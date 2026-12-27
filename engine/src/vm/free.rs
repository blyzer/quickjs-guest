//! Scope facts the compiler needs before it emits code: which names a block
//! declares, and which names the functions nested inside it reference from
//! outside themselves. A variable that no nested function references stays in a
//! frame slot; one that does is captured and lives in a heap scope.

use crate::budget::{Meter, Trap};
use crate::chars::DetMap;
use crate::syntax::ast::*;
use std::rc::Rc;

/// The direct calls of `eval` in a part of the program. Their text can read anything.
#[derive(Clone, Copy, Default)]
pub struct Evals {
    /// There is one, maybe in a function inside: every variable in sight stays in the heap.
    pub any: bool,
    /// One reads the `this`, `new.target` and `arguments` of the place. A function that is not an arrow
    /// has its own.
    pub this: bool,
    /// One is in the code itself, not in a function inside.
    pub own: bool,
}

impl Evals {
    const CALL: Evals = Evals {
        any: true,
        this: true,
        own: true,
    };

    fn add(&mut self, e: Evals) {
        self.any |= e.any;
        self.this |= e.this;
        self.own |= e.own;
    }
}

/// Whether a call of `callee` is a direct `eval` (if the value called is the intrinsic one).
pub fn is_direct_eval(callee: &Expr) -> bool {
    matches!(callee, Expr::Ident(n) if &**n == "eval")
}

/// What a part of the program reads. The meter counts the names until `free`.
#[derive(Default)]
pub struct Reads {
    pub names: NameSet,
    pub evals: Evals,
}

impl Reads {
    /// Whether the variable `n` may be read.
    pub fn contains(&self, n: &Name) -> bool {
        self.evals.any || self.names.contains(n)
    }

    pub fn add(&mut self, n: &Name, meter: &Meter) {
        if !self.names.contains(n) && meter.hold(cost::HIDDEN).is_ok() {
            self.names.insert(n.clone());
        }
    }

    /// Take over what `other` has.
    fn merge(&mut self, mut other: Reads, meter: &Meter) {
        self.evals.add(other.evals);
        let both = self.names.len() + other.names.len();
        if meter.step(other.names.len() as u64).is_err() {
            return;
        }
        // The names come in order: many are put in at once, which takes much less than one by one.
        if other.names.len() > self.names.len() / 4 {
            self.names.append(&mut other.names);
        } else {
            self.names.add_all(other.names);
        }
        meter.free((both - self.names.len()) as u64 * cost::HIDDEN);
    }

    pub fn free(self, meter: &Meter) {
        meter.free(self.names.len() as u64 * cost::HIDDEN);
    }
}

/// Memo of what each function reads, keyed by the function node.
pub struct FreeCache {
    memo: DetMap<*const Function, Rc<Reads>>,
    /// The walks below go over a nested block once per level around it, and copy sets of names: all of
    /// it is charged here. Once the meter has stopped they do nothing, and the compiler ends.
    meter: Meter,
}

/// Names in the order they were first added.
#[derive(Default)]
pub struct NameList {
    list: Vec<Name>,
    seen: NameSet,
}

impl NameList {
    /// Add `n` unless it is there. The meter counts what a name takes here until `free`.
    pub fn add(&mut self, n: &Name, meter: &Meter) {
        if meter.check().is_ok() && self.seen.insert(n.clone()) && meter.hold(cost::HIDDEN).is_ok() {
            self.list.push(n.clone());
        }
    }

