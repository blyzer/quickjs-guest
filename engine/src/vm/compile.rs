//! AST to bytecode. Locals get frame slots at compile time; a variable that an
//! inner function references lives in a heap scope instead (see `free`). The
//! compiler also does the early errors that need scopes, such as redeclaration.

use super::code::*;
use super::free::*;
use super::{CODE_BASE_BYTES, CODE_OP_BYTES, FIN_ACTION_BYTES, FIN_TABLE_BYTES};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::{Meter, Trap};
use crate::chars::Chars;
use crate::chars::DetMap;
use crate::heap::Heap;
use crate::num::number_to_string;
use crate::stack;
use crate::syntax::ast::*;
use crate::value::ARG_UNMAPPED;
use dispose::Disposal;
use eval::{BlockFnVar, Found, GlobalDecls, Holder, ADDED, ATOM_ITEM_BYTES, BLOCK_FN_BYTES, WITH};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

#[path = "compile_dispose.rs"]
mod dispose;
#[path = "compile_eval.rs"]
pub mod eval;
#[path = "compile_module.rs"]
pub mod module;

#[derive(Debug)]
pub enum CompileError {
    Unsupported(String),
    Syntax(String),
    Trap(Trap),
}

impl From<Trap> for CompileError {
    fn from(t: Trap) -> Self {
        CompileError::Trap(t)
    }
}

type CR<T> = Result<T, CompileError>;

fn unsupported<T>(what: &str) -> CR<T> {
    Err(CompileError::Unsupported(what.to_string()))
}

fn syntax<T>(msg: String) -> CR<T> {
    Err(CompileError::Syntax(msg))
}

fn names_of(decls: &[(Name, BKind)]) -> impl Iterator<Item = &Name> {
    decls.iter().map(|(n, _)| n)
}

fn already_declared<T>(name: &Name) -> CR<T> {
    syntax(format!("Identifier '{name}' has already been declared"))
}

/// The binding of a `let`, `const` or class.
fn lexical_kind(k: VarKind) -> BKind {
    match k {
        VarKind::Const | VarKind::Using | VarKind::AwaitUsing => BKind::Const,
        _ => BKind::Let,
    }
}

/// Most captured variables in one scope (an operand is a u16).
const MAX_ENV: usize = 60_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BKind {
    Var,
    Let,
    Const,
    /// A function declaration's binding.
    Func,
    /// A function expression's own name: read-only, and silently so in sloppy code.
    FnName,
    /// An imported name: read-only, and its slot says where the variable is (`Op::GetImport`).
    Import,
}

#[derive(Clone, Copy, Debug)]
enum Loc {
    Local(u32),
    Env(u16),
}

#[derive(Clone, Copy, Debug)]
struct Binding {
    loc: Loc,
    kind: BKind,
    /// The scope that declares it, counted from 1 among all the open ones, and its place in that scope's
    /// list.
    scope: u32,
    at: u32,
    /// Equal to the scope's `epoch` when the variable is a `let` or `const` in a frame slot that is
    /// certainly initialized wherever the code compiled from here on runs, so an access needs no
    /// check. Set when the declaration has been compiled: code that follows it in the same scope can
    /// only be reached through it. Two things break that. Another function can run at any time, but
    /// then the variable is in a heap scope, where accesses are always checked. And a `switch` jumps
    /// past the declarations of earlier cases, so each case starts a new epoch.
    ready: u32,
}

/// A name declared in an open scope.
struct Declared {
    name: Name,
    loc: Loc,
    kind: BKind,
    /// What the name meant around the scope, which it means again afterwards.
    hidden: Option<Binding>,
}

struct Scope {
    names: Vec<Declared>,
    has_env: bool,
    /// How many of the scopes around this one have a heap scope.
    env_below: u32,
    /// See [`Binding::ready`]; starts at 1.
    epoch: u32,
    /// Slot counter to restore when the scope closes.
    base_slot: u32,
    /// The parameter of a `catch`: a `var` of eval code may have its name.
    catch: bool,
    /// The record of this scope for direct calls of `eval`, once there is one.
    record: Option<Rc<eval::EvalScope>>,
    /// Bytes the meter counts for it.
    held: u64,
}

enum Ctl {
    Loop {
        brk: Label,
        cont: Label,
        labels: Vec<Name>,
    },
    Switch {
        brk: Label,
    },
    Label {
        brk: Label,
        name: Name,
    },
    /// A `for await` loop's iterator and `next` sit on the stack.
    AsyncIter,
    /// An exception handler is active.
    Try,
    FinTry {
        table: u32,
        entry: Label,
    },
    /// Inside a `finally` block: the pending completion record is on the stack.
    FinBody,
    Scope {
        env: bool,
    },
    /// A stack value owned by a loop (a `for-in` iterator).
    Slot,
    /// A `for-of` loop's iterator and its `next` method (two stack values). Leaving the
    /// loop early closes the iterator.
    Iter,
    /// Inside an array pattern: its iterator and done flag are in these slots, and a handler is
    /// active. Only the `return` of a `yield` in the pattern can leave it, and closes the iterator.
    Pattern(u32, u32),
}

/// What the compiler's own data costs while it exists, in fixed bytes: a function being compiled, a
/// jump label, a string constant (with its place in the index, on top of twice its text), a name in a
/// table, and a declaration on its way into a scope.
const FUNC_BYTES: u64 = 512;
const LABEL_BYTES: u64 = 8;
const STR_BYTES: u64 = 112;
const ATOM_BYTES: u64 = 112;
const DECL_BYTES: u64 = 300;
/// Fuel for each instruction emitted: choosing it, patching its jumps, fusing it.
const OP_FUEL: u64 = 3;
/// How many meanings of a name, each in a scope around the last, a search passes for one fuel.
const PASSED_PER_FUEL: u64 = 8;
/// Fuel for what one `finally` does for one place that is jumped to.
const FIN_ACTION_FUEL: u64 = 2;
/// Fuel for each function: the walk for its free names, and its tables.
const FUNC_FUEL: u64 = 100;

/// A string constant as a key, ordered by its units: a script cannot make a search tree slow by
/// choosing its strings.
struct Text(Chars);

impl Ord for Text {
    fn cmp(&self, other: &Text) -> std::cmp::Ordering {
        self.0.cmp_units(&other.0)
    }
}

impl PartialOrd for Text {
    fn partial_cmp(&self, other: &Text) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Text) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Text {}

struct Func {
    ops: Vec<Op>,
    strs: Vec<Chars>,
    /// The first place of each text in `strs`.
    str_index: BTreeMap<Text, u32>,
    regexps: Vec<std::rc::Rc<crate::regexp::Program>>,
    labels: Vec<Option<u32>>,
    fin_tables: Vec<Vec<FinAction>>,
    /// The number of scopes open outside the function: its own come after them.
    first_scope: usize,
    ctl: Vec<Ctl>,
    next_slot: u32,
    max_slot: u32,
    strict: bool,
    is_program: bool,
    /// An arrow function: `this` comes from the function around it.
    arrow: bool,
    /// The index in `Compiler::stack` of the function whose `this`, `super` and `new.target` this
    /// one sees: its own, or for an arrow the innermost around it that is not one.
    home: usize,
    completion: Option<u32>,
    /// The slot of what the innermost scope with a `using` has to dispose.
    resources: u32,
    /// Compiling the value of a class field: eval code there may not use `arguments`.
    in_field: bool,
    /// The functions declared in its blocks that also set a variable outside, and which.
    block_fns: DetMap<*const Function, BlockFnVar>,
    /// What the function is to a class (see [`FnRole`]).
    role: FnRole,
    /// An arrow function inside reads `this` through the hidden variable `%this`.
    this_cell: bool,
    /// A derived constructor with a `super(...)` in an arrow function: `%this` (slot 0 of its scope)
    /// is the only `this` there is, since the arrow may bind it from any frame.
    super_cell: bool,
    /// An async generator: `yield` and `return` await their operand.
    async_gen: bool,
    /// A plain async function or a plain generator: every return finishes the body first
    /// (`Op::BodyDone`).
    body_done: bool,
}

/// What a function is to the class it belongs to, set by the class compiler just before it
/// compiles the function.
#[derive(Clone, Copy, Debug, Default)]
struct FnRole {
    /// Where `super.x` starts: 0 nowhere, 1 the class's prototype (instance members, the
    /// constructor), 2 the constructor itself (static members), 3 an object literal (its methods).
    home: u8,
    /// 0 for a plain function, 1 a base class's constructor, 2 a derived class's.
    class_kind: u8,
    /// The class has instance fields: the constructor runs `%init`.
    has_init: bool,
}

/// What an anonymous class is called: a name known now, or the computed key under it on the stack. The
/// class has its name before its static fields are evaluated.
#[derive(Clone, Copy)]
enum Hinted {
    Name(Option<Atom>),
    Key,
}

/// Where a name lives, from the current position.
enum Res {
    /// The flag: certainly initialized ([`Binding::ready`]).
    Local(u32, BKind, bool),
    Env(u16, u16, BKind),
    Global,
}

struct Compiler<'h> {
    heap: &'h mut Heap,
    /// Shared with the parser: see `Vm::compile_source`.
    meter: Meter,
    codes: Vec<Option<Code>>,
    stack: Vec<Func>,
    /// The open scopes of all those functions, the outermost first.
    scopes: Vec<Scope>,
    /// How many of them have a heap scope.
    env_depth: u32,
    /// What every name means here. One table for all the open scopes: a name is looked up once, however
    /// many there are, and what it meant further out is found from there (`bindings`).
    names: NameMap<Binding>,
    /// The variables `ADDED` and `WITH` of the open scopes, the innermost last. There are none where no
    /// direct call of `eval` and no `with` is around, and then no name has to be looked for among them.
    objects: Vec<Holder>,
    free: FreeCache,
    /// The atoms of the names met so far. (A map ordered by name: see `NameMap`.)
    atoms: NameMap<Atom>,
    /// The atoms of texts that are no `Name`, some of them twice.
    text_atoms: Vec<Atom>,
    depth: u32,
    /// The role of the next function compiled.
    role: FnRole,
    /// The label an optional chain being compiled jumps to when a `?.` finds undefined or null: the
    /// innermost chain is the last. (A chain is compiled whole, in one function.)
    opt_short: Vec<Label>,
    /// The number the next tagged template in the module gets.
    next_template: u32,
    /// The direct calls of `eval` compiled so far.
    evals: Vec<eval::EvalSite>,
}

/// Compile a script with no limits: for tools, and for text the host trusts.
pub fn compile_program(heap: &mut Heap, prog: &Program) -> CR<Module> {
    compile_program_metered(heap, prog, &Meter::unlimited())
}

/// Compile a script, charging `meter` for the work and for the memory held on the way.
pub fn compile_program_metered(heap: &mut Heap, prog: &Program, meter: &Meter) -> CR<Module> {
    Ok(compile_script(heap, prog, meter)?.0)
}

/// `compile_program_metered` for a script with declarations, which the machine checks first.
pub fn compile_script(heap: &mut Heap, prog: &Program, meter: &Meter) -> CR<(Module, GlobalDecls)> {
    let mut c = Compiler::new(heap, meter);
    let decls = c.program(prog)?;
    // Code that could not be paid for was left out.
    meter.check()?;
    Ok((c.module(), decls))
}

/// What an optional chain is compiled to.
#[derive(Clone, Copy)]
enum ChainKind {
    Value,
    Callee,
    Delete,
}

/// How a pattern stores what it matches.
#[derive(Clone, Copy)]
enum Bind {
    /// Initialize the bindings of a declaration.
    Decl(VarKind),
    /// Assign to existing bindings or member expressions.
    Assign,
}

/// What `prep_target` left on the stack for a member-expression target.
#[derive(Clone, Copy)]
enum Prepared {
    No,
    /// A name that eval code may have added: what `find_added` left in a slot.
    Name(Found),
    Member(Atom),
    Index,
    PrivIndex,
    /// `proto this key` of a `super` property.
    Super,
}

/// A property key of an object pattern.
#[derive(Clone, Copy)]
enum KeyRef {
    /// A plain name: its atom and, only if a rest element has to leave it out, its string constant.
    Name(Atom, u32),
    Str(u32),
    Num(f64),
    /// A computed key, evaluated once into this frame slot.
    Slot(u32),
}

impl<'h> Compiler<'h> {
    fn new(heap: &'h mut Heap, meter: &Meter) -> Self {
        Compiler {
            heap,
            meter: meter.clone(),
            codes: vec![None],
            stack: Vec::new(),
            scopes: Vec::new(),
            env_depth: 0,
            names: NameMap::new(),
            objects: Vec::new(),
            free: FreeCache::new(meter),
            atoms: NameMap::new(),
            text_atoms: Vec::new(),
            depth: 0,
            role: FnRole::default(),
            opt_short: Vec::new(),
            next_template: 0,
            evals: Vec::new(),
        }
    }

    fn module(self) -> Module {
        Module {
            codes: self
                .codes
                .into_iter()
                .map(|c| c.expect("every code is filled"))
                .collect(),
            evals: self.evals,
            names: self.atoms.into_values().chain(self.text_atoms).collect(),
        }
    }
}

