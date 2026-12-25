//! Scope facts the compiler needs before it emits code: which names a block
//! declares, and which names the functions nested inside it reference from
//! outside themselves. A variable that no nested function references stays in a
//! frame slot; one that does is captured and lives in a heap scope.

use crate::budget::Meter;
use crate::chars::{DetMap, DetSet};
use crate::syntax::ast::*;
use std::rc::Rc;

/// Hidden names a direct call of `eval` reports as read, since its text can read anything. `EVAL` is
/// bound nowhere: a scope that sees it in what it captures keeps every variable in the heap.
pub const EVAL: &str = "%eval";
/// The call reads `this`, `new.target` and `arguments`: bound by a function that is not an arrow.
pub const EVAL_THIS: &str = "%evalthis";
/// The function itself has the call, not one inside it: bound by every function.
pub const EVAL_OWN: &str = "%evalown";

/// Whether a call of `callee` is a direct `eval` (if the value called is the intrinsic one).
pub fn is_direct_eval(callee: &Expr) -> bool {
    matches!(callee, Expr::Ident(n) if &**n == "eval")
}

/// Memo of the free names of each function, keyed by the function node.
pub struct FreeCache {
    memo: DetMap<*const Function, Rc<DetSet<Name>>>,
    /// The walks below go over a nested block once per level around it, and copy sets of names: all of
    /// it is charged here. Once the meter has stopped they do nothing, and the compiler ends.
    meter: Meter,
}

/// `var` names declared in a statement list, not looking into nested functions.
pub fn var_names(stmts: &[Stmt], out: &mut NameList) {
    for s in stmts {
        var_names_stmt(s, out);
    }
}

fn var_names_stmt(s: &Stmt, out: &mut NameList) {
    match s {
        Stmt::Var(VarKind::Var, ds) => ds.iter().for_each(|d| out.add_pattern(&d.target)),
        Stmt::If(arms, other) => {
            arms.iter().for_each(|(_, s)| var_names_stmt(s, out));
            if let Some(s) = other {
                var_names_stmt(s, out);
            }
        }
        Stmt::For { init, body, .. } => {
            if let Some(ForInit::Var(VarKind::Var, ds)) = init {
                ds.iter().for_each(|d| out.add_pattern(&d.target));
            }
            var_names_stmt(body, out);
        }
        Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
            if let ForTarget::Var(VarKind::Var, p, _) = left {
                out.add_pattern(p);
            }
            var_names_stmt(body, out);
        }
        Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::Labeled(_, b) | Stmt::With(_, b) => var_names_stmt(b, out),
        Stmt::Try { block, catch, finally } => {
            var_names(block, out);
            if let Some(c) = catch {
                var_names(&c.body, out);
            }
            if let Some(f) = finally {
                var_names(f, out);
            }
        }
        Stmt::Switch(_, cases) => cases.iter().for_each(|c| var_names(&c.body, out)),
        Stmt::Block(b) => var_names(b, out),
        _ => {}
    }
}

/// `let` and `const` names declared directly in a statement list.
pub fn lexical_names(stmts: &[Stmt]) -> Vec<(Name, VarKind)> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Var(kind @ (VarKind::Let | VarKind::Const), ds) => {
                for d in ds {
                    out.extend(d.target.names().into_iter().map(|n| (n, *kind)));
                }
            }
            // A class declaration binds its name like `let`.
            Stmt::Class(c) => out.extend(c.name.iter().map(|n| (n.clone(), VarKind::Let))),
            _ => {}
        }
    }
    out
}

/// Function declarations directly in a statement list, in source order.
pub fn function_decls(stmts: &[Stmt]) -> Vec<Rc<Function>> {
    stmts.iter().filter_map(|s| s.declared_function().cloned()).collect()
}