    pub fn contains(&self, n: &Name) -> bool {
        self.seen.contains(n)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Name> {
        self.list.iter()
    }

    /// The names in the order of a `NameSet`, which takes the least time to put in another set.
    pub fn sorted(&self) -> impl Iterator<Item = &Name> + '_ {
        self.seen.iter()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Drop the list, and give back what the meter counts for it.
    pub fn free(self, meter: &Meter) {
        meter.free(self.list.len() as u64 * cost::HIDDEN);
    }
}

/// Call `f` with each name a `var` in a statement list declares, in source order, not looking into
/// nested functions. Returns whether a block in the list declares a function. The list is walked again for
/// each block around it, so every statement and name is paid for on every walk.
pub fn each_var(stmts: &[Stmt], meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<bool, Trap> {
    use std::slice::from_ref;
    fn block(stmts: &[Stmt], meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<bool, Trap> {
        Ok(each_var(stmts, meter, f)? | stmts.iter().any(|s| s.declared_function().is_some()))
    }
    meter.step(stmts.len() as u64)?;
    let mut found = false;
    for s in stmts {
        match s {
            Stmt::Var(VarKind::Var, ds) => each_declared(ds, meter, f)?,
            Stmt::If(arms, other) => {
                for (_, s) in arms {
                    found |= each_var(from_ref(s), meter, f)?;
                }
                if let Some(s) = other {
                    found |= each_var(from_ref(s), meter, f)?;
                }
            }
            Stmt::For { init, body, .. } => {
                if let Some(ForInit::Var(VarKind::Var, ds)) = init {
                    each_declared(ds, meter, f)?;
                }
                found |= each_var(from_ref(body), meter, f)?;
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
                if let ForTarget::Var(VarKind::Var, p, _) = left {
                    p.each_name(meter, f)?;
                }
                found |= each_var(from_ref(body), meter, f)?;
            }
            Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::Labeled(_, b) | Stmt::With(_, b) => {
                found |= each_var(from_ref(b), meter, f)?;
            }
            Stmt::Try {
                block: b,
                catch,
                finally,
            } => {
                found |= block(b, meter, f)?;
                if let Some(c) = catch {
                    found |= block(&c.body, meter, f)?;
                }
                if let Some(b) = finally {
                    found |= block(b, meter, f)?;
                }
            }
            Stmt::Switch(_, cases) => {
                meter.step(cases.len() as u64)?;
                for c in cases {
                    found |= block(&c.body, meter, f)?;
                }
            }
            Stmt::Block(b) => found |= block(b, meter, f)?,
            _ => {}
        }
    }
    Ok(found)
}

/// Call `f` with each name a list of declarators declares.
pub fn each_declared(ds: &[Declarator], meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<(), Trap> {
    ds.iter().try_for_each(|d| d.target.each_name(meter, f))
}

/// `let`, `const`, `using` and class names declared directly in a statement list, paid for.
pub fn lexical_names(stmts: &[Stmt], meter: &Meter) -> Result<Vec<(Name, VarKind)>, Trap> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Var(kind, ds) if kind.is_lexical() => {
                each_declared(ds, meter, &mut |n| out.push((n.clone(), *kind)))?;
            }
            // A class declaration binds its name like `let`.
            Stmt::Class(c) => out.extend(c.name.iter().map(|n| (n.clone(), VarKind::Let))),
            _ => {}
        }
    }
    Ok(out)
}

/// Function declarations directly in a statement list, in source order.
pub fn function_decls(stmts: &[Stmt]) -> Vec<Rc<Function>> {
    stmts.iter().filter_map(|s| s.declared_function().cloned()).collect()
}

/// The name of a function declaration.
pub fn decl_name(f: &Function) -> &Name {
    f.name.as_ref().expect("declarations are named")
}

/// Call `f` with each name the parameter list of `func` binds.
pub fn each_param(func: &Function, meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<(), Trap> {
    meter.step(func.params.len() as u64)?;
    for (p, pat) in func.params.iter().zip(&func.patterns) {
        match pat {
            Some(pat) => pat.each_name(meter, f)?,
            None => f(p),
        }
    }
    match &func.rest_pattern {
        Some(pat) => pat.each_name(meter, f)?,
        None => func.rest.iter().for_each(f),
    }
    Ok(())
}

/// The functions declared in a block of sloppy code that also set a variable of the function or script
/// around it (Annex B.3.2), in source order: `{ function f() {} } f()`. One does unless a `var` in its
/// place would be a SyntaxError. `lexical` is what the outermost list, `stmts`, declares with `let` and
/// the like. Only for a list with a function in a block: `each_var` says so.
pub fn block_functions(stmts: &[Stmt], lexical: &[(Name, VarKind)], meter: &Meter) -> Result<Vec<Rc<Function>>, Trap> {
    let mut w = BlockFunctions {
        meter,
        depth: 0,
        declared: NameMap::new(),
        found: Vec::new(),
    };
    w.within(lexical.iter().map(|(n, _)| n.clone()).collect(), |w| {
        stmts.iter().try_for_each(|s| w.stmt(s))
    })?;
    Ok(w.found)
}

/// Whether one of the declarations is a function named `arguments`.
pub fn declares_arguments(funcs: &[Rc<Function>]) -> bool {
    funcs.iter().any(|g| &**decl_name(g) == "arguments")
}

/// `block_functions` for a function's body.
pub struct BodyBlockFunctions {
    pub list: Vec<Rc<Function>>,
    /// The function is an arrow, and one of them would make a variable `arguments` of it that does not
    /// exist until then. That is not built, and `function_inner` refuses an arrow that could see it.
    pub late_arguments: bool,
}

/// The functions in blocks of `f` that set a variable of it: a parameter of the name keeps its value.
/// `var_arguments`: the body has a `var` named `arguments`.
pub fn body_block_functions(
    f: &Function,
    lexical: &[(Name, VarKind)],
    var_arguments: bool,
    meter: &Meter,
) -> Result<BodyBlockFunctions, Trap> {
    let mut list = block_functions(&f.body, lexical, meter)?;
    let mut params = NameSet::new();
    each_param(f, meter, &mut |n| {
        params.insert(n.clone());
    })?;
    // So does the arguments object. A function of that name at the top takes its place, if no
    // parameter could have seen it first. An arrow function has no such object, so a declaration of its
    // own is an ordinary variable. Without one the variable would exist only once the block's function is
    // evaluated, and until then the name is the one outside.
    let has = declares_arguments(&list);
    let declared = has && declares_arguments(&function_decls(&f.body));
    let own = if f.arrow {
        declared || var_arguments
    } else {
        // `each_param` went over the patterns, so this is paid for.
        let mut patterns = f.patterns.iter().flatten().chain(f.rest_pattern.iter());
        declared && f.defaults.iter().all(Option::is_none) && !patterns.any(Pattern::has_expression)
    };
    let late_arguments = has && f.arrow && !own && !params.contains(&Name::from("arguments"));
    list.retain(|g| {
        let n = decl_name(g);
        !params.contains(n) && (own || &**n != "arguments")
    });
    Ok(BodyBlockFunctions { list, late_arguments })
}

struct BlockFunctions<'a> {
    meter: &'a Meter,
    /// How many scopes the walk is in, and which of them, counted from the outside, is the first that
    /// declares each name.
    depth: u32,
    declared: NameMap<u32>,
    found: Vec<Rc<Function>>,
}

impl BlockFunctions<'_> {
    /// Run `walk` inside a scope that declares `names`.
    fn within(&mut self, names: Vec<Name>, walk: impl FnOnce(&mut Self) -> Result<(), Trap>) -> Result<(), Trap> {
        let held = names.len() as u64 * cost::HIDDEN;
        self.meter.step(names.iter().map(|n| 2 + n.long()).sum())?;
        self.meter.hold(held)?;
        self.depth += 1;
        for n in &names {
            self.declared.get_or_insert(n.clone(), self.depth);
        }
        walk(self)?;
        for n in &names {
            if self.declared.get(n) == Some(&self.depth) {
                self.declared.remove(n);
            }
        }
        self.depth -= 1;
        self.meter.free(held);
        Ok(())
    }