impl Compiler<'_> {
    // ---- plumbing ---------------------------------------------------------

    fn f(&mut self) -> &mut Func {
        self.stack.last_mut().expect("a function is being compiled")
    }

    /// Append an instruction, paid for. Once the meter has stopped nothing is added: the next `enter`
    /// ends the compilation.
    fn emit(&mut self, op: Op) {
        let f = self.stack.last_mut().expect("a function is being compiled");
        if self.meter.step(OP_FUEL).is_ok() {
            let _ = self.meter.push(&mut f.ops, op, CODE_OP_BYTES);
        }
    }

    fn label(&mut self) -> Label {
        // Twice, for the list that grows: a label is always made, since code refers to it.
        let _ = self.meter.hold(2 * LABEL_BYTES);
        let f = self.f();
        f.labels.push(None);
        (f.labels.len() - 1) as Label
    }

    fn bind(&mut self, l: Label) {
        let f = self.f();
        f.labels[l as usize] = Some(f.ops.len() as u32);
    }

    fn atom(&mut self, n: &Name) -> CR<Atom> {
        if let Some(a) = self.atoms.get(n) {
            return Ok(*a);
        }
        self.meter.hold(ATOM_BYTES + ATOM_ITEM_BYTES + 2 * n.len() as u64)?;
        let a = self.heap.intern(n)?;
        self.atoms.insert(n.clone(), a);
        Ok(a)
    }

    /// The atom of a text that may have lone surrogates.
    fn text_atom(&mut self, c: &Chars) -> CR<Atom> {
        self.meter.check_host()?;
        let a = self.heap.intern_chars(c)?;
        // Twice, for the list that is made of these and the others.
        self.meter.hold(ATOM_ITEM_BYTES)?;
        self.meter.push(&mut self.text_atoms, a, ATOM_ITEM_BYTES)?;
        Ok(a)
    }

    fn key_atom(&mut self, k: &PropKey) -> CR<Atom> {
        Ok(match k {
            PropKey::Name(n) => self.atom(n)?,
            PropKey::Str(c) => self.text_atom(c)?,
            PropKey::Num(n) => {
                let s = number_to_string(*n);
                self.atom(&Name::from(s))?
            }
            PropKey::Computed(_) => unreachable!("a computed key has no atom"),
            PropKey::Private(_) => unreachable!("a private key has no atom"),
        })
    }

    /// The name of the getter or setter for the key `a`.
    fn accessor_name(&mut self, a: Atom, get: bool) -> CR<Atom> {
        let prefix = if get { "get " } else { "set " };
        let key = self.heap.atom_chars(a);
        let text = key.to_rust_string();
        if Chars::from_text(&text) == *key {
            return self.atom(&Name::from(format!("{prefix}{text}")));
        }
        // A key with a lone surrogate is no Rust string.
        let units: Vec<u16> = prefix.encode_utf16().chain(key.units()).collect();
        self.meter.hold(ATOM_BYTES + 2 * units.len() as u64)?;
        self.text_atom(&Chars::from_units(&units))
    }

    /// The index of the string constant `c`.
    fn str_const(&mut self, c: &Chars) -> u32 {
        let f = self.stack.last_mut().expect("a function is being compiled");
        if self.meter.step(1 + (c.len() as u64 >> 3)).is_err() {
            return 0;
        }
        let key = Text(c.clone());
        if let Some(&i) = f.str_index.get(&key) {
            return i;
        }
        if self.meter.hold(STR_BYTES + 2 * c.byte_size()).is_err() {
            return 0;
        }
        let i = f.strs.len() as u32;
        f.str_index.insert(key, i);
        f.strs.push(c.clone());
        i
    }

    /// A string at the end of the constants, for code that finds it by its place there.
    fn str_append(&mut self, c: Chars) -> CR<()> {
        self.meter.step(1 + (c.len() as u64 >> 3))?;
        self.meter.hold(STR_BYTES + 2 * c.byte_size())?;
        let f = self.f();
        let i = f.strs.len() as u32;
        f.str_index.entry(Text(c.clone())).or_insert(i);
        f.strs.push(c);
        Ok(())
    }

    fn alloc_slot(&mut self) -> u32 {
        let f = self.f();
        let s = f.next_slot;
        f.next_slot += 1;
        f.max_slot = f.max_slot.max(f.next_slot);
        s
    }

    fn enter(&mut self) -> CR<()> {
        self.depth += 1;
        self.meter.check_stack(self.depth * stack::COMPILE)?;
        // Every statement and expression passes here: a limit reached since the last one stops now.
        Ok(self.heap.budget.settle(&self.meter)?)
    }

    // ---- scopes -----------------------------------------------------------

    /// Open a scope declaring `decls`. Names in `captured` get a slot in a heap
    /// scope; the rest get a frame slot. Returns nothing: closing is `close_scope`.
    fn open_scope(&mut self, decls: &[(Name, BKind)], captured: &Reads) -> CR<()> {
        self.open_scope_with(decls, captured, 0..0)
    }

    /// `open_scope` for `decls` of which those in the range `shared` are captured too.
    fn open_scope_with(&mut self, decls: &[(Name, BKind)], captured: &Reads, shared: Range<usize>) -> CR<()> {
        self.meter.step(decls.len() as u64)?;
        let held = decls.len() as u64 * DECL_BYTES;
        self.meter.hold(held)?;
        self.scopes.push(Scope {
            held,
            names: Vec::new(),
            has_env: false,
            env_below: self.env_depth,
            epoch: 1,
            base_slot: self.stack.last().map_or(0, |f| f.next_slot),
            catch: false,
            record: None,
        });
        let mut env_count = 0u16;
        let mut clears = Vec::new();
        let mut env_vars = Vec::new();
        for (at, (name, kind)) in decls.iter().enumerate() {
            if let Some(old) = self.declared_here(name) {
                let both_var = matches!(old.kind, BKind::Var | BKind::Func) && matches!(kind, BKind::Var | BKind::Func);
                if !both_var {
                    return already_declared(name);
                }
                continue;
            }
            let loc = if shared.contains(&at) || captured.contains(name) {
                if env_count as usize >= MAX_ENV {
                    return unsupported("too many captured variables");
                }
                let i = env_count;
                env_count += 1;
                if matches!(kind, BKind::Var | BKind::Func) {
                    env_vars.push(i);
                }
                Loc::Env(i)
            } else {
                let s = self.alloc_slot();
                if matches!(kind, BKind::Let | BKind::Const) {
                    clears.push(s);
                }
                Loc::Local(s)
            };
            self.declare(name.clone(), loc, *kind);
        }
        let has_env = env_count != 0;
        self.scopes.last_mut().expect("a scope is open").has_env = has_env;
        self.env_depth += u32::from(has_env);
        self.f().ctl.push(Ctl::Scope { env: has_env });
        if has_env {
            self.emit(Op::PushEnv(env_count));
            for i in env_vars {
                self.emit(Op::Undef);
                self.emit(Op::InitEnv(0, i));
            }
        }
        for s in clears {
            self.emit(Op::ClearLocal(s));
        }
        Ok(())
    }

    /// Give `name` a new meaning until the innermost scope closes. That scope does not declare it yet.
    fn declare(&mut self, name: Name, loc: Loc, kind: BKind) {
        let place = self.scopes.len() as u32;
        let scope = self.scopes.last_mut().expect("a scope is open");
        let binding = Binding {
            loc,
            kind,
            scope: place,
            at: scope.names.len() as u32,
            ready: 0,
        };
        let with = &*name == WITH;
        if with || &*name == ADDED {
            self.objects.push(Holder { with, at: binding });
        }
        let hidden = self.names.insert(name.clone(), binding);
        scope.names.push(Declared {
            name,
            loc,
            kind,
            hidden,
        });
    }

    /// The binding of `name`, if the innermost scope declares it.
    fn declared_here(&self, name: &Name) -> Option<&Binding> {
        self.names.get(name).filter(|b| b.scope as usize == self.scopes.len())
    }

    /// What `name` means here, then what it meant around the scope that declares it, and so on outwards.
    fn bindings<'a>(&'a self, name: &Name) -> impl Iterator<Item = &'a Binding> {
        let outer = |b: &&'a Binding| self.scope_of(b).names[b.at as usize].hidden.as_ref();
        std::iter::successors(self.names.get(name), outer)
    }

    fn scope_of(&self, b: &Binding) -> &Scope {
        &self.scopes[b.scope as usize - 1]
    }

    fn close_scope(&mut self) {
        let scope = self.drop_scope();
        let f = self.f();
        f.ctl.pop();
        f.next_slot = scope.base_slot;
        if scope.has_env {
            self.emit(Op::PopEnv);
        }
    }

    /// Take the innermost scope away: what it declares goes back to what it meant before.
    fn drop_scope(&mut self) -> Scope {
        let place = self.scopes.len() as u32;
        let mut scope = self.scopes.pop().expect("a scope is open");
        for d in std::mem::take(&mut scope.names) {
            self.forget(&d);
        }
        if self.objects.last().is_some_and(|o| o.at.scope == place) {
            self.objects.pop();
        }
        self.env_depth -= u32::from(scope.has_env);
        self.meter.free(scope.held);
        scope
    }

    /// A name declared in the innermost scope means again what it meant outside.
    fn forget(&mut self, d: &Declared) {
        match d.hidden {
            Some(b) => self.names.insert(d.name.clone(), b),
            None => self.names.remove(&d.name),
        };
    }

    /// What the instruction costs covers this: one search, however many scopes are open.
    fn resolve(&self, name: &Name) -> CR<Res> {
        self.meter.step(name.long())?;
        self.place(self.names.get(name))
    }

    /// `resolve`, but a match only counts outside the innermost function that is not an arrow. That is
    /// where the class whose `super` this code uses keeps `%proto`, `%ctor` and `%init`; a class still being
    /// defined closer in (this code is in its heritage or in a computed key) has its own.
    fn resolve_home(&self, name: &Name) -> CR<Res> {
        let b = self.outside(name, self.home_func().first_scope as u32)?;
        self.place(b)
    }

    /// What `name` means in the scope `place`, counted like [`Binding::scope`]: a search that passes what it
    /// means in every scope closer in.
    fn outside(&self, name: &Name, place: u32) -> CR<Option<&Binding>> {
        let mut passed = 0;
        let b = self.bindings(name).inspect(|_| passed += 1).find(|b| b.scope <= place);
        self.meter.step(passed / PASSED_PER_FUEL)?;
        Ok(b)
    }

    fn place(&self, b: Option<&Binding>) -> CR<Res> {
        let Some(b) = b else {
            return Ok(Res::Global);
        };
        match b.loc {
            Loc::Local(s) if b.scope as usize > self.stack.last().map_or(0, |f| f.first_scope) => {
                Ok(Res::Local(s, b.kind, b.ready == self.scope_of(b).epoch))
            }
            Loc::Local(_) => unsupported("a captured variable was not marked captured"),
            Loc::Env(i) => Ok(Res::Env(self.hops_to(b)?, i, b.kind)),
        }
    }

    /// How many heap scopes up the variable's is.
    fn hops_to(&self, b: &Binding) -> CR<u16> {
        match u16::try_from(self.env_depth - self.scope_of(b).env_below - 1) {
            Ok(hops) => Ok(hops),
            Err(_) => unsupported("scopes nested too deeply"),
        }
    }

    /// The heap scope and slot of a variable that lives there.
    fn env_of(&self, b: &Binding) -> CR<(u16, u16)> {
        match b.loc {
            Loc::Env(i) => Ok((self.hops_to(b)?, i)),
            Loc::Local(_) => unsupported("a captured variable was not marked captured"),
        }
    }

    /// The innermost function that is not an arrow: whose `this`, `super` and `new.target` the code
    /// being compiled sees.
    fn home_func(&self) -> &Func {
        &self.stack[self.stack.last().expect("a function is being compiled").home]
    }

    /// Push a hidden variable of the class the running code's `super` belongs to.
    fn load_home(&mut self, name: &str) -> CR<()> {
        match self.resolve_home(&Name::from(name))? {
            Res::Env(h, i, _) => self.emit(Op::GetEnv(h, i)),
            _ => return unsupported("super outside a class member"),
        }
        Ok(())
    }

    fn strict(&mut self) -> bool {
        self.f().strict
    }

    // ---- names ------------------------------------------------------------

    fn load_name(&mut self, name: &Name) -> CR<()> {
        if self.may_be_added(name) {
            return self.load_added(name, false);
        }
        self.load_own(name)
    }

    /// `load_name` for a name that no eval code can have added.
    fn load_own(&mut self, name: &Name) -> CR<()> {
        match self.resolve(name)? {
            Res::Local(s, k, ready) => {
                if matches!(k, BKind::Let | BKind::Const) && !ready {
                    let a = self.atom(name)?;
                    self.emit(Op::GetLocalChk(s, a));
                } else {
                    self.emit(Op::GetLocal(s));
                }
            }
            Res::Env(h, i, BKind::Import) => {
                let a = self.atom(name)?;
                self.emit(Op::GetImport(h, i, a));
            }
            Res::Env(h, i, k) => {
                if matches!(k, BKind::Let | BKind::Const) {
                    let a = self.atom(name)?;
                    self.emit(Op::GetEnvChk(h, i, a));
                } else {
                    self.emit(Op::GetEnv(h, i));
                }
            }
            Res::Global => {
                if &**name == "undefined" {
                    self.emit(Op::Undef);
                } else {
                    let a = self.atom(name)?;
                    self.emit(Op::GetGlobal(a));
                }
            }
        }
        Ok(())
    }

    /// Assignment: the value on top of the stack stays there.
    fn store_name(&mut self, name: &Name) -> CR<()> {
        if self.may_be_added(name) {
            let at = self.find_added(name)?;
            return self.store_found(name, at);
        }
        self.store_own(name)
    }

    fn store_own(&mut self, name: &Name) -> CR<()> {
        let strict = self.strict();
        let a = self.atom(name)?;
        match self.resolve(name)? {
            Res::Local(s, k, ready) => match k {
                BKind::Const => {
                    if !ready {
                        // Before its declaration this is a ReferenceError, not a TypeError.
                        self.emit(Op::GetLocalChk(s, a));
                        self.emit(Op::Pop);
                    }
                    self.emit(Op::ConstAssign(a));
                }
                BKind::FnName if strict => self.emit(Op::ConstAssign(a)),
                BKind::FnName => {}
                BKind::Let if !ready => self.emit(Op::SetLocalChk(s, a)),
                _ => self.emit(Op::SetLocal(s)),
            },
            Res::Env(h, i, k) => match k {
                BKind::Const => {
                    self.emit(Op::GetEnvChk(h, i, a));
                    self.emit(Op::Pop);
                    self.emit(Op::ConstAssign(a));
                }
                BKind::FnName if strict => self.emit(Op::ConstAssign(a)),
                BKind::FnName => {}
                BKind::Let => self.emit(Op::SetEnvChk(h, i, a)),
                BKind::Import => self.emit(Op::ConstAssign(a)),
                _ => self.emit(Op::SetEnv(h, i)),
            },
            Res::Global => self.emit(Op::SetGlobal(a, strict)),
        }
        Ok(())
    }

    /// A declaration's own initialization: pops the value.
    fn init_name(&mut self, name: &Name, kind: VarKind) -> CR<()> {
        if kind == VarKind::Var && (self.may_be_added(name) || self.is_catch_name(name)) {
            self.store_name(name)?;
            self.emit(Op::Pop);
            return Ok(());
        }
        self.init_own(name, kind)
    }

    /// Whether `name` is bound by the pattern of a `catch`. Only a `var` of eval code can have the name
    /// too, and its value is an ordinary assignment to the pattern's variable.
    fn is_catch_name(&self, name: &Name) -> bool {
        let b = self.names.get(name);
        b.is_some_and(|b| b.kind == BKind::Let && self.scope_of(b).catch)
    }

    fn init_own(&mut self, name: &Name, kind: VarKind) -> CR<()> {
        match self.resolve(name)? {
            Res::Local(s, ..) => {
                self.emit(Op::InitLocal(s));
                self.mark_ready(name);
            }
            Res::Env(h, i, _) => self.emit(Op::InitEnv(h, i)),
            Res::Global => {
                let a = self.atom(name)?;
                if kind == VarKind::Var {
                    let strict = self.strict();
                    self.emit(Op::SetGlobal(a, strict));
                    self.emit(Op::Pop);
                } else {
                    self.emit(Op::InitGlobalLex(a));
                }
            }
        }
        Ok(())
    }

    /// The declaration of `name`, a variable of this function in a frame slot, has just been
    /// compiled (see [`Binding::ready`]).
    fn mark_ready(&mut self, name: &Name) {
        if let Some(b) = self.names.get_mut(name) {
            b.ready = self.scopes[b.scope as usize - 1].epoch;
        }
    }

    // ---- classes ----------------------------------------------------------------

    /// `this` of the running function, or of the one around an arrow (`%this`).
    fn emit_this(&mut self) -> CR<()> {
        if self.f().arrow {
            // The enclosing function's `this`, or the script's at the top level.
            self.load_this_var()?;
        } else if self.f().super_cell {
            self.load_this_var()?;
        } else if self.f().role.class_kind == 2 {
            self.emit(Op::ThisChecked);
        } else {
            self.emit(Op::This);
        }
        Ok(())
    }

    /// The hidden variable `%this`, or the script's `this` where no function is around.
    fn load_this_var(&mut self) -> CR<()> {
        match self.resolve(&Name::from("%this"))? {
            Res::Global => self.emit(Op::GlobalThis),
            Res::Env(h, i, BKind::Let) => {
                // The error names it `this`.
                let a = self.atom(&Name::from("this"))?;
                self.emit(Op::GetEnvChk(h, i, a));
            }
            _ => self.load_name(&Name::from("%this"))?,
        }
        Ok(())
    }

    /// The prototype of the home object, the start of a `super.x` lookup.
    fn super_base(&mut self) -> CR<()> {
        let home = match self.f().role.home {
            1 => "%proto",
            2 => "%ctor",
            3 => "%home",
            _ => return unsupported("super outside a class member"),
        };
        self.load_home(home)?;
        self.emit(Op::ProtoOf);
        Ok(())
    }

    /// `proto this key` for `super.name` or `super[expr]`, the target of a store. `now`: the key is used more than
    /// once, so it becomes a property key before the rest. A plain store does that after its value is known.
    fn super_triple(&mut self, e: &Expr, now: bool) -> CR<()> {
        self.super_base()?;
        self.emit_this()?;
        match e {
            Expr::SuperMember(n) => {
                let i = self.str_const(&Chars::from_text(n));
                self.emit(Op::Str(i));
            }
            Expr::SuperIndex(k) => {
                self.expr(k)?;
                if now {
                    self.emit(Op::ToKey);
                }
            }
            _ => unreachable!("a super property"),
        }
        Ok(())
    }

    /// The start of `super(...)`: the parent constructor, twice. Whether the constructor keeps its
    /// `this` in its scope (then `new.target` is under them), because an arrow calls `super`.
    fn super_start(&mut self) -> CR<bool> {
        if self.home_func().role.class_kind != 2 {
            return unsupported("super() outside a derived class constructor");
        }
        let cell = self.home_func().super_cell;
        if cell {
            self.load_name(&Name::from("%nt"))?;
            self.load_name(&Name::from("%func"))?;
            self.emit(Op::ProtoOf);
            self.emit(Op::Dup);
        } else {
            self.emit(Op::SuperPrep);
        }
        Ok(cell)
    }

    /// The rest of `super(...)`, with `n` arguments (or one array of them) on the stack: call the
    /// parent, bind `this`, and define the instance fields.
    fn super_finish(&mut self, n: usize, spread: bool, cell: bool) -> CR<()> {
        if n >= SUPER_CELL_BIND as usize {
            return unsupported("a call with this many arguments");
        }
        let n = n as u32;
        self.emit(Op::SuperNt(if cell { n | SUPER_CELL } else { n }));
        self.emit(if spread { Op::NewSpread } else { Op::New(n) });
        if cell {
            let Res::Env(hops, 0, _) = self.resolve(&Name::from("%this"))? else {
                return unsupported("super() outside a derived class constructor");
            };
            self.emit(Op::SuperNt(SUPER_CELL_BIND | u32::from(hops)));
        } else {
            self.emit(Op::SuperBind);
            // `this` is bound for arrows first: a field initializer may call one.
            if self.f().this_cell {
                self.emit(Op::This);
                self.init_name(&Name::from("%this"), VarKind::Var)?;
            }
        }
        if self.home_func().role.has_init {
            self.load_home("%init")?;
            if cell {
                self.load_this_var()?;
            } else {
                self.emit(Op::This);
            }
            self.emit(Op::Call(0));
            self.emit(Op::Pop);
        }
        Ok(())
    }

    fn class(&mut self, c: &Rc<Class>, hint: Hinted) -> CR<()> {
        self.enter()?;
        let r = self.class_inner(c, hint);
        self.depth -= 1;
        r
    }

    /// Compile a class member's function with its role, marking it as a method.
    fn class_fn(&mut self, f: &Rc<Function>, is_static: bool, name: Option<Atom>) -> CR<u32> {
        self.role = FnRole {
            home: if is_static { 2 } else { 1 },
            ..FnRole::default()
        };
        let idx = self.function(f, false, name)?;
        if let Some(c) = self.codes[idx as usize].as_mut() {
            c.is_method = true;
        }
        Ok(idx)
    }

    /// Take the private names of the class whose scope was just opened out of sight: its heritage sees
    /// only those of the classes outside.
    fn hide_privates(&mut self, c: &Class) -> CR<Vec<Declared>> {
        let Some(first) = c.privates.iter().chain(&c.priv_fns).next() else {
            return Ok(Vec::new());
        };
        let names = &mut self.scopes.last_mut().expect("the scope of the class").names;
        self.meter.step(2 * names.len() as u64)?;
        // They were declared last.
        let at = names.iter().position(|d| d.name == *first);
        let hidden = names.split_off(at.expect("the class declares its private names"));
        hidden.iter().for_each(|d| self.forget(d));
        Ok(hidden)
    }

    fn show_privates(&mut self, hidden: Vec<Declared>) {
        for d in hidden {
            self.declare(d.name, d.loc, d.kind);
            // A record made for an `eval` in the heritage does not have them.
            self.scopes.last_mut().expect("the scope of the class").record = None;
        }
    }

    /// A class definition leaves the constructor on the stack.
    fn class_inner(&mut self, c: &Rc<Class>, hint: Hinted) -> CR<()> {
        let has_init = c.init.is_some();
        let (proto_n, ctor_n, init_n): (Name, Name, Name) = ("%proto".into(), "%ctor".into(), "%init".into());
        let mut decls: Vec<(Name, BKind)> = Vec::new();
        if let Some(n) = &c.name {
            decls.push((n.clone(), BKind::Const));
        }
        decls.push((proto_n.clone(), BKind::Var));
        decls.push((ctor_n.clone(), BKind::Var));
        if has_init {
            decls.push((init_n.clone(), BKind::Var));
        }
        for k in &c.field_keys {
            decls.push((k.clone(), BKind::Var));
        }
        for k in c.privates.iter().chain(c.priv_fns.iter()) {
            decls.push((k.clone(), BKind::Var));
        }
        let mut walk = self.free.used_among(names_of(&decls));
        walk.class(c);
        let mut captured = walk.used();
        if has_init {
            captured.add(&init_n, &self.meter);
        }
        self.open_scope(&decls, &captured)?;
        captured.free(&self.meter);
        // A fresh private name for each `#x` the class declares.
        for pn in &c.privates {
            let text = Chars::from_text(pn);
            let i = self.str_const(&text);
            self.emit(Op::Str(i));
            self.emit(Op::NewPrivate);
            self.init_name(pn, VarKind::Var)?;
        }
        // All of a class is strict code.
        let strict = std::mem::replace(&mut self.f().strict, true);
        if let Some(h) = &c.heritage {
            let hidden = self.hide_privates(c)?;
            self.expr(h)?;
            self.show_privates(hidden);
        }
        let name_atom = match &c.name {
            Some(n) => Some(self.atom(n)?),
            None => match hint {
                Hinted::Name(hint) => hint,
                Hinted::Key => None,
            },
        };
        self.role = FnRole {
            home: 1,
            class_kind: if c.heritage.is_some() { 2 } else { 1 },
            has_init,
        };
        let ci = self.function(&c.ctor, false, name_atom)?;
        self.emit(Op::ClassDef(ci, c.heritage.is_some() as u8));
        if matches!(hint, Hinted::Key) && c.name.is_none() {
            self.emit(Op::SetFnName(super::code::NAME_CLASS));
        }
        // [ctor proto]: remember both for `super.x` and the members.
        self.emit(Op::Dup);
        self.init_name(&proto_n, VarKind::Var)?;
        self.emit(Op::Swap);
        self.emit(Op::Dup);
        self.init_name(&ctor_n, VarKind::Var)?;
        self.emit(Op::Swap);
        for m in &c.members {
            match (&m.kind, &m.key) {
                (MemberKind::Field(hidden), key) => {
                    if let (Some(h), PropKey::Computed(ke)) = (hidden, key) {
                        self.expr(ke)?;
                        self.emit(Op::ToKey);
                        self.init_name(h, VarKind::Var)?;
                    }
                }
                (MemberKind::Method(f) | MemberKind::Get(f) | MemberKind::Set(f), PropKey::Private(pn)) => {
                    // The function is made once and installed on each instance (or on the class).
                    let name = match &m.kind {
                        MemberKind::Get(_) => self.atom(&Name::from(format!("get {pn}")))?,
                        MemberKind::Set(_) => self.atom(&Name::from(format!("set {pn}")))?,
                        _ => self.atom(pn)?,
                    };
                    let idx = self.class_fn(f, m.is_static, Some(name))?;
                    self.emit(Op::Closure(idx));
                    let h = m.hidden_fn.as_ref().expect("a private function has a hidden variable");
                    self.init_name(h, VarKind::Var)?;
                }
                (MemberKind::Method(f) | MemberKind::Get(f) | MemberKind::Set(f), key) => {
                    let kind: u8 = match &m.kind {
                        MemberKind::Get(_) => 1,
                        MemberKind::Set(_) => 2,
                        _ => 0,
                    };
                    if m.is_static {
                        self.emit(Op::Swap);
                    }
                    match key {
                        PropKey::Computed(ke) => {
                            self.expr(ke)?;
                            self.emit(Op::ToKey);
                            let idx = self.class_fn(f, m.is_static, None)?;
                            self.emit(Op::Closure(idx));
                            self.emit(Op::SetFnName(kind));
                            self.emit(Op::ClassMemberElem(kind));
                        }
                        _ => {
                            let a = self.key_atom(key)?;
                            let name = match kind {
                                0 => a,
                                _ => self.accessor_name(a, kind == 1)?,
                            };
                            let idx = self.class_fn(f, m.is_static, Some(name))?;
                            self.emit(Op::Closure(idx));
                            self.emit(Op::ClassMember(kind, a));
                        }
                    }
                    if m.is_static {
                        self.emit(Op::Swap);
                    }
                }
            }
        }
        if let Some(init) = &c.init {
            let idx = self.class_fn(init, false, None)?;
            self.emit(Op::Closure(idx));
            self.init_name(&init_n, VarKind::Var)?;
        }
        if let Some(n) = &c.name {
            self.emit(Op::Swap);
            self.emit(Op::Dup);
            self.init_name(n, VarKind::Const)?;
            self.emit(Op::Swap);
        }
        if let Some(sinit) = &c.static_init {
            let idx = self.class_fn(sinit, true, None)?;
            self.emit(Op::Closure(idx));
            self.load_name(&ctor_n)?;
            self.emit(Op::Call(0));
            self.emit(Op::Pop);
        }
        self.f().strict = strict;
        self.emit(Op::Pop);
        self.close_scope();
        Ok(())
    }

    // ---- destructuring --------------------------------------------------------

    /// Bind (or assign) the value on top of the stack to a pattern, consuming it.
    fn bind_pattern(&mut self, p: &Pattern, mode: Bind) -> CR<()> {
        self.enter()?;
        let r = self.bind_pattern_inner(p, mode);
        self.depth -= 1;
        r
    }

    fn bind_pattern_inner(&mut self, p: &Pattern, mode: Bind) -> CR<()> {
        match p {
            Pattern::Name(n) => match mode {
                Bind::Decl(k) => self.init_name(n, k)?,
                Bind::Assign => {
                    self.store_name(n)?;
                    self.emit(Op::Pop);
                }
            },
            Pattern::Target(e) => self.assign_to(e)?,
            Pattern::Array(elems, rest) => {
                let saved = self.f().next_slot;
                let (it, nx, dn) = (self.alloc_slot(), self.alloc_slot(), self.alloc_slot());
                // The iterator, its `next` and whether it is done live in frame slots, so the
                // handler below can close it whatever the stack looks like when an error comes.
                self.emit(Op::GetIterator);
                self.emit(Op::InitLocal(nx));
                self.emit(Op::InitLocal(it));
                self.emit(Op::False);
                self.emit(Op::InitLocal(dn));
                let (handler, end) = (self.label(), self.label());
                self.emit(Op::TryEnter(handler));
                self.f().ctl.push(Ctl::Pattern(it, dn));
                for e in elems {
                    match e {
                        None => {
                            self.emit(Op::DStep(it, nx, dn));
                            self.emit(Op::Pop);
                        }
                        Some(PatElem { target, default }) => {
                            let prep = self.prep_target(target)?;
                            self.emit(Op::DStep(it, nx, dn));
                            self.finish_elem(target, default, prep, mode)?;
                        }
                    }
                }
                if let Some(r) = rest {
                    let prep = self.prep_target(r)?;
                    self.emit(Op::NewArray);
                    self.emit(Op::DRest(it, nx, dn));
                    self.store_prepared(r, prep, mode)?;
                }
                self.f().ctl.pop();
                self.emit(Op::TryLeave);
                self.emit(Op::DClose(it, dn));
                self.emit(Op::Jump(end));
                self.bind(handler);
                self.emit(Op::DAbort(it, dn));
                self.emit(Op::Throw);
                self.bind(end);
                self.f().next_slot = saved;
            }
            Pattern::Object(props, rest) => {
                let saved = self.f().next_slot;
                let src = self.alloc_slot();
                self.emit(Op::RequireCoercible);
                self.emit(Op::InitLocal(src));
                // The keys the pattern named, for a rest element to leave out.
                let mut named: Vec<KeyRef> = Vec::new();
                for pp in props {
                    let key = match &pp.key {
                        PropKey::Name(n) => {
                            let a = self.atom(n)?;
                            let c = rest.as_ref().map(|_| self.str_const(&Chars::from_text(n)));
                            KeyRef::Name(a, c.unwrap_or(0))
                        }
                        PropKey::Str(c) => KeyRef::Str(self.str_const(c)),
                        PropKey::Num(f) => KeyRef::Num(*f),
                        PropKey::Computed(e) => {
                            self.expr(e)?;
                            self.emit(Op::ToKey);
                            let t = self.alloc_slot();
                            self.emit(Op::InitLocal(t));
                            KeyRef::Slot(t)
                        }
                        PropKey::Private(_) => unreachable!("an object pattern has no private key"),
                    };
                    let prep = self.prep_target(&pp.target)?;
                    self.emit(Op::GetLocal(src));
                    match key {
                        KeyRef::Name(a, _) => self.emit(Op::GetProp(a, 0)),
                        _ => {
                            self.push_key(key);
                            self.emit(Op::GetElem);
                        }
                    }
                    self.finish_elem(&pp.target, &pp.default, prep, mode)?;
                    if rest.is_some() {
                        named.push(key);
                    }
                }
                if let Some(r) = rest {
                    let prep = self.prep_target(r)?;
                    for k in &named {
                        self.push_key(*k);
                    }
                    self.emit(Op::ObjRest(src, named.len() as u32));
                    self.store_prepared(r, prep, mode)?;
                }
                self.f().next_slot = saved;
            }
        }
        Ok(())
    }

    /// Push a key as a value.
    fn push_key(&mut self, k: KeyRef) {
        match k {
            KeyRef::Name(_, i) | KeyRef::Str(i) => self.emit(Op::Str(i)),
            KeyRef::Num(f) => self.emit(Op::Num(f)),
            KeyRef::Slot(t) => self.emit(Op::GetLocal(t)),
        }
    }

    /// An assignment target that is a member expression has its object (and key) evaluated before
    /// the value it will receive is fetched; leave them on the stack for `store_prepared`.
    fn prep_target(&mut self, p: &Pattern) -> CR<Prepared> {
        match p {
            Pattern::Target(e) => match &**e {
                Expr::Member(o, n) => {
                    self.expr(o)?;
                    Ok(Prepared::Member(self.atom(n)?))
                }
                Expr::Index(o, k) => {
                    self.expr(o)?;
                    self.expr(k)?;
                    Ok(if matches!(**k, Expr::PrivKey(_)) {
                        Prepared::PrivIndex
                    } else {
                        Prepared::Index
                    })
                }
                e @ (Expr::SuperMember(_) | Expr::SuperIndex(_)) => {
                    self.super_triple(e, false)?;
                    Ok(Prepared::Super)
                }
                _ => syntax("Invalid destructuring assignment target".into()),
            },
            Pattern::Name(n) if self.may_be_added(n) => Ok(Prepared::Name(self.find_added(n)?)),
            _ => Ok(Prepared::No),
        }
    }

    /// The value is on top of whatever `prep_target` pushed: store it and drop it.
    fn store_prepared(&mut self, p: &Pattern, prep: Prepared, mode: Bind) -> CR<()> {
        match prep {
            Prepared::Member(a) => {
                self.emit(Op::SetProp(a, 0));
                self.emit(Op::Pop);
                Ok(())
            }
            Prepared::Index => {
                self.emit(Op::SetElem);
                self.emit(Op::Pop);
                Ok(())
            }
            Prepared::PrivIndex => {
                self.emit(Op::PrivSet);
                self.emit(Op::Pop);
                Ok(())
            }
            Prepared::Super => {
                let strict = self.strict() as u8;
                self.emit(Op::SuperSet(strict));
                self.emit(Op::Pop);
                Ok(())
            }
            Prepared::Name(at) => {
                let Pattern::Name(n) = p else {
                    unreachable!("prepared as a name")
                };
                self.store_found(n, at)?;
                self.emit(Op::Pop);
                Ok(())
            }
            Prepared::No => self.bind_pattern(p, mode),
        }
    }

    /// An element's value is on top: apply its default if it is undefined, then store it.
    fn finish_elem(&mut self, target: &Pattern, default: &Option<Expr>, prep: Prepared, mode: Bind) -> CR<()> {
        if let Some(d) = default {
            let l = self.label();
            self.emit(Op::Dup);
            self.emit(Op::JumpIfNotUndef(l));
            self.emit(Op::Pop);
            let hint = match target {
                Pattern::Name(n) => Some(self.atom(n)?),
                _ => None,
            };
            self.expr_hint(d, hint)?;
            self.bind(l);
        }
        self.store_prepared(target, prep, mode)
    }

    /// `var`/`let`/`const`/`using` declarators.
    fn declarators(&mut self, kind: VarKind, decls: &[Declarator]) -> CR<()> {
        for d in decls {
            match (&d.target, &d.init) {
                (Pattern::Name(n), Some(e)) => {
                    let hint = self.name_hint(n)?;
                    if self.may_be_added(n) {
                        let saved = self.f().next_slot;
                        let at = self.find_added(n)?;
                        self.expr_hint(e, hint)?;
                        self.store_found(n, at)?;
                        self.emit(Op::Pop);
                        self.f().next_slot = saved;
                        continue;
                    }
                    self.expr_hint(e, hint)?;
                    if kind.is_using() {
                        self.add_resource(kind);
                    }
                    self.init_name(n, kind)?;
                }
                (Pattern::Name(n), None) => {
                    if kind == VarKind::Var {
                        continue;
                    }
                    self.emit(Op::Undef);
                    self.init_name(n, kind)?;
                }
                (pat, Some(e)) => {
                    self.expr(e)?;
                    self.bind_pattern(pat, Bind::Decl(kind))?;
                }
                (_, None) => return syntax("Missing initializer in destructuring declaration".into()),
            }
        }
        Ok(())
    }

    /// The right side of a `for-in`/`for-of`. It is outside the scopes of the iterations, in one of its
    /// own where the names the loop declares are in their dead zone: opened when something can tell.
    fn for_right(&mut self, left: &ForTarget, right: &Expr) -> CR<()> {
        let pat = match left {
            ForTarget::Var(k, pat, _) if k.is_lexical() => pat,
            _ => return self.expr(right),
        };
        let mut names = NameList::default();
        pat.each_name(&self.meter, &mut |n| names.add(n, &self.meter))?;
        let reads = self.free.expr_free(right);
        self.meter.step(names.len() as u64)?;
        let seen = names.iter().any(|n| reads.contains(n));
        reads.free(&self.meter);
        if !seen {
            names.free(&self.meter);
            return self.expr(right);
        }
        let mut walk = self.free.used_among(names.iter());
        walk.expr(right);
        let captured = walk.used();
        let decls: Vec<(Name, BKind)> = names.iter().map(|n| (n.clone(), BKind::Let)).collect();
        names.free(&self.meter);
        self.open_scope(&decls, &captured)?;
        captured.free(&self.meter);
        self.expr(right)?;
        self.close_scope();
        Ok(())
    }

    /// The loop variable of a `for-in`/`for-of`: the value is on top of the stack. For a `using` the caller ends
    /// the disposal after the body.
    fn for_bind(&mut self, whole: &Stmt, left: &ForTarget, body: &Stmt) -> CR<Option<Disposal>> {
        match left {
            ForTarget::Var(k, pat, _) if k.is_lexical() => {
                let mut names = NameList::default();
                pat.each_name(&self.meter, &mut |n| names.add(n, &self.meter))?;
                self.check_loop_var_conflict(&names, body)?;
                let mut walk = self.free.used_among(names.iter());
                walk.stmt(whole);
                let captured = walk.used();
                let decls: Vec<(Name, BKind)> = names.iter().map(|n| (n.clone(), lexical_kind(*k))).collect();
                names.free(&self.meter);
                self.open_scope(&decls, &captured)?;
                captured.free(&self.meter);
                let disposal = self.begin_disposal(k.is_using().then_some(*k), true)?;
                if disposal.is_some() {
                    self.add_resource(*k);
                }
                self.bind_pattern(pat, Bind::Decl(*k))?;
                return Ok(disposal);
            }
            ForTarget::Var(_, pat, _) => self.bind_pattern(pat, Bind::Decl(VarKind::Var))?,
            ForTarget::Expr(e) => self.assign_to(e)?,
            ForTarget::Pattern(p) => self.bind_pattern(p, Bind::Assign)?,
        }
        Ok(None)
    }

    // ---- functions and the program ------------------------------------------

    fn new_func(&mut self, strict: bool, is_program: bool, nparams: u32) {
        let home = self.stack.len();
        let _ = self.meter.step(FUNC_FUEL);
        let _ = self.meter.hold(FUNC_BYTES);
        self.stack.push(Func {
            home,
            ops: Vec::new(),
            strs: Vec::new(),
            str_index: BTreeMap::new(),
            regexps: Vec::new(),
            labels: Vec::new(),
            fin_tables: Vec::new(),
            first_scope: self.scopes.len(),
            ctl: Vec::new(),
            next_slot: nparams,
            max_slot: nparams,
            strict,
            is_program,
            arrow: false,
            completion: None,
            resources: 0,
            in_field: false,
            block_fns: DetMap::default(),
            role: FnRole::default(),
            this_cell: false,
            super_cell: false,
            async_gen: false,
            body_done: false,
        });
    }

    fn finish(&mut self, name: Option<Atom>, nparams: u32, src: (u32, u32)) -> Code {
        let mut f = self.stack.pop().expect("a function was being compiled");
        while self.scopes.len() > f.first_scope {
            self.drop_scope();
        }
        let pc = |l: Label| f.labels[l as usize].expect("every label is bound");
        // The code is copied, and then what it was built in goes away.
        let fits = self.meter.hold(f.ops.len() as u64 * CODE_OP_BYTES).is_ok();
        let labels = f.labels.len() as u64 * 2 * LABEL_BYTES;
        let blocks = f.block_fns.len() as u64 * BLOCK_FN_BYTES;
        self.meter
            .free(FUNC_BYTES + f.ops.capacity() as u64 * CODE_OP_BYTES + labels + blocks);
        if !fits {
            // The compile ends in the trap, so nobody runs this: no copy that was not paid for.
            f.ops = Vec::new();
            f.fin_tables = Vec::new();
        }
        let ops = f
            .ops
            .iter()
            .map(|op| match *op {
                Op::Jump(l) => Op::Jump(pc(l)),
                Op::JumpIfFalse(l) => Op::JumpIfFalse(pc(l)),
                Op::JumpIfTrue(l) => Op::JumpIfTrue(pc(l)),
                Op::JumpIfFalseKeep(l) => Op::JumpIfFalseKeep(pc(l)),
                Op::JumpIfTrueKeep(l) => Op::JumpIfTrueKeep(pc(l)),
                Op::JumpIfNotNullishKeep(l) => Op::JumpIfNotNullishKeep(pc(l)),
                Op::JumpIfNotUndef(l) => Op::JumpIfNotUndef(pc(l)),
                Op::TryEnter(l) => Op::TryEnter(pc(l)),
                Op::TryEnterBelow(l) => Op::TryEnterBelow(pc(l)),
                Op::ForInNext(l) => Op::ForInNext(pc(l)),
                Op::IterNext(l) => Op::IterNext(pc(l)),
                Op::ResumeNext(l) => Op::ResumeNext(pc(l)),
                Op::ResumeThrow(l) => Op::ResumeThrow(pc(l)),
                Op::YieldStar(l) => Op::YieldStar(pc(l)),
                Op::AsyncIterStep(l) => Op::AsyncIterStep(pc(l)),
                Op::AsyncYsCall(a, b) => Op::AsyncYsCall(pc(a), pc(b)),
                Op::AsyncYsStep(l) => Op::AsyncYsStep(pc(l)),
                Op::AsyncYsUnwrap(l) => Op::AsyncYsUnwrap(pc(l)),
                Op::AsyncYsFinish(l) => Op::AsyncYsFinish(pc(l)),
                Op::AsyncIterReturn(n, l) => Op::AsyncIterReturn(n, pc(l)),
                Op::AsyncIterReturnQuiet(l) => Op::AsyncIterReturnQuiet(pc(l)),
                other => other,
            })
            .collect();
        for t in &mut f.fin_tables {
            for a in t.iter_mut().filter(|a| a.goto != GOTO_RETURN) {
                a.goto = pc(a.goto);
            }
            t.shrink_to_fit();
        }
        f.fin_tables.shrink_to_fit();
        f.strs.shrink_to_fit();
        f.regexps.shrink_to_fit();
        Code {
            name,
            nparams,
            length: nparams,
            rest_slot: None,
            args_slot: None,
            args_map: Vec::new(),
            nlocals: f.max_slot,
            strict: f.strict,
            is_program: f.is_program,
            is_method: false,
            class_kind: f.role.class_kind,
            this_cell: f.super_cell,
            is_generator: false,
            is_async: false,
            rare_entry: f.role.class_kind != 0,
            long_name: false,
            unit: Handle::NONE,
            #[cfg(feature = "spike")]
            reg: None,
            ops,
            strs: f.strs,
            regexps: f.regexps,
            ics: Box::default(),
            fin_tables: f.fin_tables,
            src,
        }
    }

    fn program(&mut self, prog: &Program) -> CR<GlobalDecls> {
        let mut out = GlobalDecls::default();
        self.new_func(prog.strict, true, 0);
        // Slot 0 holds the completion value.
        let c = self.alloc_slot();
        self.f().completion = Some(c);

        let mut vars = NameList::default();
        let blocks = each_var(&prog.body, &self.meter, &mut |n| vars.add(n, &self.meter))?;
        let funcs = function_decls(&prog.body);
        let lex = lexical_names(&prog.body, &self.meter)?;
        // Redeclaration within the script.
        let mut seen = NameSet::new();
        for (n, _) in &lex {
            if !seen.insert(n.clone()) {
                return already_declared(n);
            }
        }
        let func_names = || funcs.iter().map(|f| decl_name(f));
        if let Some(n) = vars.iter().chain(func_names()).find(|n| seen.contains(n)) {
            return already_declared(n);
        }
        drop(seen);
        for (n, k) in &lex {
            let a = self.atom(n)?;
            self.meter.push(&mut out.lexical, a, ATOM_ITEM_BYTES)?;
            self.emit(Op::DeclGlobalLex(a, *k == VarKind::Const));
        }
        if blocks && !prog.strict {
            let found = block_functions(&prog.body, &lex, &self.meter)?;
            for f in &found {
                self.global_block_fn(f, false)?;
            }
            self.meter.free(found.capacity() as u64 * FOUND_BYTES);
        }
        drop(lex);
        let functions: NameSet = func_names().cloned().collect();
        for n in vars.iter() {
            let a = self.atom(n)?;
            if !functions.contains(n) {
                self.meter.push(&mut out.vars, a, ATOM_ITEM_BYTES)?;
            }
            self.emit(Op::DeclGlobalVar(a));
        }
        drop(functions);
        vars.free(&self.meter);
        for f in &funcs {
            let idx = self.function(f, false, None)?;
            self.emit(Op::Closure(idx));
            let a = self.atom(decl_name(f))?;
            self.meter.push(&mut out.functions, a, ATOM_ITEM_BYTES)?;
            self.emit(Op::DeclGlobalFn(a));
        }
        self.stmts(&prog.body)?;
        self.emit(Op::GetLocal(c));
        self.emit(Op::Return);
        let code = self.finish(None, 0, (0, 0));
        self.codes[0] = Some(code);
        Ok(out)
    }

    /// Compile a function and return its code index.
    fn function(&mut self, func: &Rc<Function>, is_expr: bool, hint: Option<Atom>) -> CR<u32> {
        self.enter()?;
        let r = self.function_inner(func, is_expr, hint);
        self.depth -= 1;
        r
    }

    fn function_inner(&mut self, func: &Rc<Function>, is_expr: bool, hint: Option<Atom>) -> CR<u32> {
        let idx = self.codes.len() as u32;
        self.meter.push(&mut self.codes, None, CODE_BASE_BYTES)?;
        let nparams = func.params.len() as u32;
        let rest_slot = func.rest.as_ref().map(|_| nparams);
        let mut role = std::mem::take(&mut self.role);
        let arguments_name = Name::from("arguments");
        // What the function declares: the names its parameter list binds, and in the body the `var`s (with
        // those that functions in blocks set), the functions, and the `let`s, `const`s and classes.
        let mut bound = NameList::default();
        each_param(func, &self.meter, &mut |n| bound.add(n, &self.meter))?;
        let mut vars = NameList::default();
        let blocks = each_var(&func.body, &self.meter, &mut |n| vars.add(n, &self.meter))?;
        let funcs = function_decls(&func.body);
        let lex = lexical_names(&func.body, &self.meter)?;
        let own = self.free.free_of(func, is_expr);
        let mut block_fns = Vec::new();
        if blocks && !func.strict {
            block_fns = body_block_functions(func, &lex, &self.meter)?;
            block_fns.iter().for_each(|g| vars.add(decl_name(g), &self.meter));
        }
        let reads = self.free.param_reads(func, &bound);
        // Does the function need an arguments object? Not an arrow (it sees the one around it), and
        // not when a parameter, a function declaration or a `let` of the same name hides it.
        // A default value does not see what the body declares, so it can still need it then.
        let uses_args = !func.arrow && !bound.contains(&arguments_name) && {
            let early = reads.all.evals.this || reads.all.names.contains(&arguments_name);
            let hidden = declares_arguments(&funcs) || lex.iter().any(|(n, _)| *n == arguments_name);
            let used = own.evals.this || own.names.contains(&arguments_name) || vars.contains(&arguments_name);
            used && (early || !hidden)
        };
        let simple_params = func.defaults.iter().all(Option::is_none)
            && func.patterns.iter().all(Option::is_none)
            && func.rest.is_none()
            && func.rest_pattern.is_none();
        let mapped_args = uses_args && !func.strict && simple_params;
        // The rest parameter's array, and then the array of all the arguments, arrive in the slots
        // right after the named parameters.
        self.new_func(
            func.strict,
            false,
            nparams + rest_slot.is_some() as u32 + uses_args as u32,
        );
        let args_slot = uses_args.then(|| nparams + rest_slot.is_some() as u32);
        self.f().arrow = func.arrow;
        self.f().async_gen = func.generator && func.is_async;
        self.f().body_done = func.is_async != func.generator;
        if func.arrow {
            // An arrow's `super` is the one of the function around it.
            let outer = self.stack.len() - 2;
            role.home = self.stack[outer].role.home;
            self.f().home = self.stack[outer].home;
            self.f().in_field = self.stack[outer].in_field;
        }
        self.f().role = role;
        let derived = role.class_kind == 2;
        // A default that reads its own parameter or a later one finds it in its dead zone: then the
        // parameters are variables like those of `let`, set from the frame's argument slots in order.
        let dead_zone = reads.early;
        // Arrow functions inside this one read its `this`, `new.target` and (for `super(...)`) the
        // function itself through hidden captured variables.
        let (this_name, nt_name, func_name): (Name, Name, Name) = ("%this".into(), "%nt".into(), "%func".into());
        let hidden = [&arguments_name, &this_name, &nt_name, &func_name];
        let body_names = || {
            let functions = funcs.iter().map(|g| decl_name(g));
            vars.sorted().chain(functions).chain(lex.iter().map(|(n, _)| n))
        };
        // A mapped arguments object shares the parameters' variables, so they live in the heap whether a
        // function uses them or not.
        let params_sought = if mapped_args { 0 } else { bound.len() };
        let mut walk = self.free.used_among(
            (bound.sorted().take(params_sought))
                .chain(body_names())
                .chain(func.name.as_ref().filter(|_| is_expr))
                .chain(hidden.into_iter().filter(|_| !func.arrow)),
        );
        if own.evals.own {
            walk.until_own_eval();
        }
        walk.stmts(&func.body);
        let body_adds = !func.strict && walk.evals().own;
        let params_add = !func.strict && reads.all.evals.own;
        walk.parameters(func);
        let captured = walk.used();
        let in_heap = |p: &Name| mapped_args || dead_zone || captured.contains(p);
        // The body has a scope of its own, inside the parameters', when a single one would show: a
        // default reads a name that only the body declares, or a function in it a name that both do.
        // A direct call of `eval` can show it too.
        let split = reads.any && {
            self.meter.step(2 * (vars.len() + funcs.len() + lex.len()) as u64)?;
            let read = |n: &&Name| reads.all.names.contains(n);
            let shared: Vec<&Name> = body_names().filter(|n| bound.contains(n)).collect();
            let shows = body_adds
                || reads.all.evals.any
                || (dead_zone && !shared.is_empty())
                || body_names().any(|n| read(&n) && !bound.contains(n));
            let mut both = shared.into_iter().filter(read).peekable();
            shows
                || (both.peek().is_some() && {
                    let mut walk = self.free.used_among(both);
                    walk.parameters(func);
                    let used = walk.used();
                    let any = !used.names.is_empty();
                    used.free(&self.meter);
                    any
                })
        };
        let eval_this = captured.evals.this;
        // Declarations of the function's top scope, in a fixed order.
        let mut decls: Vec<(Name, BKind)> = Vec::new();
        let capture_this = !func.arrow && (captured.names.contains(&this_name) || eval_this);
        let capture_nt = !func.arrow && (captured.names.contains(&nt_name) || eval_this);
        let super_cell = derived && (captured.names.contains(&func_name) || eval_this);
        // In a derived constructor `this` does not exist until `super(...)` returns.
        let this_decl = (this_name.clone(), if derived { BKind::Let } else { BKind::Var });
        if super_cell {
            // First, so that it is slot 0 (`Code::this_cell`).
            decls.push(this_decl.clone());
            decls.push((func_name.clone(), BKind::Var));
        }
        if uses_args {
            // A `var arguments` in the text of an `eval` among the parameters conflicts with it, as
            // with a parameter.
            decls.push((arguments_name.clone(), if params_add { BKind::Let } else { BKind::Var }));
        }
        if capture_this && !super_cell {
            decls.push(this_decl);
        }
        if capture_nt {
            decls.push((nt_name.clone(), BKind::Var));
        }
        self.f().this_cell = capture_this;
        self.f().super_cell = super_cell;
        // Every parameter arrives in the slot of its place in the list. `last_at` says which place counts
        // for each name if that is not plain: names repeat, or patterns have hidden names of their own.
        let params = || func.params.iter().chain(&func.rest);
        let param_count = func.params.len() + usize::from(func.rest.is_some());
        let patterns = func.patterns.iter().any(Option::is_some) || func.rest_pattern.is_some();
        let last_at: Option<NameMap<u32>> = (patterns || bound.len() != param_count).then(|| {
            let mut last = NameMap::new();
            last.extend(params().cloned().zip(0..));
            last
        });
        let is_param = |n: &Name| {
            last_at
                .as_ref()
                .map_or_else(|| bound.contains(n), |l| l.contains_key(n))
        };
        let counts = |p: &Name, i: usize| last_at.as_ref().is_none_or(|l| l.get(p) == Some(&(i as u32)));
        // Those of the body's own scope, if it has one.
        let mut body_decls: Vec<(Name, BKind)> = Vec::new();
        // Parameters that are captured need a heap slot; the others are the
        // frame's own argument slots.
        let param_kind = if dead_zone { BKind::Let } else { BKind::Var };
        let first_param = decls.len();
        for p in bound.iter().filter(|p| in_heap(p) && (!patterns || is_param(p))) {
            decls.push((p.clone(), param_kind));
        }
        let shared_params = if mapped_args { first_param..decls.len() } else { 0..0 };
        // The names a parameter pattern binds are variables of the function.
        if patterns {
            for n in bound.iter().filter(|n| !is_param(n)) {
                decls.push((n.clone(), param_kind));
            }
        }
        for v in vars.iter() {
            if split {
                body_decls.push((v.clone(), BKind::Var));
            } else if !bound.contains(v) && !(uses_args && *v == arguments_name) {
                decls.push((v.clone(), BKind::Var));
            }
        }
        let mut func_names = NameList::default();
        for n in funcs.iter().map(|g| decl_name(g)) {
            func_names.add(n, &self.meter);
            if split {
                body_decls.push((n.clone(), BKind::Func));
            } else if is_param(n) && !(mapped_args || captured.contains(n)) {
                // A function declaration replaces a parameter of the same name.
            } else {
                decls.push((n.clone(), BKind::Func));
            }
        }
        for (n, k) in &lex {
            if bound.contains(n) || vars.contains(n) || func_names.contains(n) {
                return already_declared(n);
            }
            let scope = if split { &mut body_decls } else { &mut decls };
            scope.push((n.clone(), lexical_kind(*k)));
        }
        if let (true, Some(n)) = (is_expr, &func.name) {
            let taken = bound.contains(n)
                || (uses_args && *n == arguments_name)
                || (!split && (vars.contains(n) || func_names.contains(n) || lex.iter().any(|(l, _)| l == n)));
            if !taken {
                decls.push((n.clone(), BKind::FnName));
            }
        }
        // A `var` of the body with the name of a parameter starts with the parameter's value.
        let mut copied: Vec<Name> = Vec::new();
        if split {
            let shared = |n: &&Name| bound.contains(n) || (uses_args && **n == arguments_name);
            copied.extend(vars.iter().filter(shared).cloned());
        }
        for list in [vars, func_names, bound] {
            list.free(&self.meter);
        }
        drop(lex);
        if params_add || (body_adds && !split) {
            decls.push((ADDED.into(), BKind::Var));
        }
        if split && body_adds {
            body_decls.push((ADDED.into(), BKind::Var));
        }
        // The function's own name, before the parameters if one of them reads it.
        let self_name = func.name.as_ref().filter(|_| is_expr);
        let read_early = self_name.is_some_and(|n| reads.all.contains(n));
        reads.all.free(&self.meter);
        self.open_scope_with(&decls, &captured, shared_params)?;
        drop(decls);
        let self_name = self_name.filter(|n| self.declared_here(n).is_some_and(|b| b.kind == BKind::FnName));
        // Uncaptured parameters are frame slots named in the same scope.
        let held = last_at.as_ref().map_or(param_count, NameMap::len) as u64 * DECL_BYTES;
        self.meter.hold(held)?;
        self.scopes.last_mut().expect("a scope is open").held += held;
        for ((i, p), pat) in params()
            .enumerate()
            .zip(func.patterns.iter().chain([&func.rest_pattern]))
        {
            if (pat.is_some() || !in_heap(p)) && counts(p, i) {
                self.declare(p.clone(), Loc::Local(i as u32), BKind::Var);
            }
        }
        if params_add || (body_adds && !split) {
            self.make_added()?;
        }
        // A base class's constructor defines the instance fields before anything else.
        if role.class_kind == 1 && role.has_init {
            self.load_name(&Name::from("%init"))?;
            self.emit(Op::This);
            self.emit(Op::Call(0));
            self.emit(Op::Pop);
        }
        // An async function's parameters are initialized inside its promise: an error there
        // rejects it instead of throwing at the call.
        if func.is_async && !func.generator {
            self.emit(Op::GenStart);
        }
        // What arrow functions see comes before the parameters: a default may call one.
        if capture_this && !derived {
            self.emit(Op::This);
            self.init_name(&this_name, VarKind::Var)?;
        }
        if capture_nt {
            self.emit(Op::NewTarget);
            self.init_name(&nt_name, VarKind::Var)?;
        }
        if super_cell {
            self.emit(Op::Callee);
            self.init_name(&func_name, VarKind::Var)?;
        }
        // The arguments object comes before the parameters are initialized: a default may read it.
        let mut args_map: Vec<u32> = Vec::new();
        if let Some(slot) = args_slot {
            if mapped_args {
                // Argument `i` shares the variable of parameter `i`, unless a later parameter has the
                // same name (the last one wins).
                for (i, p) in func.params.iter().enumerate() {
                    args_map.push(match (counts(p, i), self.resolve(p)?) {
                        (true, Res::Env(0, slot, _)) => u32::from(slot),
                        _ => ARG_UNMAPPED,
                    });
                }
            }
            self.emit(Op::GetLocal(slot));
            self.emit(Op::MakeArguments(mapped_args));
            self.init_name(&arguments_name, VarKind::Var)?;
        }
        if let (Some(n), true) = (self_name, read_early) {
            self.emit(Op::Callee);
            self.init_own(n, VarKind::Var)?;
        }
        // The scope was just opened, so its own env (if any) is the current one.
        // Parameters in order: a default is evaluated into the argument's own slot, and a captured
        // parameter is then copied to its heap slot, so a later default sees the earlier ones.
        for (i, p) in func.params.iter().enumerate() {
            if let Some(d) = &func.defaults[i] {
                let done = self.label();
                self.emit(Op::GetLocal(i as u32));
                self.emit(Op::JumpIfNotUndef(done));
                let hint = match &func.patterns[i] {
                    Some(_) => None,
                    None => Some(self.atom(p)?),
                };
                self.expr_hint(d, hint)?;
                self.emit(Op::SetLocal(i as u32));
                self.emit(Op::Pop);
                self.bind(done);
            }
            if let Some(pat) = &func.patterns[i] {
                self.emit(Op::GetLocal(i as u32));
                self.bind_pattern(pat, Bind::Decl(VarKind::Var))?;
            }
            if func.patterns[i].is_none() && in_heap(p) && counts(p, i) {
                self.emit(Op::GetLocal(i as u32));
                self.init_name(p, VarKind::Var)?;
            }
        }
        if let Some(pat) = &func.rest_pattern {
            self.emit(Op::GetLocal(nparams));
            self.bind_pattern(pat, Bind::Decl(VarKind::Var))?;
        } else if let Some(r) = &func.rest {
            if in_heap(r) {
                self.emit(Op::GetLocal(nparams));
                self.init_name(r, VarKind::Var)?;
            }
        }
        if let (Some(n), false) = (self_name, read_early) {
            self.emit(Op::Callee);
            self.init_own(n, VarKind::Var)?;
        }
        if split {
            for n in &copied {
                self.load_name(n)?;
            }
            self.open_scope(&body_decls, &captured)?;
            for n in copied.iter().rev() {
                self.init_name(n, VarKind::Var)?;
            }
            // The other `var`s start undefined, but their frame slots hold what the parameters left there.
            let copied: NameSet = copied.into_iter().collect();
            for (n, _) in body_decls.iter().filter(|(n, _)| !copied.contains(n)) {
                if let Res::Local(s, BKind::Var, _) = self.resolve(n)? {
                    self.emit(Op::Undef);
                    self.emit(Op::InitLocal(s));
                }
            }
            if body_adds {
                self.make_added()?;
            }
        }
        drop((body_decls, last_at));
        captured.free(&self.meter);
        for g in &funcs {
            let gi = self.function(g, false, None)?;
            self.emit(Op::Closure(gi));
            self.init_name(decl_name(g), VarKind::Var)?;
        }
        self.meter.hold(block_fns.len() as u64 * BLOCK_FN_BYTES)?;
        for g in &block_fns {
            let var = self
                .declared_here(decl_name(g))
                .expect("the function declares the variable");
            let var = BlockFnVar::Scope(*var);
            self.f().block_fns.insert(Rc::as_ptr(g), var);
        }
        self.meter.free(block_fns.capacity() as u64 * FOUND_BYTES);
        drop(block_fns);
        if func.generator {
            self.emit(Op::GenStart);
        }
        self.stmts_disposing(&func.body)?;
        if split {
            self.close_scope();
        }
        self.emit(Op::Undef);
        self.emit_return();
        let name = match &func.name {
            Some(n) => Some(self.atom(n)?),
            None => hint,
        };
        let mut code = self.finish(name, nparams, (func.start, func.end));
        code.rest_slot = rest_slot;
        code.args_slot = args_slot;
        code.args_map = args_map;
        code.rare_entry = rest_slot.is_some() || args_slot.is_some() || code.class_kind != 0;
        code.length = func
            .defaults
            .iter()
            .position(Option::is_some)
            .unwrap_or(func.params.len()) as u32;
        if func.arrow {
            // Not a constructor and no `prototype`, like a method.
            code.is_method = true;
        }
        if func.generator {
            // Not a constructor either; its `prototype` is made by `make_closure`.
            code.is_method = true;
            code.is_generator = true;
        }
        if func.is_async {
            // An async function is not a constructor and has no `prototype`.
            code.is_method = true;
            code.is_async = true;
        }
        self.codes[idx as usize] = Some(code);
        Ok(idx)
    }

    // ---- statements ---------------------------------------------------------

    fn stmts(&mut self, stmts: &[Stmt]) -> CR<()> {
        for s in stmts {
            self.stmt(s)?;
        }
        Ok(())
    }

    /// Two functions of a block may have one name only in sloppy code, and only plain ones.
    fn check_block_functions(&mut self, funcs: &[Rc<Function>]) -> CR<()> {
        let strict = self.strict();
        self.meter.step(funcs.len() as u64)?;
        let mut plain: NameMap<bool> = NameMap::new();
        for g in funcs {
            let n = decl_name(g);
            let is_plain = !strict && !g.is_async && !g.generator;
            if plain
                .insert(n.clone(), is_plain)
                .is_some_and(|before| !(before && is_plain))
            {
                return already_declared(n);
            }
        }
        Ok(())
    }

    /// A statement list in its own block scope.
    fn block(&mut self, stmts: &[Stmt]) -> CR<()> {
        let lex = lexical_names(stmts, &self.meter)?;
        let funcs = function_decls(stmts);
        if lex.is_empty() && funcs.is_empty() {
            return self.stmts(stmts);
        }
        let mut decls: Vec<(Name, BKind)> = lex.into_iter().map(|(n, k)| (n, lexical_kind(k))).collect();
        decls.extend(funcs.iter().map(|g| (decl_name(g).clone(), BKind::Func)));
        let mut own = NameList::default();
        names_of(&decls).for_each(|n| own.add(n, &self.meter));
        if let Some(n) = self.vars_among(&own, [stmts])?.iter().next() {
            return already_declared(n);
        }
        self.check_block_functions(&funcs)?;
        let mut walk = self.free.used_among(own.iter());
        walk.stmts(stmts);
        let captured = walk.used();
        own.free(&self.meter);
        self.open_scope(&decls, &captured)?;
        // Blocks nest: nothing that has names waits for the end.
        captured.free(&self.meter);
        drop(decls);
        for g in &funcs {
            let gi = self.function(g, false, None)?;
            self.emit(Op::Closure(gi));
            self.init_name(decl_name(g), VarKind::Var)?;
        }
        self.stmts_disposing(stmts)?;
        self.close_scope();
        Ok(())
    }

    fn set_completion_undefined(&mut self) {
        if let Some(c) = self.f().completion {
            self.emit(Op::Undef);
            self.emit(Op::InitLocal(c));
        }
    }

    fn stmt(&mut self, s: &Stmt) -> CR<()> {
        self.enter()?;
        let r = self.stmt_inner(s, Vec::new());
        self.depth -= 1;
        r
    }

    fn stmt_inner(&mut self, s: &Stmt, labels: Vec<Name>) -> CR<()> {
        match s {
            Stmt::Empty | Stmt::Debugger => Ok(()),
            Stmt::Expr(e) => {
                self.expr(e)?;
                if let Some(c) = self.f().completion {
                    self.emit(Op::InitLocal(c));
                } else {
                    self.emit(Op::Pop);
                }
                Ok(())
            }
            Stmt::Var(kind, decls) => self.declarators(*kind, decls),
            Stmt::Function(f) => self.set_block_fn(f),
            Stmt::Class(c) => {
                self.class(c, Hinted::Name(None))?;
                let n = c.name.clone().expect("a class declaration is named");
                self.init_name(&n, VarKind::Let)
            }
            Stmt::Return(e) => {
                match e {
                    Some(e) => {
                        self.expr(e)?;
                        if self.f().async_gen {
                            self.emit_await();
                        }
                    }
                    None => self.emit(Op::Undef),
                }
                self.jump_out(None, 0, true)
            }
            Stmt::If(arms, other) => {
                let end = self.label();
                for (i, (test, body)) in arms.iter().enumerate() {
                    if i > 0 {
                        self.heap.budget.settle(&self.meter)?;
                    }
                    self.set_completion_undefined();
                    self.expr(test)?;
                    let next = self.label();
                    self.emit(Op::JumpIfFalse(next));
                    self.stmt(body)?;
                    self.emit(Op::Jump(end));
                    self.bind(next);
                }
                if let Some(s) = other {
                    self.stmt(s)?;
                }
                self.bind(end);
                Ok(())
            }
            Stmt::While(c, body) => {
                self.set_completion_undefined();
                let (head, end) = (self.label(), self.label());
                self.bind(head);
                self.expr(c)?;
                self.emit(Op::JumpIfFalse(end));
                self.f().ctl.push(Ctl::Loop {
                    brk: end,
                    cont: head,
                    labels,
                });
                self.stmt(body)?;
                self.f().ctl.pop();
                self.emit(Op::Jump(head));
                self.bind(end);
                Ok(())
            }
            Stmt::DoWhile(body, c) => {
                self.set_completion_undefined();
                let (head, cont, end) = (self.label(), self.label(), self.label());
                self.bind(head);
                self.f().ctl.push(Ctl::Loop { brk: end, cont, labels });
                self.stmt(body)?;
                self.f().ctl.pop();
                self.bind(cont);
                self.expr(c)?;
                self.emit(Op::JumpIfTrue(head));
                self.bind(end);
                Ok(())
            }
            Stmt::For {
                init,
                test,
                update,
                body,
            } => self.for_stmt(s, init, test, update, body, labels),
            Stmt::ForIn { left, right, body } => self.for_in(s, left, right, body, labels),
            Stmt::ForOf {
                left,
                right,
                body,
                is_await,
            } => self.for_of(s, left, right, body, labels, *is_await),
            Stmt::Break(label) => {
                let (idx, target) = self.find_target(label.as_ref(), false)?;
                self.jump_out(Some(idx), target, false)
            }
            Stmt::Continue(label) => {
                let (idx, target) = self.find_target(label.as_ref(), true)?;
                self.jump_out(Some(idx), target, false)
            }
            Stmt::Throw(e) => {
                self.expr(e)?;
                self.emit(Op::Throw);
                Ok(())
            }
            Stmt::Try { block, catch, finally } => {
                self.set_completion_undefined();
                self.try_stmt(block, catch.as_ref(), finally.as_deref())
            }
            Stmt::Switch(d, cases) => self.switch(s, d, cases, labels),
            Stmt::Labeled(name, body) => {
                let mut all = labels;
                all.push(name.clone());
                if matches!(
                    &**body,
                    Stmt::For { .. }
                        | Stmt::ForIn { .. }
                        | Stmt::ForOf { .. }
                        | Stmt::While(..)
                        | Stmt::DoWhile(..)
                        | Stmt::Labeled(..)
                ) {
                    return self.stmt_inner(body, all);
                }
                // `a: b: { break a }`: every label of the statement leads to its end.
                let brk = self.label();
                let labels = all.len();
                for name in all {
                    self.f().ctl.push(Ctl::Label { brk, name });
                }
                self.stmt(body)?;
                let f = self.f();
                f.ctl.truncate(f.ctl.len() - labels);
                self.bind(brk);
                Ok(())
            }
            Stmt::Block(b) => self.block(b),
            Stmt::With(object, body) => self.with(object, body),
        }
    }

    fn name_hint(&mut self, n: &Name) -> CR<Option<Atom>> {
        // The variable of `export default` gives its value the name of the export.
        if &**n == DEFAULT {
            return Ok(Some(self.atom(&"default".into())?));
        }
        Ok(Some(self.atom(n)?))
    }

    /// The control entry a `break`/`continue` names.
    fn find_target(&mut self, label: Option<&Name>, is_continue: bool) -> CR<(usize, Label)> {
        let f = self.stack.last().expect("a function is being compiled");
        for (i, c) in f.ctl.iter().enumerate().rev() {
            if i & 7 == 0 {
                self.meter.step(1)?;
            }
            match (c, label) {
                (Ctl::Loop { brk, cont, labels }, l) => {
                    self.meter.step(labels.len() as u64 >> 3)?;
                    if l.is_none_or(|l| labels.contains(l)) {
                        return Ok((i, if is_continue { *cont } else { *brk }));
                    }
                }
                (Ctl::Switch { brk }, None) if !is_continue => return Ok((i, *brk)),
                (Ctl::Label { brk, name }, Some(l)) if !is_continue && name == l => return Ok((i, *brk)),
                _ => {}
            }
        }
        match label {
            Some(l) => syntax(format!("undefined label '{l}'")),
            None if is_continue => syntax("continue outside a loop".into()),
            None => syntax("break outside a loop or switch".into()),
        }
    }

    /// Leave the control entries above `target` (all of them for a `return`) and
    /// continue at `label`, running any `finally` blocks on the way.
    fn jump_out(&mut self, target: Option<usize>, label: Label, is_return: bool) -> CR<()> {
        /// What leaving one control entry takes, innermost first.
        #[derive(Clone, Copy, PartialEq)]
        enum Item {
            Leave,
            Env,
            Drop,
            FinBody,
            Iter,
            AsyncIter,
            Pattern(u32, u32),
        }
        #[derive(Default, Clone)]
        struct Seg {
            leave: u32,
            drop: u32,
            envs: u32,
            items: Vec<Item>,
            iter: bool,
        }
        let lo = target.map_or(0, |i| i + 1);
        // All jumps to one place have one kind. What a `finally` does for it depends on where its `try` is, so
        // one that knows this kind has all that is outside it done as well.
        let kind = if is_return {
            KIND_RETURN
        } else {
            KIND_FIRST_JUMP + label
        };
        let mut known = false;
        let mut segs = vec![Seg::default()];
        let mut fins: Vec<(u32, Label)> = Vec::new();
        // A constructor that keeps its `this` in its scope is read from there as it returns, so that
        // scope (the function's own, the first entry) stays.
        let keep = is_return && self.f().super_cell;
        let f = self.stack.last().expect("a function is being compiled");
        for (at, c) in f.ctl[lo..].iter().enumerate().rev() {
            if at % 4 == 3 {
                self.meter.step(1)?;
            }
            if keep && at == 0 {
                break;
            }
            let seg = segs.last_mut().expect("a segment");
            match c {
                Ctl::Try => {
                    seg.leave += 1;
                    seg.items.push(Item::Leave);
                }
                Ctl::Scope { env: true } => {
                    seg.envs += 1;
                    seg.items.push(Item::Env);
                }
                Ctl::Slot => {
                    seg.drop += 1;
                    seg.items.push(Item::Drop);
                }
                Ctl::FinBody => {
                    seg.drop += 2;
                    seg.items.push(Item::FinBody);
                }
                Ctl::Iter => {
                    seg.drop += 2;
                    seg.iter = true;
                    seg.items.push(Item::Iter);
                }
                Ctl::AsyncIter => {
                    seg.drop += 2;
                    seg.iter = true;
                    seg.items.push(Item::AsyncIter);
                }
                Ctl::Pattern(it, dn) => {
                    seg.iter = true;
                    seg.items.push(Item::Pattern(*it, *dn));
                }
                Ctl::FinTry { table, entry } => {
                    fins.push((*table, *entry));
                    if f.fin_tables[*table as usize]
                        .binary_search_by_key(&kind, |a| a.kind)
                        .is_ok()
                    {
                        known = true;
                        break;
                    }
                    segs.push(Seg::default());
                }
                _ => {}
            }
        }
        // Leave one segment's entries in order, innermost first, with `top` values above them
        // (the return value, or a pending completion record). A `for-of` iterator is closed on
        // the way. A `return` with no `finally` to run leaves its values in place, since the frame
        // is dropped anyway; one that runs a `finally` drops them, because the block can go on in
        // this frame (`continue`, `break`, a `yield`) and has to find the stack as it knows it.
        let in_place = is_return && fins.is_empty();
        let leave_seg = |c: &mut Self, items: &[Item], top: u32| {
            let mut above = 0;
            for it in items {
                match it {
                    Item::Leave => c.emit(Op::TryLeave),
                    Item::Env => c.emit(Op::PopEnv),
                    Item::Pattern(it, dn) => {
                        c.emit(Op::TryLeave);
                        c.emit(Op::DClose(*it, *dn));
                    }
                    Item::Drop | Item::FinBody | Item::Iter | Item::AsyncIter => {
                        let cells = if *it == Item::Drop { 1 } else { 2 };
                        if *it == Item::Iter {
                            c.emit(Op::IterClose(top + above));
                        } else if *it == Item::AsyncIter {
                            c.async_iter_close(top + above);
                        }
                        for _ in 0..cells {
                            if in_place {
                                above += 1;
                            } else if top == 0 {
                                c.emit(Op::Pop);
                            } else {
                                c.emit(Op::Nip(top));
                            }
                        }
                    }
                }
            }
        };
        if segs[0].iter {
            let items = segs[0].items.clone();
            leave_seg(self, &items, u32::from(is_return));
        } else {
            let first = &segs[0];
            for _ in 0..first.leave {
                self.emit(Op::TryLeave);
            }
            if !in_place {
                for _ in 0..first.drop {
                    self.emit(if is_return { Op::Nip(1) } else { Op::Pop });
                }
            }
            for _ in 0..first.envs {
                self.emit(Op::PopEnv);
            }
        }
        if fins.is_empty() {
            if is_return {
                self.emit_return();
            } else {
                self.emit(Op::Jump(label));
            }
            return Ok(());
        }
        if !is_return {
            self.emit(Op::Undef);
        }
        self.emit(Op::Num(kind as f64));
        self.emit(Op::Jump(fins[0].1));
        for (i, (table, _)) in fins[..fins.len() - usize::from(known)].iter().enumerate() {
            self.meter.step(FIN_ACTION_FUEL)?;
            let next = &segs[i + 1];
            let last = i + 1 == fins.len();
            let action = if next.iter {
                // The segment holds a `for-of` iterator to close: run its exit as code that
                // follows the `finally`, with the record kept on the stack.
                let tramp = self.label();
                self.bind(tramp);
                let items = next.items.clone();
                leave_seg(self, &items, 2);
                if !last {
                    self.emit(Op::Jump(fins[i + 1].1));
                } else if is_return {
                    self.emit(Op::Pop);
                    self.emit_return();
                } else {
                    self.emit(Op::Pop);
                    self.emit(Op::Pop);
                    self.emit(Op::Jump(label));
                }
                FinAction {
                    kind,
                    leave: 0,
                    drop: 0,
                    envs: 0,
                    goto: tramp,
                    keep: true,
                }
            } else {
                FinAction {
                    kind,
                    leave: if is_return && last { 0 } else { next.leave },
                    drop: next.drop,
                    envs: if is_return && last { 0 } else { next.envs },
                    goto: if !last {
                        fins[i + 1].1
                    } else if is_return {
                        GOTO_RETURN
                    } else {
                        label
                    },
                    keep: !last,
                }
            };
            let f = self.stack.last_mut().expect("a function is being compiled");
            let t = &mut f.fin_tables[*table as usize];
            // In order of the kinds. There are no more than places around the `try` to jump to.
            let place = t.partition_point(|a| a.kind < kind);
            self.meter.push(t, action, FIN_ACTION_BYTES)?;
            t[place..].rotate_right(1);
        }
        Ok(())
    }

    /// The `return` a `yield` was resumed with leaves the generator with its value on the stack,
    /// under it the operands of the expression the `yield` is in. What `jump_out` and the `finally`
    /// blocks do counts from the top of the stack, so the operands go first.
    fn yield_return(&mut self) -> CR<()> {
        let ctl = &self.f().ctl;
        if ctl
            .iter()
            .any(|c| matches!(c, Ctl::Iter | Ctl::AsyncIter | Ctl::FinTry { .. }))
        {
            // The entries that own stack values, above the innermost handler of a statement. (That of
            // a pattern is part of the expression.)
            let (mut cells, mut patterns) = (0, 0);
            for c in ctl.iter().rev() {
                match c {
                    Ctl::Slot => cells += 1,
                    Ctl::FinBody | Ctl::Iter | Ctl::AsyncIter => cells += 2,
                    Ctl::Pattern(..) => patterns += 1,
                    Ctl::Try => break,
                    _ => {}
                }
            }
            self.emit(Op::DropOperands(patterns, cells));
        }
        self.jump_out(None, 0, true)
    }

    /// `Return`, preceded in a plain async function or generator by the op that ends the body (settles
    /// the promise, hands `{ value, done: true }` to the frame below). It is an op of its own so that
    /// `Return` itself, which every call runs, stays as it is.
    fn emit_return(&mut self) {
        if self.f().body_done {
            self.emit(Op::BodyDone);
        }
        self.emit(Op::Return);
    }

    fn for_stmt(
        &mut self,
        whole: &Stmt,
        init: &Option<ForInit>,
        test: &Option<Box<Expr>>,
        update: &Option<Box<Expr>>,
        body: &Stmt,
        labels: Vec<Name>,
    ) -> CR<()> {
        self.set_completion_undefined();
        let lexical = match init {
            Some(ForInit::Var(k, ds)) if k.is_lexical() => Some((*k, ds)),
            _ => None,
        };
        // Whether a function in the declaration keeps a variable. It stays with the first copy of them.
        let mut seen_early = false;
        if let Some((k, ds)) = lexical {
            let mut names = NameList::default();
            // A repeated name stays repeated: `open_scope` refuses it.
            let mut decls: Vec<(Name, BKind)> = Vec::new();
            each_declared(ds, &self.meter, &mut |n| {
                names.add(n, &self.meter);
                decls.push((n.clone(), lexical_kind(k)));
            })?;
            self.check_loop_var_conflict(&names, body)?;
            let mut walk = self.free.used_among(names.iter());
            walk.stmt(whole);
            let captured = walk.used();
            self.open_scope(&decls, &captured)?;
            captured.free(&self.meter);
            if self.scopes.last().is_some_and(|s| s.has_env) {
                let mut walk = self.free.used_among(names.iter());
                walk.decls(ds);
                let early = walk.used();
                seen_early = early.evals.any || !early.names.is_empty();
                early.free(&self.meter);
            }
            names.free(&self.meter);
        }
        let using = lexical.map(|(k, _)| k).filter(|k| k.is_using());
        let disposal = self.begin_disposal(using, false)?;
        match init {
            Some(ForInit::Var(k, ds)) => self.declarators(*k, ds)?,
            Some(ForInit::Expr(e)) => {
                self.expr(e)?;
                self.emit(Op::Pop);
            }
            None => {}
        }
        let per_iteration = lexical.is_some() && self.scopes.last().is_some_and(|s| s.has_env);
        if seen_early {
            self.emit(Op::CloneEnv);
        }
        let (head, cont, end) = (self.label(), self.label(), self.label());
        self.bind(head);
        if let Some(t) = test {
            self.expr(t)?;
            self.emit(Op::JumpIfFalse(end));
        }
        self.f().ctl.push(Ctl::Loop { brk: end, cont, labels });
        self.stmt(body)?;
        self.f().ctl.pop();
        self.bind(cont);
        if per_iteration {
            self.emit(Op::CloneEnv);
        }
        if let Some(u) = update {
            self.expr(u)?;
            self.emit(Op::Pop);
        }
        self.emit(Op::Jump(head));
        self.bind(end);
        self.end_disposal(disposal);
        if lexical.is_some() {
            self.close_scope();
        }
        Ok(())
    }

    fn for_in(&mut self, whole: &Stmt, left: &ForTarget, right: &Expr, body: &Stmt, labels: Vec<Name>) -> CR<()> {
        self.set_completion_undefined();
        // `for (var x = init in o)` (Annex B) evaluates the initializer first.
        if let ForTarget::Var(VarKind::Var, Pattern::Name(n), Some(init)) = left {
            self.expr(init)?;
            self.init_name(n, VarKind::Var)?;
        }
        let lexical = matches!(left, ForTarget::Var(k, ..) if k.is_lexical());
        self.for_right(left, right)?;
        self.emit(Op::ForInPrep);
        self.f().ctl.push(Ctl::Slot);
        let (head, end) = (self.label(), self.label());
        self.f().ctl.push(Ctl::Loop {
            brk: end,
            cont: head,
            labels,
        });
        self.bind(head);
        self.emit(Op::ForInNext(end));
        self.for_bind(whole, left, body)?;
        self.stmt(body)?;
        if lexical {
            self.close_scope();
        }
        self.emit(Op::Jump(head));
        self.f().ctl.pop(); // the loop
        self.f().ctl.pop(); // the iterator slot
        self.bind(end);
        self.emit(Op::Pop);
        Ok(())
    }

    /// The names in `own` that a `var` anywhere in `lists` declares as well, in the order of those.
    fn vars_among<'a>(&self, own: &NameList, lists: impl IntoIterator<Item = &'a [Stmt]>) -> CR<NameList> {
        let mut both = NameList::default();
        for stmts in lists {
            each_var(stmts, &self.meter, &mut |n| {
                if own.contains(n) {
                    both.add(n, &self.meter);
                }
            })?;
        }
        Ok(both)
    }

    /// A `var` in a loop body may not redeclare the loop's own `let`/`const` binding.
    fn check_loop_var_conflict(&self, names: &NameList, body: &Stmt) -> CR<()> {
        let both = self.vars_among(names, [std::slice::from_ref(body)])?;
        match names.iter().find(|n| both.contains(n)) {
            Some(n) => already_declared(n),
            None => Ok(()),
        }
    }

    /// `await`: suspend with the value on top of the stack. Resumed with `received mode`: a
    /// fulfillment continues with the value and a rejection throws it.
    fn emit_await(&mut self) {
        self.emit(Op::Yield);
        let next = self.label();
        self.emit(Op::ResumeNext(next));
        self.emit(Op::ResumeThrow(next));
        self.emit(Op::Throw);
        self.bind(next);
    }

    /// `await` that drops a rejection: the value left is `undefined` then.
    fn emit_await_quiet(&mut self) {
        self.emit(Op::Yield);
        let next = self.label();
        self.emit(Op::ResumeNext(next));
        self.emit(Op::ResumeThrow(next));
        self.emit(Op::Pop);
        self.emit(Op::Undef);
        self.bind(next);
    }

    /// Close the `for await` iterator that sits under the top `depth` values, as a loop does
    /// when it is left by `break`, `return` or a jump out: call `return` and await what it gives.
    fn async_iter_close(&mut self, depth: u32) {
        let skip = self.label();
        self.emit(Op::AsyncIterReturn(depth, skip));
        self.emit_await();
        self.emit(Op::AsyncIterCloseCheck);
        self.bind(skip);
    }

    fn for_of(
        &mut self,
        whole: &Stmt,
        left: &ForTarget,
        right: &Expr,
        body: &Stmt,
        labels: Vec<Name>,
        is_await: bool,
    ) -> CR<()> {
        self.set_completion_undefined();
        let lexical = matches!(left, ForTarget::Var(k, ..) if k.is_lexical());
        self.for_right(left, right)?;
        self.emit(if is_await {
            Op::GetAsyncIterator
        } else {
            Op::GetIterator
        });
        self.f().ctl.push(if is_await { Ctl::AsyncIter } else { Ctl::Iter });
        let (head, brk, done, handler) = (self.label(), self.label(), self.label(), self.label());
        self.f().ctl.push(Ctl::Loop {
            brk,
            cont: head,
            labels,
        });
        self.bind(head);
        // An error from `next` or from the result's `done`/`value` does not close the iterator;
        // one from the binding or the body does.
        if is_await {
            // The call to `next` is awaited, and an error from it or from the result does not
            // close the iterator.
            self.emit(Op::AsyncIterCall);
            self.emit_await();
            self.emit(Op::AsyncIterStep(done));
        } else {
            self.emit(Op::IterNext(done));
        }
        self.emit(Op::TryEnterBelow(handler));
        self.f().ctl.push(Ctl::Try);
        let disposal = self.for_bind(whole, left, body)?;
        self.stmt(body)?;
        self.end_disposal(disposal);
        if lexical {
            self.close_scope();
        }
        self.f().ctl.pop(); // the handler
        self.emit(Op::TryLeave);
        self.emit(Op::Jump(head));
        self.f().ctl.pop(); // the loop
        self.f().ctl.pop(); // the iterator
                            // iterator next exception
        self.bind(handler);
        if is_await {
            let skip = self.label();
            self.emit(Op::AsyncIterReturnQuiet(skip));
            self.emit_await_quiet();
            self.emit(Op::Pop);
            self.bind(skip);
        } else {
            self.emit(Op::IterCloseThrow);
        }
        self.emit(Op::Throw);
        // `break` closes the iterator; running out of values does not.
        self.bind(brk);
        if is_await {
            self.async_iter_close(0);
        } else {
            self.emit(Op::IterClose(0));
        }
        self.bind(done);
        self.emit(Op::Pop);
        self.emit(Op::Pop);
        Ok(())
    }

    /// Store the value on top of the stack (popping it) into an assignment target.
    fn assign_to(&mut self, target: &Expr) -> CR<()> {
        match target {
            Expr::Ident(n) => {
                self.store_name(n)?;
                self.emit(Op::Pop);
            }
            Expr::Member(o, n) => {
                self.expr(o)?;
                self.emit(Op::Swap);
                let a = self.atom(n)?;
                self.emit(Op::SetProp(a, 0));
                self.emit(Op::Pop);
            }
            Expr::Index(o, k) => {
                // value -> obj key value
                self.expr(o)?;
                self.expr(k)?;
                self.emit(Op::Rot3);
                self.emit(elem_set(k));
                self.emit(Op::Pop);
            }
            Expr::SuperMember(_) | Expr::SuperIndex(_) => {
                // value -> value proto this key
                self.super_triple(target, false)?;
                let strict = self.strict() as u8;
                self.emit(Op::SuperSet(strict | 2));
            }
            Expr::Call(..) => {
                self.bad_target(target)?;
                self.emit(Op::Pop);
                self.emit(Op::Pop);
            }
            _ => return syntax("Invalid left-hand side in assignment".into()),
        }
        Ok(())
    }

    fn switch(&mut self, whole: &Stmt, d: &Expr, cases: &[Case], labels: Vec<Name>) -> CR<()> {
        self.set_completion_undefined();
        self.expr(d)?;
        let mut decls: Vec<(Name, BKind)> = Vec::new();
        let mut funcs = Vec::new();
        for c in cases {
            for (n, k) in lexical_names(&c.body, &self.meter)? {
                decls.push((n, lexical_kind(k)));
            }
            for g in function_decls(&c.body) {
                decls.push((decl_name(&g).clone(), BKind::Func));
                funcs.push(g);
            }
        }
        self.check_block_functions(&funcs)?;
        // The discriminant stays on the stack while the tests run, then is dropped.
        let scoped = !decls.is_empty();
        if scoped {
            let mut own = NameList::default();
            names_of(&decls).for_each(|n| own.add(n, &self.meter));
            let both = self.vars_among(&own, cases.iter().map(|c| &c.body[..]))?;
            if let Some(n) = own.iter().find(|n| both.contains(n)) {
                return already_declared(n);
            }
            let mut walk = self.free.used_among(own.iter());
            walk.stmt(whole);
            let captured = walk.used();
            own.free(&self.meter);
            self.open_scope(&decls, &captured)?;
            captured.free(&self.meter);
            for g in &funcs {
                let gi = self.function(g, false, None)?;
                self.emit(Op::Closure(gi));
                self.init_name(decl_name(g), VarKind::Var)?;
            }
        }
        let end = self.label();
        let bodies: Vec<Label> = cases.iter().map(|_| self.label()).collect();
        let tramps: Vec<Label> = cases.iter().map(|_| self.label()).collect();
        let mut default = None;
        for (i, c) in cases.iter().enumerate() {
            match &c.test {
                Some(t) => {
                    self.emit(Op::Dup);
                    self.expr(t)?;
                    self.emit(Op::StrictEq);
                    self.emit(Op::JumpIfTrue(tramps[i]));
                }
                None => default = Some(i),
            }
        }
        self.emit(Op::Pop);
        match default {
            Some(i) => self.emit(Op::Jump(bodies[i])),
            None => self.emit(Op::Jump(end)),
        }
        for (i, _) in cases.iter().enumerate() {
            self.bind(tramps[i]);
            self.emit(Op::Pop);
            self.emit(Op::Jump(bodies[i]));
        }
        self.f().ctl.push(Ctl::Switch { brk: end });
        if !labels.is_empty() {
            // `a: switch (..) { break a; }`
            for l in &labels {
                self.f().ctl.push(Ctl::Label {
                    brk: end,
                    name: l.clone(),
                });
            }
        }
        for (i, c) in cases.iter().enumerate() {
            self.bind(bodies[i]);
            if scoped {
                // A jump to this case passes the declarations of the ones before it.
                self.scopes.last_mut().expect("the switch's scope").epoch += 1;
            }
            self.stmts(&c.body)?;
        }
        for _ in &labels {
            self.f().ctl.pop();
        }
        self.f().ctl.pop();
        self.bind(end);
        if scoped {
            self.close_scope();
        }
        Ok(())
    }

    fn try_stmt(&mut self, block: &[Stmt], catch: Option<&Catch>, finally: Option<&[Stmt]>) -> CR<()> {
        let Some(fin) = finally else {
            return self.try_catch(block, catch.expect("a try has a catch or a finally"));
        };
        let f = self.stack.last_mut().expect("a function is being compiled");
        let table = f.fin_tables.len() as u32;
        self.meter.push(&mut f.fin_tables, Vec::new(), FIN_TABLE_BYTES)?;
        let (entry, handler) = (self.label(), self.label());
        self.f().ctl.push(Ctl::FinTry { table, entry });
        self.emit(Op::TryEnter(handler));
        self.f().ctl.push(Ctl::Try);
        match catch {
            Some(c) => self.try_catch(block, c)?,
            None => self.block(block)?,
        }
        self.f().ctl.pop();
        self.emit(Op::TryLeave);
        self.emit(Op::Undef);
        self.emit(Op::Num(KIND_NORMAL as f64));
        self.emit(Op::Jump(entry));
        self.bind(handler);
        self.emit(Op::Num(KIND_THROW as f64));
        self.f().ctl.pop(); // FinTry
        self.bind(entry);
        self.f().ctl.push(Ctl::FinBody);
        // A `finally` block that ends normally leaves the completion value as it was.
        let saved = self.f().next_slot;
        let value = self.f().completion.map(|c| (c, self.alloc_slot()));
        if let Some((c, keep)) = value {
            self.emit(Op::GetLocal(c));
            self.emit(Op::InitLocal(keep));
        }
        self.set_completion_undefined();
        self.block(fin)?;
        if let Some((c, keep)) = value {
            self.emit(Op::GetLocal(keep));
            self.emit(Op::InitLocal(c));
        }
        self.f().next_slot = saved;
        self.f().ctl.pop();
        self.emit(Op::EndFinally(table));
        Ok(())
    }

    fn try_catch(&mut self, block: &[Stmt], catch: &Catch) -> CR<()> {
        let (handler, end) = (self.label(), self.label());
        self.emit(Op::TryEnter(handler));
        self.f().ctl.push(Ctl::Try);
        self.block(block)?;
        self.f().ctl.pop();
        self.emit(Op::TryLeave);
        self.emit(Op::Jump(end));
        self.bind(handler);
        // The exception is on the stack. What the block left as the completion value does not count.
        self.set_completion_undefined();
        match &catch.param {
            Some(pat) => {
                let mut names = NameList::default();
                pat.each_name(&self.meter, &mut |n| names.add(n, &self.meter))?;
                let mut both = NameList::default();
                if !pat.is_simple() {
                    both = self.vars_among(&names, [&catch.body[..]])?;
                }
                let lex = lexical_names(&catch.body, &self.meter)?;
                let funcs = function_decls(&catch.body);
                (lex.iter().map(|(n, _)| n))
                    .chain(funcs.iter().map(|g| decl_name(g)))
                    .filter(|n| names.contains(n))
                    .for_each(|n| both.add(n, &self.meter));
                if let Some(n) = names.iter().find(|n| both.contains(n)) {
                    return already_declared(n);
                }
                drop((lex, funcs));
                let mut walk = self.free.used_among(names.iter());
                walk.stmts(&catch.body);
                walk.pattern(pat);
                let captured = walk.used();
                // A default in a pattern can read a name the pattern has not bound yet.
                let (bkind, kind) = match pat {
                    Pattern::Name(_) => (BKind::Var, VarKind::Var),
                    _ => (BKind::Let, VarKind::Let),
                };
                let decls: Vec<(Name, BKind)> = names.iter().map(|n| (n.clone(), bkind)).collect();
                names.free(&self.meter);
                self.open_scope(&decls, &captured)?;
                captured.free(&self.meter);
                self.scopes.last_mut().expect("the catch's scope").catch = true;
                self.bind_pattern(pat, Bind::Decl(kind))?;
                self.block(&catch.body)?;
                self.close_scope();
            }
            None => {
                self.emit(Op::Pop);
                self.block(&catch.body)?;
            }
        }
        self.bind(end);
        Ok(())
    }

    // ---- expressions --------------------------------------------------------

    /// Push `function this` for a call of `callee`.
    fn push_callee(&mut self, callee: &Expr) -> CR<()> {
        self.chain(callee, true)
    }

    /// An expression with a left operand (`Expr::left`), or any for a call's `function this` (`callee`).
    /// A chain can be long: this goes down it in a loop, compiles the first operand and comes back up.
    fn chain(&mut self, e: &Expr, callee: bool) -> CR<()> {
        const NODE: u64 = 16;
        // Each node of the chain, and whether a call wants `function this` from it.
        let mut nodes: Vec<(&Expr, bool)> = Vec::new();
        let (mut at, mut wants_this) = (e, callee);
        while let Some(left) = at.left() {
            self.meter.push(&mut nodes, (at, wants_this), NODE)?;
            wants_this = match at {
                Expr::Call(..) | Expr::Tagged { .. } => true,
                // `o.m?.()`: the base of the `?.` is still a reference to `m` of `o`.
                Expr::OptBase(_) => wants_this,
                _ => false,
            };
            at = left;
        }
        if wants_this {
            match at {
                // `super.m()` calls with the current `this`.
                Expr::SuperMember(_) | Expr::SuperIndex(_) => {
                    self.expr(at)?;
                    self.emit_this()?;
                }
                // A parenthesized chain, `(a?.b)()`, still calls with `this`.
                Expr::OptChain(inner) => self.opt_chain(inner, ChainKind::Callee)?,
                // A name a `with` object gives is called with that object as `this`.
                Expr::Ident(n) if self.in_with(n) => self.load_callee(n)?,
                other => {
                    self.expr(other)?;
                    self.emit(Op::Undef);
                }
            }
        } else {
            self.expr(at)?;
        }
        for &(node, wants_this) in nodes.iter().rev() {
            self.heap.budget.settle(&self.meter)?;
            self.chain_node(node, wants_this)?;
        }
        self.meter.free(nodes.capacity() as u64 * NODE);
        Ok(())
    }

    /// The rest of a node of a chain, whose left operand has been compiled.
    fn chain_node(&mut self, e: &Expr, wants_this: bool) -> CR<()> {
        match e {
            Expr::Member(_, n) => {
                if wants_this {
                    self.emit(Op::Dup);
                }
                let a = self.atom(n)?;
                self.emit(Op::GetProp(a, 0));
                if wants_this {
                    self.emit(Op::Swap);
                }
                return Ok(());
            }
            Expr::Index(_, k) => {
                if wants_this {
                    self.emit(Op::Dup);
                }
                self.expr(k)?;
                self.emit(elem_get(k));
                if wants_this {
                    self.emit(Op::Swap);
                }
                return Ok(());
            }
            // What is before a `?.`: when it is undefined or null the whole chain stops.
            Expr::OptBase(_) => {
                let short = *self.opt_short.last().expect("an optional base is inside its chain");
                let go_on = self.label();
                if wants_this {
                    // `function this`: look at the function, below the `this`.
                    self.emit(Op::Swap);
                    self.emit(Op::JumpIfNotNullishKeep(go_on));
                    self.emit(Op::Pop);
                } else {
                    self.emit(Op::JumpIfNotNullishKeep(go_on));
                }
                self.emit(Op::Jump(short));
                self.bind(go_on);
                if wants_this {
                    self.emit(Op::Swap);
                }
                return Ok(());
            }
            Expr::Binary(op, _, b) => {
                self.expr(b)?;
                self.emit(binary_op(*op));
            }
            Expr::Logical(op, _, b) => {
                let end = self.label();
                self.emit(logical_jump(*op, end));
                self.expr(b)?;
                self.bind(end);
            }
            Expr::Call(callee, args) if is_direct_eval(callee) => self.eval_call(args)?,
            Expr::Call(_, args) => {
                if args.iter().any(|a| matches!(a, Expr::Spread(_))) {
                    self.spread_args(args)?;
                    self.emit(Op::CallSpread);
                } else {
                    for a in args {
                        self.expr(a)?;
                    }
                    self.emit(Op::Call(args.len() as u32));
                }
            }
            Expr::Tagged {
                tag: _,
                cooked,
                raw,
                exprs,
            } => {
                let flags: String = cooked.iter().map(|c| if c.is_some() { '0' } else { '1' }).collect();
                let site = self.next_template;
                self.next_template += 1;
                let first = self.f().strs.len();
                self.str_append(Chars::from_text(&flags))?;
                for c in cooked {
                    self.str_append(c.clone().unwrap_or_else(Chars::empty))?;
                }
                for r in raw {
                    self.str_append(r.clone())?;
                }
                if first >= (super::code::TEMPLATE_SITE_BIT >> 1) as usize {
                    return unsupported("a function with this many strings");
                }
                self.emit(Op::RegExp(site, super::code::TEMPLATE_SITE_BIT | first as u32));
                for e in exprs {
                    self.expr(e)?;
                }
                self.emit(Op::Call(exprs.len() as u32 + 1));
            }
            _ => unreachable!("the node has a left operand"),
        }
        // Any other value is called with an undefined `this`.
        if wants_this {
            self.emit(Op::Undef);
        }
        Ok(())
    }

    /// A whole optional chain: its value, the pair `function this` for a call, or the result of a
    /// `delete`. When a `?.` in it stops the chain the result is `undefined` (`true` for `delete`).
    fn opt_chain(&mut self, inner: &Expr, kind: ChainKind) -> CR<()> {
        let (short, end) = (self.label(), self.label());
        self.opt_short.push(short);
        let r = match kind {
            ChainKind::Value => self.expr(inner),
            ChainKind::Callee => self.push_callee(inner),
            ChainKind::Delete => self.unary(UnaryOp::Delete, inner),
        };
        self.opt_short.pop();
        r?;
        self.emit(Op::Jump(end));
        self.bind(short);
        match kind {
            ChainKind::Value => self.emit(Op::Undef),
            ChainKind::Callee => {
                self.emit(Op::Undef);
                self.emit(Op::Undef);
            }
            ChainKind::Delete => self.emit(Op::True),
        }
        self.bind(end);
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> CR<()> {
        self.expr_hint(e, None)
    }

    /// An expression; an anonymous function in it is named `hint`.
    fn expr_hint(&mut self, e: &Expr, hint: Option<Atom>) -> CR<()> {
        self.enter()?;
        let r = self.expr_inner(e, hint);
        self.depth -= 1;
        r
    }

    /// The value of a property whose computed key is on top of the stack: an anonymous function or class
    /// gets the key for its name.
    pub(super) fn expr_named_by_key(&mut self, v: &Expr) -> CR<()> {
        match v {
            Expr::Function(f) if f.name.is_none() => {
                self.expr(v)?;
                self.emit(Op::SetFnName(0));
                Ok(())
            }
            Expr::Class(c) => self.class(c, Hinted::Key),
            _ => self.expr(v),
        }
    }

    fn expr_inner(&mut self, e: &Expr, hint: Option<Atom>) -> CR<()> {
        match e {
            Expr::AssignPattern(pat, value) => {
                // `[a, b] = v` is `v`, and the pattern is stored from a copy.
                self.expr(value)?;
                self.emit(Op::Dup);
                self.bind_pattern(pat, Bind::Assign)?;
            }
            Expr::Num(n) => self.emit(Op::Num(*n)),
            Expr::Str(c) => {
                let i = self.str_const(c);
                self.emit(Op::Str(i));
            }
            Expr::BigInt(text) => {
                // The literal's text is kept with the code's strings and read when the op runs. It
                // rides on the regexp op, whose second operand marks it: a variant of its own in
                // `Op` would move the interpreter loop's code and cost every program instructions,
                // and a field in `Code` would charge every program for it.
                let work = crate::bigint::text_ops(text.len() / 9 + 1);
                self.meter.step(crate::bigint::fuel_for(work))?;
                let Some(b) = crate::bigint::Big::parse_literal(text) else {
                    return syntax("Invalid BigInt literal".to_string());
                };
                if b.bit_len() > crate::bigint::MAX_BITS {
                    return syntax("BigInt literal is too large".to_string());
                }
                let text = self.str_const(&Chars::from_text(text));
                self.emit(Op::RegExp(text, super::code::BIGINT_SITE));
            }
            Expr::Regex { pattern, flags } => {
                let Some(fl) = crate::regexp::Flags::parse(&flags.encode_utf16().collect::<Vec<u16>>()) else {
                    return syntax("Invalid regular expression flags".to_string());
                };
                // A literal that cannot compile is an early error of the whole script. One that
                // can is kept: the program is built here, once, and every evaluation shares it.
                let before = self.meter.held();
                let here = self.depth * stack::COMPILE;
                self.meter.enter(here)?;
                let compiled = crate::regexp::compile_metered(pattern, fl, &self.meter);
                self.meter.leave(here);
                self.meter.free(self.meter.held() - before);
                let prog = match compiled {
                    Ok(p) => p,
                    Err(crate::regexp::Error::Syntax(m)) => return syntax(format!("Invalid regular expression: {m}")),
                    Err(crate::regexp::Error::Unsupported(w)) => return unsupported(w),
                    Err(crate::regexp::Error::Stopped(t)) => return Err(t.into()),
                };
                let site = {
                    self.meter.hold(2 * prog.mem_bytes())?;
                    let f = self.f();
                    f.regexps.push(std::rc::Rc::new(prog));
                    f.regexps.len() as u32 - 1
                };
                let p = self.str_const(&Chars::from_units(pattern));
                self.emit(Op::RegExp(site, p));
            }
            Expr::Bool(true) => self.emit(Op::True),
            Expr::Bool(false) => self.emit(Op::False),
            Expr::Null => self.emit(Op::Null),
            Expr::This => self.emit_this()?,
            Expr::Class(c) => self.class(c, Hinted::Name(hint))?,
            Expr::ImportMeta => self.emit(Op::ImportMeta),
            Expr::ImportCall(specifier, options) => {
                self.expr(specifier)?;
                match options {
                    Some(o) => self.expr(o)?,
                    None => self.emit(Op::Undef),
                }
                self.emit(Op::ImportCall);
            }
            Expr::NewTarget => {
                if self.f().arrow {
                    self.load_name(&Name::from("%nt"))?;
                } else {
                    self.emit(Op::NewTarget);
                }
            }
            Expr::SuperCall(args) => {
                let cell = self.super_start()?;
                if args.iter().any(|a| matches!(a, Expr::Spread(_))) {
                    self.spread_args(args)?;
                    self.super_finish(1, true, cell)?;
                } else {
                    for a in args {
                        self.expr(a)?;
                    }
                    self.super_finish(args.len(), false, cell)?;
                }
            }
            Expr::SuperForward(rest) => {
                let cell = self.super_start()?;
                self.expr(rest)?;
                self.super_finish(1, true, cell)?;
            }
            Expr::SuperMember(n) => {
                self.super_base()?;
                let a = self.atom(n)?;
                self.emit_this()?;
                self.emit(Op::SuperGetProp(a));
            }
            Expr::SuperIndex(k) => {
                // `this` is read before the key is evaluated, so `super[super()]` fails on it.
                self.super_base()?;
                self.emit_this()?;
                self.expr(k)?;
                self.emit(Op::SuperGetElem);
            }
            Expr::DefineField(k, v) => {
                self.emit(Op::This);
                self.expr(k)?;
                self.emit(Op::ToKey);
                match v {
                    None => self.emit(Op::Undef),
                    Some(v) => {
                        // A constant key names an anonymous function or class through the hint;
                        // a computed one names it when it is made.
                        let hint = match &**k {
                            Expr::Str(c) => Some(self.text_atom(c)?),
                            Expr::Num(n) => {
                                let s = number_to_string(*n);
                                Some(self.atom(&Name::from(s))?)
                            }
                            _ => None,
                        };
                        self.field_value(v, hint)?;
                    }
                }
                // The object stays as the expression's value; the statement around it pops it.
                self.emit(Op::DefField);
            }
            Expr::Ident(n) | Expr::PrivKey(n) => self.load_name(n)?,
            Expr::PrivIn(k, o) => {
                self.expr(k)?;
                self.expr(o)?;
                self.emit(Op::PrivIn);
            }
            Expr::PrivDefine(kind, name, a, b) => {
                self.emit_this()?;
                self.load_name(name)?;
                match kind {
                    PrivKind::Field => match a {
                        None => self.emit(Op::Undef),
                        Some(v) => {
                            let at = self.atom(name)?;
                            // The hint names an anonymous function or class `#x`.
                            self.field_value(v, Some(at))?;
                        }
                    },
                    PrivKind::Method => match a {
                        Some(v) => self.expr(v)?,
                        None => self.emit(Op::Undef),
                    },
                    PrivKind::Accessor => {
                        for v in [a, b] {
                            match v {
                                Some(v) => self.expr(v)?,
                                None => self.emit(Op::Undef),
                            }
                        }
                    }
                }
                self.emit(Op::PrivDef(match kind {
                    PrivKind::Field => 0,
                    PrivKind::Method => 1,
                    PrivKind::Accessor => 2,
                }));
                // `this` stays as the expression's value, as for a public field.
            }
            Expr::Array(items) => {
                self.emit(Op::NewArray);
                for it in items {
                    match it {
                        Some(Expr::Spread(e)) => {
                            self.expr(e)?;
                            self.emit(Op::GetIterator);
                            self.emit(Op::ArraySpread);
                        }
                        Some(e) => {
                            self.expr(e)?;
                            self.emit(Op::ArrayPush);
                        }
                        None => self.emit(Op::ArrayHole),
                    }
                }
            }
            Expr::Spread(_) => return syntax("unexpected spread element".into()),
            Expr::Object(props) => {
                // A method that uses `super` reads the literal as its home object: the literal keeps
                // itself in a hidden variable for as long as it is being built.
                let home_n: Name = Name::from("%home");
                let has_methods = props
                    .iter()
                    .any(|p| matches!(p, Prop::Method(..) | Prop::Get(..) | Prop::Set(..)));
                let mut used = Reads::default();
                if has_methods {
                    let mut walk = self.free.used_among([&home_n]);
                    walk.expr(e);
                    used = walk.used();
                }
                let home = used.contains(&home_n);
                if home {
                    self.open_scope(&[(home_n.clone(), BKind::Var)], &used)?;
                }
                used.free(&self.meter);
                self.emit(Op::NewObject);
                if home {
                    self.emit(Op::Dup);
                    self.init_name(&home_n, VarKind::Var)?;
                }
                for p in props {
                    match p {
                        Prop::Spread(src) => {
                            self.expr(src)?;
                            self.emit(Op::ObjSpread);
                        }
                        Prop::ShorthandInit(..) => {
                            return syntax("Invalid shorthand property initializer".into());
                        }
                        Prop::Init(PropKey::Computed(ke), v) => {
                            self.expr(ke)?;
                            self.emit(Op::ToKey);
                            self.expr_named_by_key(v)?;
                            self.emit(Op::InitElem);
                        }
                        Prop::Method(k, f) => {
                            let hint = match k {
                                PropKey::Computed(ke) => {
                                    self.expr(ke)?;
                                    self.emit(Op::ToKey);
                                    None
                                }
                                _ => Some(self.key_atom(k)?),
                            };
                            self.role = FnRole {
                                home: 3,
                                ..FnRole::default()
                            };
                            let idx = self.function(f, true, hint)?;
                            if let Some(c) = self.codes[idx as usize].as_mut() {
                                c.is_method = true;
                            }
                            self.emit(Op::Closure(idx));
                            match hint {
                                Some(a) => self.emit(Op::InitProp(a)),
                                None => {
                                    self.emit(Op::SetFnName(0));
                                    self.emit(Op::InitElem);
                                }
                            }
                        }
                        Prop::Init(k, v) => {
                            let is_proto = matches!(k, PropKey::Name(n) if &**n == "__proto__")
                                || matches!(k, PropKey::Str(c) if c.to_rust_string() == "__proto__");
                            if is_proto {
                                self.expr(v)?;
                                self.emit(Op::InitProto);
                            } else {
                                let a = self.key_atom(k)?;
                                self.expr_hint(v, Some(a))?;
                                self.emit(Op::InitProp(a));
                            }
                        }
                        Prop::Get(k, f) | Prop::Set(k, f) => {
                            let get = matches!(p, Prop::Get(..));
                            let a = match k {
                                PropKey::Computed(ke) => {
                                    self.expr(ke)?;
                                    self.emit(Op::ToKey);
                                    None
                                }
                                _ => Some(self.key_atom(k)?),
                            };
                            let name = match a {
                                Some(a) => Some(self.accessor_name(a, get)?),
                                None => None,
                            };
                            self.role = FnRole {
                                home: 3,
                                ..FnRole::default()
                            };
                            let idx = self.function(f, true, name)?;
                            if let Some(c) = self.codes[idx as usize].as_mut() {
                                c.is_method = true;
                            }
                            self.emit(Op::Closure(idx));
                            match a {
                                Some(a) => self.emit(if get { Op::InitGetter(a) } else { Op::InitSetter(a) }),
                                None => {
                                    self.emit(Op::SetFnName(if get { 1 } else { 2 }));
                                    self.emit(if get { Op::InitGetterElem } else { Op::InitSetterElem });
                                }
                            }
                        }
                    }
                }
                if home {
                    self.close_scope();
                }
            }
            Expr::Function(f) => {
                let idx = self.function(f, true, hint)?;
                self.emit(Op::Closure(idx));
            }
            Expr::Template { quasis, exprs } => {
                let s = self.str_const(&quasis[0]);
                self.emit(Op::Str(s));
                for (i, e) in exprs.iter().enumerate() {
                    self.expr(e)?;
                    self.emit(Op::ToStr);
                    self.emit(Op::Add);
                    let q = &quasis[i + 1];
                    if !q.is_empty() {
                        let s = self.str_const(q);
                        self.emit(Op::Str(s));
                        self.emit(Op::Add);
                    }
                }
            }
            Expr::Unary(op, a) => self.unary(*op, a)?,
            Expr::Update {
                increment,
                prefix,
                target,
            } => self.update(*increment, *prefix, target)?,
            Expr::Binary(..)
            | Expr::Logical(..)
            | Expr::Member(..)
            | Expr::Index(..)
            | Expr::Call(..)
            | Expr::Tagged { .. }
            | Expr::OptBase(_) => self.chain(e, false)?,
            Expr::Assign { op, target, value } => self.assign(*op, target, value)?,
            Expr::Cond(arms, other) => {
                let end = self.label();
                for (i, (test, value)) in arms.iter().enumerate() {
                    if i > 0 {
                        self.heap.budget.settle(&self.meter)?;
                    }
                    self.expr(test)?;
                    let next = self.label();
                    self.emit(Op::JumpIfFalse(next));
                    self.expr(value)?;
                    self.emit(Op::Jump(end));
                    self.bind(next);
                }
                self.expr(other)?;
                self.bind(end);
            }
            Expr::OptChain(inner) => self.opt_chain(inner, ChainKind::Value)?,
            Expr::New(callee, args) => {
                self.expr(callee)?;
                if args.iter().any(|a| matches!(a, Expr::Spread(_))) {
                    self.spread_args(args)?;
                    self.emit(Op::NewSpread);
                } else {
                    for a in args {
                        self.expr(a)?;
                    }
                    self.emit(Op::New(args.len() as u32));
                }
            }
            Expr::Yield(arg, false) => {
                match arg {
                    Some(e) => self.expr(e)?,
                    None => self.emit(Op::Undef),
                }
                let async_gen = self.f().async_gen;
                if async_gen {
                    // `yield v` in an async generator awaits `v` first.
                    self.emit_await();
                    self.emit(Op::YieldAsync);
                } else {
                    self.emit(Op::Yield);
                }
                // Resumed with `received mode`: `next` continues with the value, `throw` throws it,
                // and `return` returns it through any `finally` blocks around the `yield` (an async
                // generator awaits the value it is asked to return).
                let (next, ret) = (self.label(), self.label());
                self.emit(Op::ResumeNext(next));
                self.emit(Op::ResumeThrow(ret));
                self.emit(Op::Throw);
                self.bind(ret);
                if async_gen {
                    self.emit_await();
                }
                self.yield_return()?;
                self.bind(next);
            }
            Expr::Await(e) => {
                self.expr(e)?;
                // The same suspension a `yield` makes; the driver of an async function treats it as
                // an `await`.
                self.emit_await();
            }
            Expr::Yield(Some(e), true) if self.f().async_gen => {
                // `yield*` in an async generator: a loop over the delegate with `[iterator next
                // received mode]` on the stack, every step awaited (the spec's algorithm).
                self.expr(e)?;
                self.emit(Op::GetAsyncIterator);
                self.emit(Op::Undef);
                self.emit(Op::Num(0.0));
                let (lp, step_exit, ret_nomethod, nothrow, ret_exit, end, ok) = (
                    self.label(),
                    self.label(),
                    self.label(),
                    self.label(),
                    self.label(),
                    self.label(),
                    self.label(),
                );
                self.bind(lp);
                self.emit(Op::AsyncYsCall(ret_nomethod, nothrow));
                self.emit_await();
                self.emit(Op::AsyncYsStep(step_exit));
                // Not done: yield the value as it is (it is not awaited again), then take what
                // the consumer sends.
                self.emit(Op::Swap);
                self.emit(Op::Pop);
                self.emit(Op::YieldAsync);
                self.emit(Op::AsyncYsUnwrap(lp));
                // A `return` is awaited; if that rejects it becomes a throw.
                self.emit(Op::Swap);
                self.emit(Op::Yield);
                self.emit(Op::ResumeNext(ok));
                self.emit(Op::ResumeThrow(ok));
                self.emit(Op::Swap);
                self.emit(Op::Pop);
                self.emit(Op::Num(1.0));
                self.emit(Op::Swap);
                self.bind(ok);
                self.emit(Op::Swap);
                self.emit(Op::Jump(lp));
                // The delegate finished.
                self.bind(step_exit);
                self.emit(Op::AsyncYsFinish(ret_exit));
                self.emit(Op::Nip(1));
                self.emit(Op::Nip(1));
                self.emit(Op::Jump(end));
                self.bind(ret_exit);
                self.emit(Op::Nip(1));
                self.emit(Op::Nip(1));
                self.yield_return()?;
                // No `return` method: return what was received, awaited.
                self.bind(ret_nomethod);
                self.emit_await();
                self.emit(Op::Nip(1));
                self.emit(Op::Nip(1));
                self.yield_return()?;
                // No `throw` method: close the delegate, then complain.
                self.bind(nothrow);
                self.emit(Op::Pop);
                let skip = self.label();
                self.emit(Op::AsyncIterReturn(0, skip));
                self.emit_await();
                self.emit(Op::AsyncIterCloseCheck);
                self.bind(skip);
                self.emit(Op::AsyncYsNoThrow);
                self.bind(end);
            }
            Expr::Yield(_, true) if self.f().async_gen => return unsupported("yield* in an async generator"),
            Expr::Yield(arg, true) => {
                let Some(e) = arg else {
                    unreachable!("yield* has an operand")
                };
                self.expr(e)?;
                self.emit(Op::GetIterator);
                self.emit(Op::Undef);
                self.emit(Op::Num(0.0));
                let (ret, end) = (self.label(), self.label());
                self.emit(Op::YieldStar(ret));
                self.emit(Op::Jump(end));
                self.bind(ret);
                self.yield_return()?;
                self.bind(end);
            }
            Expr::Seq(es) => {
                for (i, e) in es.iter().enumerate() {
                    self.expr(e)?;
                    if i + 1 < es.len() {
                        self.emit(Op::Pop);
                    }
                }
            }
        }
        Ok(())
    }

    /// Evaluate call arguments, at least one a spread, into one array.
    fn spread_args(&mut self, args: &[Expr]) -> CR<()> {
        self.emit(Op::NewArray);
        for a in args {
            match a {
                Expr::Spread(e) => {
                    self.expr(e)?;
                    self.emit(Op::GetIterator);
                    self.emit(Op::ArraySpread);
                }
                e => {
                    self.expr(e)?;
                    self.emit(Op::ArrayPush);
                }
            }
        }
        Ok(())
    }

    fn unary(&mut self, op: UnaryOp, a: &Expr) -> CR<()> {
        match op {
            UnaryOp::Typeof => {
                if let Expr::Ident(n) = a {
                    if self.may_be_added(n) {
                        return self.load_added(n, true);
                    }
                    return self.typeof_own(n);
                }
                self.expr(a)?;
                self.emit(Op::Typeof);
            }
            UnaryOp::Void => {
                self.expr(a)?;
                self.emit(Op::Pop);
                self.emit(Op::Undef);
            }
            UnaryOp::Delete => match a {
                Expr::OptChain(inner) => self.opt_chain(inner, ChainKind::Delete)?,
                Expr::Member(o, n) => {
                    self.expr(o)?;
                    let at = self.atom(n)?;
                    self.emit(Op::DeleteProp(at));
                }
                Expr::Index(o, k) => {
                    self.expr(o)?;
                    self.expr(k)?;
                    self.emit(Op::DeleteElem);
                }
                Expr::Ident(n) if self.may_be_added(n) => self.delete_added(n)?,
                Expr::Ident(n) => match self.resolve(n)? {
                    Res::Global => {
                        let at = self.atom(n)?;
                        self.emit(Op::DeleteGlobal(at));
                    }
                    _ => self.emit(Op::False),
                },
                // `this` is read first (it may be unbound), then the key is evaluated, then the error.
                Expr::SuperMember(_) => {
                    self.emit_this()?;
                    self.emit(Op::Pop);
                    self.emit(Op::SuperDelete);
                }
                Expr::SuperIndex(k) => {
                    self.emit_this()?;
                    self.emit(Op::Pop);
                    self.expr(k)?;
                    self.emit(Op::Pop);
                    self.emit(Op::SuperDelete);
                }
                other => {
                    self.expr(other)?;
                    self.emit(Op::Pop);
                    self.emit(Op::True);
                }
            },
            UnaryOp::Neg => {
                self.expr(a)?;
                self.emit(Op::Neg);
            }
            UnaryOp::Plus => {
                self.expr(a)?;
                self.emit(Op::Plus);
            }
            UnaryOp::Not => {
                self.expr(a)?;
                self.emit(Op::Not);
            }
            UnaryOp::BitNot => {
                self.expr(a)?;
                self.emit(Op::BitNot);
            }
        }
        Ok(())
    }

    fn update(&mut self, increment: bool, prefix: bool, target: &Expr) -> CR<()> {
        let step = if increment { Op::Inc } else { Op::Dec };
        match target {
            Expr::Ident(n) if self.may_be_added(n) => {
                let saved = self.f().next_slot;
                let at = self.find_added(n)?;
                self.load_found(n, at)?;
                if !prefix {
                    self.emit(Op::ToNumeric);
                    self.emit(Op::Dup);
                }
                self.emit(step);
                self.store_found(n, at)?;
                if !prefix {
                    self.emit(Op::Pop);
                }
                self.f().next_slot = saved;
            }
            Expr::Ident(n) => {
                self.load_name(n)?;
                if prefix {
                    self.emit(step);
                    self.store_name(n)?;
                } else {
                    self.emit(Op::ToNumeric);
                    self.emit(Op::Dup);
                    self.emit(step);
                    self.store_name(n)?;
                    self.emit(Op::Pop);
                }
            }
            Expr::Member(o, n) => {
                let a = self.atom(n)?;
                self.expr(o)?;
                self.emit(Op::Dup);
                self.emit(Op::GetProp(a, 0));
                if prefix {
                    self.emit(step);
                    self.emit(Op::SetProp(a, 0));
                } else {
                    self.emit(Op::ToNumeric);
                    self.emit(Op::Insert1);
                    self.emit(step);
                    self.emit(Op::SetProp(a, 0));
                    self.emit(Op::Pop);
                }
            }
            Expr::Index(o, k) => {
                self.expr(o)?;
                self.expr(k)?;
                self.emit(Op::Dup2);
                self.emit(elem_get(k));
                if prefix {
                    self.emit(step);
                    self.emit(elem_set(k));
                } else {
                    self.emit(Op::ToNumeric);
                    self.emit(Op::Insert2);
                    self.emit(step);
                    self.emit(elem_set(k));
                    self.emit(Op::Pop);
                }
            }
            Expr::SuperMember(_) | Expr::SuperIndex(_) => {
                self.super_triple(target, true)?;
                let strict = self.strict() as u8;
                self.emit(Op::SuperGetKeep);
                if prefix {
                    self.emit(step);
                    self.emit(Op::SuperSet(strict));
                } else {
                    self.emit(Op::ToNumeric);
                    self.emit(Op::Insert3);
                    self.emit(step);
                    self.emit(Op::SuperSet(strict));
                    self.emit(Op::Pop);
                }
            }
            Expr::Call(..) => self.bad_target(target)?,
            _ => return syntax("Invalid left-hand side expression in postfix operation".into()),
        }
        Ok(())
    }

    /// A call where something is assigned to, which sloppy code may have (`Parser::check_target`): it is made, and
    /// then it is a ReferenceError. What comes after is compiled for its errors, and as if the call's value were there.
    fn bad_target(&mut self, call: &Expr) -> CR<()> {
        self.expr(call)?;
        self.emit(Op::BadTarget);
        Ok(())
    }

    fn assign(&mut self, op: AssignOp, target: &Expr, value: &Expr) -> CR<()> {
        match target {
            Expr::Ident(n) if self.may_be_added(n) => {
                // Where the name is comes first: an `eval` in the value may add it closer by.
                let saved = self.f().next_slot;
                let at = self.find_added(n)?;
                let hint = self.name_hint(n)?;
                let end = self.label();
                match op {
                    AssignOp::Assign => self.expr_hint(value, hint)?,
                    AssignOp::Op(b) => {
                        self.load_found(n, at)?;
                        self.expr(value)?;
                        self.emit(binary_op(b));
                    }
                    AssignOp::Logical(l) => {
                        self.load_found(n, at)?;
                        self.emit(logical_jump(l, end));
                        self.expr_hint(value, hint)?;
                    }
                }
                self.store_found(n, at)?;
                self.bind(end);
                self.f().next_slot = saved;
            }
            Expr::Ident(n) => match op {
                AssignOp::Assign => {
                    let hint = self.name_hint(n)?;
                    self.expr_hint(value, hint)?;
                    self.store_name(n)?;
                }
                AssignOp::Op(b) => {
                    self.load_name(n)?;
                    self.expr(value)?;
                    self.emit(binary_op(b));
                    self.store_name(n)?;
                }
                AssignOp::Logical(l) => {
                    self.load_name(n)?;
                    let end = self.label();
                    self.emit(logical_jump(l, end));
                    let hint = self.name_hint(n)?;
                    self.expr_hint(value, hint)?;
                    self.store_name(n)?;
                    self.bind(end);
                }
            },
            Expr::Member(o, n) => {
                let a = self.atom(n)?;
                self.expr(o)?;
                match op {
                    AssignOp::Assign => {
                        self.expr(value)?;
                        self.emit(Op::SetProp(a, 0));
                    }
                    AssignOp::Op(b) => {
                        self.emit(Op::Dup);
                        self.emit(Op::GetProp(a, 0));
                        self.expr(value)?;
                        self.emit(binary_op(b));
                        self.emit(Op::SetProp(a, 0));
                    }
                    AssignOp::Logical(l) => {
                        self.emit(Op::Dup);
                        self.emit(Op::GetProp(a, 0));
                        let (short, end) = (self.label(), self.label());
                        self.emit(logical_jump(l, short));
                        self.expr(value)?;
                        self.emit(Op::SetProp(a, 0));
                        self.emit(Op::Jump(end));
                        self.bind(short);
                        self.emit(Op::Swap);
                        self.emit(Op::Pop);
                        self.bind(end);
                    }
                }
            }
            Expr::Index(o, k) => {
                self.expr(o)?;
                self.expr(k)?;
                match op {
                    AssignOp::Assign => {
                        self.expr(value)?;
                        self.emit(elem_set(k));
                    }
                    AssignOp::Op(b) => {
                        self.emit(Op::Dup2);
                        self.emit(elem_get(k));
                        self.expr(value)?;
                        self.emit(binary_op(b));
                        self.emit(elem_set(k));
                    }
                    AssignOp::Logical(l) => {
                        self.emit(Op::Dup2);
                        self.emit(elem_get(k));
                        let (short, end) = (self.label(), self.label());
                        self.emit(logical_jump(l, short));
                        self.expr(value)?;
                        self.emit(elem_set(k));
                        self.emit(Op::Jump(end));
                        self.bind(short);
                        self.emit(Op::Swap);
                        self.emit(Op::Pop);
                        self.emit(Op::Swap);
                        self.emit(Op::Pop);
                        self.bind(end);
                    }
                }
            }
            Expr::SuperMember(_) | Expr::SuperIndex(_) => {
                self.super_triple(target, op != AssignOp::Assign)?;
                let strict = self.strict() as u8;
                match op {
                    AssignOp::Assign => {
                        self.expr(value)?;
                        self.emit(Op::SuperSet(strict));
                    }
                    AssignOp::Op(b) => {
                        self.emit(Op::SuperGetKeep);
                        self.expr(value)?;
                        self.emit(binary_op(b));
                        self.emit(Op::SuperSet(strict));
                    }
                    AssignOp::Logical(l) => {
                        self.emit(Op::SuperGetKeep);
                        let (short, end) = (self.label(), self.label());
                        self.emit(logical_jump(l, short));
                        self.expr(value)?;
                        self.emit(Op::SuperSet(strict));
                        self.emit(Op::Jump(end));
                        self.bind(short);
                        // proto this key current -> current
                        for _ in 0..3 {
                            self.emit(Op::Nip(1));
                        }
                        self.bind(end);
                    }
                }
            }
            Expr::Call(..) => {
                self.bad_target(target)?;
                self.expr(value)?;
                self.emit(Op::Pop);
            }
            _ => return syntax("Invalid left-hand side in assignment".into()),
        }
        Ok(())
    }
}

