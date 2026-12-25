//! Compiling eval code: like a script, except for where its declarations go. `let`, `const` and
//! `class` stay inside the code, and so does everything in strict code. The `var`s and functions of
//! sloppy code belong to the scope `eval` is called from.
//!
//! For a direct call the compiler records the scopes open there ([`EvalSite`]). When the call runs, a
//! compiler is put back in that state and compiles the text as an arrow function at that place. The
//! design is described in `docs/engine-plan.md`.

use super::*;
use crate::syntax::{ParseContext, PrivateNames};

/// The hidden variable of a sloppy function with a direct call of `eval`: an object without a
/// prototype whose properties are the variables that eval code added to the function. Scripts can
/// not reach the object itself.
pub(super) const ADDED: &str = "%vars";

/// The hidden variable of the scope a `with` statement opens: its object. Names are looked up in it
/// the way they are in an `ADDED` object, at the steps `Op::With` gives.
pub(super) const WITH: &str = "%with";

/// A variable that holds an object names may be found in: `ADDED`, or `WITH`.
#[derive(Clone, Copy)]
pub(super) struct Holder {
    pub with: bool,
    pub at: Binding,
}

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
/// Fuel for each name when a scope is opened again, and for each private name put in a set.
const NAME_FUEL: u64 = 6;
/// What the meter counts for an atom in a list of declarations, and for a function in `Func::block_fns`.
pub(super) const ATOM_ITEM_BYTES: u64 = 4;
pub(super) const BLOCK_FN_BYTES: u64 = 96;
/// Scopes around one call, those of the evals it runs in included.
const MAX_SCOPES: u32 = 1000;