    /// A block: several lists for a `switch`, whose cases share a scope.
    fn block<'a>(&mut self, lists: impl Iterator<Item = &'a [Stmt]> + Clone) -> Result<(), Trap> {
        let mut own = Vec::new();
        for l in lists.clone() {
            self.meter.step(1)?;
            own.extend(lexical_names(l, self.meter)?.into_iter().map(|(n, _)| n));
            own.extend(function_decls(l).iter().map(|g| decl_name(g).clone()));
        }
        self.within(own, |w| {
            for s in lists.flatten() {
                match s.declared_function() {
                    Some(f) if !f.generator && !f.is_async => {
                        // If a scope further out declares the name too, that is in the way.
                        if w.declared.get(decl_name(f)) == Some(&w.depth) {
                            w.meter.push(&mut w.found, f.clone(), FOUND_BYTES)?;
                        }
                    }
                    _ => w.stmt(s)?,
                }
            }
            Ok(())
        })
    }

    /// Run `walk` inside a scope that declares what `p` binds.
    fn pattern_scope(
        &mut self,
        p: Option<&Pattern>,
        walk: impl FnOnce(&mut Self) -> Result<(), Trap>,
    ) -> Result<(), Trap> {
        let mut names = Vec::new();
        if let Some(p) = p {
            p.each_name(self.meter, &mut |n| names.push(n.clone()))?;
        }
        self.within(names, walk)
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), Trap> {
        use std::iter::once;
        self.meter.step(1)?;
        match s {
            Stmt::Block(b) => self.block(once(&b[..])),
            Stmt::If(arms, other) => {
                arms.iter().try_for_each(|(_, s)| self.stmt(s))?;
                other.iter().try_for_each(|s| self.stmt(s))
            }
            Stmt::For { init, body, .. } => {
                let mut names = Vec::new();
                if let Some(ForInit::Var(k, ds)) = init {
                    if k.is_lexical() {
                        each_declared(ds, self.meter, &mut |n| names.push(n.clone()))?;
                    }
                }
                self.within(names, |w| w.stmt(body))
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => match left {
                ForTarget::Var(k, p, _) if k.is_lexical() => self.pattern_scope(Some(p), |w| w.stmt(body)),
                _ => self.stmt(body),
            },
            Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::Labeled(_, b) | Stmt::With(_, b) => self.stmt(b),
            Stmt::Try { block, catch, finally } => {
                self.block(once(&block[..]))?;
                if let Some(c) = catch {
                    // A `var` may have the name of a parameter that is not a pattern (B.3.4).
                    let param = c.param.as_ref().filter(|p| !p.is_simple());
                    self.pattern_scope(param, |w| w.block(once(&c.body[..])))?;
                }
                finally.iter().try_for_each(|f| self.block(once(&f[..])))
            }
            Stmt::Switch(_, cases) => self.block(cases.iter().map(|c| &c.body[..])),
            _ => Ok(()),
        }
    }
}

/// What the default values and computed keys of a parameter list read.
#[derive(Default)]
pub struct ParamReads {
    pub all: Reads,
    /// There is at least one.
    pub any: bool,
    /// One of them, or a function in it, reads its own parameter or a later one.
    pub early: bool,
}

/// What the meter counts for a function in a list.
pub const FOUND_BYTES: u64 = 8;

/// A walk over a part of the tree, for one of two questions: which names it reads and does not bind, or
/// (`among`) which names of one scope the functions inside it use.
pub struct Walker<'a> {
    cache: &'a mut FreeCache,
    /// The names bound by the scopes being walked, each with how many of them bind it. One table for all
    /// of them: a name is looked up once, however deep it is used. Empty in a walk with `among`.
    bound: NameMap<u32>,
    /// The names of the scope no function was seen to use yet. A block is walked again for every scope
    /// around it, so such a walk must not collect what the scope does not declare.
    among: Option<Among<'a>>,
    /// A walk with `among` goes on until it has seen a direct call of `eval` in the code itself.
    until_own_eval: bool,
    out: Reads,
}

