//! Compiling eval code: like a script, except for where its declarations go. `let`, `const` and
//! `class` stay inside the code, and so does everything in strict code. The `var`s and functions of
//! sloppy code belong to the scope `eval` is called from.
//!
//! For a direct call the compiler records the scopes open there ([`EvalSite`]). When the call runs, a
//! compiler is put back in that state and compiles the text as an arrow function at that place. The
//! design is described in `docs/engine-plan.md`.

use super::*;
use crate::syntax::ParseContext;

/// The hidden variable of a sloppy function with a direct call of `eval`: an object without a
/// prototype whose properties are the variables that eval code added to the function. Scripts can
/// not reach the object itself.
pub(super) const ADDED: &str = "%vars";

/// The hidden variable of the scope a `with` statement opens: its object. Names are looked up in it
/// the way they are in an `ADDED` object, at the steps `Op::With` gives.
const WITH: &str = "%with";

/// An object a name may be found in when the code runs.
#[derive(Clone, Copy)]
struct Object {
    with: bool,
    /// Where the variable holding it is.
    env: (u16, u16),
}

/// What a record costs in the memory model: fixed numbers, for the same count on every target.
const SITE_BYTES: u64 = 96;
const SCOPE_BYTES: u64 = 256;
const NAME_BYTES: u64 = 96;
/// Fuel for each name when a scope is opened again.
const NAME_FUEL: u64 = 6;
/// Scopes around one call, those of the evals it runs in included.
const MAX_SCOPES: u32 = 1000;

/// One scope around a direct call of `eval`.
#[derive(Debug)]
pub struct EvalScope {
    outer: Option<Rc<EvalScope>>,
    /// The function the scope is in: scopes of one function share it.
    func: Rc<EvalFunc>,
    names: DetMap<Name, Binding>,
    has_env: bool,
    catch: bool,
    /// Scopes, and names in them, from here outwards.
    depth: u32,
    total_names: u64,
    /// Fuel for hashing the long ones among those names once.
    long_names: u64,
}

/// The scopes around one are let go in a loop: a chain can be longer than the native stack is deep.
impl Drop for EvalScope {
    fn drop(&mut self) {
        let mut next = self.outer.take();
        while let Some(mut scope) = next.and_then(|s| Rc::try_unwrap(s).ok()) {
            next = scope.outer.take();
        }
    }
}

/// A function around a direct call of `eval`.
#[derive(Debug)]
pub struct EvalFunc {
    /// Not a function but the script, for the variables of its blocks.
    is_program: bool,
    arrow: bool,
    role: FnRole,
    super_cell: bool,
}

/// A direct call of `eval`: what its text is compiled in.
#[derive(Debug)]
pub struct EvalSite {
    scope: Option<Rc<EvalScope>>,
    strict: bool,
    in_field: bool,
    new_target: bool,
    super_call: bool,
    role: FnRole,
    /// The bytes of the record itself and of the scopes recorded for it first.
    bytes: u64,
}

impl EvalSite {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// How many names are in sight.
    pub fn names(&self) -> u64 {
        self.scope.as_ref().map_or(0, |s| s.total_names + u64::from(s.depth))
    }

    /// What going through those names costs, for the long ones.
    pub fn long_names(&self) -> u64 {
        self.scope.as_ref().map_or(0, |s| s.long_names)
    }

    /// What the parser needs to know about the call's surroundings.
    pub fn context(&self) -> ParseContext {
        let mut private_names = DetSet::default();
        let mut scope = self.scope.as_ref();
        while let Some(s) = scope {
            private_names.extend(s.names.keys().filter(|n| n.starts_with('#')).cloned());
            scope = s.outer.as_ref();
        }
        ParseContext {
            strict: self.strict,
            new_target: self.new_target,
            super_prop: match self.role {
                FnRole { home: 0, .. } => 0,
                _ => 2,
            },
            super_call: self.super_call,
            in_field: self.in_field,
            private_names,
        }
    }
}

