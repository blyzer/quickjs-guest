//! The module grammar: `import` and `export` declarations, `import.meta` and `import()`.

use super::*;
use crate::chars::DetSet;

/// Parse `source` as a module, charging `meter` as `parse_text` does.
pub fn parse_module(source: Rc<Vec<char>>, meter: &Meter) -> R<ModuleText> {
    let r = parse(source, meter);
    meter.check().map_err(|t| stopped(t, 0))?;
    r
}

fn parse(source: Rc<Vec<char>>, meter: &Meter) -> R<ModuleText> {
    let ctx = ParseContext {
        strict: true,
        ..ParseContext::default()
    };
    let mut p = Parser::new(source, ctx, true, meter)?;
    let mut m = Items::default();
    while !matches!(p.cur.tok, Tok::Eof) {
        p.enter(stack::ITEM)?;
        let r = p.module_item(&mut m);
        p.leave(stack::ITEM);
        r?;
    }
    let exports = p.finish_exports(m.exports, &m.imports)?;
    Ok(ModuleText {
        program: Program {
            body: m.body,
            strict: true,
            has_regex: p.has_regex,
        },
        requests: m.requests,
        imports: m.imports,
        exports,
        default_fn: m.default_fn,
        has_await: p.has_await,
    })
}

/// A module as it is read.
#[derive(Default)]
struct Items {
    body: Vec<Stmt>,
    requests: Vec<ModuleRequest>,
    imports: Vec<ImportEntry>,
    exports: Vec<ExportEntry>,
    default_fn: Option<Rc<Function>>,
}

/// A name in `{a as b}`, and what it was written as: a string is no variable, and neither is a keyword.
struct ExportName {
    name: Name,
    pos: usize,
    is_string: bool,
}

impl Parser {
    fn at(&self, pos: usize, msg: impl Into<String>) -> ParseError {
        ParseError { pos, ..self.err(msg) }
    }

    fn module_item(&mut self, m: &mut Items) -> R<()> {
        if self.is_word("import") && !matches!(self.peek()?.tok, Tok::Punct("(") | Tok::Punct(".")) {
            return self.import_declaration(m);
        }
        if self.is_word("export") {
            return self.export_declaration(m);
        }
        let s = self.statement_list_item()?;
        self.push(&mut m.body, s, cost::STMT)
    }

    // ---- imports -----------------------------------------------------------------

    fn import_declaration(&mut self, m: &mut Items) -> R<()> {
        self.advance()?;
        let request = m.requests.len() as u32;
        if !matches!(self.cur.tok, Tok::Str { .. }) {
            self.import_clause(m, request)?;
            self.expect_word("from")?;
        }
        self.module_request(m)?;
        self.semicolon()
    }