/// The names of a scope, a set only once there is something to look for: most scopes have no function in
/// them.
enum Among<'a> {
    List(Vec<&'a Name>),
    Set(NameSet),
}

impl Among<'_> {
    fn len(&self) -> usize {
        match self {
            Among::List(names) => names.len(),
            Among::Set(names) => names.len(),
        }
    }

    /// The names as a set. The list may repeat some, which `meter` counted.
    fn set(&mut self, meter: &Meter) -> &mut NameSet {
        if let Among::List(names) = self {
            let set: NameSet = names.iter().copied().cloned().collect();
            meter.free((names.len() - set.len()) as u64 * cost::HIDDEN);
            *self = Among::Set(set);
        }
        match self {
            Among::Set(names) => names,
            Among::List(_) => unreachable!("made a set above"),
        }
    }
}

impl FreeCache {
    pub fn new(meter: &Meter) -> FreeCache {
        FreeCache {
            memo: DetMap::default(),
            meter: meter.clone(),
        }
    }

    /// What `f` reads of the names it does not declare itself.
    pub fn free_of(&mut self, f: &Rc<Function>, is_expr: bool) -> Rc<Reads> {
        let key = Rc::as_ptr(f);
        if let Some(r) = self.memo.get(&key) {
            return r.clone();
        }
        let mut w = self.walk(None);
        let mut top: Vec<Name> = f.params.iter().chain(f.rest.iter()).cloned().collect();
        for p in f.patterns.iter().flatten().chain(f.rest_pattern.iter()) {
            w.bound_by(p, &mut top);
        }
        // A function expression's own name is visible inside it (a declaration's
        // name belongs to the enclosing scope), unless it is `arguments`: that is the object.
        if let (true, Some(n)) = (is_expr, &f.name) {
            if &**n != "arguments" {
                top.push(n.clone());
            }
        }
        // A function that is not an arrow takes `this` from its caller; an arrow reads the ones
        // around it. (`arguments` is a free name too: `function_inner` decides who declares it.)
        if !f.arrow {
            top.extend(["%this", "%nt", "%func"].map(Name::from));
        }
        // The function's walk ends with its scopes, so nothing takes the names out again.
        let held = w.open(&top);
        // A default initializer runs in the function's own scope, so what it reads counts too.
        w.parameters(f);
        // It does not see what the body declares.
        let mut body = Vec::new();
        if w.body_names(f, &mut body).is_err() {
            return Rc::default();
        }
        let held = held + w.open(&body);
        w.stmts(&f.body);
        w.cache.meter.free(held);
        let r = Rc::new(w.out);
        self.memo.insert(key, r.clone());
        r
    }

    /// What one expression reads of the names it does not bind itself.
    pub fn expr_free(&mut self, e: &Expr) -> Reads {
        let mut w = self.walk(None);
        w.expr(e);
        w.out
    }

    /// What the parameters of `f` read, walked in the order they are initialized. `bound` is every
    /// name the list binds.
    pub fn param_reads(&mut self, f: &Function, bound: &NameList) -> ParamReads {
        let mut out = ParamReads::default();
        let patterns = f.patterns.iter().any(Option::is_some) || f.rest_pattern.is_some();
        if !patterns && f.defaults.iter().all(Option::is_none) {
            return out;
        }
        // The parameters not initialized yet.
        let mut waiting = NameSet::new();
        let held = bound.len() as u64 * cost::HIDDEN;
        if self.meter.step(2 * bound.len() as u64).is_err() || self.meter.hold(held).is_err() {
            return out;
        }
        waiting.extend(bound.iter().cloned());
        for (i, p) in f.params.iter().enumerate() {
            if let Some(e) = &f.defaults[i] {
                self.param_expr(e, &waiting, &mut out);
            }
            match &f.patterns[i] {
                Some(pat) => self.param_pattern(pat, &mut waiting, &mut out),
                None => {
                    waiting.remove(p);
                }
            }
        }
        if let Some(pat) = &f.rest_pattern {
            self.param_pattern(pat, &mut waiting, &mut out);
        }
        self.meter.free(held);
        out
    }

    fn param_expr(&mut self, e: &Expr, waiting: &NameSet, out: &mut ParamReads) {
        let reads = self.expr_free(e);
        out.any = true;
        // The text of an `eval` can read any parameter.
        out.early |= reads.evals.any;
        if !out.early {
            let searches = reads.names.len().min(waiting.len()) as u64;
            out.early = self.meter.step(searches).is_ok() && reads.names.common(waiting).next().is_some();
        }
        out.all.merge(reads, &self.meter);
    }