/// The names a function's parameter list binds.
pub fn param_names(func: &Function) -> NameList {
    let mut out = NameList::default();
    for (p, pat) in func.params.iter().zip(&func.patterns) {
        match pat {
            Some(pat) => out.add_pattern(pat),
            None => out.add(p),
        }
    }
    match &func.rest_pattern {
        Some(pat) => out.add_pattern(pat),
        None => func.rest.iter().for_each(|r| out.add(r)),
    }
    out
}

/// The functions declared in a block of sloppy code that also set a variable of the function or script
/// around it (Annex B.3.2), in source order: `{ function f() {} } f()`. One does unless a `var` in its
/// place would be a SyntaxError. `lexical` is what the outermost list, `stmts`, declares with `let` and
/// the like.
pub fn block_functions(stmts: &[Stmt], lexical: &[(Name, VarKind)]) -> Vec<Rc<Function>> {
    let mut w = BlockFunctions::default();
    if stmts.iter().any(has_block_function) {
        w.within(lexical.iter().map(|(n, _)| n.clone()).collect(), |w| {
            stmts.iter().for_each(|s| w.stmt(s));
        });
    }
    w.found
}

fn is_arguments(g: &Rc<Function>) -> bool {
    g.name.as_deref() == Some("arguments")
}

/// Whether the body of `f` has a `var` or, at the top, a function named `arguments`.
fn declares_arguments(f: &Function) -> bool {
    let mut vars = NameList::default();
    var_names(&f.body, &mut vars);
    vars.contains("arguments") || function_decls(&f.body).iter().any(is_arguments)
}

/// Whether a function named `arguments` in a block of the arrow function `f` should make a variable of
/// `f` that does not exist until then. It does not (`body_block_functions`).
pub fn arrow_block_arguments(f: &Function) -> bool {
    f.arrow
        && !f.strict
        && block_functions(&f.body, &lexical_names(&f.body))
            .iter()
            .any(is_arguments)
        && !declares_arguments(f)
        && !param_names(f).contains("arguments")
}

/// The same for a function's body: a parameter of the name keeps its value.
pub fn body_block_functions(f: &Function) -> Vec<Rc<Function>> {
    if f.strict || !f.body.iter().any(has_block_function) {
        return Vec::new();
    }
    let mut found = block_functions(&f.body, &lexical_names(&f.body));
    let params = param_names(f);
    // So does the arguments object. A function of that name at the top takes its place, if no
    // parameter could have seen it first. An arrow function has no such object, so a declaration of its
    // own is an ordinary variable. Without one the variable would exist only once the block's function is
    // evaluated, and until then the name is the one outside: that is not built, and `function_inner`
    // refuses an arrow function that could see it.
    let own = found.iter().any(is_arguments)
        && if f.arrow {
            declares_arguments(f)
        } else {
            let mut patterns = f.patterns.iter().flatten().chain(f.rest_pattern.iter());
            f.defaults.iter().all(Option::is_none)
                && !patterns.any(Pattern::has_expression)
                && function_decls(&f.body).iter().any(is_arguments)
        };
    found.retain(|g| {
        let n = g.name.as_ref().expect("declarations are named");
        !params.contains(n) && (own || &**n != "arguments")
    });
    found
}

/// Whether a function is declared in a block inside `s`: most code has none, and stops here.
fn has_block_function(s: &Stmt) -> bool {
    let list = |b: &[Stmt]| {
        b.iter()
            .any(|s| s.declared_function().is_some() || has_block_function(s))
    };
    match s {
        Stmt::Block(b) => list(b),
        Stmt::If(arms, other) => {
            arms.iter().any(|(_, s)| has_block_function(s)) || other.as_ref().is_some_and(|s| has_block_function(s))
        }
        Stmt::For { body: b, .. } | Stmt::ForIn { body: b, .. } | Stmt::ForOf { body: b, .. } => has_block_function(b),
        Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::Labeled(_, b) | Stmt::With(_, b) => has_block_function(b),
        Stmt::Try { block, catch, finally } => {
            list(block) || catch.as_ref().is_some_and(|c| list(&c.body)) || finally.as_ref().is_some_and(|f| list(f))
        }
        Stmt::Switch(_, cases) => cases.iter().any(|c| list(&c.body)),
        _ => false,
    }
}

