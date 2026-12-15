//! Scope facts the compiler needs before it emits code: which names a block
//! declares, and which names the functions nested inside it reference from
//! outside themselves. A variable that no nested function references stays in a
//! frame slot; one that does is captured and lives in a heap scope.

use crate::chars::{DetMap, DetSet};
use crate::syntax::ast::*;
use std::rc::Rc;

/// Memo of the free names of each function, keyed by the function node.
#[derive(Default)]
pub struct FreeCache {
    memo: DetMap<*const Function, Rc<DetSet<Name>>>,
}

fn push_unique(out: &mut Vec<Name>, n: &Name) {
    if !out.contains(n) {
        out.push(n.clone());
    }
}

/// `var` names declared in a statement list, not looking into nested functions.
pub fn var_names(stmts: &[Stmt], out: &mut Vec<Name>) {
    for s in stmts {
        var_names_stmt(s, out);
    }
}

fn var_names_stmt(s: &Stmt, out: &mut Vec<Name>) {
    match s {
        Stmt::Var(VarKind::Var, ds) => ds.iter().for_each(|d| push_unique(out, &d.name)),
        Stmt::If(_, a, b) => {
            var_names_stmt(a, out);
            if let Some(b) = b {
                var_names_stmt(b, out);
            }
        }
        Stmt::For { init, body, .. } => {
            if let Some(ForInit::Var(VarKind::Var, ds)) = init {
                ds.iter().for_each(|d| push_unique(out, &d.name));
            }
            var_names_stmt(body, out);
        }
        Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
            if let ForTarget::Var(VarKind::Var, n, _) = left {
                push_unique(out, n);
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
        if let Stmt::Var(kind @ (VarKind::Let | VarKind::Const), ds) = s {
            for d in ds {
                out.push((d.name.clone(), *kind));
            }
        }
    }
    out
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

struct Walker<'a> {
    cache: &'a mut FreeCache,
    /// With `track`, names bound by the scopes being walked; without it, empty.
    scopes: Vec<DetSet<Name>>,
    track: bool,
    out: DetSet<Name>,
}

impl FreeCache {
    /// Names `f` references that it does not declare itself.
    pub fn free_of(&mut self, f: &Rc<Function>, is_expr: bool) -> Rc<DetSet<Name>> {
        let key = Rc::as_ptr(f);
        if let Some(r) = self.memo.get(&key) {
            return r.clone();
        }
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            track: true,
            out: DetSet::default(),
        };
        let mut top: DetSet<Name> = DetSet::default();
        top.extend(f.params.iter().cloned());
        top.extend(f.rest.iter().cloned());
        let mut vars = Vec::new();
        var_names(&f.body, &mut vars);
        top.extend(vars);
        top.extend(function_decls(&f.body).iter().filter_map(|g| g.name.clone()));
        top.extend(lexical_names(&f.body).into_iter().map(|(n, _)| n));
        // A function expression's own name is visible inside it (a declaration's
        // name belongs to the enclosing scope), and `arguments` is always declared.
        if let (true, Some(n)) = (is_expr, &f.name) {
            top.insert(n.clone());
        }
        top.insert("arguments".into());
        if !f.arrow {
            top.insert("%this".into());
        }
        w.scopes.push(top);
        // A default initializer runs in the function's own scope, so what it reads counts too.
        for e in f.defaults.iter().flatten() {
            w.expr(e);
        }
        w.stmts(&f.body);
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
            track: false,
            out: DetSet::default(),
        };
        w.expr(e);
        w.out
    }

    pub fn nested_free(&mut self, stmts: &[Stmt]) -> DetSet<Name> {
        let mut w = Walker {
            cache: self,
            scopes: Vec::new(),
            track: false,
            out: DetSet::default(),
        };
        w.stmts(stmts);
        w.out
    }
}

