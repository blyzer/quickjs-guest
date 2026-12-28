//! ES modules: the host's map of sources, and the specification's loading, linking and evaluation over
//! it. The design is described in `docs/engine-plan.md`.
//!
//! Modules are plain records in a table, addressed by number, and every walk over their graph keeps its
//! own stack: a chain of imports is as long as the host's map allows, not as the native stack is deep.
//! Loading and linking a graph makes room for what it takes, so it can collect: what is kept of a module is
//! in its record or in `by_key`, which are roots. Its code stays for good (`Units::kept`), and with it its names.

use super::compile::module::{compile_module, Export, ModuleCode};
use super::desc::Desc;
use super::object::KeyKind;
use super::props::{OwnProp, KEY_BYTES};
use super::string::well_formed;
use super::text::Piece;
use super::units::Unit;
use super::{Ex, Key, Outcome, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::Budget;
use crate::chars::{Chars, DetMap, DetSet};
use crate::shape::PropFlags;
use crate::value::{exact, list, Class, Obj, Value, OBJ_BASE, SLOT_BYTES, STR_BASE};
use std::rc::Rc;

/// How many modules a machine can be given, and how large the source of one may be.
pub const MAX_MODULES: usize = 1000;
pub const MAX_MODULE_BYTES: usize = 1 << 20;

/// What an entry of the map holds. An import must ask for JSON with `with { type: "json" }`, and for
/// JavaScript without: whoever writes a data file cannot have it run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModuleKind {
    #[default]
    JavaScript,
    Json,
}

/// A module the host lets scripts import.
#[derive(Clone, Debug, Default)]
pub struct ModuleEntry {
    /// Its name: any text, with `/` between the parts a relative import walks over.
    pub key: String,
    pub source: String,
    pub kind: ModuleKind,
    /// What the module sees as `import.meta.url`. Nothing by default.
    pub url: Option<String>,
}

/// The modules of a machine. Nothing else can ever be imported.
#[derive(Clone, Debug)]
pub struct ModuleConfig {
    pub entries: Vec<ModuleEntry>,
    /// Other names for keys: `("lodash", "npm/lodash/index.js")`.
    pub aliases: Vec<(String, String)>,
    /// Whether `import()` works. If not, only what the first module needs can ever run, and an `import()` from
    /// before whose module has not started is rejected as well. Once a machine was given `false`, it stays so.
    pub dynamic_import: bool,
    /// The key that scripts count as having: a relative `import()` in one starts from there. `None` leaves
    /// it as it is, which is the empty text at first.
    pub script_key: Option<String>,
}

impl Default for ModuleConfig {
    fn default() -> ModuleConfig {
        ModuleConfig {
            entries: Vec::new(),
            aliases: Vec::new(),
            dynamic_import: true,
            script_key: None,
        }
    }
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
const RECORD_BYTES: u64 = 768;
const NAME_BYTES: u64 = 48;
/// The tables of a namespace themselves.
const NAMES_BYTES: u64 = 160;
/// What `ResolveExport` keeps for each name it looked for in a module, and how many it counts at once.
const WALK_BYTES: u64 = 96;
const WALK_TURN: usize = 64;

/// What the copies of a text take for each of its characters while a specifier is resolved or an error's
/// message is put together: up to three bytes in each copy, and room to grow.
const COPIES_BYTES: u64 = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Unlinked,
    Linked,
    /// On the stack of `evaluate`.
    Evaluating,
    /// Waiting for its own `await` or for another module.
    Waiting,
    Evaluated,
}