    fn import_clause(&mut self, m: &mut Items, request: u32) -> R<()> {
        let mut add = |p: &mut Parser, name, local| {
            let entry = ImportEntry { request, name, local };
            p.push(&mut m.imports, entry, cost::MODULE_ENTRY)
        };
        if !self.is_punct("*") && !self.is_punct("{") {
            let local = self.binding_ident(true)?;
            add(self, ImportName::Name("default".into()), local)?;
            if !self.eat_punct(",")? {
                return Ok(());
            }
        }
        if self.eat_punct("*")? {
            self.expect_word("as")?;
            let local = self.binding_ident(true)?;
            return add(self, ImportName::Namespace, local);
        }
        self.expect_punct("{")?;
        while !self.is_punct("}") {
            let from = self.export_name()?;
            let local = if self.eat_word("as")? {
                self.binding_ident(true)?
            } else {
                self.check_variable(&from)?;
                let n = &*from.name;
                if matches!(n, "eval" | "arguments") {
                    return Err(self.at(from.pos, format!("'{n}' cannot be a binding name in strict code")));
                }
                from.name.clone()
            };
            add(self, ImportName::Name(from.name), local)?;
            if !self.is_punct("}") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        Ok(())
    }

    /// `'specifier'` and the attributes after it.
    fn module_request(&mut self, m: &mut Items) -> R<()> {
        let pos = self.cur.start as u32;
        let specifier = self.string("expected a module specifier")?;
        let mut attributes = Vec::new();
        if self.eat_word("with")? {
            self.expect_punct("{")?;
            let mut seen: DetSet<Chars> = DetSet::default();
            while !self.is_punct("}") {
                let at = self.cur.start;
                let key = if matches!(self.cur.tok, Tok::Str { .. }) {
                    self.string("")?
                } else {
                    Chars::from_text(&self.property_name()?)
                };
                self.expect_punct(":")?;
                let value = self.string("the value of an import attribute must be a string")?;
                self.meter.hold(cost::HIDDEN)?;
                if !seen.insert(key.clone()) {
                    return Err(self.at(at, "an import attribute is given twice"));
                }
                self.push(&mut attributes, (key, value), cost::MODULE_ENTRY)?;
                if !self.is_punct("}") {
                    self.expect_punct(",")?;
                }
            }
            self.advance()?;
        }
        let r = ModuleRequest {
            specifier,
            attributes,
            pos,
        };
        self.push(&mut m.requests, r, cost::MODULE_ENTRY)
    }

    fn string(&mut self, expected: &str) -> R<Chars> {
        let Tok::Str { value, octal } = &self.cur.tok else {
            return Err(self.err(expected));
        };
        if *octal {
            return Err(self.err("octal escape sequences are not allowed in strict code"));
        }
        let c = Chars::from_vec(value.clone());
        self.advance()?;
        Ok(c)
    }

    /// The name of an import or an export: any word, or a string.
    fn export_name(&mut self) -> R<ExportName> {
        let pos = self.cur.start;
        if let Tok::Str { value, .. } = &self.cur.tok {
            let Ok(name) = String::from_utf16(value) else {
                return Err(self.err("the name of an export must be well-formed Unicode"));
            };
            self.string("")?;
            return Ok(ExportName {
                name: name.into(),
                pos,
                is_string: true,
            });
        }
        Ok(ExportName {
            name: self.property_name()?,
            pos,
            is_string: false,
        })
    }

    /// `n` stands for a variable, so it has to be one that can exist.
    fn check_variable(&self, n: &ExportName) -> R<()> {
        if n.is_string {
            return Err(self.at(n.pos, "expected an identifier"));
        }
        if self.reserved(&n.name) {
            return Err(self.at(n.pos, format!("'{}' is reserved", n.name)));
        }
        Ok(())
    }

    // ---- exports -----------------------------------------------------------------

    fn export_declaration(&mut self, m: &mut Items) -> R<()> {
        self.advance()?;
        if self.eat_punct("*")? {
            let name = if self.eat_word("as")? {
                Some(self.export_name()?.name)
            } else {
                None
            };
            self.expect_word("from")?;
            let request = m.requests.len() as u32;
            self.module_request(m)?;
            let entry = match name {
                Some(name) => ExportEntry::Indirect {
                    name,
                    request,
                    from: ImportName::Namespace,
                },
                None => ExportEntry::Star { request },
            };
            self.push(&mut m.exports, entry, cost::MODULE_ENTRY)?;
            return self.semicolon();
        }
        if self.is_punct("{") {
            return self.export_list(m);
        }
        if self.eat_word("default")? {
            return self.export_default(m);
        }
        let declares = ["var", "let", "const", "function", "class", "async"];
        if !declares.iter().any(|w| self.is_word(w)) {
            return Err(self.err("expected a declaration after 'export'"));
        }
        let at = self.cur.start;
        let s = self.statement_list_item()?;
        let mut names = Vec::new();
        match &s {
            Stmt::Var(_, ds) => {
                let mut add = |n: &Name| names.push(n.clone());
                ds.iter().try_for_each(|d| d.target.each_name(&self.meter, &mut add))?;
            }
            Stmt::Function(f) => names.extend(f.name.clone()),
            Stmt::Class(c) => names.extend(c.name.clone()),
            _ => return Err(self.at(at, "expected a declaration after 'export'")),
        }
        for n in names {
            self.export_local(m, n.clone(), n)?;
        }
        self.push(&mut m.body, s, cost::STMT)
    }

    fn export_local(&mut self, m: &mut Items, name: Name, local: Name) -> R<()> {
        self.push(&mut m.exports, ExportEntry::Local { name, local }, cost::MODULE_ENTRY)
    }

    fn export_list(&mut self, m: &mut Items) -> R<()> {
        self.advance()?;
        let mut list = Vec::new();
        while !self.is_punct("}") {
            let from = self.export_name()?;
            let name = if self.eat_word("as")? {
                self.export_name()?.name
            } else {
                from.name.clone()
            };
            self.push(&mut list, (from, name), cost::MODULE_ENTRY)?;
            if !self.is_punct("}") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        let held = list.capacity() as u64 * cost::MODULE_ENTRY;
        if self.eat_word("from")? {
            let request = m.requests.len() as u32;
            self.module_request(m)?;
            for (from, name) in list {
                let entry = ExportEntry::Indirect {
                    name,
                    request,
                    from: ImportName::Name(from.name),
                };
                self.push(&mut m.exports, entry, cost::MODULE_ENTRY)?;
            }
        } else {
            for (from, name) in list {
                self.check_variable(&from)?;
                self.export_local(m, name, from.name)?;
            }
        }
        self.meter.free(held);
        self.semicolon()
    }

    /// `export default`, after the `default`.
    fn export_default(&mut self, m: &mut Items) -> R<()> {
        let start = self.cur.start;
        let is_async = self.is_word("async") && self.async_function_follows()?;
        if is_async {
            self.advance()?;
        }
        let value = if self.is_word("function") {
            let f = self.function_from(false, is_async.then_some(start))?;
            let Some(n) = f.name.clone() else {
                m.default_fn = Some(f);
                return self.export_local(m, "default".into(), DEFAULT.into());
            };
            self.push(&mut m.body, Stmt::Function(f), cost::STMT)?;
            return self.export_local(m, "default".into(), n);
        } else if self.is_word("class") {
            let c = self.class(false)?;
            if let Some(n) = c.name.clone() {
                self.push(&mut m.body, Stmt::Class(c), cost::STMT)?;
                return self.export_local(m, "default".into(), n);
            }
            Expr::Class(c)
        } else {
            let e = self.assign(true)?;
            if self.cover_inits != 0 {
                return Err(self.err("a shorthand property initializer is only valid in a pattern"));
            }
            self.semicolon()?;
            e
        };
        let mut decls = Vec::new();
        let d = Declarator {
            target: Pattern::Name(DEFAULT.into()),
            init: Some(value),
        };
        self.push(&mut decls, d, cost::DECLARATOR)?;
        self.push(&mut m.body, Stmt::Var(VarKind::Const, decls), cost::STMT)?;
        self.export_local(m, "default".into(), DEFAULT.into())
    }

    /// The exports, once every import is known: one of an imported name is one of what the other module
    /// exports. No name may be exported twice, nor imported twice.
    fn finish_exports(&mut self, exports: Vec<ExportEntry>, imports: &[ImportEntry]) -> R<Vec<ExportEntry>> {
        let n = (exports.len() + imports.len()) as u64;
        let named = |e: &ExportEntry| match e {
            ExportEntry::Local { name, local } => name.long() + local.long(),
            ExportEntry::Indirect { name, .. } => name.long(),
            ExportEntry::Star { .. } => 0,
        };
        self.meter
            .step(n + imports.iter().map(|i| i.local.long()).sum::<u64>() + exports.iter().map(named).sum::<u64>())?;
        self.meter.hold(n * cost::HIDDEN)?;
        let mut imported: NameMap<&ImportEntry> = NameMap::new();
        for i in imports {
            if imported.insert(i.local.clone(), i).is_some() {
                return Err(self.err(format!("Identifier '{}' has already been declared", i.local)));
            }
        }
        let mut seen = NameSet::new();
        let mut out = Vec::with_capacity(exports.len());
        for e in exports {
            let e = match e {
                ExportEntry::Local { name, local } => match imported.get(&local) {
                    Some(i) => ExportEntry::Indirect {
                        name,
                        request: i.request,
                        from: i.name.clone(),
                    },
                    None => ExportEntry::Local { name, local },
                },
                e => e,
            };
            if let ExportEntry::Local { name, .. } | ExportEntry::Indirect { name, .. } = &e {
                if !seen.insert(name.clone()) {
                    return Err(self.err(format!("'{name}' is exported twice")));
                }
            }
            out.push(e);
        }
        self.meter.free(n * cost::HIDDEN);
        Ok(out)
    }

    // ---- expressions -------------------------------------------------------------

    /// `import.meta`, `import(specifier)` or `import(specifier, options)`.
    #[inline(never)]
    pub(super) fn import_expr(&mut self) -> R<Expr> {
        self.advance()?;
        if self.eat_punct(".")? {
            if !self.is_word("meta") {
                return Err(self.err("expected 'meta' after 'import.'"));
            }
            if !self.module {
                return Err(self.err("'import.meta' is only valid in a module"));
            }
            self.advance()?;
            return Ok(Expr::ImportMeta);
        }
        if !self.is_punct("(") {
            return Err(self.err("an import declaration is only valid at the top level of a module"));
        }
        self.advance()?;
        let specifier = Box::new(self.assign(true)?);
        let mut options = None;
        if self.eat_punct(",")? && !self.is_punct(")") {
            options = Some(Box::new(self.assign(true)?));
            self.eat_punct(",")?;
        }
        self.expect_punct(")")?;
        Ok(Expr::ImportCall(specifier, options))
    }
}