impl Walker<'_> {
    fn bound(&self, n: &Name) -> bool {
        self.scopes.iter().any(|s| s.contains(n))
    }

    fn reference(&mut self, n: &Name) {
        if self.track && !self.bound(n) {
            self.out.insert(n.clone());
        }
    }

    fn function(&mut self, f: &Rc<Function>, is_expr: bool) {
        let free = self.cache.free_of(f, is_expr);
        for n in free.iter() {
            if !self.track || !self.bound(n) {
                self.out.insert(n.clone());
            }
        }
    }

    fn block(&mut self, stmts: &[Stmt]) {
        if self.track {
            let mut s: DetSet<Name> = DetSet::default();
            s.extend(lexical_names(stmts).into_iter().map(|(n, _)| n));
            s.extend(function_decls(stmts).iter().filter_map(|g| g.name.clone()));
            self.scopes.push(s);
            self.stmts(stmts);
            self.scopes.pop();
        } else {
            self.stmts(stmts);
        }
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn decls(&mut self, ds: &[Declarator]) {
        for d in ds {
            if let Some(e) = &d.init {
                self.expr(e);
            }
            // The declared name is a reference too: `var x = 1` writes to it,
            // and a captured `var` must be seen as used by the function that
            // declares it only through nested functions, which `expr` covers.
        }
    }

    fn stmt(&mut self, s: &Stmt) {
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
            Stmt::If(c, a, b) => {
                self.expr(c);
                self.stmt(a);
                if let Some(b) = b {
                    self.stmt(b);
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
                        s.extend(ds.iter().map(|d| d.name.clone()));
                    }
                    self.scopes.push(s);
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
                    self.scopes.pop();
                }
            }
            Stmt::ForIn { left, right, body } | Stmt::ForOf { left, right, body } => {
                self.expr(right);
                let lexical = matches!(left, ForTarget::Var(VarKind::Let | VarKind::Const, ..));
                if self.track && lexical {
                    if let ForTarget::Var(_, n, _) = left {
                        self.scopes.push(DetSet::from_iter([n.clone()]));
                    }
                }
                match left {
                    ForTarget::Var(_, _, Some(init)) => self.expr(init),
                    ForTarget::Var(..) => {}
                    ForTarget::Expr(e) => self.expr(e),
                }
                self.stmt(body);
                if self.track && lexical {
                    self.scopes.pop();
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
                        s.extend(c.param.iter().cloned());
                        self.scopes.push(s);
                    }
                    self.block(&c.body);
                    if self.track {
                        self.scopes.pop();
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
                    self.scopes.push(s);
                }
                for c in cases {
                    if let Some(t) = &c.test {
                        self.expr(t);
                    }
                    self.stmts(&c.body);
                }
                if self.track {
                    self.scopes.pop();
                }
            }
            Stmt::Labeled(_, b) => self.stmt(b),
            Stmt::Block(b) => self.block(b),
            Stmt::With(e, b) => {
                self.expr(e);
                self.stmt(b);
            }
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Num(_) | Expr::Str(_) | Expr::BigInt(_) | Expr::Regex { .. } | Expr::Bool(_) | Expr::Null => {}
            // An arrow function reads the `this` of the function around it, so `this` is a
            // reference to a hidden variable that every non-arrow function declares.
            Expr::This => self.reference(&Name::from("%this")),
            Expr::Ident(n) => self.reference(n),
            Expr::Template { exprs, .. } => exprs.iter().for_each(|e| self.expr(e)),
            Expr::Array(items) => items.iter().flatten().for_each(|e| self.expr(e)),
            Expr::Spread(e) => self.expr(e),
            Expr::Object(props) => {
                for p in props {
                    let key = match p {
                        Prop::Init(k, _) | Prop::Method(k, _) | Prop::Get(k, _) | Prop::Set(k, _) => k,
                    };
                    if let PropKey::Computed(e) = key {
                        self.expr(e);
                    }
                    match p {
                        Prop::Init(_, e) => self.expr(e),
                        Prop::Method(_, f) | Prop::Get(_, f) | Prop::Set(_, f) => self.function(f, true),
                    }
                }
            }
            Expr::Function(f) => self.function(f, true),
            Expr::Unary(_, a) | Expr::Update { target: a, .. } => self.expr(a),
            Expr::Binary(_, a, b) | Expr::Logical(_, a, b) | Expr::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            Expr::Cond(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            Expr::Call(f, args) | Expr::New(f, args) => {
                self.expr(f);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Member(o, _) => self.expr(o),
            Expr::Seq(es) => es.iter().for_each(|e| self.expr(e)),
        }
    }
}