/// The global names a script or sloppy eval code declares. The machine checks that it can create all
/// of them before it runs any of the code.
#[derive(Debug, Default)]
pub struct GlobalDecls {
    /// The `let`, `const` and class names of a script. Those of eval code are its own.
    pub lexical: Vec<Atom>,
    pub functions: Vec<Atom>,
    /// The `var` names that are not also functions.
    pub vars: Vec<Atom>,
}

/// Where the `var`s and functions of eval code go.
enum VarScope {
    /// The code is strict: its own scope.
    Own,
    Global,
    /// The function scope at this place. The names it does not declare are properties of its
    /// `ADDED` object.
    Function((u32, u32), DetSet<Name>),
}

/// The variable that a function declared in a block of sloppy code sets when its declaration is
/// evaluated (Annex B.3.2).
#[derive(Clone, Copy, Debug)]
pub(super) enum BlockFnVar {
    /// The global of its name, if the slot holds true.
    Global(u32),
    /// The variable of its name in this scope.
    Scope((u32, u32)),
    /// A property of the `ADDED` object of this scope.
    Added((u32, u32)),
}

/// The slot that says where a name was found: the position of an object among those `added` lists,
/// or their number when it was in none.
#[derive(Clone, Copy)]
pub(super) struct Found(u32);

/// Compile eval code, charging `meter`: at a direct call's site, or in the global scope. Code 0 of
/// the module is the text itself.
pub fn compile_eval(
    heap: &mut Heap,
    prog: &Program,
    meter: &Meter,
    site: Option<&EvalSite>,
) -> CR<(Module, GlobalDecls)> {
    let mut c = Compiler::new(heap, meter);
    if let Some(site) = site {
        c.enter_site(site)?;
    }
    let decls = c.eval_code(prog, site)?;
    // Code that could not be paid for was left out.
    meter.check()?;
    Ok((c.module(), decls))
}