/// A module that was loaded.
pub(crate) struct Record {
    key: Rc<str>,
    pub(super) state: State,
    pub(super) code: Rc<ModuleCode>,
    /// The code of its text, whose first is the body. A JSON module has none.
    unit: Option<Handle<Unit>>,
    /// The value of a JSON module.
    json: Value,
    pub(super) url: Option<Rc<str>>,
    /// The module each request names, once it was loaded.
    requests: Vec<Option<u32>>,
    /// Every module it needs is loaded, and all that those need.
    complete: bool,
    env: Option<Handle<Obj>>,
    namespace: Option<Handle<Obj>>,
    names: Option<Rc<Names>>,
    /// What evaluating it threw: every later import throws the same value.
    pub(super) error: Option<Value>,
    /// A run was stopped before the module was done: it will never be, and those who wait are still to be told.
    cut_off: bool,
    pub(super) meta: Option<Handle<Obj>>,
    /// Its place in the evaluation under way, and the earliest place it leads back to.
    index: u32,
    low: u32,
    /// The first module of its cycle, once that is known.
    pub(super) cycle_root: Option<u32>,
    /// The promise of its evaluation, if it was asked for.
    pub(super) done: Option<Handle<Obj>>,
    /// Its place among the modules that wait, from when it starts to wait until it is done.
    pub(super) order: Option<u64>,
    /// How many modules it waits for, and the modules that wait for it.
    pub(super) pending: u32,
    pub(super) waiting: Vec<u32>,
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
pub(crate) struct Modules {
    sources: DetMap<Rc<str>, Source>,
    aliases: DetMap<String, Rc<str>>,
    /// Whether `import()` is allowed.
    pub(super) dynamic: bool,
    script_key: Rc<str>,
    /// How many modules have begun to wait.
    waited: u64,
    /// What `import()` gave out, where the job that would have settled it was stopped itself.
    left: Vec<Handle<Obj>>,
    /// Whether any record has `cut_off` set, or something is `left`.
    any_cut_off: bool,
    pub(super) records: Vec<Record>,
    by_key: DetMap<Rc<str>, Result<u32, Value>>,
}

struct Source {
    text: Rc<str>,
    kind: ModuleKind,
    url: Option<Rc<str>>,
}

impl Default for Modules {
    fn default() -> Modules {
        Modules {
            sources: DetMap::default(),
            aliases: DetMap::default(),
            dynamic: true,
            script_key: Rc::from(""),
            waited: 0,
            left: Vec::new(),
            any_cut_off: false,
            records: Vec::new(),
            by_key: DetMap::default(),
        }
    }
}

impl Modules {
    /// What the modules that were loaded count outside the heap.
    pub(super) fn lasting_bytes(&self) -> u64 {
        let of_names = |n: &Rc<Names>| NAMES_BYTES + n.list.len() as u64 * NAME_BYTES;
        let of = |r: &Record| RECORD_BYTES + r.key.len() as u64 + r.code.bytes() + r.names.as_ref().map_or(0, of_names);
        self.records.iter().map(of).sum()
    }

    pub(super) fn any_cut_off(&self) -> bool {
        self.any_cut_off
    }

    /// What `Vm::fail_cut_off` does, for `Vm::recover`: give the modules that were cut off the error `e`, up to the next
    /// one whose promise is waited for, which is the caller's to reject.
    pub(super) fn next_cut_off(&mut self, e: Value) -> Option<Handle<Obj>> {
        if !self.any_cut_off {
            return None;
        }
        for r in self.records.iter_mut().filter(|r| r.cut_off) {
            r.error.get_or_insert(e);
            r.cut_off = false;
            if r.done.is_some() {
                return r.done;
            }
        }
        let left = self.left.pop();
        self.any_cut_off = left.is_some();
        left
    }

    /// The job that would have settled `p`, the promise of an `import()`, was stopped.
    pub(super) fn leave_import(&mut self, p: Handle<Obj>) {
        self.left.push(p);
        self.any_cut_off = true;
    }