#[derive(Default)]
struct BlockFunctions {
    /// How many of the blocks around declare each name.
    names: DetMap<Name, u32>,
    found: Vec<Rc<Function>>,
}

impl BlockFunctions {
    /// Run `walk` inside a scope that declares `names`, each once.
    fn within(&mut self, names: DetSet<Name>, walk: impl FnOnce(&mut Self)) {
        for n in &names {
            *self.names.entry(n.clone()).or_default() += 1;
        }
        walk(self);
        for n in &names {
            *self.names.get_mut(n).expect("the name was counted") -= 1;
        }
    }

    /// A block: several lists for a `switch`, whose cases share a scope.
    fn block<'a>(&mut self, lists: impl Iterator<Item = &'a [Stmt]> + Clone) {
        let mut own: DetSet<Name> = DetSet::default();
        for l in lists.clone() {
            own.extend(lexical_names(l).into_iter().map(|(n, _)| n));
            own.extend(function_decls(l).iter().filter_map(|g| g.name.clone()));
        }
        self.within(own, |w| {
            for s in lists.flatten() {
                match s.declared_function() {
                    Some(f) if !f.generator && !f.is_async => {
                        // Declared once here: anywhere further out it is in the way.
                        let n = f.name.as_ref().expect("declarations are named");
                        if w.names[n] == 1 {
                            w.found.push(f.clone());
                        }
                    }
                    _ => w.stmt(s),
                }
            }
        });
    }

    fn loop_body(&mut self, head: Option<(VarKind, Vec<Name>)>, body: &Stmt) {
        let names = match head {
            Some((VarKind::Let | VarKind::Const, names)) => names.into_iter().collect(),
            _ => DetSet::default(),
        };
        self.within(names, |w| w.stmt(body));
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Block(b) => self.block(std::iter::once(&b[..])),
            Stmt::If(arms, other) => {
                arms.iter().for_each(|(_, s)| self.stmt(s));
                if let Some(s) = other {
                    self.stmt(s);
                }
            }
            Stmt::For { init, body, .. } => {
                let head = match init {
                    Some(ForInit::Var(k, ds)) => Some((*k, ds.iter().flat_map(|d| d.target.names()).collect())),
                    _ => None,
                };
                self.loop_body(head, body);
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
                let head = match left {
                    ForTarget::Var(k, p, _) => Some((*k, p.names())),
                    _ => None,
                };
                self.loop_body(head, body);
            }
            Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::Labeled(_, b) | Stmt::With(_, b) => self.stmt(b),
            Stmt::Try { block, catch, finally } => {
                self.block(std::iter::once(&block[..]));
                if let Some(c) = catch {
                    // A `var` may have the name of a parameter that is not a pattern (B.3.4).
                    let names = match &c.param {
                        None | Some(Pattern::Name(_)) => DetSet::default(),
                        Some(p) => p.names().into_iter().collect(),
                    };
                    self.within(names, |w| w.block(std::iter::once(&c.body[..])));
                }
                if let Some(f) = finally {
                    self.block(std::iter::once(&f[..]));
                }
            }
            Stmt::Switch(_, cases) => self.block(cases.iter().map(|c| &c.body[..])),
            _ => {}
        }
    }
}

/// The names the body of `f` declares.
pub fn body_names(f: &Function) -> DetSet<Name> {
    let mut vars = NameList::default();
    var_names(&f.body, &mut vars);
    for g in body_block_functions(f) {
        vars.add(g.name.as_ref().expect("declarations are named"));
    }
    let mut out: DetSet<Name> = vars.into_vec().into_iter().collect();
    out.extend(function_decls(&f.body).iter().filter_map(|g| g.name.clone()));
    out.extend(lexical_names(&f.body).into_iter().map(|(n, _)| n));
    out
}