/// One scope around a direct call of `eval`.
#[derive(Debug)]
pub struct EvalScope {
    outer: Option<Rc<EvalScope>>,
    /// The function the scope is in: scopes of one function share it.
    func: Rc<EvalFunc>,
    /// The variables in the heap: name, slot and kind.
    names: Vec<(Name, u16, BKind)>,
    /// The private names in sight.
    private: Option<Rc<PrivateNames>>,
    has_env: bool,
    catch: bool,
    /// Scopes, and names in them, from here outwards.
    depth: u32,
    total_names: u64,
    /// Fuel for looking up the long ones among those names once.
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
        ParseContext {
            strict: self.strict,
            new_target: self.new_target,
            super_prop: match self.role {
                FnRole { home: 0, .. } => 0,
                _ => 2,
            },
            super_call: self.super_call,
            in_field: self.in_field,
            private_names: self.scope.as_ref().and_then(|s| s.private.clone()),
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
#[derive(Clone, Copy)]
enum VarScope {
    /// The code is strict: its own scope.
    Own,
    Global,
    /// The function scope with this `ADDED` object. The names the scope does not declare are properties of
    /// the object.
    Function(Binding),
}

/// The variable that a function declared in a block of sloppy code sets when its declaration is
/// evaluated (Annex B.3.2).
#[derive(Clone, Copy, Debug)]
pub(super) enum BlockFnVar {
    /// The global of its name, if the slot holds true.
    Global(u32),
    /// This variable of its name.
    Scope(Binding),
    /// A property of this `ADDED` object.
    Added(Binding),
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
        // The innermost scopes that have no record yet, and the one around them that has.
        let recorded = self.scopes.iter().rposition(|s| s.record.is_some());
        let mut outer = recorded.and_then(|s| self.scopes[s].record.clone());
        let (mut bytes, mut f) = (0, 0);
        let mut func: Option<(usize, Rc<EvalFunc>)> = None;
        for s in recorded.map_or(0, |s| s + 1)..self.scopes.len() {
            // The function the scope is in: the last that begins before it.
            while self.stack.get(f + 1).is_some_and(|next| next.first_scope <= s) {
                f += 1;
            }
            let of = &self.stack[f];
            let shared = match (&func, &outer) {
                (Some((at, e)), _) if *at == f => e.clone(),
                // The scope before this one, in the same function, was recorded earlier.
                (_, Some(o)) if s > of.first_scope => o.func.clone(),
                _ => Rc::new(EvalFunc {
                    is_program: of.is_program,
                    arrow: of.arrow,
                    role: of.role,
                    super_cell: of.super_cell,
                }),
            };
            func = Some((f, shared.clone()));
            let scope = &self.scopes[s];
            self.meter.step(1 + scope.names.len() as u64)?;
            // Only variables in the heap can be reached; the frame slots left are the compiler's own.
            let in_heap = scope.names.iter().filter_map(|d| match d.loc {
                Loc::Env(i) => Some((d.name.clone(), i, d.kind)),
                Loc::Local(_) => None,
            });
            let names: Vec<(Name, u16, BKind)> = in_heap.collect();
            bytes += SCOPE_BYTES + names.iter().map(|(n, ..)| NAME_BYTES + n.len() as u64).sum::<u64>();
            let private: NameSet = (names.iter().map(|(n, ..)| n).filter(|n| n.starts_with('#')))
                .cloned()
                .collect();
            self.meter.step(private.len() as u64 * NAME_FUEL)?;
            let around = outer.as_ref().and_then(|o| o.private.clone());
            let private = match private.is_empty() {
                true => around,
                false => Some(Rc::new(PrivateNames::new(private, around))),
            };
            let of_outer = |o: &Rc<EvalScope>| (o.depth, o.total_names, o.long_names);
            let (depth, total, total_long) = outer.as_ref().map_or((0, 0, 0), of_outer);
            if depth >= MAX_SCOPES {
                return Err(CompileError::Trap(Trap::TooDeep));
            }
            let record = Rc::new(EvalScope {
                outer,
                func: shared,
                total_names: total + names.len() as u64,
                long_names: total_long + names.iter().map(|(n, ..)| n.long()).sum::<u64>(),
                names,
                private,
                has_env: scope.has_env,
                catch: scope.catch,
                depth: depth + 1,
            });
            self.scopes[s].record = Some(record.clone());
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
            self.scopes.push(Scope {
                names: Vec::new(),
                has_env: s.has_env,
                env_below: self.env_depth,
                epoch: 1,
                base_slot: 0,
                held: 0,
                catch: s.catch,
                record: Some(s.clone()),
            });
            for (n, slot, kind) in &s.names {
                self.declare(n.clone(), Loc::Env(*slot), *kind);
            }
            self.env_depth += u32::from(s.has_env);
        }
        Ok(())
    }

    fn eval_code(&mut self, prog: &Program, site: Option<&EvalSite>) -> CR<GlobalDecls> {
        let mut vars = NameList::default();
        let blocks = each_var(&prog.body, &self.meter, &mut |n| vars.add(n, &self.meter))?;
        // Of two functions with one name only the last is ever seen.
        let functions = function_decls(&prog.body);
        let mut last: NameMap<usize> = NameMap::new();
        for (i, f) in functions.iter().enumerate() {
            last.insert(decl_name(f).clone(), i);
        }
        let lex = lexical_names(&prog.body, &self.meter)?;
        if let Some((n, _)) = lex.iter().find(|(n, _)| vars.contains(n) || last.contains_key(n)) {
            return already_declared(n);
        }
        let target = match prog.strict {
            true => VarScope::Own,
            false => self.var_scope(functions.iter().map(|f| decl_name(f)).chain(vars.iter()))?,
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
            decls.extend(functions.iter().map(|f| (decl_name(f).clone(), BKind::Func)));
        }
        decls.extend(lex.iter().map(|(n, k)| (n.clone(), lexical_kind(*k))));
        let mut walk = self.free.used_among(names_of(&decls));
        walk.stmts(&prog.body);
        let captured = walk.used();
        self.open_scope(&decls, &captured)?;
        captured.free(&self.meter);
        drop(decls);

        let mut out = GlobalDecls::default();
        if blocks && !prog.strict {
            let found = block_functions(&prog.body, &lex, &self.meter)?;
            for f in &found {
                self.eval_block_fn(f, target)?;
            }
            self.meter.free(found.capacity() as u64 * FOUND_BYTES);
        }
        drop(lex);
        for (i, f) in functions.iter().enumerate() {
            let n = decl_name(f);
            // The others are compiled too, for the errors in them.
            let idx = self.function(f, false, None)?;
            if last.get(n) != Some(&i) {
                continue;
            }
            // Straight to the scope it is declared in: a `catch` parameter may have the same name.
            match target {
                VarScope::Own => {
                    self.emit(Op::Closure(idx));
                    self.init_own(n, VarKind::Var)?;
                }
                VarScope::Global => {
                    let a = self.atom(n)?;
                    self.meter.push(&mut out.functions, a, ATOM_ITEM_BYTES)?;
                    self.emit(Op::Closure(idx));
                    self.emit(Op::SetGlobal(a, false));
                    self.emit(Op::Pop);
                }
                VarScope::Function(object) => match self.var_of(n, &object)? {
                    Some(b) => {
                        let (h, i) = self.env_of(&b)?;
                        self.emit(Op::Closure(idx));
                        self.emit(Op::InitEnv(h, i));
                    }
                    None => {
                        let a = self.atom(n)?;
                        let (h, i) = self.env_of(&object)?;
                        self.emit(Op::GetEnv(h, i));
                        self.emit(Op::Closure(idx));
                        self.emit(Op::InitProp(a));
                        self.emit(Op::Pop);
                    }
                },
            }
        }
        for n in vars.iter().filter(|n| !last.contains_key(n)) {
            match target {
                VarScope::Global => {
                    let a = self.atom(n)?;
                    self.meter.push(&mut out.vars, a, ATOM_ITEM_BYTES)?;
                }
                VarScope::Function(object) if self.var_of(n, &object)?.is_none() => self.add_var(n, &object)?,
                _ => {}
            }
        }
        vars.free(&self.meter);
        drop(last);
        self.stmts(&prog.body)?;
        self.emit(Op::GetLocal(c));
        self.emit(Op::Return);
        let code = self.finish(None, 0, (0, 0));
        self.codes[0] = Some(code);
        Ok(out)
    }

    /// Where the `names` that sloppy code declares go from the place the compiler is at, or the
    /// SyntaxError when a `let` or the like is on the way.
    fn var_scope<'a>(&self, names: impl Iterator<Item = &'a Name>) -> CR<VarScope> {
        let object = self.objects.iter().rev().find(|o| !o.with).map(|o| o.at);
        let target = object.map_or(VarScope::Global, VarScope::Function);
        for n in names {
            self.meter.step(1 + n.long())?;
            if self.in_the_way(n, u32::MAX, target)? {
                return already_declared(n);
            }
        }
        Ok(target)
    }

