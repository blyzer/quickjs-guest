//! ES modules: the host's map of sources, and the specification's loading, linking and evaluation over
//! it. The design is described in `docs/engine-plan.md`.
//!
//! Modules are plain records in a table, addressed by number, and every walk over their graph keeps its
//! own stack: a chain of imports is as long as the host's map allows, not as the native stack is deep. No
//! collection can happen while a graph is loaded or linked, since no script runs then.

use super::compile::module::{compile_module, Export, ModuleCode};
use super::desc::Desc;
use super::props::OwnProp;
use super::text::Piece;
use super::{Ex, Key, Outcome, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::Budget;
use crate::chars::{Chars, DetMap, DetSet};
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};
use std::rc::Rc;

/// How many modules a machine can be given, and how large the source of one may be.
pub const MAX_MODULES: usize = 1000;
pub const MAX_MODULE_BYTES: usize = 1 << 20;

/// A module the host lets scripts import.
#[derive(Clone, Debug)]
pub struct ModuleEntry {
    /// Its name: any text, with `/` between the parts a relative import walks over.
    pub key: String,
    pub source: String,
}

/// The modules of a machine. Nothing else can ever be imported.
#[derive(Clone, Debug, Default)]
pub struct ModuleConfig {
    pub entries: Vec<ModuleEntry>,
    /// Other names for keys: `("lodash", "npm/lodash/index.js")`.
    pub aliases: Vec<(String, String)>,
}

/// Why a [`ModuleConfig`] was refused. Nothing of it was taken then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleConfigError {
    TooMany,
    /// The source of this key is longer than [`MAX_MODULE_BYTES`].
    TooLarge(String),
    /// The key is given twice, or a module of that name is already in use.
    Duplicate(String),
}

/// What a record costs in the memory model, on top of its tables, and an entry of a namespace.
const RECORD_BYTES: u64 = 256;
const NAME_BYTES: u64 = 48;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Unlinked,
    Linked,
    Evaluating,
    Evaluated,
}

/// A module that was loaded.
pub(crate) struct Record {
    key: Rc<str>,
    state: State,
    code: Rc<ModuleCode>,
    /// The module's first code in the machine's table: its body.
    first: u32,
    /// The module each request names, once it was loaded.
    requests: Vec<Option<u32>>,
    /// Every module it needs is loaded, and all that those need.
    complete: bool,
    env: Option<Handle<Obj>>,
    namespace: Option<Handle<Obj>>,
    names: Option<Rc<Names>>,
    /// What evaluating it threw: every later import throws the same value.
    error: Option<Value>,
    /// Its place in the evaluation under way, and the earliest place it leads back to.
    index: u32,
    low: u32,
}

/// The exports of a namespace object, in the order of their names.
struct Names {
    list: Vec<(Atom, Target)>,
    places: DetMap<Atom, u32>,
}

/// Where an exported name leads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    /// A variable of a module's scope.
    Slot(u32, u16),
    Namespace(u32),
}

enum Resolved {
    Found(Target),
    Missing,
    /// Two `export *` give it different variables.
    Ambiguous,
}

/// The modules of a machine: the sources, and what was loaded of them.
#[derive(Default)]
pub(crate) struct Modules {
    sources: DetMap<Rc<str>, Rc<str>>,
    aliases: DetMap<String, Rc<str>>,
    records: Vec<Record>,
    by_key: DetMap<Rc<str>, Result<u32, Value>>,
}

impl Modules {
    /// What the collector must keep: the scopes, namespaces and errors.
    pub(super) fn roots(&self, out: &mut Vec<Value>) {
        for r in &self.records {
            out.extend(r.env.into_iter().chain(r.namespace).map(Value::Object));
            out.extend(r.error);
        }
        // The errors of sources that do not compile. The order is of no consequence to the collector.
        out.extend(self.by_key.values().filter_map(|r| r.err()));
    }
}

/// The names that a module of the text `source` asks for, in order, each once: for a host that builds its map.
/// The error is the message of the SyntaxError.
pub fn module_requests(source: &str) -> Result<Vec<String>, String> {
    let chars = Rc::new(source.chars().collect());
    let m = crate::syntax::parse_module(chars, &crate::budget::Meter::unlimited()).map_err(|e| e.msg)?;
    let mut seen: DetSet<String> = DetSet::default();
    let names = m.requests.iter().map(|r| r.specifier.to_rust_string());
    Ok(names.filter(|n| seen.insert(n.clone())).collect())
}