/// What the default values and computed keys of a parameter list read.
#[derive(Default)]
pub struct ParamReads {
    /// Their free names.
    pub all: DetSet<Name>,
    /// The free names of the functions in them.
    pub nested: DetSet<Name>,
    /// There is at least one.
    pub any: bool,
    /// One of them, or a function in it, reads its own parameter or a later one.
    pub early: bool,
}

struct Walker<'a> {
    cache: &'a mut FreeCache,
    /// With `track`, names bound by the scopes being walked; without it, empty.
    scopes: Vec<DetSet<Name>>,
    /// How many of `scopes` bind each name.
    names: DetMap<Name, u32>,
    track: bool,
    out: DetSet<Name>,
}

impl FreeCache {
    pub fn new(meter: &Meter) -> FreeCache {
        FreeCache {
            memo: DetMap::default(),
            meter: meter.clone(),
        }
    }

    /// Names `f` references that it does not declare itself.
    pub fn free_of(&mut self, f: &Rc<Function>, is_expr: bool) -> Rc<DetSet<Name>> {
        let key = Rc::as_ptr(f);
        if let Some(r) = self.memo.get(&key) {
            return r.clone();
        }
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            names: DetMap::default(),
            track: true,
            out: DetSet::default(),
        };
        let mut top: DetSet<Name> = DetSet::default();
        top.extend(f.params.iter().cloned());
        top.extend(f.rest.iter().cloned());
        for p in f.patterns.iter().flatten().chain(f.rest_pattern.iter()) {
            top.extend(p.names());
        }
        // A function expression's own name is visible inside it (a declaration's
        // name belongs to the enclosing scope), unless it is `arguments`: that is the object.
        if let (true, Some(n)) = (is_expr, &f.name) {
            if &**n != "arguments" {
                top.insert(n.clone());
            }
        }
        // A function that is not an arrow takes `this` from its caller; an arrow reads the ones
        // around it. (`arguments` is a free name too: `function_inner` decides who declares it.)
        if !f.arrow {
            for h in ["%this", "%nt", "%func"] {
                top.insert(h.into());
            }
        }
        w.open(top);
        // A default initializer runs in the function's own scope, so what it reads counts too.
        for e in f.defaults.iter().flatten() {
            w.expr(e);
        }
        for p in f.patterns.iter().flatten().chain(f.rest_pattern.iter()) {
            w.pattern(p);
        }
        // It does not see what the body declares.
        w.open(body_names(f));
        w.stmts(&f.body);
        w.close();
        w.close();
        let r = Rc::new(w.out);
        self.memo.insert(key, r.clone());
        r
    }

    /// The union of the free names of every function inside `stmts` (not
    /// looking inside those functions: their free sets already include theirs).
    /// The free names of one expression (every name it reads that it does not bind itself).
    pub fn expr_free(&mut self, e: &Expr) -> DetSet<Name> {
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            names: DetMap::default(),
            track: true,
            out: DetSet::default(),
        };
        w.expr(e);
        w.out
    }

    /// Like `nested_free`, for one expression: the free names of the functions inside it.
    pub fn nested_free_expr(&mut self, e: &Expr) -> DetSet<Name> {
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            names: DetMap::default(),
            track: false,
            out: DetSet::default(),
        };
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
        let mut waiting: DetSet<Name> = bound.iter().cloned().collect();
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
        out
    }

    fn param_expr(&mut self, e: &Expr, waiting: &DetSet<Name>, out: &mut ParamReads) {
        let all = self.expr_free(e);
        out.any = true;
        // The text of an `eval` can read any parameter.
        out.early |= all.contains(EVAL);
        out.early |= all.iter().any(|n| waiting.contains(n));
        out.all.extend(all);
        out.nested.extend(self.nested_free_expr(e));
    }

    fn param_pattern(&mut self, p: &Pattern, waiting: &mut DetSet<Name>, out: &mut ParamReads) {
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

    /// Like `nested_free_expr`, for a pattern's defaults, computed keys and targets.
    pub fn nested_free_pattern(&mut self, p: &Pattern) -> DetSet<Name> {
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            names: DetMap::default(),
            track: false,
            out: DetSet::default(),
        };
        w.pattern(p);
        w.out
    }

    /// The free names of the functions inside a class: what its scope must keep in the heap.
    pub fn nested_free_class(&mut self, c: &Rc<Class>) -> DetSet<Name> {
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            names: DetMap::default(),
            track: false,
            out: DetSet::default(),
        };
        w.class(c);
        w.out
    }

    pub fn nested_free(&mut self, stmts: &[Stmt]) -> DetSet<Name> {
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            names: DetMap::default(),
            track: false,
            out: DetSet::default(),
        };
        w.stmts(stmts);
        w.out
    }
}