    fn param_pattern(&mut self, p: &Pattern, waiting: &mut NameSet, out: &mut ParamReads) {
        let rest = match p {
            Pattern::Name(n) => {
                waiting.remove(n);
                return;
            }
            Pattern::Target(_) => return,
            Pattern::Array(elems, rest) => {
                for e in elems.iter().flatten() {
                    if let Some(d) = &e.default {
                        self.param_expr(d, waiting, out);
                    }
                    self.param_pattern(&e.target, waiting, out);
                }
                rest
            }
            Pattern::Object(props, rest) => {
                for pr in props {
                    if let PropKey::Computed(e) = &pr.key {
                        self.param_expr(e, waiting, out);
                    }
                    if let Some(d) = &pr.default {
                        self.param_expr(d, waiting, out);
                    }
                    self.param_pattern(&pr.target, waiting, out);
                }
                rest
            }
        };
        if let Some(r) = rest {
            self.param_pattern(r, waiting, out);
        }
    }

    /// A walk that finds which of `names`, those a scope declares, the functions inside it use: what the
    /// scope must keep in the heap. The caller goes over all parts of the scope and calls `used`.
    pub fn used_among<'c, 'n: 'c>(&'c mut self, names: impl IntoIterator<Item = &'n Name>) -> Walker<'c> {
        let names: Vec<&Name> = names.into_iter().collect();
        let _ = self.meter.hold(names.len() as u64 * cost::HIDDEN);
        self.walk(Some(Among::List(names)))
    }

    fn walk<'n>(&'n mut self, among: Option<Among<'n>>) -> Walker<'n> {
        Walker {
            cache: self,
            bound: NameMap::new(),
            among,
            until_own_eval: false,
            out: Reads::default(),
        }
    }
}