    /// What the collector must keep: the scopes, namespaces and errors.
    pub(super) fn roots(&self, out: &mut Vec<Value>) {
        out.extend(self.left.iter().map(|&p| Value::Object(p)));
        for r in &self.records {
            let objects = [r.env, r.namespace, r.meta, r.done];
            out.extend(objects.into_iter().flatten().map(Value::Object));
            out.extend(r.error);
            out.push(r.json);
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
    // The parts so far, joined. `any` tells no part from a single empty one.
    let mut out = String::with_capacity(from.len() + specifier.len() + 1);
    let mut any = false;
    if let Some((directory, _)) = from.rsplit_once('/') {
        out.push_str(directory);
        any = true;
    }
    for part in specifier.split('/') {
        match part {
            "." => {}
            ".." => {
                let slash = out.rfind('/');
                let last = &out[slash.map_or(0, |i| i + 1)..];
                if !any || matches!(last, "" | "." | "..") {
                    return None;
                }
                any = slash.is_some();
                out.truncate(slash.unwrap_or(0));
            }
            p => {
                if any {
                    out.push('/');
                }
                out.push_str(p);
                any = true;
            }
        }
    }
    Some(out)
}

impl Vm {
    // ---- the host's side ------------------------------------------------------------------------

    /// Give the machine modules and aliases, on top of those it has. A key may be given again until the module
    /// was used.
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
            let source = Source {
                text: e.source.into(),
                kind: e.kind,
                url: e.url.map(Rc::from),
            };
            self.modules.sources.insert(e.key.into(), source);
        }
        for (name, key) in config.aliases {
            self.modules.aliases.insert(name, key.into());
        }
        self.modules.dynamic &= config.dynamic_import;
        if let Some(key) = config.script_key {
            self.modules.script_key = key.into();
        }
        Ok(())
    }

    /// Run the module `key` and the modules it needs, and then the jobs they queued.
    pub fn run_module(&mut self, key: &str) -> Outcome {
        let key: Rc<str> = key.into();
        // What an earlier run left is out of the way.
        self.make_room(RECORD_BYTES);
        let ready = self.fail_cut_off().and_then(|()| self.load_key(&key)).and_then(|m| {
            self.load_graph(m)?;
            self.link(m)?;
            Ok(m)
        });
        let m = match ready {
            Ok(m) => m,
            Err(e) => {
                // Nothing has run, so what stopped it stops nothing else, and a SyntaxError is one of the
                // source: as in a script.
                if let Some(stopped) = Vm::stopped(&e) {
                    return stopped;
                }
                return match self.finish_run(Err(e)) {
                    Outcome::Error { name, message } if name == "SyntaxError" => Outcome::SyntaxError { message },
                    other => other,
                };
            }
        };
        // The promise is the record's, so it stays while the jobs run.
        let done = self.evaluate(m).and_then(|p| {
            self.run_jobs()?;
            Ok(p)
        });
        let result = match done.map(|p| self.heap.class(p)) {
            Ok(Class::Promise(p)) if p.state == 0 => return Outcome::Pending,
            Ok(Class::Promise(p)) if p.state == 2 => Err(Ex::Throw(p.result)),
            Ok(_) => Ok(String::new()),
            Err(e) => Err(e),
        };
        self.finish_run(result)
    }

    // ---- loading --------------------------------------------------------------------------------

    /// The key a specifier stands for, if it names a module of the map.
    fn resolve_specifier(&mut self, from: &str, specifier: &Chars) -> R<Option<Rc<str>>> {
        // It is converted, split, joined and hashed.
        let units = specifier.len() as u64 + from.len() as u64;
        self.heap.budget.charge(1 + Budget::read_fuel(units))?;
        self.make_room(COPIES_BYTES * units);
        self.heap.budget.check_fits(COPIES_BYTES * units)?;
        // No key has a lone surrogate in it.
        if !well_formed(specifier) {
            return Ok(None);
        }
        let Some(key) = join(from, &specifier.to_rust_string()) else {
            return Ok(None);
        };
        let key = match self.modules.aliases.get(&key) {
            Some(k) if !specifier_is_relative(specifier) => k.clone(),
            _ => Rc::from(key),
        };
        Ok(self.modules.sources.contains_key(&key).then_some(key))
    }

