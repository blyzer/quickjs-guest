//! Scope facts the compiler needs before it emits code: which names a block
//! declares, and which names the functions nested inside it reference from
//! outside themselves. A variable that no nested function references stays in a
//! frame slot; one that does is captured and lives in a heap scope.

use crate::budget::{Meter, Trap};
use crate::chars::DetMap;
use crate::syntax::ast::*;
use std::rc::Rc;

/// Memo of the free names of each function, keyed by the function node.
pub struct FreeCache {
    memo: DetMap<*const Function, Rc<NameSet>>,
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
        if !self.seen.contains(n) && meter.hold(cost::HIDDEN).is_ok() {
            self.seen.insert(n.clone());
            self.list.push(n.clone());
        }
    }

    pub fn contains(&self, n: &Name) -> bool {
        self.seen.contains(n)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Name> {
        self.list.iter()
    }

    /// Drop the list, and give back what the meter counts for it.
    pub fn free(self, meter: &Meter) {
        meter.free(self.list.len() as u64 * cost::HIDDEN);
    }
}

/// Call `f` with each name a `var` in a statement list declares, in source order, not looking into
/// nested functions. The list is walked again for each block around it, so every statement and name is
/// paid for on every walk.
pub fn each_var(stmts: &[Stmt], meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<(), Trap> {
    use std::slice::from_ref;
    meter.step(stmts.len() as u64)?;
    for s in stmts {
        match s {
            Stmt::Var(VarKind::Var, ds) => each_declared(ds, meter, f)?,
            Stmt::If(arms, other) => {
                for (_, s) in arms {
                    each_var(from_ref(s), meter, f)?;
                }
                if let Some(s) = other {
                    each_var(from_ref(s), meter, f)?;
                }
            }
            Stmt::For { init, body, .. } => {
                if let Some(ForInit::Var(VarKind::Var, ds)) = init {
                    each_declared(ds, meter, f)?;
                }
                each_var(from_ref(body), meter, f)?;
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
                if let ForTarget::Var(VarKind::Var, p, _) = left {
                    p.each_name(meter, f)?;
                }
                each_var(from_ref(body), meter, f)?;
            }
            Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::Labeled(_, b) | Stmt::With(_, b) => {
                each_var(from_ref(b), meter, f)?
            }
            Stmt::Try { block, catch, finally } => {
                each_var(block, meter, f)?;
                if let Some(c) = catch {
                    each_var(&c.body, meter, f)?;
                }
                if let Some(b) = finally {
                    each_var(b, meter, f)?;
                }
            }
            Stmt::Switch(_, cases) => {
                meter.step(cases.len() as u64)?;
                for c in cases {
                    each_var(&c.body, meter, f)?;
                }
            }
            Stmt::Block(b) => each_var(b, meter, f)?,
            _ => {}
        }
    }
    Ok(())
}

/// Call `f` with each name a list of declarators declares.
pub fn each_declared(ds: &[Declarator], meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<(), Trap> {
    ds.iter().try_for_each(|d| d.target.each_name(meter, f))
}

/// `let`, `const` and class names declared directly in a statement list, paid for.
pub fn lexical_names(stmts: &[Stmt], meter: &Meter) -> Result<Vec<(Name, VarKind)>, Trap> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Var(kind @ (VarKind::Let | VarKind::Const), ds) => {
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
    stmts
        .iter()
        .filter_map(|s| match s {
            Stmt::Function(f) => Some(f.clone()),
            _ => None,
        })
        .collect()
}

/// A walk over a part of the tree, for one of two questions: which names it reads and does not bind, or
/// (`among`) which names of one scope the functions inside it use.
pub struct Walker<'a> {
    cache: &'a mut FreeCache,
    /// The names bound by the scopes being walked, each with how many of them bind it. One table for all
    /// of them: a name is looked up once, however deep it is used. Empty in a walk with `among`.
    bound: NameMap<u32>,
    /// The names of the scope no function was seen to use yet. A block is walked again for every scope
    /// around it, so such a walk must not collect what the scope does not declare.
    among: Option<NameSet>,
    out: NameSet,
}

impl FreeCache {
    pub fn new(meter: &Meter) -> FreeCache {
        FreeCache {
            memo: DetMap::default(),
            meter: meter.clone(),
        }
    }

    /// Names `f` references that it does not declare itself.
    pub fn free_of(&mut self, f: &Rc<Function>, is_expr: bool) -> Rc<NameSet> {
        let key = Rc::as_ptr(f);
        if let Some(r) = self.memo.get(&key) {
            return r.clone();
        }
        let mut w = self.walk(None);
        let mut top: Vec<Name> = f.params.iter().chain(f.rest.iter()).cloned().collect();
        for p in f.patterns.iter().flatten().chain(f.rest_pattern.iter()) {
            w.bound_by(p, &mut top);
        }
        let _ = each_var(&f.body, &w.cache.meter, &mut |n| {
            top.push(n.clone());
        });
        w.declared_in(&f.body, &mut top);
        // A function expression's own name is visible inside it (a declaration's
        // name belongs to the enclosing scope), and `arguments` is always declared.
        if let (true, Some(n)) = (is_expr, &f.name) {
            top.push(n.clone());
        }
        // A function that is not an arrow takes `this` from its caller; an arrow reads the ones
        // around it. (`arguments` is a free name too: `function_inner` decides who declares it.)
        if !f.arrow {
            top.push("%this".into());
            top.push("%nt".into());
        }
        let held = top.len() as u64 * cost::HIDDEN;
        if w.stops(top.len() as u64) || w.cache.meter.hold(held).is_err() {
            return Rc::default();
        }
        // The function's walk ends with its scope, so nothing takes the names out again.
        w.open(&top);
        // A default initializer runs in the function's own scope, so what it reads counts too.
        for e in f.defaults.iter().flatten() {
            w.expr(e);
        }
        for p in f.patterns.iter().flatten().chain(f.rest_pattern.iter()) {
            w.pattern(p);
        }
        w.stmts(&f.body);
        w.cache.meter.free(held);
        let r = Rc::new(w.out);
        self.memo.insert(key, r.clone());
        r
    }

    /// The free names of one expression (every name it reads that it does not bind itself).
    pub fn expr_free(&mut self, e: &Expr) -> NameSet {
        let mut w = self.walk(None);
        w.expr(e);
        w.out
    }

    /// The names a pattern's defaults and computed keys read (not the names it binds).
    pub fn pattern_reads(&mut self, p: &Pattern) -> NameSet {
        let mut w = self.walk(None);
        w.pattern_reads(p);
        w.out
    }

    /// A walk that finds which of `names`, those a scope declares, the functions inside it use: what the
    /// scope must keep in the heap. The caller goes over all parts of the scope and calls `used`.
    pub fn used_among<'n>(&mut self, names: impl IntoIterator<Item = &'n Name>) -> Walker<'_> {
        let names: NameSet = names.into_iter().cloned().collect();
        let _ = self.meter.hold(names.len() as u64 * cost::HIDDEN);
        self.walk(Some(names))
    }

    fn walk(&mut self, among: Option<NameSet>) -> Walker<'_> {
        Walker {
            cache: self,
            bound: NameMap::new(),
            among,
            out: NameSet::new(),
        }
    }
}

