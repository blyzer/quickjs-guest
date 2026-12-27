//! Compiling a module. It becomes two nested functions: the outer one has no code, only a scope, which
//! holds everything another module or an inner function can see: the imported and exported names, the
//! top-level functions, and whatever is captured. The linker makes that scope before anything runs. The
//! inner one is the body, a function over that scope whose other names are ordinary frame slots. The
//! design is described in `docs/engine-plan.md`.

use super::*;

/// What the linker needs to know about a compiled module. Names are atoms that
/// the module's code keeps.
#[derive(Debug, Default)]
pub struct ModuleCode {
    /// Every `from 'x'` and `import 'x'`, in source order.
    pub requests: Vec<Request>,
    /// How many variables the module's scope holds.
    pub slots: u16,
    /// Those that are `undefined` from the start (`var`), not in their dead zone.
    pub vars: Vec<u16>,
    /// The functions declared at the top level: slot, and index of their code in the module.
    pub functions: Vec<(u16, u32)>,
    pub imports: Vec<Import>,
    pub exports: DetMap<Atom, Export>,
    /// The names of `exports`, in source order.
    pub export_names: Vec<Atom>,
    /// The requests of `export * from 'x'`.
    pub stars: Vec<u32>,
    /// The name `default`, which `export *` leaves out.
    pub default: Option<Atom>,
    /// The body has an `await` of its own.
    pub has_await: bool,
}

#[derive(Debug)]
pub struct Request {
    pub specifier: Chars,
    pub attributes: Vec<(Chars, Chars)>,
}

#[derive(Debug)]
pub struct Import {
    pub slot: u16,
    pub request: u32,
    /// `None` is the namespace.
    pub name: Option<Atom>,
}

#[derive(Clone, Copy, Debug)]
pub enum Export {
    /// A variable of the module's scope.
    Slot(u16),
    /// What the module of a request exports; `None` is its namespace.
    From(u32, Option<Atom>),
}

/// What one entry of the tables costs in the memory model.
const ENTRY_BYTES: u64 = 64;
/// What a request costs beyond that, before its texts.
const REQUEST_BYTES: u64 = 80;

impl ModuleCode {
    pub fn bytes(&self) -> u64 {
        let requests: u64 = self
            .requests
            .iter()
            .map(|r| {
                let attributes = r.attributes.iter().map(|(k, v)| k.byte_size() + v.byte_size());
                REQUEST_BYTES + r.specifier.byte_size() + attributes.sum::<u64>()
            })
            .sum();
        let entries = self.requests.len()
            + self.vars.len()
            + self.functions.len()
            + self.imports.len()
            + 2 * self.export_names.len()
            + self.stars.len();
        requests + entries as u64 * ENTRY_BYTES
    }
}

/// Compile a module, charging `meter`. Code 0 is its body.
pub fn compile_module(heap: &mut Heap, text: &ModuleText, meter: &Meter) -> CR<(Module, ModuleCode)> {
    let mut c = Compiler::new(heap, meter);
    let code = c.module_text(text)?;
    // Code that could not be paid for was left out.
    meter.check()?;
    Ok((c.module(), code))
}