    /// Pay for the message of an error that quotes `units` characters of the program's text, before they
    /// are copied into it.
    pub(super) fn pay_for_message(&mut self, units: usize) -> R<()> {
        self.heap.budget.charge(Budget::read_fuel(units as u64))?;
        self.make_room(COPIES_BYTES * units as u64);
        Ok(self.heap.budget.check_fits(COPIES_BYTES * units as u64)?)
    }

    /// The message about an import attribute that is not `type`.
    pub(super) fn unknown_attribute(&mut self, name: &Chars) -> R<String> {
        self.pay_for_message(name.len())?;
        let name = name.to_rust_string();
        Ok(format!("Import attribute '{name}' is not supported"))
    }

    /// The module of the entry `key`, for the host.
    fn load_key(&mut self, key: &Rc<str>) -> R<u32> {
        match self.modules.sources.contains_key(key) {
            true => self.load_module(key),
            false => Err(self.type_error(&format!("Cannot find module '{key}'"))),
        }
    }

    /// The module that `specifier` names in the module `from`, or in a script. `kind` is the `type` the
    /// import asks for.
    pub(super) fn load_specifier(&mut self, from: Option<u32>, specifier: &Chars, kind: Option<&Chars>) -> R<u32> {
        let from = match from {
            Some(m) => self.module_at(m).key.clone(),
            None => self.modules.script_key.clone(),
        };
        let kind = match kind {
            None => ModuleKind::JavaScript,
            Some(k) if is(k, "json") => ModuleKind::Json,
            Some(k) => {
                self.pay_for_message(k.len())?;
                let k = k.to_rust_string();
                return Err(self.type_error(&format!("Import type '{k}' is not supported")));
            }
        };
        let key = self.resolve_specifier(&from, specifier)?;
        let problem = match key {
            Some(key) if self.modules.sources[&key].kind == kind => return self.load_module(&key),
            Some(_) if kind == ModuleKind::Json => Some("is not JSON"),
            Some(_) => Some("needs the import attribute type: 'json'"),
            None => None,
        };
        self.pay_for_message(specifier.len())?;
        let s = specifier.to_rust_string();
        Err(self.type_error(&match problem {
            Some(problem) => format!("Module '{s}' {problem}"),
            None => format!("Cannot find module '{s}'"),
        }))
    }

    /// The record of `key`, parsed and compiled the first time. A source with a SyntaxError gives the same
    /// error every time. Any other error is not the source's: whoever imports it with little native stack
    /// left gets a RangeError, and the next one the module.
    fn load_module(&mut self, key: &Rc<str>) -> R<u32> {
        if let Some(r) = self.modules.by_key.get(key) {
            return r.map_err(Ex::Throw);
        }
        let r = self.compile_key(key);
        match r {
            Ok(m) => {
                self.modules.by_key.insert(key.clone(), Ok(m));
            }
            Err(Ex::Throw(e)) if self.is_syntax_error(e) => {
                self.modules.by_key.insert(key.clone(), Err(e));
            }
            Err(_) => {}
        }
        r
    }

    /// Whether an error the engine has just made is a SyntaxError.
    fn is_syntax_error(&self, e: Value) -> bool {
        matches!(e, Value::Object(o) if self.heap.proto_of(o) == Some(self.realm.syntax_error_proto))
    }