impl Walker<'_> {
    /// Go on after all names are found, until a direct call of `eval` in the code itself is too: there is
    /// one in a part the caller goes over.
    pub fn until_own_eval(&mut self) {
        self.until_own_eval = true;
    }

    /// The default values and patterns of a parameter list.
    pub fn parameters(&mut self, f: &Function) {
        for e in f.defaults.iter().flatten() {
            self.expr(e);
        }
        for p in f.patterns.iter().flatten().chain(f.rest_pattern.iter()) {
            self.pattern(p);
        }
    }

    /// The direct calls of `eval` seen so far.
    pub fn evals(&self) -> Evals {
        self.out.evals
    }

    /// What was found. A direct call of `eval` stands for all the names looked for.
    pub fn used(self) -> Reads {
        let left = self.among.map_or(0, |n| n.len());
        self.cache.meter.free(left as u64 * cost::HIDDEN);
        self.out
    }

    /// The walk keeps track of the names bound.
    fn tracks(&self) -> bool {
        self.among.is_none()
    }

    /// All the names looked for are found.
    fn done(&self) -> bool {
        self.among.as_ref().is_some_and(|n| n.len() == 0) && (!self.until_own_eval || self.out.evals.own)
    }

    /// Direct calls of `eval`: a walk with `among` need not look for what they can read any more.
    fn has_evals(&mut self, e: Evals) {
        let before = self.out.evals;
        self.out.evals.add(e);
        let news = (e.any && !before.any) || (e.this && !before.this);
        if let (true, Some(among)) = (news, &mut self.among) {
            let among = among.set(&self.cache.meter);
            let all = among.len();
            // Those that a function which is not an arrow has for itself.
            let own = ["%this", "%nt", "%func"].map(Name::from);
            *among = own.into_iter().filter(|n| !e.this && among.contains(n)).collect();
            self.cache.meter.free((all - among.len()) as u64 * cost::HIDDEN);
        }
    }

    /// Pay `n` fuel for the walk; true when it has to end.
    fn stops(&self, n: u64) -> bool {
        self.cache.meter.step(n).is_err()
    }

    /// Add the names `p` binds to `scope`.
    fn bound_by(&self, p: &Pattern, scope: &mut Vec<Name>) {
        let _ = p.each_name(&self.cache.meter, &mut |n| scope.push(n.clone()));
    }

    /// Add the names of the declarations directly in `stmts` to `scope`: `let`, `const`, classes and
    /// functions.
    fn declared_in(&self, stmts: &[Stmt], scope: &mut Vec<Name>) {
        if let Ok(names) = lexical_names(stmts, &self.cache.meter) {
            scope.extend(names.into_iter().map(|(n, _)| n));
            scope.extend(function_decls(stmts).iter().map(|g| decl_name(g).clone()));
        }
    }

    /// Add the names the body of `f` declares to `scope`.
    fn body_names(&self, f: &Function, scope: &mut Vec<Name>) -> Result<(), Trap> {
        let meter = &self.cache.meter;
        let mut var_arguments = false;
        let blocks = each_var(&f.body, meter, &mut |n| {
            var_arguments |= &**n == "arguments";
            scope.push(n.clone());
        })?;
        let lexical = lexical_names(&f.body, meter)?;
        if blocks && !f.strict {
            let functions = body_block_functions(f, &lexical, var_arguments, meter)?.list;
            scope.extend(functions.iter().map(|g| decl_name(g).clone()));
            meter.free(functions.capacity() as u64 * FOUND_BYTES);
        }
        scope.extend(lexical.into_iter().map(|(n, _)| n));
        scope.extend(function_decls(&f.body).iter().map(|g| decl_name(g).clone()));
        Ok(())
    }

    /// Go into a scope that binds `names`, a repeated one repeated. Returns the bytes the meter counts
    /// until `close`.
    fn open(&mut self, names: &[Name]) -> u64 {
        let held = names.len() as u64 * cost::HIDDEN;
        if self.stops(names.iter().map(|n| 1 + n.long()).sum()) || self.cache.meter.hold(held).is_err() {
            return 0;
        }
        for n in names {
            *self.bound.get_or_insert(n.clone(), 0) += 1;
        }
        held
    }

    /// Come back out of it.
    fn close(&mut self, names: &[Name]) {
        self.cache.meter.free(names.len() as u64 * cost::HIDDEN);
        for n in names {
            match self.bound.get_mut(n) {
                Some(scopes) if *scopes > 1 => *scopes -= 1,
                _ => {
                    self.bound.remove(n);
                }
            }
        }
    }

    fn reference(&mut self, n: &Name) {
        if self.tracks() && !self.stops(1 + n.long()) && !self.bound.contains_key(n) {
            self.out.add(n, &self.cache.meter);
        }
    }

    pub fn function(&mut self, f: &Rc<Function>, is_expr: bool) {
        self.function_in(f, is_expr, false);
    }

    /// A function, or (`method`) a method of an object literal. That reads the literal itself as its home
    /// object, through a hidden variable the literal declares; everything else in the literal sees the
    /// one outside.
    fn function_in(&mut self, f: &Rc<Function>, is_expr: bool, method: bool) {
        if self.done() || self.stops(2) {
            return;
        }
        let free = self.cache.free_of(f, is_expr);
        self.has_evals(Evals {
            any: free.evals.any,
            this: free.evals.this && f.arrow,
            own: false,
        });
        let free = &free.names;
        // A function that is not an arrow has its own `arguments`.
        let passes = |n: &&Name| f.arrow || &***n != "arguments";
        if let Some(among) = &mut self.among {
            let among = among.set(&self.cache.meter);
            let searches = among.len().min(free.len()) as u64;
            if self.cache.meter.step(2 * searches).is_err() {
                return;
            }
            let found: Vec<Name> = free.common(among).filter(passes).cloned().collect();
            // A name is found once in a walk, so this is paid for with its declaration.
            for n in found {
                among.remove(&n);
                self.out.names.insert(n);
            }
            return;
        }
        // Two searches for each name.
        if self.stops(free.iter().map(|n| 2 + n.long()).sum()) {
            return;
        }
        let new: Vec<Name> = free
            .not_in(&self.out.names)
            .filter(passes)
            .filter(|n| !self.bound.contains_key(n) && !(method && &***n == "%home"))
            .cloned()
            .collect();
        if self.cache.meter.hold(new.len() as u64 * cost::HIDDEN).is_err() {
            return;
        }
        // The names come in order: many are put in at once, which takes much less than one by one.
        if new.len() > self.out.names.len() / 4 {
            self.out.names.append(&mut new.into_iter().collect());
        } else {
            self.out.names.extend(new);
        }
    }

    /// A class: its heritage and computed keys, and its functions, inside a scope of the hidden
    /// variables the compiler declares for it. A `super` in the heritage or in a computed key is
    /// the one of the code around the class, so there `%proto`, `%ctor` and `%init` are not this
    /// class's: only its functions see those.
    pub fn class(&mut self, c: &Rc<Class>) {
        let mut own: Vec<Name> = Vec::new();
        let mut also = |w: &mut Self, names: &mut dyn Iterator<Item = Name>| {
            if w.tracks() {
                let from = own.len();
                own.extend(names);
                w.open(&own[from..]);
            }
        };
        also(self, &mut c.name.iter().chain(&c.field_keys).cloned());
        // The heritage sees the private names of the classes outside only.
        if let Some(h) = &c.heritage {
            self.expr(h);
        }
        also(self, &mut c.privates.iter().chain(&c.priv_fns).cloned());
        for m in &c.members {
            if let PropKey::Computed(e) = &m.key {
                self.expr(e);
            }
        }
        also(self, &mut ["%proto", "%ctor", "%init"].into_iter().map(Name::from));
        self.function(&c.ctor, false);
        for m in &c.members {
            if let MemberKind::Method(f) | MemberKind::Get(f) | MemberKind::Set(f) = &m.kind {
                self.function(f, false);
            }
        }
        for f in c.init.iter().chain(c.static_init.iter()) {
            self.function(f, false);
        }
        self.close(&own);
    }

    /// `this`, and the two hidden variables a `super.x` reads its home object from.
    fn super_refs(&mut self) {
        for n in ["%this", "%proto", "%ctor", "%home"] {
            self.reference(&Name::from(n));
        }
    }

    fn block(&mut self, stmts: &[Stmt]) {
        if self.tracks() {
            let mut own = Vec::new();
            self.declared_in(stmts, &mut own);
            self.open(&own);
            self.stmts(stmts);
            self.close(&own);
        } else {
            self.stmts(stmts);
        }
    }

    pub fn stmts(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            if self.done() {
                return;
            }
            self.stmt(s);
        }
    }

    /// What a pattern reads: defaults, computed keys, member targets, and the names it assigns.
    pub fn pattern(&mut self, p: &Pattern) {
        match p {
            Pattern::Name(n) => self.reference(n),
            Pattern::Target(e) => self.expr(e),
            Pattern::Array(elems, rest) => {
                // Holes are walked over too.
                if self.stops(elems.len() as u64 / 8) {
                    return;
                }
                for e in elems.iter().flatten() {
                    self.pattern(&e.target);
                    if let Some(d) = &e.default {
                        self.expr(d);
                    }
                }
                if let Some(r) = rest {
                    self.pattern(r);
                }
            }
            Pattern::Object(props, rest) => {
                if self.stops(props.len() as u64 / 4) {
                    return;
                }
                for pr in props {
                    if let PropKey::Computed(e) = &pr.key {
                        self.expr(e);
                    }
                    self.pattern(&pr.target);
                    if let Some(d) = &pr.default {
                        self.expr(d);
                    }
                }
                if let Some(r) = rest {
                    self.pattern(r);
                }
            }
        }
    }

    fn decls(&mut self, ds: &[Declarator]) {
        for d in ds {
            if let Some(e) = &d.init {
                self.expr(e);
            }
            self.pattern(&d.target);
            // The declared name is a reference too: `var x = 1` writes to it,
            // and a captured `var` must be seen as used by the function that
            // declares it only through nested functions, which `expr` covers.
        }
    }

    pub fn stmt(&mut self, s: &Stmt) {
        if self.done() || self.stops(1) {
            return;
        }
        match s {
            Stmt::Empty | Stmt::Debugger | Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::Expr(e) | Stmt::Throw(e) => self.expr(e),
            Stmt::Var(_, ds) => self.decls(ds),
            Stmt::Function(f) => self.function(f, false),
            Stmt::Return(e) => {
                if let Some(e) = e {
                    self.expr(e);
                }
            }
            Stmt::If(arms, other) => {
                for (i, (test, body)) in arms.iter().enumerate() {
                    // Each `else if` is a statement of its own.
                    if i > 0 && self.stops(1) {
                        return;
                    }
                    self.expr(test);
                    self.stmt(body);
                }
                if let Some(s) = other {
                    self.stmt(s);
                }
            }
            Stmt::For {
                init,
                test,
                update,
                body,
            } => {
                let lexical = matches!(init, Some(ForInit::Var(k, _)) if k.is_lexical());
                let mut own = Vec::new();
                if self.tracks() && lexical {
                    if let Some(ForInit::Var(_, ds)) = init {
                        for d in ds {
                            self.bound_by(&d.target, &mut own);
                        }
                    }
                    self.open(&own);
                }
                match init {
                    Some(ForInit::Var(_, ds)) => self.decls(ds),
                    Some(ForInit::Expr(e)) => self.expr(e),
                    None => {}
                }
                if let Some(t) = test {
                    self.expr(t);
                }
                if let Some(u) = update {
                    self.expr(u);
                }
                self.stmt(body);
                self.close(&own);
            }
            Stmt::ForIn { left, right, body } | Stmt::ForOf { left, right, body, .. } => {
                let lexical = matches!(left, ForTarget::Var(k, ..) if k.is_lexical());
                let mut own = Vec::new();
                if self.tracks() && lexical {
                    if let ForTarget::Var(_, p, _) = left {
                        self.bound_by(p, &mut own);
                        self.open(&own);
                    }
                }
                // The names are bound in the right side too: it finds them in their dead zone.
                self.expr(right);
                match left {
                    ForTarget::Var(_, p, init) => {
                        if let Some(init) = init {
                            self.expr(init);
                        }
                        self.pattern(p);
                    }
                    ForTarget::Expr(e) => self.expr(e),
                    ForTarget::Pattern(p) => self.pattern(p),
                }
                self.stmt(body);
                self.close(&own);
            }
            Stmt::While(c, b) => {
                self.expr(c);
                self.stmt(b);
            }
            Stmt::DoWhile(b, c) => {
                self.stmt(b);
                self.expr(c);
            }
            Stmt::Try { block, catch, finally } => {
                self.block(block);
                if let Some(c) = catch {
                    let mut own = Vec::new();
                    if self.tracks() {
                        if let Some(p) = &c.param {
                            self.bound_by(p, &mut own);
                        }
                        self.open(&own);
                    }
                    if let Some(p) = &c.param {
                        self.pattern(p);
                    }
                    self.block(&c.body);
                    self.close(&own);
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            Stmt::Switch(d, cases) => {
                self.expr(d);
                let mut own = Vec::new();
                if self.tracks() {
                    for c in cases {
                        self.declared_in(&c.body, &mut own);
                    }
                    self.open(&own);
                }
                for c in cases {
                    if let Some(t) = &c.test {
                        self.expr(t);
                    }
                    self.stmts(&c.body);
                }
                self.close(&own);
            }
            Stmt::Labeled(_, b) => self.stmt(b),
            Stmt::Block(b) => self.block(b),
            Stmt::With(e, b) => {
                self.expr(e);
                self.stmt(b);
            }
            Stmt::Class(c) => self.class(c),
        }
    }

    pub fn expr(&mut self, e: &Expr) {
        // Down the chain of left operands to the first, then back up through what is right of them.
        const NODE: u64 = 8;
        let (mut at, mut chain) = (e, Vec::new());
        while let Some(left) = at.left() {
            if self.stops(1) || self.cache.meter.push(&mut chain, at, NODE).is_err() {
                return;
            }
            at = left;
        }
        self.operand(at);
        for e in chain.iter().rev() {
            match e {
                Expr::Binary(_, _, b) | Expr::Logical(_, _, b) | Expr::Index(_, b) => self.expr(b),
                Expr::Call(callee, args) => {
                    if is_direct_eval(callee) {
                        self.has_evals(Evals::CALL);
                    }
                    args.iter().for_each(|a| self.expr(a));
                }
                Expr::Tagged { exprs: args, .. } => args.iter().for_each(|a| self.expr(a)),
                _ => {}
            }
        }
        self.cache.meter.free(chain.capacity() as u64 * NODE);
    }

    /// An expression that does not go on in a left operand.
    fn operand(&mut self, e: &Expr) {
        if self.done() || self.stops(1) {
            return;
        }
        match e {
            Expr::Binary(..)
            | Expr::Logical(..)
            | Expr::Member(..)
            | Expr::Index(..)
            | Expr::Call(..)
            | Expr::Tagged { .. }
            | Expr::OptBase(_) => unreachable!("these have a left operand"),
            Expr::Num(_) | Expr::Str(_) | Expr::BigInt(_) | Expr::Regex { .. } | Expr::Bool(_) | Expr::Null => {}
            // An arrow function reads the `this` of the function around it, so `this` is a
            // reference to a hidden variable that every non-arrow function declares.
            Expr::This => self.reference(&Name::from("%this")),
            Expr::Ident(n) | Expr::PrivKey(n) => self.reference(n),
            Expr::Template { exprs, .. } => exprs.iter().for_each(|e| self.expr(e)),
            Expr::OptChain(e) => self.expr(e),
            Expr::Yield(a, _) => a.iter().for_each(|e| self.expr(e)),
            Expr::Await(a) => self.expr(a),
            Expr::Array(items) => {
                // Holes are walked over too.
                if !self.stops(items.len() as u64 / 8) {
                    items.iter().flatten().for_each(|e| self.expr(e));
                }
            }
            Expr::Spread(e) => self.expr(e),
            Expr::Object(props) => {
                for p in props {
                    let key = match p {
                        Prop::Init(k, _) | Prop::Method(k, _) | Prop::Get(k, _) | Prop::Set(k, _) => Some(k),
                        Prop::Spread(_) | Prop::ShorthandInit(..) => None,
                    };
                    if let Some(PropKey::Computed(e)) = key {
                        self.expr(e);
                    }
                    match p {
                        Prop::Init(_, e) | Prop::Spread(e) | Prop::ShorthandInit(_, e) => self.expr(e),
                        Prop::Method(_, f) | Prop::Get(_, f) | Prop::Set(_, f) => self.function_in(f, true, true),
                    }
                }
            }
            Expr::Function(f) => self.function(f, true),
            Expr::Unary(_, a) | Expr::Update { target: a, .. } => self.expr(a),
            Expr::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            Expr::AssignPattern(p, v) => {
                self.pattern(p);
                self.expr(v);
            }
            Expr::Cond(arms, other) => {
                for (i, (test, value)) in arms.iter().enumerate() {
                    // Each alternative that is a conditional is an expression of its own.
                    if i > 0 && self.stops(1) {
                        return;
                    }
                    self.expr(test);
                    self.expr(value);
                }
                self.expr(other);
            }
            Expr::New(f, args) => {
                self.expr(f);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Seq(es) => es.iter().for_each(|e| self.expr(e)),
            Expr::Class(c) => self.class(c),
            Expr::SuperCall(args) => {
                // In an arrow it needs three things of the constructor around it: the `this` it
                // binds, `new.target`, and the constructor itself (whose parent it calls).
                for n in ["%this", "%nt", "%func"] {
                    self.reference(&Name::from(n));
                }
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::SuperForward(e) => {
                self.reference(&Name::from("%this"));
                self.expr(e);
            }
            Expr::SuperMember(_) => self.super_refs(),
            Expr::SuperIndex(e) => {
                self.super_refs();
                self.expr(e);
            }
            // An arrow reads the `new.target` of the function around it, through a hidden variable.
            Expr::NewTarget => self.reference(&Name::from("%nt")),
            Expr::ImportMeta => {}
            Expr::ImportCall(specifier, options) => {
                self.expr(specifier);
                if let Some(o) = options {
                    self.expr(o);
                }
            }
            Expr::DefineField(k, v) => {
                self.expr(k);
                if let Some(v) = v {
                    self.expr(v);
                }
            }
            Expr::PrivIn(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::PrivDefine(_, n, a, b) => {
                // It reads `this` and the private name `n`.
                self.reference(n);
                for v in [a, b].into_iter().flatten() {
                    self.expr(v);
                }
            }
        }
    }
}