impl Compiler<'_> {
    fn module_text(&mut self, text: &ModuleText) -> CR<ModuleCode> {
        let body = &text.program.body;
        let n = (text.imports.len() + text.exports.len() + text.requests.len()) as u64;
        self.meter.step(n)?;
        self.meter.hold(n * (DECL_BYTES + ENTRY_BYTES))?;
        let decls = module_names(text, &self.meter)?;

        // What has to be in the module's scope, and what can stay in the body's frame.
        let this = Name::from("%this");
        let mut walk = self.free.used_among(decls.iter().map(|(n, _)| n).chain([&this]));
        walk.stmts(body);
        if let Some(f) = &text.default_fn {
            walk.function(f, false);
        }
        let mut captured = walk.used();
        let declared: NameSet = decls.iter().map(|(n, _)| n.clone()).collect();
        for e in &text.exports {
            if let ExportEntry::Local { local, .. } = e {
                if !declared.contains(local) {
                    return syntax(format!("Export '{local}' is not defined in module"));
                }
                captured.add(local, &self.meter);
            }
        }
        drop(declared);
        let (mut shared, mut own): (Vec<_>, Vec<_>) = decls
            .into_iter()
            .partition(|(n, k)| matches!(k, BKind::Import | BKind::Func) || captured.contains(n));
        if captured.names.contains(&this) || captured.evals.this {
            // `undefined`, for the arrow functions inside.
            shared.push((this, BKind::Var));
        }
        // A `var` of the frame needs nothing before the code; the others start in their dead zone.
        own.sort_by_key(|(_, k)| *k == BKind::Var);
        captured.free(&self.meter);

        self.new_func(true, true, 0);
        self.module_scope(&shared)?;
        let mut code = ModuleCode {
            slots: shared.len() as u16,
            has_await: text.has_await,
            default: Some(self.atom(&"default".into())?),
            ..ModuleCode::default()
        };
        for (i, (_, kind)) in shared.iter().enumerate() {
            if *kind == BKind::Var {
                code.vars.push(i as u16);
            }
        }
        for f in function_decls(body) {
            let idx = self.function(&f, false, None)?;
            let slot = self.module_slot(f.name.as_ref().expect("declarations are named"));
            code.functions.push((slot, idx));
        }
        if let Some(f) = &text.default_fn {
            let name = self.atom(&"default".into())?;
            let idx = self.function(f, false, Some(name))?;
            code.functions.push((self.module_slot(&DEFAULT.into()), idx));
        }
        self.module_tables(text, &mut code)?;

        // The body.
        self.new_func(true, true, 0);
        self.f().body_done = text.has_await;
        if text.has_await {
            self.emit(Op::GenStart);
        }
        self.open_scope(&own, &Reads::default())?;
        drop(own);
        self.stmts_disposing(body)?;
        self.emit(Op::Undef);
        self.emit_return();
        let mut c = self.finish(None, 0, (0, 0));
        c.is_method = true;
        c.is_async = text.has_await;
        self.codes[0] = Some(c);
        self.finish(None, 0, (0, 0));
        Ok(code)
    }

    /// Open the module's scope, which the linker makes: the slot of each name is its place in the list.
    fn module_scope(&mut self, names: &[(Name, BKind)]) -> CR<()> {
        if names.len() >= MAX_ENV {
            return unsupported("too many captured variables");
        }
        let held = names.len() as u64 * DECL_BYTES;
        self.meter.hold(held)?;
        self.scopes.push(Scope {
            names: Vec::new(),
            has_env: true,
            env_below: self.env_depth,
            epoch: 1,
            base_slot: 0,
            held,
            catch: false,
            record: None,
        });
        self.env_depth += 1;
        for (i, (name, kind)) in names.iter().enumerate() {
            self.declare(name.clone(), Loc::Env(i as u16), *kind);
        }
        Ok(())
    }

    /// The place of a name in the module's scope, while no other is open.
    fn module_slot(&self, name: &Name) -> u16 {
        match self.names.get(name).map(|b| b.loc) {
            Some(Loc::Env(i)) => i,
            _ => unreachable!("the module's scope declares it, in the heap"),
        }
    }

    fn module_tables(&mut self, text: &ModuleText, code: &mut ModuleCode) -> CR<()> {
        for r in &text.requests {
            code.requests.push(Request {
                specifier: r.specifier.clone(),
                attributes: r.attributes.clone(),
            });
        }
        for i in &text.imports {
            let import = Import {
                slot: self.module_slot(&i.local),
                request: i.request,
                name: self.import_name(&i.name)?,
            };
            code.imports.push(import);
        }
        for e in &text.exports {
            let (name, export) = match e {
                ExportEntry::Star { request } => {
                    code.stars.push(*request);
                    continue;
                }
                ExportEntry::Local { name, local } => (name, Export::Slot(self.module_slot(local))),
                ExportEntry::Indirect { name, request, from } => {
                    (name, Export::From(*request, self.import_name(from)?))
                }
            };
            let name = self.atom(name)?;
            code.exports.insert(name, export);
            code.export_names.push(name);
        }
        Ok(())
    }

    fn import_name(&mut self, name: &ImportName) -> CR<Option<Atom>> {
        match name {
            ImportName::Name(n) => Ok(Some(self.atom(n)?)),
            ImportName::Namespace => Ok(None),
        }
    }
}

/// Every name a module declares at its top level, each once. A function there is like a `let`: nothing
/// else may have its name.
fn module_names(text: &ModuleText, meter: &Meter) -> CR<Vec<(Name, BKind)>> {
    let body = &text.program.body;
    let mut out: Vec<(Name, BKind)> = text.imports.iter().map(|i| (i.local.clone(), BKind::Import)).collect();
    out.extend(
        lexical_names(body, meter)?
            .into_iter()
            .map(|(n, k)| (n, lexical_kind(k))),
    );
    out.extend(function_decls(body).iter().map(|f| (decl_name(f).clone(), BKind::Func)));
    if text.default_fn.is_some() {
        out.push((DEFAULT.into(), BKind::Func));
    }
    let mut vars = NameList::default();
    each_var(body, meter, &mut |n| vars.add(n, meter))?;
    out.extend(vars.iter().map(|n| (n.clone(), BKind::Var)));
    vars.free(meter);
    meter.step(out.iter().map(|(n, _)| 1 + n.long()).sum())?;
    meter.hold(out.len() as u64 * DECL_BYTES)?;
    let mut seen = NameSet::new();
    if let Some((n, _)) = out.iter().find(|(n, _)| !seen.insert(n.clone())) {
        return already_declared(n);
    }
    Ok(out)
}