    fn compile_key(&mut self, key: &Rc<str>) -> R<u32> {
        let Source { text, kind, url } = &self.modules.sources[key];
        let (text, kind, url) = (text.clone(), *kind, url.clone());
        if kind == ModuleKind::Json {
            self.make_room(STR_BASE + 2 * text.len() as u64);
            let text = self.new_str(&text)?;
            // The value keeps its names alive from here on, and `json` the value.
            let atoms = self.key_mark();
            let value = self.json_of(text);
            self.unroot_atoms(atoms);
            let json = value?;
            let default = self.heap.intern_permanent("default")?;
            let code = ModuleCode {
                slots: 1,
                exports: [(default, Export::Slot(0))].into_iter().collect(),
                export_names: vec![default],
                default: Some(default),
                ..ModuleCode::default()
            };
            self.add_record(key, url, code, json, None)
        } else {
            let source = self.source_text(&[Piece::Text(&text)])?;
            let what = "a construct in a module";
            let (compiled, code) = self.compile_parsed(source, crate::syntax::parse_module, what, compile_module)?;
            let m = self.modules.records.len() as u32;
            self.with_loaded(compiled, Some(m), None, |vm, unit| {
                vm.add_record(key, url, code, Value::Undefined, Some(unit))
            })
        }
    }

    /// Add a module. Its code stays from now on.
    fn add_record(
        &mut self,
        key: &Rc<str>,
        url: Option<Rc<str>>,
        code: ModuleCode,
        json: Value,
        unit: Option<Handle<Unit>>,
    ) -> R<u32> {
        let bytes = RECORD_BYTES + key.len() as u64 + code.bytes();
        self.room_beside(json, bytes);
        self.heap.reserve_external(bytes)?;
        self.heap.units.kept.extend(unit);
        self.modules.records.push(Record {
            key: key.clone(),
            state: State::Unlinked,
            requests: vec![None; code.requests.len()],
            complete: code.requests.is_empty(),
            code: Rc::new(code),
            unit,
            json,
            url,
            env: None,
            namespace: None,
            names: None,
            error: None,
            cut_off: false,
            meta: None,
            index: 0,
            low: 0,
            cycle_root: None,
            done: None,
            order: None,
            pending: 0,
            waiting: Vec::new(),
        });
        Ok(self.modules.records.len() as u32 - 1)
    }

    /// Load everything the module `root` needs, depth first in the order of the requests, so the error is
    /// always that of the same module.
    pub(super) fn load_graph(&mut self, root: u32) -> R<()> {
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
        Ok(())
    }

    /// The module that request `i` of `m` names.
    fn load_request(&mut self, m: u32, i: usize) -> R<u32> {
        if let Some(dep) = self.module_at(m).requests[i] {
            return Ok(dep);
        }
        let code = self.module_at(m).code.clone();
        let request = &code.requests[i];
        if let Some((k, _)) = request.attributes.iter().find(|(k, _)| !is(k, "type")) {
            let message = self.unknown_attribute(k)?;
            return Err(self.syntax_error(&message));
        }
        let kind = request.attributes.first().map(|(_, v)| v);
        let dep = self.load_specifier(Some(m), &request.specifier, kind)?;
        self.modules.records[m as usize].requests[i] = Some(dep);
        Ok(dep)
    }

    #[inline]
    pub(super) fn module_at(&self, m: u32) -> &Record {
        &self.modules.records[m as usize]
    }

    /// The module that request `i` of `m`, whose graph is loaded, names.
    fn requested(&self, m: u32, i: u32) -> u32 {
        self.module_at(m).requests[i as usize].expect("the graph is loaded")
    }

    // ---- linking --------------------------------------------------------------------------------