    /// Whether a `let` or the like of the scopes from `from` outwards keeps a `var` named `n` from
    /// getting to `target`. The parameter of a `catch` does not.
    fn in_the_way(&self, n: &Name, from: u32, target: VarScope) -> CR<bool> {
        let last = match target {
            VarScope::Function(object) => object.scope,
            _ => 0,
        };
        let mut passed = 0;
        let found = self
            .bindings(n)
            .inspect(|_| passed += 1)
            .take_while(|b| b.scope >= last)
            .filter(|b| b.scope <= from && !self.scope_of(b).catch)
            .any(|b| b.scope > last || matches!(b.kind, BKind::Let | BKind::Const));
        self.meter.step(passed / PASSED_PER_FUEL)?;
        Ok(found)
    }

    /// The variable `name` that code declares in the function scope with the `ADDED` object `object`. The
    /// name of a function expression is not one.
    fn var_of(&self, name: &Name, object: &Binding) -> CR<Option<Binding>> {
        let b = self.outside(name, object.scope)?;
        Ok(b.filter(|b| b.scope == object.scope && b.kind != BKind::FnName)
            .copied())
    }

    // ---- functions in blocks (Annex B.3.2) ------------------------------------------

    /// Declare the global that `f`, declared in a block, sets.
    pub(super) fn global_block_fn(&mut self, f: &Rc<Function>, deletable: bool) -> CR<()> {
        let a = self.atom(decl_name(f))?;
        let slot = self.alloc_slot();
        self.emit(Op::DeclBlockFn(a, deletable));
        self.emit(Op::InitLocal(slot));
        self.add_block_fn(f, BlockFnVar::Global(slot))
    }

    fn add_block_fn(&mut self, f: &Rc<Function>, var: BlockFnVar) -> CR<()> {
        self.meter.hold(BLOCK_FN_BYTES)?;
        self.f().block_fns.insert(Rc::as_ptr(f), var);
        Ok(())
    }