/// The op that reads `o[k]`: a private name reads the private member instead.
fn elem_get(k: &Expr) -> Op {
    if matches!(k, Expr::PrivKey(_)) {
        Op::PrivGet
    } else {
        Op::GetElem
    }
}

fn elem_set(k: &Expr) -> Op {
    if matches!(k, Expr::PrivKey(_)) {
        Op::PrivSet
    } else {
        Op::SetElem
    }
}

fn logical_jump(l: LogicalOp, to: Label) -> Op {
    match l {
        LogicalOp::And => Op::JumpIfFalseKeep(to),
        LogicalOp::Or => Op::JumpIfTrueKeep(to),
        LogicalOp::Coalesce => Op::JumpIfNotNullishKeep(to),
    }
}

fn binary_op(op: BinaryOp) -> Op {
    match op {
        BinaryOp::Add => Op::Add,
        BinaryOp::Sub => Op::Sub,
        BinaryOp::Mul => Op::Mul,
        BinaryOp::Div => Op::Div,
        BinaryOp::Rem => Op::Rem,
        BinaryOp::Exp => Op::Exp,
        BinaryOp::Shl => Op::Shl,
        BinaryOp::Shr => Op::Shr,
        BinaryOp::UShr => Op::UShr,
        BinaryOp::BitAnd => Op::BitAnd,
        BinaryOp::BitOr => Op::BitOr,
        BinaryOp::BitXor => Op::BitXor,
        BinaryOp::Lt => Op::Lt,
        BinaryOp::Gt => Op::Gt,
        BinaryOp::Le => Op::Le,
        BinaryOp::Ge => Op::Ge,
        BinaryOp::Eq => Op::Eq,
        BinaryOp::Ne => Op::Ne,
        BinaryOp::StrictEq => Op::StrictEq,
        BinaryOp::StrictNe => Op::StrictNe,
        BinaryOp::In => Op::In,
        BinaryOp::Instanceof => Op::Instanceof,
    }
}