    /// Link the module `root` and everything it needs: find the variable behind every import, make the
    /// scopes, and fill in the functions. An error leaves every module as it was.
    pub(super) fn link(&mut self, root: u32) -> R<()> {
        let order = self.unlinked(root)?;
        let mut imports: Vec<(u32, u16, Target)> = Vec::new();
        for &m in &order {
            let code = self.module_at(m).code.clone();
            // A module that cannot be linked is gone through again by every `import()` of it.
            let entries = code.export_names.len() + code.imports.len();
            self.heap.budget.charge(entries as u64 / 4)?;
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
            self.make_room(OBJ_BASE + exact(slots as usize, SLOT_BYTES));
            let env = self.heap.new_env(None, slots as usize)?;
            self.modules.records[m as usize].env = Some(env);
        }
        for (i, (m, slot, target)) in imports.into_iter().enumerate() {
            self.room_each(i, OBJ_BASE);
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
            let (code, unit, env) = (
                self.module_at(m).code.clone(),
                self.module_at(m).unit,
                self.module_env(m),
            );
            for &slot in &code.vars {
                self.heap.env_set(env, slot as usize, Value::Undefined);
            }
            match unit {
                None => self.heap.env_set(env, 0, self.module_at(m).json),
                Some(unit) => {
                    for (i, &(slot, idx)) in code.functions.iter().enumerate() {
                        self.heap.budget.charge(1)?;
                        self.room_each(i, 2 * (OBJ_BASE + list(1, SLOT_BYTES)));
                        let f = self.make_closure(self.heap.units.place(unit, idx), Some(env))?;
                        self.heap.env_set(env, slot as usize, f);
                    }
                }
            }
        }
        // Only now, as a limit can end the run at any step before: whoever tries again starts over, with new
        // scopes for all of them.
        for &m in &order {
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
        let specifier = self.module_at(m).code.requests[request as usize].specifier.clone();
        self.pay_for_message(specifier.len() + self.heap.atom_chars(name).len())?;
        let specifier = specifier.to_rust_string();
        let name = self.atom_text(name);
        Err(self.syntax_error(&format!("The requested module '{specifier}' {problem} '{name}'")))
    }

    /// `ResolveExport`. The walk can meet every name of the graph in every module, which is much more than the
    /// modules themselves count for, so what it keeps is counted while it runs.
    fn resolve_export(&mut self, module: u32, name: Atom) -> R<Resolved> {
        let mut held = 0;
        let r = self.walk_exports(module, name, &mut held);
        self.heap.budget.release_external(held);
        r
    }

    /// The frames are the modules whose `export *` are being tried.
    fn walk_exports(&mut self, module: u32, name: Atom, held: &mut u64) -> R<Resolved> {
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
                if seen.len().is_multiple_of(WALK_TURN) {
                    let bytes = WALK_TURN as u64 * WALK_BYTES;
                    self.make_room(bytes);
                    self.heap.reserve_external(bytes)?;
                    *held += bytes;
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
    pub(super) fn namespace(&mut self, m: u32) -> R<Handle<Obj>> {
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
        // Sorting looks at every name about `rounds` times, and may read all of it each time.
        let n = list.len() as u64;
        let rounds = u64::from(64 - n.leading_zeros());
        self.heap.budget.charge(n * rounds / 8)?;
        let atoms = &self.heap.atoms;
        let units: u64 = list.iter().map(|(a, _)| atoms.chars(*a).len() as u64).sum();
        self.heap
            .budget
            .charge(Budget::copy_fuel(units.saturating_mul(rounds)))?;
        list.sort_by(|(a, _), (b, _)| atoms.chars(*a).cmp_units(atoms.chars(*b)));
        self.make_room(NAMES_BYTES + n * NAME_BYTES);
        self.heap.reserve_external(NAMES_BYTES + n * NAME_BYTES)?;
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
            if let Key::Atom(a) = key {
                self.pay_for_message(self.heap.atom_chars(a).len())?;
            }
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

    /// `Vm::own_keys_of` for a namespace: the exports by name, whether that spells an index or not, and then the
    /// symbols. The names of exports are those of loaded modules, whose code stays.
    pub(super) fn ns_own_keys(&mut self, h: Handle<Obj>, m: u32, kind: KeyKind) -> R<Vec<(Key, bool)>> {
        let symbols = self.heap.list_keys(h, false, !matches!(kind, KeyKind::Strings))?.named;
        let exports = match kind {
            KeyKind::Symbols => 0,
            _ => self.names_of(m).list.len(),
        };
        let bytes = KEY_BYTES * (exports + symbols.len()) as u64;
        self.room_beside(Value::Object(h), 2 * bytes);
        self.heap.budget.check_fits(2 * bytes)?;
        let mut keys: Vec<(Key, bool)> = Vec::with_capacity(exports + symbols.len());
        if exports > 0 {
            keys.extend(self.ns_keys(m)?.into_iter().map(|k| (k, true)));
        }
        keys.extend(symbols.into_iter().map(|(a, e)| (Key::Atom(a), e)));
        self.keep_listed(exports, &keys)?;
        Ok(keys)
    }

    // ---- evaluation -----------------------------------------------------------------------------

    /// Run the linked module `root` after every module it needs, and give the promise that says when it is
    /// done: `Evaluate`.
    pub(super) fn evaluate(&mut self, root: u32) -> R<Handle<Obj>> {
        let root = self.module_at(root).cycle_root.unwrap_or(root);
        if let Some(p) = self.module_at(root).done {
            return Ok(p);
        }
        let promise = self.new_promise()?;
        self.modules.records[root as usize].done = Some(promise);
        let mut open: Vec<u32> = Vec::new();
        let r = self.evaluate_graph(root, &mut open);
        // A limit leaves them as they are, for `cut_off_modules`.
        if let Err(Ex::Throw(e)) = r {
            for m in open {
                let r = &mut self.modules.records[m as usize];
                (r.state, r.order, r.error) = (State::Evaluated, None, Some(e));
            }
        }
        match r {
            Ok(()) if self.module_at(root).state == State::Evaluated => self.settle(promise, 1, Value::Undefined)?,
            Ok(()) => {}
            Err(Ex::Throw(e)) => self.settle(promise, 2, e)?,
            Err(e) => return Err(e),
        }
        Ok(promise)
    }

    /// A limit, or something the engine does not support, has stopped the run. That can be anywhere in the
    /// evaluation of a module, or in a job that would have gone on with one. So no module that has begun and
    /// is not done yet will ever be, even if the host goes on with the machine.
    pub(super) fn cut_off_modules(&mut self) {
        for r in &mut self.modules.records {
            if matches!(r.state, State::Evaluating | State::Waiting) {
                (r.state, r.order, r.cut_off) = (State::Evaluated, None, true);
                self.modules.any_cut_off = true;
            }
        }
    }

    /// Give the modules that were cut off the error that every import of them throws from now on, and tell those
    /// who wait for one. Before any script goes on, so that none meets a module in between. If a limit ends this
    /// too, the next run goes on with it.
    #[inline]
    pub(super) fn fail_cut_off(&mut self) -> R<()> {
        match self.modules.any_cut_off {
            true => self.fail_cut_off_now(),
            false => Ok(()),
        }
    }

    #[cold]
    #[inline(never)]
    fn fail_cut_off_now(&mut self) -> R<()> {
        // What the stopped run left is out of the way.
        self.make_room(RECORD_BYTES);
        let e = match self.range_error("A module was stopped before it was done") {
            Ex::Throw(e) => e,
            trap => return Err(trap),
        };
        // From here on the records keep the error.
        for r in self.modules.records.iter_mut().filter(|r| r.cut_off) {
            r.error.get_or_insert(e);
        }
        for m in 0..self.modules.records.len() {
            let Record {
                cut_off: true,
                done,
                error: Some(e),
                ..
            } = self.modules.records[m]
            else {
                continue;
            };
            self.heap.budget.charge(1)?;
            if let Some(p) = done {
                self.settle(p, 2, e)?;
            }
            self.modules.records[m].cut_off = false;
        }
        self.with_root(e, |vm| {
            while let Some(&p) = vm.modules.left.last() {
                vm.settle(p, 2, e)?;
                vm.modules.left.pop();
            }
            Ok(())
        })?;
        self.modules.any_cut_off = false;
        Ok(())
    }

    /// `InnerModuleEvaluation`. The members of a cycle stay on `open` until the first of them is done, and
    /// share its fate.
    fn evaluate_graph(&mut self, root: u32, open: &mut Vec<u32>) -> R<()> {
        let mut index = 0;
        let mut stack: Vec<(u32, u32)> = Vec::new();
        // The module to go into, or to look at once more now that it is done.
        let mut next = Some(root);
        loop {
            if let Some(m) = next.take() {
                let r = &mut self.modules.records[m as usize];
                if r.state == State::Linked {
                    (r.state, r.index, r.low) = (State::Evaluating, index, index);
                    index += 1;
                    open.push(m);
                    stack.push((m, 0));
                } else {
                    self.after_request(stack.last().map(|(p, _)| *p), m)?;
                }
            }
            let Some((m, i)) = stack.last_mut() else {
                return Ok(());
            };
            let (m, request) = (*m, *i);
            *i += 1;
            self.heap.budget.charge(1)?;
            if (request as usize) < self.module_at(m).requests.len() {
                next = Some(self.requested(m, request));
                continue;
            }
            let has_await = self.module_at(m).code.has_await;
            if self.module_at(m).pending > 0 || has_await {
                self.modules.waited += 1;
                self.modules.records[m as usize].order = Some(self.modules.waited);
                if self.module_at(m).pending == 0 {
                    self.start_body(m)?;
                }
            } else {
                self.run_body(m)?;
            }
            if self.module_at(m).index == self.module_at(m).low {
                while let Some(x) = open.pop() {
                    let r = &mut self.modules.records[x as usize];
                    r.cycle_root = Some(m);
                    r.state = match r.order {
                        Some(_) => State::Waiting,
                        None => State::Evaluated,
                    };
                    if x == m {
                        break;
                    }
                }
            }
            stack.pop();
            next = stack.last().map(|_| m);
        }
    }

    /// The module `m`, which `by` asked for, has been gone through, now or before.
    fn after_request(&mut self, by: Option<u32>, m: u32) -> R<()> {
        let Record { state, low, error, .. } = *self.module_at(m);
        let m = match state {
            State::Evaluating => m,
            _ => self.module_at(m).cycle_root.unwrap_or(m),
        };
        if let Some(e) = error.or(self.module_at(m).error) {
            return Err(Ex::Throw(e));
        }
        let Some(by) = by else { return Ok(()) };
        let waits = self.module_at(m).order.is_some();
        let r = &mut self.modules.records[by as usize];
        if state == State::Evaluating {
            r.low = r.low.min(low);
        }
        if waits {
            r.pending += 1;
            self.modules.records[m as usize].waiting.push(by);
        }
        Ok(())
    }

    /// Run the code of a module. One with `await` gives a promise.
    pub(super) fn run_body(&mut self, m: u32) -> R<Value> {
        let Some(unit) = self.module_at(m).unit else {
            return Ok(Value::Undefined);
        };
        let body = self.make_closure(self.heap.units.place(unit, 0), Some(self.module_env(m)))?;
        self.call_value(body, Value::Undefined, &[])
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

/// Whether `c` is the text `s`.
pub(super) fn is(c: &Chars, s: &str) -> bool {
    *c == Chars::from_text(s)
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
            ("lib/main.js", ".//a.js", Some("lib//a.js")),
            ("lib/main.js", ".//../a.js", None),
            ("lib/main.js", "./", Some("lib/")),
            ("lib/main.js", "./x/..", Some("lib")),
            ("main.js", "./x/..", Some("")),
            ("main.js", "./x/../a.js", Some("a.js")),
            ("main.js", ".//a.js", Some("/a.js")),
            ("/main.js", "./x/../a.js", Some("/a.js")),
            ("/main.js", "../a.js", None),
        ] {
            assert_eq!(join(from, specifier).as_deref(), key, "{specifier} from {from}");
        }
    }
}