impl Compiler<'_> {
    // ---- the call ---------------------------------------------------------------

    /// `eval(...)`, its callee pushed: an ordinary call, unless that is the intrinsic `eval`.
    pub(super) fn eval_call(&mut self, args: &[Expr]) -> CR<()> {
        let spread = args.iter().any(|a| matches!(a, Expr::Spread(_)));
        if spread {
            self.spread_args(args)?;
        } else {
            for a in args {
                self.expr(a)?;
            }
        }
        let site = self.eval_site()?;
        let end = self.label();
        let n = args.len() as u32;
        self.emit(Op::DirectEval(if spread { EVAL_SPREAD } else { n }, site));
        self.emit(Op::JumpIfTrue(end));
        self.emit(if spread { Op::CallSpread } else { Op::Call(n) });
        self.bind(end);
        Ok(())
    }

    /// Record the current place.
    fn eval_site(&mut self) -> CR<u32> {
        let (scope, new_bytes) = self.record_scopes()?;
        let bytes = SITE_BYTES + new_bytes;
        self.meter.hold(bytes)?;
        let home = self.home_func();
        let (new_target, super_call) = (!home.is_program, home.role.class_kind == 2);
        let f = self.f();
        let site = EvalSite {
            scope,
            strict: f.strict,
            in_field: f.in_field,
            new_target,
            super_call,
            role: f.role,
            bytes,
        };
        self.evals.push(site);
        Ok(self.evals.len() as u32 - 1)
    }

    /// The record of the innermost open scope. Those of the scopes around it that have none yet are
    /// made on the way; the number is their size.
    fn record_scopes(&mut self) -> CR<(Option<Rc<EvalScope>>, u64)> {
        let mut todo: Vec<(usize, usize)> = Vec::new();
        let mut outer = None;
        'search: for f in (0..self.stack.len()).rev() {
            for s in (0..self.stack[f].scopes.len()).rev() {
                outer = self.stack[f].scopes[s].record.clone();
                if outer.is_some() {
                    break 'search;
                }
                todo.push((f, s));
            }
        }
        let mut bytes = 0;
        let mut func: Option<(usize, Rc<EvalFunc>)> = None;
        for (f, s) in todo.into_iter().rev() {
            let same = |o: &Rc<EvalScope>| s > 0 && o.depth > 0;
            let shared = match (&func, &outer) {
                (Some((at, e)), _) if *at == f => e.clone(),
                // The scope before this one, in the same function, was recorded earlier.
                (_, Some(o)) if same(o) => o.func.clone(),
                _ => {
                    let of = &self.stack[f];
                    Rc::new(EvalFunc {
                        is_program: of.is_program,
                        arrow: of.arrow,
                        role: of.role,
                        super_cell: of.super_cell,
                    })
                }
            };
            func = Some((f, shared.clone()));
            let scope = &self.stack[f].scopes[s];
            // Only variables in the heap can be reached; the frame slots left are the compiler's own.
            let in_heap = |b: &Binding| matches!(b.loc, Loc::Env(_));
            let names = scope.names.iter().filter(|(_, b)| in_heap(b));
            let names: DetMap<Name, Binding> = names.map(|(n, b)| (n.clone(), *b)).collect();
            self.meter.step(1 + names.len() as u64)?;
            bytes += SCOPE_BYTES + names.keys().map(|n| NAME_BYTES + n.len() as u64).sum::<u64>();
            let long = names.keys().map(|n| long_name(n)).sum::<u64>();
            self.meter.step(long)?;
            let of_outer = |o: &Rc<EvalScope>| (o.depth, o.total_names, o.long_names);
            let (depth, total, total_long) = outer.as_ref().map_or((0, 0, 0), of_outer);
            if depth >= MAX_SCOPES {
                return Err(CompileError::Trap(Trap::TooDeep));
            }
            let record = Rc::new(EvalScope {
                outer,
                func: shared,
                total_names: total + names.len() as u64,
                long_names: total_long + long,
                names,
                has_env: scope.has_env,
                catch: scope.catch,
                depth: depth + 1,
            });
            self.stack[f].scopes[s].record = Some(record.clone());
            outer = Some(record);
        }
        Ok((outer, bytes))
    }

    // ---- the text ---------------------------------------------------------------

    /// Open the scopes recorded at `site` again.
    fn enter_site(&mut self, site: &EvalSite) -> CR<()> {
        self.meter.step(1 + site.names() * NAME_FUEL + site.long_names())?;
        self.meter.hold(site.names() * NAME_BYTES)?;
        let mut chain: Vec<&Rc<EvalScope>> = Vec::new();
        let mut next = site.scope.as_ref();
        while let Some(s) = next {
            chain.push(s);
            next = s.outer.as_ref();
        }
        // The script, whose own names are global.
        self.new_func(false, true, 0);
        let mut last: Option<&Rc<EvalFunc>> = None;
        for s in chain.into_iter().rev() {
            if !last.is_some_and(|f| Rc::ptr_eq(f, &s.func)) {
                let home = self.f().home;
                self.new_func(false, s.func.is_program, 0);
                let f = self.f();
                f.role = s.func.role;
                f.super_cell = s.func.super_cell;
                f.arrow = s.func.arrow;
                if f.arrow {
                    f.home = home;
                }
                last = Some(&s.func);
            }
            let at = (self.stack.len() as u32 - 1, self.f().scopes.len() as u32);
            for n in s.names.keys() {
                self.sites.entry(n.clone()).or_default().push(at);
            }
            let scope = Scope {
                names: s.names.clone(),
                has_env: s.has_env,
                env_count: 0,
                env_below: self.env_depth,
                epoch: 1,
                base_slot: 0,
                held: 0,
                catch: s.catch,
                record: Some(s.clone()),
            };
            self.env_depth += u32::from(s.has_env);
            self.f().scopes.push(scope);
        }
        Ok(())
    }

    fn eval_code(&mut self, prog: &Program, site: Option<&EvalSite>) -> CR<GlobalDecls> {
        let mut vars = NameList::default();
        var_names(&prog.body, &mut vars);
        // Of two functions with one name only the last is ever seen.
        let functions = function_decls(&prog.body);
        let mut last: DetMap<Name, usize> = DetMap::default();
        for (i, f) in functions.iter().enumerate() {
            last.insert(f.name.clone().expect("declarations are named"), i);
        }
        let mut names: DetSet<Name> = last.keys().cloned().collect();
        let lex = lexical_names(&prog.body);
        if let Some((n, _)) = lex.iter().find(|(n, _)| vars.contains(n) || names.contains(n)) {
            return syntax(format!("Identifier '{n}' has already been declared"));
        }
        names.extend(vars.iter().cloned());
        let target = if prog.strict {
            VarScope::Own
        } else {
            let in_order = functions.iter().filter_map(|f| f.name.as_ref()).chain(vars.iter());
            self.var_scope(names, in_order)?
        };

        // `this`, `new.target` and `super` are those of the code around, as in an arrow function.
        let home = self.stack.last().map_or(0, |f| f.home);
        self.new_func(prog.strict, true, 0);
        let f = self.f();
        f.arrow = true;
        f.home = home;
        if let Some(site) = site {
            f.role.home = site.role.home;
            f.in_field = site.in_field;
        }
        let c = self.alloc_slot();
        self.f().completion = Some(c);

        let mut decls: Vec<(Name, BKind)> = Vec::new();
        if prog.strict {
            decls.extend(vars.iter().map(|n| (n.clone(), BKind::Var)));
            decls.extend(functions.iter().filter_map(|f| Some((f.name.clone()?, BKind::Func))));
        }
        let lexical = |k: VarKind| if k == VarKind::Const { BKind::Const } else { BKind::Let };
        decls.extend(lex.iter().map(|(n, k)| (n.clone(), lexical(*k))));
        let captured = self.free.nested_free(&prog.body);
        self.open_scope(&decls, &captured)?;

        let mut out = GlobalDecls::default();
        if !prog.strict {
            for f in block_functions(&prog.body, &lex) {
                self.eval_block_fn(&f, &target)?;
            }
        }
        for (i, f) in functions.iter().enumerate() {
            let n = f.name.as_ref().expect("declarations are named");
            // The others are compiled too, for the errors in them.
            let idx = self.function(f, false, None)?;
            if last[n] != i {
                continue;
            }
            // Straight to the scope it is declared in: a `catch` parameter may have the same name.
            match &target {
                VarScope::Own => {
                    self.emit(Op::Closure(idx));
                    self.init_own(n, VarKind::Var)?;
                }
                VarScope::Global => {
                    let a = self.atom(n)?;
                    out.functions.push(a);
                    self.emit(Op::Closure(idx));
                    self.emit(Op::SetGlobal(a, false));
                    self.emit(Op::Pop);
                }
                VarScope::Function(at, missing) if missing.contains(n) => {
                    let a = self.atom(n)?;
                    let (h, i) = self.env_at(*at, ADDED)?;
                    self.emit(Op::GetEnv(h, i));
                    self.emit(Op::Closure(idx));
                    self.emit(Op::InitProp(a));
                    self.emit(Op::Pop);
                }
                VarScope::Function(at, _) => {
                    let (h, i) = self.env_at(*at, n)?;
                    self.emit(Op::Closure(idx));
                    self.emit(Op::InitEnv(h, i));
                }
            }
        }
        for n in vars.iter().filter(|n| !last.contains_key(*n)) {
            match &target {
                VarScope::Global => out.vars.push(self.atom(n)?),
                VarScope::Function(at, missing) if missing.contains(n) => self.add_var(n, *at)?,
                _ => {}
            }
        }
        self.stmts(&prog.body)?;
        self.emit(Op::GetLocal(c));
        self.emit(Op::Return);
        let code = self.finish(None, 0, (0, 0));
        self.codes[0] = Some(code);
        Ok(out)
    }

    /// Where the `names` that sloppy code declares go from the place the compiler is at, or the
    /// SyntaxError when a `let` or the like is on the way. The error is about the first such name
    /// `in_order`: the order of a set is not the same on every target.
    fn var_scope<'a>(&mut self, mut names: DetSet<Name>, mut in_order: impl Iterator<Item = &'a Name>) -> CR<VarScope> {
        let work = 1 + names.len() as u64 + names.iter().map(|n| long_name(n)).sum::<u64>();
        for f in (0..self.stack.len()).rev() {
            for s in (0..self.stack[f].scopes.len()).rev() {
                let scope = &self.stack[f].scopes[s];
                let last = scope.names.contains_key(ADDED);
                if scope.catch {
                    continue;
                }
                self.meter.step(work)?;
                let clash = |n: &&Name| match scope.names.get(*n) {
                    None => false,
                    Some(b) => !last || matches!(b.kind, BKind::Let | BKind::Const),
                };
                if names.iter().any(|n| clash(&n)) {
                    let n = in_order.find(clash).expect("the same names");
                    return syntax(format!("Identifier '{n}' has already been declared"));
                }
                if last {
                    names.retain(|n| {
                        let there = scope.names.get(n);
                        there.is_none_or(|b| b.kind == BKind::FnName)
                    });
                    return Ok(VarScope::Function((f as u32, s as u32), names));
                }
            }
        }
        Ok(VarScope::Global)
    }

    // ---- functions in blocks (Annex B.3.2) ------------------------------------------

    /// Declare the global that `f`, declared in a block, sets.
    pub(super) fn global_block_fn(&mut self, f: &Rc<Function>, deletable: bool) -> CR<()> {
        let a = self.atom(f.name.as_ref().expect("declarations are named"))?;
        let slot = self.alloc_slot();
        self.emit(Op::DeclBlockFn(a, deletable));
        self.emit(Op::InitLocal(slot));
        self.f().block_fns.insert(Rc::as_ptr(f), BlockFnVar::Global(slot));
        Ok(())
    }

    /// The same for one in eval code, whose `var`s go to `target`.
    fn eval_block_fn(&mut self, f: &Rc<Function>, target: &VarScope) -> CR<()> {
        let n = f.name.as_ref().expect("declarations are named");
        // The scopes of the text itself were looked at: these are those around the call.
        let last = match target {
            VarScope::Function(at, _) => *at,
            _ => (0, 0),
        };
        let top = self.stack.len() - 1;
        for (fi, func) in self.stack[..top].iter().enumerate().skip(last.0 as usize) {
            for (si, scope) in func.scopes.iter().enumerate() {
                let at = (fi as u32, si as u32);
                let is_target = at == last && matches!(target, VarScope::Function(..));
                if at < last || scope.catch {
                    continue;
                }
                self.meter.step(1 + long_name(n))?;
                let lexical = |b: &Binding| matches!(b.kind, BKind::Let | BKind::Const);
                if scope.names.get(n).is_some_and(|b| !is_target || lexical(b)) {
                    return Ok(());
                }
            }
        }
        let VarScope::Function(at, _) = target else {
            return self.global_block_fn(f, true);
        };
        let scope = &self.stack[at.0 as usize].scopes[at.1 as usize];
        let there = scope.names.get(n).is_some_and(|b| b.kind != BKind::FnName);
        if !there {
            self.add_var(n, *at)?;
        }
        let var = if there {
            BlockFnVar::Scope(*at)
        } else {
            BlockFnVar::Added(*at)
        };
        self.f().block_fns.insert(Rc::as_ptr(f), var);
        Ok(())
    }

    /// The declaration of `f` is evaluated: the variable outside the block gets the block's value.
    pub(super) fn set_block_fn(&mut self, f: &Rc<Function>) -> CR<()> {
        let Some(&var) = self.f().block_fns.get(&Rc::as_ptr(f)) else {
            return Ok(());
        };
        let n = f.name.as_ref().expect("declarations are named");
        match var {
            BlockFnVar::Global(slot) => {
                let a = self.atom(n)?;
                let skip = self.label();
                self.emit(Op::GetLocal(slot));
                self.emit(Op::JumpIfFalse(skip));
                self.load_own(n)?;
                self.emit(Op::SetGlobal(a, false));
                self.emit(Op::Pop);
                self.bind(skip);
            }
            BlockFnVar::Scope(at) => {
                self.load_own(n)?;
                let scope = &self.stack[at.0 as usize].scopes[at.1 as usize];
                let op = match scope.names[n].loc {
                    Loc::Local(s) => Op::InitLocal(s),
                    Loc::Env(i) => Op::InitEnv(self.hops_to(scope)?, i),
                };
                self.emit(op);
            }
            BlockFnVar::Added(at) => {
                let a = self.atom(n)?;
                let (h, i) = self.env_at(at, ADDED)?;
                self.emit(Op::GetEnv(h, i));
                self.load_own(n)?;
                self.emit(Op::SetProp(a, 0));
                self.emit(Op::Pop);
            }
        }
        Ok(())
    }

    // ---- names that eval code can add ---------------------------------------------

    /// Make `name` a variable of the `ADDED` object of the scope at `at`, if it is not one.
    fn add_var(&mut self, name: &Name, at: (u32, u32)) -> CR<()> {
        let object = self.env_at(at, ADDED)?;
        let a = self.atom(name)?;
        let there = self.label();
        let text = self.str_const(&Chars::from_text(name));
        self.has_added(
            a,
            text,
            Object {
                with: false,
                env: object,
            },
        );
        self.emit(Op::JumpIfTrue(there));
        self.emit(Op::GetEnv(object.0, object.1));
        self.emit(Op::Undef);
        self.emit(Op::InitProp(a));
        self.emit(Op::Pop);
        self.bind(there);
        Ok(())
    }

    /// Make the `ADDED` object of the scope just opened.
    pub(super) fn make_added(&mut self) -> CR<()> {
        self.emit(Op::NewObject);
        self.emit(Op::Null);
        self.emit(Op::InitProto);
        self.init_own(&ADDED.into(), VarKind::Var)
    }

    /// The heap scope and slot of a variable of the scope at `at`.
    fn env_at(&self, at: (u32, u32), name: &str) -> CR<(u16, u16)> {
        let scope = &self.stack[at.0 as usize].scopes[at.1 as usize];
        match scope.names[name].loc {
            Loc::Env(i) => Ok((self.hops_to(scope)?, i)),
            Loc::Local(_) => unsupported("a captured variable was not marked captured"),
        }
    }

    /// Whether the `ADDED` object at `object` is closer than the variable `name` that code declares.
    /// The name of a function expression is outside the variables of the function.
    fn hides(&self, object: (u32, u32), name: &str) -> bool {
        match self.sites.get(name).and_then(|v| v.last()) {
            None => true,
            Some(&at) if at == object => {
                let scope = &self.stack[at.0 as usize].scopes[at.1 as usize];
                scope.names[name].kind == BKind::FnName
            }
            Some(&at) => object > at,
        }
    }

    /// Whether the variable `name` could be one that eval code added or a property of a `with` object,
    /// so that it has to be looked up when the code runs. Never where neither is around.
    pub(super) fn may_be_added(&self, name: &str) -> bool {
        let closest = |hidden: &str| self.sites.get(hidden).and_then(|v| v.last()).copied();
        let mut around = [closest(ADDED), closest(WITH)].into_iter().flatten().peekable();
        around.peek().is_some() && !name.starts_with(['%', '#']) && around.any(|o| self.hides(o, name))
    }

    /// Whether a `with` object is among those `name` is looked up in.
    pub(super) fn in_with(&self, name: &str) -> bool {
        let closest = self.sites.get(WITH).and_then(|v| v.last());
        !name.starts_with(['%', '#']) && closest.is_some_and(|&o| self.hides(o, name))
    }

    /// The objects to look for `name` in, innermost first.
    fn added(&self, name: &str) -> CR<Vec<Object>> {
        let closer = |hidden: &str| {
            let all = self.sites.get(hidden).map_or(&[][..], |v| v);
            all.iter().rev().copied().take_while(|o| self.hides(*o, name))
        };
        let (mut vars, mut with) = (closer(ADDED).peekable(), closer(WITH).peekable());
        let mut out = Vec::new();
        loop {
            // Places are ordered outside in, so the greater of the two is the closer one.
            let is_with = match (vars.peek(), with.peek()) {
                (None, None) => return Ok(out),
                (v, w) => w > v,
            };
            let (at, hidden) = if is_with {
                (with.next(), WITH)
            } else {
                (vars.next(), ADDED)
            };
            let env = self.env_at(at.expect("peeked"), hidden)?;
            out.push(Object { with: is_with, env });
        }
    }

    // ---- `with` -----------------------------------------------------------------

    pub(super) fn with(&mut self, object: &Expr, body: &Stmt) -> CR<()> {
        self.set_completion_undefined();
        self.expr(object)?;
        let none = self.atom(WITH)?;
        self.emit(Op::With(none, WITH_TO_OBJECT));
        let name = Name::from(WITH);
        let mut captured = DetSet::default();
        captured.insert(name.clone());
        self.open_scope(&[(name, BKind::Var)], &captured)?;
        self.emit(Op::InitEnv(0, 0));
        self.stmt(body)?;
        self.close_scope();
        Ok(())
    }

    /// Push `function this` for a call of `name` under a `with`.
    pub(super) fn load_callee(&mut self, name: &Name) -> CR<()> {
        let a = self.atom(name)?;
        let get = if self.f().strict { WITH_GET_STRICT } else { WITH_GET };
        self.look_up(
            name,
            |c, _, o| {
                c.emit(Op::GetEnv(o.env.0, o.env.1));
                if o.with {
                    c.emit(Op::With(a, get));
                    c.emit(Op::GetEnv(o.env.0, o.env.1));
                } else {
                    c.emit(Op::GetProp(a, 0));
                    c.emit(Op::Undef);
                }
                Ok(())
            },
            |c, _| {
                c.load_own(name)?;
                c.emit(Op::Undef);
                Ok(())
            },
        )
    }

    /// Push whether `object` has `name`, a string of the function.
    fn has_added(&mut self, a: Atom, name: u32, object: Object) {
        if object.with {
            self.emit(Op::GetEnv(object.env.0, object.env.1));
            self.emit(Op::With(a, WITH_HAS));
        } else {
            self.emit(Op::Str(name));
            self.emit(Op::GetEnv(object.env.0, object.env.1));
            self.emit(Op::In);
        }
    }

    /// Run `then` for the first object that has `name`, or `other` if none does.
    fn look_up(
        &mut self,
        name: &Name,
        then: impl Fn(&mut Self, u32, Object) -> CR<()>,
        other: impl FnOnce(&mut Self, u32) -> CR<()>,
    ) -> CR<()> {
        let objects = self.added(name)?;
        let end = self.label();
        let a = self.atom(name)?;
        let text = match objects.iter().all(|o| o.with) {
            true => 0,
            false => self.str_const(&Chars::from_text(name)),
        };
        for (i, object) in objects.iter().enumerate() {
            let next = self.label();
            self.has_added(a, text, *object);
            self.emit(Op::JumpIfFalse(next));
            then(self, i as u32, *object)?;
            self.emit(Op::Jump(end));
            self.bind(next);
        }
        other(self, objects.len() as u32)?;
        self.bind(end);
        Ok(())
    }

    /// Push the value of `name`, or its `typeof`.
    pub(super) fn load_added(&mut self, name: &Name, of_type: bool) -> CR<()> {
        let a = self.atom(name)?;
        let get = if self.f().strict { WITH_GET_STRICT } else { WITH_GET };
        self.look_up(
            name,
            |c, _, o| {
                c.emit(Op::GetEnv(o.env.0, o.env.1));
                c.emit(if o.with { Op::With(a, get) } else { Op::GetProp(a, 0) });
                if of_type {
                    c.emit(Op::Typeof);
                }
                Ok(())
            },
            |c, _| if of_type { c.typeof_own(name) } else { c.load_own(name) },
        )
    }

    /// `typeof name` for a name that no eval code can have added.
    pub(super) fn typeof_own(&mut self, name: &Name) -> CR<()> {
        if let Res::Global = self.resolve(name)? {
            let a = self.atom(name)?;
            self.emit(Op::TypeofGlobal(a));
        } else {
            self.load_own(name)?;
            self.emit(Op::Typeof);
        }
        Ok(())
    }

    pub(super) fn delete_added(&mut self, name: &Name) -> CR<()> {
        let a = self.atom(name)?;
        self.look_up(
            name,
            |c, _, o| {
                c.emit(Op::GetEnv(o.env.0, o.env.1));
                c.emit(Op::DeleteProp(a));
                Ok(())
            },
            |c, _| {
                let global = matches!(c.resolve(name)?, Res::Global);
                c.emit(if global { Op::DeleteGlobal(a) } else { Op::False });
                Ok(())
            },
        )
    }

    /// Find `name` now, for a store later: an assignment decides where it goes before its right side
    /// runs. The slot is the caller's to give back.
    pub(super) fn find_added(&mut self, name: &Name) -> CR<Found> {
        let slot = self.alloc_slot();
        self.look_up(
            name,
            |c, i, _| {
                c.emit(Op::Num(f64::from(i)));
                Ok(())
            },
            |c, n| {
                c.emit(Op::Num(f64::from(n)));
                Ok(())
            },
        )?;
        self.emit(Op::InitLocal(slot));
        Ok(Found(slot))
    }

    /// Run `then` for the object `name` was found in, or `other` if it was in none.
    fn at_found(
        &mut self,
        name: &Name,
        at: Found,
        then: impl Fn(&mut Self, Object),
        other: impl FnOnce(&mut Self) -> CR<()>,
    ) -> CR<()> {
        let end = self.label();
        for (i, object) in self.added(name)?.into_iter().enumerate() {
            let next = self.label();
            self.emit(Op::GetLocal(at.0));
            self.emit(Op::Num(i as f64));
            self.emit(Op::StrictEq);
            self.emit(Op::JumpIfFalse(next));
            then(self, object);
            self.emit(Op::Jump(end));
            self.bind(next);
        }
        other(self)?;
        self.bind(end);
        Ok(())
    }

    pub(super) fn load_found(&mut self, name: &Name, at: Found) -> CR<()> {
        let a = self.atom(name)?;
        let get = if self.f().strict { WITH_GET_STRICT } else { WITH_GET };
        self.at_found(
            name,
            at,
            |c, o| {
                c.emit(Op::GetEnv(o.env.0, o.env.1));
                c.emit(if o.with { Op::With(a, get) } else { Op::GetProp(a, 0) });
            },
            |c| c.load_own(name),
        )
    }

    /// Store the value on top of the stack, which stays there.
    pub(super) fn store_found(&mut self, name: &Name, at: Found) -> CR<()> {
        let a = self.atom(name)?;
        let set = if self.f().strict { WITH_SET_STRICT } else { WITH_SET };
        self.at_found(
            name,
            at,
            |c, o| {
                c.emit(Op::GetEnv(o.env.0, o.env.1));
                c.emit(Op::Swap);
                c.emit(if o.with { Op::With(a, set) } else { Op::SetProp(a, 0) });
            },
            |c| c.store_own(name),
        )
    }

    /// The value of a class field. Without a name for it the key is on top of the stack.
    pub(super) fn field_value(&mut self, v: &Expr, hint: Option<Atom>) -> CR<()> {
        let outer = std::mem::replace(&mut self.f().in_field, true);
        let r = match hint {
            Some(_) => self.expr_hint(v, hint),
            None => self.expr_named_by_key(v),
        };
        self.f().in_field = outer;
        r
    }
}