/// The key that `specifier`, written in the module `from`, stands for before the aliases. One that starts
/// with `./` or `../` is joined to the importer's directory. `None` when it climbs above the root.
pub fn join(from: &str, specifier: &str) -> Option<String> {
    if !specifier.starts_with("./") && !specifier.starts_with("../") {
        return Some(specifier.to_string());
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in specifier.split('/') {
        match part {
            "." => {}
            ".." => match parts.pop() {
                None | Some("" | "." | "..") => return None,
                Some(_) => {}
            },
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

impl Vm {
    // ---- the host's side ------------------------------------------------------------------------

    /// Give the machine modules, on top of those it has. A key may be given again until the module was
    /// used.
    pub fn set_modules(&mut self, config: ModuleConfig) -> Result<(), ModuleConfigError> {
        let mut keys: DetSet<&str> = DetSet::default();
        for e in &config.entries {
            if e.source.len() > MAX_MODULE_BYTES {
                return Err(ModuleConfigError::TooLarge(e.key.clone()));
            }
            if !keys.insert(&e.key) || self.modules.by_key.contains_key(&*e.key) {
                return Err(ModuleConfigError::Duplicate(e.key.clone()));
            }
        }
        let new = keys.iter().filter(|k| !self.modules.sources.contains_key(**k)).count();
        if self.modules.sources.len() + new > MAX_MODULES {
            return Err(ModuleConfigError::TooMany);
        }
        for e in config.entries {
            self.modules.sources.insert(e.key.into(), e.source.into());
        }
        for (name, key) in config.aliases {
            self.modules.aliases.insert(name, key.into());
        }
        Ok(())
    }

    /// Run the module `key` and the modules it needs, and then the jobs they queued.
    pub fn run_module(&mut self, key: &str) -> Outcome {
        let loaded = self.load_graph(key).and_then(|m| {
            self.link(m)?;
            Ok(m)
        });
        let m = match loaded {
            Ok(m) => m,
            Err(e) => {
                // Nothing has run: a SyntaxError here is one of the source, as in a script.
                return match self.finish_run(Err(e)) {
                    Outcome::Error { name, message } if name == "SyntaxError" => Outcome::SyntaxError { message },
                    other => other,
                };
            }
        };
        let r = self.evaluate(m);
        self.finish_run(r.map(|()| String::new()))
    }

    // ---- loading --------------------------------------------------------------------------------

    /// The key a specifier stands for, if it names a module of the map.
    fn resolve_specifier(&mut self, from: &str, specifier: &Chars) -> R<Option<Rc<str>>> {
        self.heap
            .budget
            .charge(1 + Budget::copy_fuel(specifier.len() as u64 + from.len() as u64))?;
        let Some(key) = join(from, &specifier.to_rust_string()) else {
            return Ok(None);
        };
        let key = match self.modules.aliases.get(&key) {
            Some(k) if !specifier_is_relative(specifier) => k.clone(),
            _ => Rc::from(key),
        };
        Ok(self.modules.sources.contains_key(&key).then_some(key))
    }

    /// The record of `key`, parsed and compiled the first time. A source with a SyntaxError gives the same
    /// error every time.
    fn load_module(&mut self, key: &Rc<str>) -> R<u32> {
        if let Some(r) = self.modules.by_key.get(key) {
            return r.map_err(Ex::Throw);
        }
        let r = self.compile_key(key);
        match r {
            Ok(m) => {
                self.modules.by_key.insert(key.clone(), Ok(m));
            }
            Err(Ex::Throw(e)) => {
                self.modules.by_key.insert(key.clone(), Err(e));
            }
            Err(_) => {}
        }
        r
    }

    fn compile_key(&mut self, key: &Rc<str>) -> R<u32> {
        let text = self.modules.sources[key].clone();
        let source = self.source_text(&[Piece::Text(&text)])?;
        let what = "a construct in a module";
        let (compiled, code) = self.compile_parsed(source, crate::syntax::parse_module, what, compile_module)?;
        self.heap
            .reserve_external(RECORD_BYTES + key.len() as u64 + code.bytes())?;
        let first = self.load(compiled)?;
        self.modules.records.push(Record {
            key: key.clone(),
            state: State::Unlinked,
            requests: vec![None; code.requests.len()],
            complete: code.requests.is_empty(),
            code: Rc::new(code),
            first,
            env: None,
            namespace: None,
            names: None,
            error: None,
            index: 0,
            low: 0,
        });
        Ok(self.modules.records.len() as u32 - 1)
    }

    /// Load the module `key` and everything it needs, depth first in the order of the requests, so the
    /// error is always that of the same module.
    fn load_graph(&mut self, key: &str) -> R<u32> {
        let key: Rc<str> = key.into();
        if !self.modules.sources.contains_key(&key) {
            return Err(self.type_error(&format!("Cannot find module '{key}'")));
        }
        let root = self.load_module(&key)?;
        let mut seen: DetSet<u32> = DetSet::default();
        let mut stack: Vec<(u32, usize)> = Vec::new();
        if !self.module_at(root).complete {
            seen.insert(root);
            stack.push((root, 0));
        }
        while let Some((m, next)) = stack.last_mut() {
            let (m, i) = (*m, *next);
            *next += 1;
            self.heap.budget.charge(1)?;
            if i == self.module_at(m).requests.len() {
                stack.pop();
                continue;
            }
            let dep = self.load_request(m, i)?;
            if !self.module_at(dep).complete && seen.insert(dep) {
                stack.push((dep, 0));
            }
        }
        for &m in &seen {
            self.modules.records[m as usize].complete = true;
        }
        Ok(root)
    }

    /// The module that request `i` of `m` names.
    fn load_request(&mut self, m: u32, i: usize) -> R<u32> {
        if let Some(dep) = self.module_at(m).requests[i] {
            return Ok(dep);
        }
        let (from, code) = (self.module_at(m).key.clone(), self.module_at(m).code.clone());
        let request = &code.requests[i];
        if let Some((k, _)) = request.attributes.iter().find(|(k, _)| k.to_rust_string() != "type") {
            let k = k.to_rust_string();
            return Err(self.syntax_error(&format!("Import attribute '{k}' is not supported")));
        }
        if !request.attributes.is_empty() {
            return Err(Ex::Unsupported("import attributes"));
        }
        let Some(key) = self.resolve_specifier(&from, &request.specifier)? else {
            let s = request.specifier.to_rust_string();
            return Err(self.type_error(&format!("Cannot find module '{s}'")));
        };
        let dep = self.load_module(&key)?;
        self.modules.records[m as usize].requests[i] = Some(dep);
        Ok(dep)
    }

    #[inline]
    fn module_at(&self, m: u32) -> &Record {
        &self.modules.records[m as usize]
    }

    /// The module that request `i` of `m`, whose graph is loaded, names.
    fn requested(&self, m: u32, i: u32) -> u32 {
        self.module_at(m).requests[i as usize].expect("the graph is loaded")
    }

    // ---- linking --------------------------------------------------------------------------------

    /// Link the module `root` and everything it needs: find the variable behind every import, make the
    /// scopes, and fill in the functions. An error leaves every module as it was.
    fn link(&mut self, root: u32) -> R<()> {
        let order = self.unlinked(root)?;
        let mut imports: Vec<(u32, u16, Target)> = Vec::new();
        for &m in &order {
            let code = self.module_at(m).code.clone();
            for &name in &code.export_names {
                if let Export::From(request, Some(from)) = code.exports[&name] {
                    self.resolve_import(m, request, from)?;
                }
            }
            for i in &code.imports {
                let target = match i.name {
                    None => Target::Namespace(self.requested(m, i.request)),
                    Some(name) => self.resolve_import(m, i.request, name)?,
                };
                imports.push((m, i.slot, target));
            }
        }
        // Everything that can be wrong was looked at. The scopes come first: imports lead into them.
        for &m in &order {
            let slots = self.module_at(m).code.slots;
            self.heap.budget.charge(1 + u64::from(slots) / 8)?;
            let env = self.heap.new_env(None, slots as usize)?;
            self.modules.records[m as usize].env = Some(env);
        }
        for (m, slot, target) in imports {
            let v = match target {
                Target::Slot(from, slot) => {
                    let env = self.module_env(from);
                    let cell = Class::ModRef { env, slot };
                    self.heap.new_object_of(None, cell)?
                }
                Target::Namespace(of) => self.namespace(of)?,
            };
            self.heap.env_set(self.module_env(m), slot as usize, Value::Object(v));
        }
        for &m in &order {
            let (code, first, env) = (
                self.module_at(m).code.clone(),
                self.module_at(m).first,
                self.module_env(m),
            );
            for &slot in &code.vars {
                self.heap.env_set(env, slot as usize, Value::Undefined);
            }
            for &(slot, idx) in &code.functions {
                self.heap.budget.charge(1)?;
                let f = self.make_closure(first + idx, Some(env))?;
                self.heap.env_set(env, slot as usize, f);
            }
            self.modules.records[m as usize].state = State::Linked;
        }
        Ok(())
    }

    /// The scope of a module that is linked, or being linked.
    fn module_env(&self, m: u32) -> Handle<Obj> {
        self.module_at(m).env.expect("the module has its scope")
    }

    /// `root` and the modules it needs that are not linked yet, each after those it needs.
    fn unlinked(&mut self, root: u32) -> R<Vec<u32>> {
        let mut order = Vec::new();
        if self.module_at(root).state != State::Unlinked {
            return Ok(order);
        }
        let mut seen: DetSet<u32> = DetSet::default();
        seen.insert(root);
        let mut stack: Vec<(u32, u32)> = vec![(root, 0)];
        while let Some((m, next)) = stack.last_mut() {
            let (m, i) = (*m, *next);
            *next += 1;
            self.heap.budget.charge(1)?;
            if i as usize == self.module_at(m).requests.len() {
                stack.pop();
                order.push(m);
                continue;
            }
            let dep = self.requested(m, i);
            if self.module_at(dep).state == State::Unlinked && seen.insert(dep) {
                stack.push((dep, 0));
            }
        }
        Ok(order)
    }

    /// The variable behind `name` of the module that request `request` of `m` names, or a SyntaxError.
    fn resolve_import(&mut self, m: u32, request: u32, name: Atom) -> R<Target> {
        let from = self.requested(m, request);
        let problem = match self.resolve_export(from, name)? {
            Resolved::Found(t) => return Ok(t),
            Resolved::Missing => "does not provide an export named",
            Resolved::Ambiguous => "contains conflicting star exports for name",
        };
        let specifier = self.module_at(m).code.requests[request as usize]
            .specifier
            .to_rust_string();
        let name = self.atom_text(name);
        Err(self.syntax_error(&format!("The requested module '{specifier}' {problem} '{name}'")))
    }

    /// `ResolveExport`. The frames are the modules whose `export *` are being tried.
    fn resolve_export(&mut self, module: u32, name: Atom) -> R<Resolved> {
        struct Stars {
            module: u32,
            name: Atom,
            next: usize,
            found: Option<Target>,
        }
        let mut seen: DetSet<(u32, Atom)> = DetSet::default();
        let mut stack: Vec<Stars> = Vec::new();
        let mut ask = Some((module, name));
        loop {
            let mut answer = None;
            while let Some((m, name)) = ask.take() {
                self.heap.budget.charge(1)?;
                if !seen.insert((m, name)) {
                    break;
                }
                match self.module_at(m).code.exports.get(&name) {
                    Some(Export::Slot(slot)) => answer = Some(Target::Slot(m, *slot)),
                    Some(Export::From(r, None)) => answer = Some(Target::Namespace(self.requested(m, *r))),
                    Some(Export::From(r, Some(from))) => ask = Some((self.requested(m, *r), *from)),
                    // `export *` leaves the default export out.
                    None if self.module_at(m).code.default == Some(name) => {}
                    None => {
                        stack.push(Stars {
                            module: m,
                            name,
                            next: 0,
                            found: None,
                        });
                        break;
                    }
                }
            }
            // Go on with the innermost list of stars; one at its end answers the list around it.
            loop {
                let Some(top) = stack.last_mut() else {
                    return Ok(answer.map_or(Resolved::Missing, Resolved::Found));
                };
                match (top.found, answer.take()) {
                    (Some(a), Some(b)) if a != b => return Ok(Resolved::Ambiguous),
                    (None, b) => top.found = b,
                    _ => {}
                }
                let (m, name, next) = (top.module, top.name, top.next);
                top.next += 1;
                match self.module_at(m).code.stars.get(next) {
                    Some(&r) => {
                        ask = Some((self.requested(m, r), name));
                        break;
                    }
                    None => answer = stack.pop().expect("a list").found,
                }
            }
        }
    }

    // ---- namespaces -----------------------------------------------------------------------------

    /// The namespace object of a module: the same one every time.
    fn namespace(&mut self, m: u32) -> R<Handle<Obj>> {
        if let Some(o) = self.module_at(m).namespace {
            return Ok(o);
        }
        let names = self.exported_names(m)?;
        let mut list: Vec<(Atom, Target)> = Vec::with_capacity(names.len());
        for name in names {
            if let Resolved::Found(t) = self.resolve_export(m, name)? {
                list.push((name, t));
            }
        }
        let n = list.len() as u64;
        self.heap.budget.charge(n * u64::from(64 - n.leading_zeros()) / 8)?;
        let atoms = &self.heap.atoms;
        list.sort_by(|(a, _), (b, _)| atoms.chars(*a).cmp_units(atoms.chars(*b)));
        self.heap.reserve_external(n * NAME_BYTES)?;
        let places = list.iter().enumerate().map(|(i, (a, _))| (*a, i as u32)).collect();
        let o = self.heap.new_object_of(None, Class::Namespace(m))?;
        let tag = self.new_str("Module")?;
        let to_string_tag = self.realm.sym.to_string_tag;
        self.heap.define(o, to_string_tag, tag, PropFlags(0))?;
        self.heap.set_extensible(o, false);
        let r = &mut self.modules.records[m as usize];
        r.names = Some(Rc::new(Names { list, places }));
        r.namespace = Some(o);
        Ok(o)
    }

    /// `GetExportedNames`, each name once, in the order they are found.
    fn exported_names(&mut self, m: u32) -> R<Vec<Atom>> {
        let mut out = Vec::new();
        let mut names: DetSet<Atom> = DetSet::default();
        let mut seen: DetSet<u32> = DetSet::default();
        let mut todo = vec![m];
        while let Some(x) = todo.pop() {
            self.heap.budget.charge(1)?;
            if !seen.insert(x) {
                continue;
            }
            let code = self.module_at(x).code.clone();
            self.heap.budget.charge(code.export_names.len() as u64 / 4)?;
            for &a in &code.export_names {
                // The default export is only the module's own.
                if (x == m || code.default != Some(a)) && names.insert(a) {
                    out.push(a);
                }
            }
            todo.extend(code.stars.iter().rev().map(|&r| self.requested(x, r)));
        }
        Ok(out)
    }

    /// The exports of the namespace object of module `m`, which exists.
    fn names_of(&self, m: u32) -> &Rc<Names> {
        self.module_at(m).names.as_ref().expect("the namespace was made")
    }

    /// The export of the namespace of `m` that `key` names.
    fn ns_target(&self, m: u32, key: Key) -> Option<Target> {
        let a = match key {
            Key::Atom(a) => a,
            Key::Index(_) if !self.heap.atoms.has_index_atoms() => return None,
            Key::Index(i) => self.heap.atoms.lookup(&Chars::from_text(&i.to_string()))?,
        };
        let names = self.names_of(m);
        names.places.get(&a).map(|&i| names.list[i as usize].1)
    }

    pub(super) fn ns_has(&self, m: u32, key: Key) -> bool {
        self.ns_target(m, key).is_some()
    }

    /// `[[GetOwnProperty]]` for an export; `None` when `key` is not one.
    pub(super) fn ns_own_prop(&mut self, m: u32, key: Key) -> R<Option<OwnProp>> {
        let v = match self.ns_target(m, key) {
            None => return Ok(None),
            Some(Target::Namespace(of)) => Value::Object(self.namespace(of)?),
            Some(Target::Slot(of, slot)) => self.heap.env_get(self.module_env(of), slot as usize),
        };
        if v.is_empty() {
            let k = self.key_text(key);
            return Err(self.reference_error(&format!("{k} is not initialized")));
        }
        let flags = PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE);
        Ok(Some(OwnProp::data(v, flags)))
    }

    /// `[[DefineOwnProperty]]` for an export: true when `d` asks for nothing that is not so already.
    pub(super) fn ns_define(&mut self, m: u32, key: Key, d: &Desc) -> R<bool> {
        let Some(cur) = self.ns_own_prop(m, key)? else {
            return Ok(false);
        };
        if d.configurable == Some(true) || d.enumerable == Some(false) || d.is_accessor() || d.writable == Some(false) {
            return Ok(false);
        }
        match d.value {
            Some(v) => self.same_value(v, cur.value),
            None => Ok(true),
        }
    }

    /// The names of the exports, sorted.
    pub(super) fn ns_keys(&mut self, m: u32) -> R<Vec<Key>> {
        let names = self.names_of(m).clone();
        self.heap.budget.charge(Budget::copy_fuel(names.list.len() as u64))?;
        Ok(names.list.iter().map(|(a, _)| self.key_of_atom(*a)).collect())
    }

    // ---- evaluation -----------------------------------------------------------------------------

    /// Run the linked module `root`, after every module it needs: `InnerModuleEvaluation`. The members of
    /// a cycle stay on `open` until the first of them is done, and share its fate.
    fn evaluate(&mut self, root: u32) -> R<()> {
        let mut open: Vec<u32> = Vec::new();
        let r = self.evaluate_graph(root, &mut open);
        if let Err(Ex::Throw(e)) = r {
            for m in open {
                let r = &mut self.modules.records[m as usize];
                r.state = State::Evaluated;
                r.error = Some(e);
            }
        }
        r
    }

    fn evaluate_graph(&mut self, root: u32, open: &mut Vec<u32>) -> R<()> {
        let mut index = 0;
        let mut stack: Vec<(u32, u32)> = Vec::new();
        let mut enter = Some(root);
        loop {
            if let Some(m) = enter.take() {
                let below = stack.last().map(|(p, _)| *p as usize);
                let r = &mut self.modules.records[m as usize];
                match r.state {
                    State::Evaluated => {
                        if let Some(e) = r.error {
                            return Err(Ex::Throw(e));
                        }
                    }
                    State::Evaluating => {
                        let place = r.index;
                        let p = &mut self.modules.records[below.expect("an importer")];
                        p.low = p.low.min(place);
                    }
                    State::Linked => {
                        (r.state, r.index, r.low) = (State::Evaluating, index, index);
                        index += 1;
                        open.push(m);
                        stack.push((m, 0));
                    }
                    State::Unlinked => unreachable!("the graph is linked"),
                }
            }
            let Some((m, next)) = stack.last_mut() else {
                return Ok(());
            };
            let (m, i) = (*m, *next);
            *next += 1;
            self.heap.budget.charge(1)?;
            if (i as usize) < self.module_at(m).requests.len() {
                enter = Some(self.requested(m, i));
                continue;
            }
            self.run_body(m)?;
            let (index, low) = (self.module_at(m).index, self.module_at(m).low);
            if index == low {
                while let Some(x) = open.pop() {
                    self.modules.records[x as usize].state = State::Evaluated;
                    if x == m {
                        break;
                    }
                }
            }
            stack.pop();
            if let Some((p, _)) = stack.last() {
                let p = &mut self.modules.records[*p as usize];
                p.low = p.low.min(low);
            }
        }
    }

    /// Run the code of a module.
    fn run_body(&mut self, m: u32) -> R<()> {
        if self.module_at(m).code.has_await {
            return Err(Ex::Unsupported("await at the top level of a module"));
        }
        let env = self.module_env(m);
        let body = self.make_closure(self.module_at(m).first, Some(env))?;
        self.call_value(body, Value::Undefined, &[])?;
        Ok(())
    }

    /// `Op::GetImport`: the variable behind an imported name. `None` while it is uninitialized.
    pub(super) fn import_value(&self, env: Handle<Obj>, slot: usize) -> Option<Value> {
        let v = match self.heap.env_get(env, slot) {
            Value::Object(o) => match self.heap.class(o) {
                Class::ModRef { env, slot } => self.heap.env_get(*env, *slot as usize),
                _ => Value::Object(o),
            },
            v => v,
        };
        (!v.is_empty()).then_some(v)
    }
}

fn specifier_is_relative(s: &Chars) -> bool {
    let at = |i: usize, c: char| i < s.len() && s.unit(i) == c as u16;
    at(0, '.') && (at(1, '/') || (at(1, '.') && at(2, '/')))
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn relative_names_are_joined_to_the_importers_directory() {
        for (from, specifier, key) in [
            ("main.js", "./a.js", Some("a.js")),
            ("lib/main.js", "./a.js", Some("lib/a.js")),
            ("lib/main.js", "../a.js", Some("a.js")),
            ("lib/x/main.js", "../../a.js", Some("a.js")),
            ("lib/main.js", "./x/../y/./a.js", Some("lib/y/a.js")),
            ("lib/main.js", "../../a.js", None),
            ("main.js", "../a.js", None),
            ("/abs/main.js", "../a.js", Some("/a.js")),
            ("/abs/main.js", "../../a.js", None),
            ("./main.js", "./a.js", Some("./a.js")),
            ("./main.js", "../a.js", None),
            ("lib/main.js", "a.js", Some("a.js")),
            ("lib/main.js", ".a.js", Some(".a.js")),
            ("lib/main.js", "/a.js", Some("/a.js")),
            ("lib/main.js", "./A%2e.js", Some("lib/A%2e.js")),
            ("lib/main.js", "", Some("")),
        ] {
            assert_eq!(join(from, specifier).as_deref(), key, "{specifier} from {from}");
        }
    }
}