impl Walker<'_> {
    /// Pay `n` fuel for the walk; true when it has to end.
    fn stops(&self, n: u64) -> bool {
        self.cache.meter.step(n).is_err()
    }

    /// Go into a scope that binds these names, which are paid for until `close`.
    fn open(&mut self, scope: DetSet<Name>) {
        let n = scope.len() as u64;
        let work = scope.iter().map(|n| 1 + 2 * long_name(n)).sum();
        let stops = self.stops(work) || self.cache.meter.hold(n * cost::HIDDEN).is_err();
        self.scopes.push(if stops { DetSet::default() } else { scope });
        for n in self.scopes.last().expect("just pushed") {
            *self.names.entry(n.clone()).or_default() += 1;
        }
    }

    fn close(&mut self) {
        let scope = self.scopes.pop().expect("a scope is open");
        self.cache.meter.free(scope.len() as u64 * cost::HIDDEN);
        for n in scope {
            *self.names.get_mut(&n).expect("the name was counted") -= 1;
        }
    }

    /// A name found, with its place in the set paid for.
    fn found(&mut self, n: &Name) {
        if !self.out.contains(n) && self.cache.meter.hold(cost::HIDDEN).is_ok() {
            self.out.insert(n.clone());
        }
    }

    fn bound(&self, n: &Name) -> bool {
        self.names.get(n).is_some_and(|&k| k > 0)
    }

    fn reference(&mut self, n: &Name) {
        if self.track && !self.stops(1 + 2 * long_name(n)) && !self.bound(n) {
            self.found(n);
        }
    }

    fn function(&mut self, f: &Rc<Function>, is_expr: bool) {
        let free = self.cache.free_of(f, is_expr);
        if self.stops(free.iter().map(|n| 1 + 4 * long_name(n)).sum()) {
            return;
        }
        for n in free.iter() {
            // A function that is not an arrow has its own `arguments`, and what goes with them.
            if (!f.arrow && matches!(&**n, "arguments" | EVAL_THIS)) || &**n == EVAL_OWN {
                continue;
            }
            if !self.track || !self.bound(n) {
                self.found(n);
            }
        }
    }

    /// A class: its heritage and computed keys, and its functions, inside a scope of the hidden
    /// variables the compiler declares for it. A `super` in the heritage or in a computed key is
    /// the one of the code around the class, so there `%proto`, `%ctor` and `%init` are not this
    /// class's: only its functions see those.
    fn class(&mut self, c: &Rc<Class>) {
        if self.track {
            let mut s: DetSet<Name> = DetSet::default();
            s.extend(c.name.iter().cloned());
            s.extend(c.field_keys.iter().cloned());
            self.open(s);
        }
        // The heritage sees the private names of the classes outside only.
        if let Some(h) = &c.heritage {
            self.expr(h);
        }
        if self.track {
            self.open(c.privates.iter().chain(&c.priv_fns).cloned().collect());
        }
        for m in &c.members {
            if let PropKey::Computed(e) = &m.key {
                self.expr(e);
            }
        }
        if self.track {
            self.open(["%proto", "%ctor", "%init"].into_iter().map(Name::from).collect());
        }
        self.function(&c.ctor, false);
        for m in &c.members {
            if let MemberKind::Method(f) | MemberKind::Get(f) | MemberKind::Set(f) = &m.kind {
                self.function(f, false);
            }
        }
        for f in c.init.iter().chain(c.static_init.iter()) {
            self.function(f, false);
        }
        if self.track {
            self.close();
            self.close();
            self.close();
        }
    }

    /// `this`, and the two hidden variables a `super.x` reads its home object from.
    fn super_refs(&mut self) {
        for n in ["%this", "%proto", "%ctor", "%home"] {
            self.reference(&Name::from(n));
        }
    }

    fn block(&mut self, stmts: &[Stmt]) {
        if self.track {
            let mut s: DetSet<Name> = DetSet::default();
            s.extend(lexical_names(stmts).into_iter().map(|(n, _)| n));
            s.extend(function_decls(stmts).iter().filter_map(|g| g.name.clone()));
            self.open(s);
            self.stmts(stmts);
            self.close();
        } else {
            self.stmts(stmts);
        }
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    /// What a pattern reads: defaults, computed keys, member targets, and the names it assigns.
    fn pattern(&mut self, p: &Pattern) {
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

    fn stmt(&mut self, s: &Stmt) {
        if self.stops(1) {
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
                let lexical = matches!(init, Some(ForInit::Var(VarKind::Let | VarKind::Const, _)));
                if self.track && lexical {
                    let mut s = DetSet::default();
                    if let Some(ForInit::Var(_, ds)) = init {
                        for d in ds {
                            s.extend(d.target.names());
                        }
                    }
                    self.open(s);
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
                if self.track && lexical {
                    self.close();
                }
            }
            Stmt::ForIn { left, right, body } | Stmt::ForOf { left, right, body, .. } => {
                let lexical = matches!(left, ForTarget::Var(VarKind::Let | VarKind::Const, ..));
                if self.track && lexical {
                    if let ForTarget::Var(_, p, _) = left {
                        self.open(DetSet::from_iter(p.names()));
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
                if self.track && lexical {
                    self.close();
                }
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
                    if self.track {
                        let mut s: DetSet<Name> = DetSet::default();
                        if let Some(p) = &c.param {
                            s.extend(p.names());
                        }
                        self.open(s);
                    }
                    if let Some(p) = &c.param {
                        self.pattern(p);
                    }
                    self.block(&c.body);
                    if self.track {
                        self.close();
                    }
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            Stmt::Switch(d, cases) => {
                self.expr(d);
                if self.track {
                    let mut s: DetSet<Name> = DetSet::default();
                    for c in cases {
                        s.extend(lexical_names(&c.body).into_iter().map(|(n, _)| n));
                        s.extend(function_decls(&c.body).iter().filter_map(|g| g.name.clone()));
                    }
                    self.open(s);
                }
                for c in cases {
                    if let Some(t) = &c.test {
                        self.expr(t);
                    }
                    self.stmts(&c.body);
                }
                if self.track {
                    self.close();
                }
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

    fn expr(&mut self, e: &Expr) {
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
                        self.out.extend([EVAL, EVAL_THIS, EVAL_OWN].map(Name::from));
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
        if self.stops(1) {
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
                        // A method reads the literal itself as its home object, through a hidden variable
                        // the literal declares. Everything else in the literal sees the one outside.
                        Prop::Method(_, f) | Prop::Get(_, f) | Prop::Set(_, f) => {
                            if self.track {
                                self.open(std::iter::once(Name::from("%home")).collect());
                            }
                            self.function(f, true);
                            if self.track {
                                self.close();
                            }
                        }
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
            Expr::NewTarget => self.reference(&Name::from("%nt")),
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