impl Walker<'_> {
    /// The names found. What the meter counts for them stays until it closes.
    pub fn used(self) -> NameSet {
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
        self.among.as_ref().is_some_and(NameSet::is_empty)
    }

    /// Pay `n` fuel for the walk; true when it has to end.
    fn stops(&self, n: u64) -> bool {
        self.cache.meter.step(n).is_err()
    }

    /// A name found, with its place in the set paid for.
    fn found(&mut self, n: &Name) {
        if !self.out.contains(n) && self.cache.meter.hold(cost::HIDDEN).is_ok() {
            self.out.insert(n.clone());
        }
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
            scope.extend(function_decls(stmts).iter().filter_map(|g| g.name.clone()));
        }
    }

    /// Go into a scope that binds `names`, a repeated one repeated.
    fn open(&mut self, names: &[Name]) {
        for n in names {
            *self.bound.get_or_insert(n.clone(), 0) += 1;
        }
    }

    /// Come back out of it.
    fn close(&mut self, names: &[Name]) {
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
            self.found(n);
        }
    }

    pub fn function(&mut self, f: &Rc<Function>, is_expr: bool) {
        if self.done() || self.stops(2) {
            return;
        }
        let free = self.cache.free_of(f, is_expr);
        // A function that is not an arrow has its own `arguments`.
        let passes = |n: &&Name| f.arrow || &***n != "arguments";
        if let Some(among) = &mut self.among {
            let searches = among.len().min(free.len()) as u64;
            if self.cache.meter.step(2 * searches).is_err() {
                return;
            }
            let found: Vec<Name> = free.common(among).filter(passes).cloned().collect();
            // A name is found once in a walk, so this is paid for with its declaration.
            for n in found {
                among.remove(&n);
                self.out.insert(n);
            }
            return;
        }
        // Two searches for each name.
        if self.stops(free.iter().map(|n| 2 + n.long()).sum()) {
            return;
        }
        let new: Vec<Name> = free
            .not_in(&self.out)
            .filter(passes)
            .filter(|n| !self.bound.contains_key(n))
            .cloned()
            .collect();
        if self.cache.meter.hold(new.len() as u64 * cost::HIDDEN).is_err() {
            return;
        }
        // The names come in order: many are put in at once, which takes much less than one by one.
        if new.len() > self.out.len() / 4 {
            self.out.append(&mut new.into_iter().collect());
        } else {
            self.out.extend(new);
        }
    }

    /// A class: its heritage and computed keys, and its functions, inside a scope of the hidden
    /// variables the compiler declares for it.
    pub fn class(&mut self, c: &Rc<Class>) {
        let mut own: Vec<Name> = Vec::new();
        if self.tracks() {
            own.extend(c.name.iter().cloned());
            own.extend(["%proto", "%ctor", "%init", "%sinit"].map(Name::from));
            own.extend(c.field_keys.iter().chain(&c.privates).chain(&c.priv_fns).cloned());
            self.open(&own);
        }
        if let Some(h) = &c.heritage {
            self.expr(h);
        }
        self.function(&c.ctor, false);
        for m in &c.members {
            if let PropKey::Computed(e) = &m.key {
                self.expr(e);
            }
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
    /// Only what a pattern evaluates: defaults and computed keys, at every depth.
    fn pattern_reads(&mut self, p: &Pattern) {
        match p {
            Pattern::Name(_) => {}
            Pattern::Target(e) => self.expr(e),
            Pattern::Array(elems, rest) => {
                for e in elems.iter().flatten() {
                    self.pattern_reads(&e.target);
                    if let Some(d) = &e.default {
                        self.expr(d);
                    }
                }
                if let Some(r) = rest {
                    self.pattern_reads(r);
                }
            }
            Pattern::Object(props, rest) => {
                for pr in props {
                    if let PropKey::Computed(e) = &pr.key {
                        self.expr(e);
                    }
                    self.pattern_reads(&pr.target);
                    if let Some(d) = &pr.default {
                        self.expr(d);
                    }
                }
                if let Some(r) = rest {
                    self.pattern_reads(r);
                }
            }
        }
    }

    pub fn pattern(&mut self, p: &Pattern) {
        match p {
            Pattern::Name(n) => self.reference(n),
            Pattern::Target(e) => self.expr(e),
            Pattern::Array(elems, rest) => {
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
                let lexical = matches!(init, Some(ForInit::Var(VarKind::Let | VarKind::Const, _)));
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
                self.expr(right);
                let lexical = matches!(left, ForTarget::Var(VarKind::Let | VarKind::Const, ..));
                let mut own = Vec::new();
                if self.tracks() && lexical {
                    if let ForTarget::Var(_, p, _) = left {
                        self.bound_by(p, &mut own);
                        self.open(&own);
                    }
                }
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
                Expr::Call(_, args) | Expr::Tagged { exprs: args, .. } => args.iter().for_each(|a| self.expr(a)),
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
            Expr::Array(items) => items.iter().flatten().for_each(|e| self.expr(e)),
            Expr::Spread(e) => self.expr(e),
            Expr::Object(props) => {
                // A method of the literal reads the literal itself as its home object, through a
                // hidden variable the literal declares.
                let own = self.tracks().then(|| Name::from("%home"));
                self.open(own.as_slice());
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
                        Prop::Method(_, f) | Prop::Get(_, f) | Prop::Set(_, f) => self.function(f, true),
                    }
                }
                self.close(own.as_slice());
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
                self.reference(&Name::from("%this"));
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