    /// The same for one in eval code, whose `var`s go to `target`.
    fn eval_block_fn(&mut self, f: &Rc<Function>, target: VarScope) -> CR<()> {
        let n = decl_name(f);
        self.meter.step(1 + n.long())?;
        // The scopes of the text itself were looked at: these are those around the call.
        let outside = self.f().first_scope as u32;
        if self.in_the_way(n, outside, target)? {
            return Ok(());
        }
        let VarScope::Function(object) = target else {
            return self.global_block_fn(f, true);
        };
        let var = match self.var_of(n, &object)? {
            Some(b) => BlockFnVar::Scope(b),
            None => {
                self.add_var(n, &object)?;
                BlockFnVar::Added(object)
            }
        };
        self.add_block_fn(f, var)
    }

    /// The declaration of `f` is evaluated: the variable outside the block gets the block's value.
    pub(super) fn set_block_fn(&mut self, f: &Rc<Function>) -> CR<()> {
        let Some(&var) = self.f().block_fns.get(&Rc::as_ptr(f)) else {
            return Ok(());
        };
        let n = decl_name(f);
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
            BlockFnVar::Scope(b) => {
                self.load_own(n)?;
                let op = match b.loc {
                    Loc::Local(s) => Op::InitLocal(s),
                    Loc::Env(i) => Op::InitEnv(self.hops_to(&b)?, i),
                };
                self.emit(op);
            }
            BlockFnVar::Added(object) => {
                let a = self.atom(n)?;
                let (h, i) = self.env_of(&object)?;
                self.emit(Op::GetEnv(h, i));
                self.load_own(n)?;
                self.emit(Op::SetProp(a, 0));
                self.emit(Op::Pop);
            }
        }
        Ok(())
    }

    // ---- names that eval code can add ---------------------------------------------

    /// Make `name` a variable of the `ADDED` object `object`, if it is not one.
    fn add_var(&mut self, name: &Name, object: &Binding) -> CR<()> {
        let object = self.env_of(object)?;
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

    /// Whether the object the variable `object` holds is closer than what `name` means here, `b`. The name of a
    /// function expression is outside the variables of the function.
    fn hides(object: &Binding, b: Option<&Binding>) -> bool {
        b.is_none_or(|b| match b.scope == object.scope {
            true => b.kind == BKind::FnName,
            false => object.scope > b.scope,
        })
    }

    /// Whether the variable `name` could be one that eval code added or a property of a `with` object,
    /// so that it has to be looked up when the code runs. Never where neither is around.
    pub(super) fn may_be_added(&self, name: &Name) -> bool {
        // If an object is closer than the variable, so is the innermost one.
        let Some(object) = self.objects.last() else {
            return false;
        };
        !name.starts_with(['%', '#']) && Self::hides(&object.at, self.names.get(name))
    }

    /// Whether a `with` object is among those `name` is looked up in.
    pub(super) fn in_with(&self, name: &Name) -> bool {
        self.may_be_added(name) && self.closer(name).any(|o| o.with)
    }

    /// The variables that hold the objects to look for `name` in, innermost first. Its caller pays: the
    /// instructions for the name are as many.
    fn closer(&self, name: &Name) -> impl Iterator<Item = &Holder> {
        let b = self.names.get(name);
        self.objects.iter().rev().take_while(move |o| Self::hides(&o.at, b))
    }

    /// The objects to look for `name` in, innermost first.
    fn added(&self, name: &Name) -> CR<Vec<Object>> {
        let place = |o: &Holder| {
            Ok(Object {
                with: o.with,
                env: self.env_of(&o.at)?,
            })
        };
        self.closer(name).map(place).collect()
    }

    // ---- `with` -----------------------------------------------------------------

    pub(super) fn with(&mut self, object: &Expr, body: &Stmt) -> CR<()> {
        self.set_completion_undefined();
        self.expr(object)?;
        let name = Name::from(WITH);
        let none = self.atom(&name)?;
        self.emit(Op::With(none, WITH_TO_OBJECT));
        let mut captured = Reads::default();
        captured.add(&name, &self.meter);
        self.open_scope(&[(name, BKind::Var)], &captured)?;
        captured.free(&self.meter);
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
