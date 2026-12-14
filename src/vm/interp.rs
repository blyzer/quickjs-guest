//! Stack interpreter.
//!
//! One [`Budget`] is shared by every frame. After a host effect, an
//! unsupported operation is an error: the program is not started again on
//! QuickJS. Function calls use the session function store.

use super::compile::{Compiled, EnvSrc, Op};
use super::value::{
    display, relate, strict_equal, to_number, to_number_string, truthy, Frame, HostFn, Kind, RelOp,
    Value,
};
use super::{Budget, Fail, Machine};

pub struct Executed {
    pub value: Result<Value, Fail>,
    pub bindings: Vec<super::value::Binding>,
}

pub fn run(machine: &mut Machine, program: &Compiled, session: u32) -> Executed {
    machine.budget.steps = 0;
    machine.budget.effects = false;
    machine.live_consts = program.consts.clone();
    machine.cells.extend(program.cells.iter().copied());
    machine.frames.push(Frame {
        stack: Vec::new(),
        bindings: program.slots.clone(),
        this: Value::Undef,
        boxes: Vec::new(),
        env: Vec::new(),
        promise: None,
    });
    let index = machine.frames.len() - 1;
    let value = drive(machine, Source::Script(program), index, session, false, 0);
    machine.live_consts.clear();
    let frame = machine.frames.pop().expect("script frame");
    Executed {
        value,
        bindings: frame.bindings,
    }
}

pub fn call(
    machine: &mut Machine,
    session: u32,
    id: u16,
    this: Value,
    args: &[Value],
) -> Result<Value, Fail> {
    if machine.frames.is_empty() {
        machine.budget.steps = 0;
    }
    invoke(machine, session, id, this, args)
}

fn invoke(
    machine: &mut Machine,
    session: u32,
    id: u16,
    this: Value,
    args: &[Value],
) -> Result<Value, Fail> {
    invoke_with(machine, session, id, Vec::new(), this, args)
}

/// Call a function made by a `MakeClosure`, over the boxes it captured.
pub fn call_closure_id(
    machine: &mut Machine,
    session: u32,
    closure: u32,
    this: Value,
    args: &[Value],
) -> Result<Value, Fail> {
    let Some(func) = machine.closure_function(closure) else {
        return Err(Fail::Error("TypeError: function is gone".to_string()));
    };
    let env = machine.closure_env(closure);
    invoke_with(machine, session, func, env, this, args)
}

fn invoke_with(
    machine: &mut Machine,
    session: u32,
    id: u16,
    env: Vec<u32>,
    this: Value,
    args: &[Value],
) -> Result<Value, Fail> {
    let Some(func) = machine.functions.get(id as usize) else {
        return Err(Fail::Unsupported);
    };
    let is_async = func.is_async;
    if machine.frames.len() <= 1 {
        machine.stack_base = stack_address();
    }
    if machine.frames.len() >= MAX_FRAMES || stack_used(machine) > STACK_BUDGET {
        return Err(Fail::Error(
            "RangeError: Maximum call stack size exceeded".to_string(),
        ));
    }
    let param_slots = func.param_slots.clone();
    let mut bindings = func.slots.clone();
    let box_consts = func.boxes.clone();
    for (index, arg) in args.iter().enumerate().take(param_slots.len()) {
        let slot = param_slots[index];
        if let Some(binding) = bindings.get_mut(slot) {
            binding.value = *arg;
            binding.init = true;
        }
    }
    if machine.collection_due() {
        let mut values = args.to_vec();
        values.push(this);
        machine.collect(&values, &env);
    }
    let boxes: Vec<u32> = box_consts
        .iter()
        .map(|constant| machine.new_box(*constant))
        .collect();
    // An `async` call returns a promise, made before the body runs.
    let promise = if is_async {
        Some(unsafe { crate::promise_new(session) }?)
    } else {
        None
    };
    machine.frames.push(Frame {
        stack: Vec::new(),
        bindings,
        this,
        boxes,
        env,
        promise: promise.map(|(_, ids)| ids),
    });
    let index = machine.frames.len() - 1;
    let value = drive(machine, Source::Fun(id), index, session, true, 0);
    let Some((result, (_, resolve, reject))) = promise else {
        machine.frames.pop();
        return value;
    };
    if matches!(value, Err(Fail::Suspended)) {
        // The frame is saved. The caller gets the promise.
        return Ok(result);
    }
    machine.frames.pop();
    finish_async(session, resolve, reject, value)?;
    Ok(result)
}

/// Suspend the running `async` call on the value on top of its stack. The
/// frame is saved to continue at `next`. Gives `Suspended` when it worked, so
/// the call that was running unwinds, or the error that stopped it.
#[inline(never)]
fn await_step(machine: &mut Machine, index: usize, session: u32, func: u16, next: usize) -> Fail {
    let Ok(value) = pop(machine, index) else {
        return oom();
    };
    if machine.frames[index].promise.is_none() || index + 1 != machine.frames.len() {
        return Fail::Unsupported;
    }
    // Whatever runs after this cannot be undone, or run again.
    machine.budget.effects = true;
    let Some(frame) = machine.frames.pop() else {
        return oom();
    };
    let id = machine.park(frame, next, func);
    match unsafe { crate::await_register(session, id, value) } {
        Ok(()) => Fail::Suspended,
        Err(error) => {
            if let Some(item) = machine.unpark(id) {
                machine.frames.push(item.frame);
            }
            error
        }
    }
}

/// Settle an `async` call's promise with how its body ended. A script error
/// rejects it. Anything else, such as a budget limit, is not the script's to
/// catch.
fn finish_async(
    session: u32,
    resolve: u32,
    reject: u32,
    result: Result<Value, Fail>,
) -> Result<(), Fail> {
    match result {
        Ok(value) => unsafe { crate::promise_resolve(session, resolve, value) },
        Err(Fail::Thrown(id)) => unsafe { crate::promise_reject_held(session, reject, id) },
        Err(Fail::Error(text)) if script_error(&text) => unsafe {
            crate::promise_reject_text(session, reject, &text)
        },
        Err(other) => Err(other),
    }
}

fn script_error(text: &str) -> bool {
    ["TypeError", "RangeError", "ReferenceError", "SyntaxError"]
        .iter()
        .any(|name| text.starts_with(&format!("{name}: ")))
}

/// Continue a call suspended at an `await`, with the value it produced.
pub fn resume(machine: &mut Machine, session: u32, id: u32, value: Value) -> Result<(), Fail> {
    let Some(item) = machine.unpark(id) else {
        return Ok(());
    };
    let Some((_, resolve, reject)) = item.frame.promise else {
        return Ok(());
    };
    if machine.frames.is_empty() {
        machine.budget.steps = 0;
    }
    if machine.frames.len() <= 1 {
        machine.stack_base = stack_address();
    }
    let mut frame = item.frame;
    frame.stack.push(value);
    machine.frames.push(frame);
    let index = machine.frames.len() - 1;
    let result = drive(machine, Source::Fun(item.func), index, session, true, item.ip);
    if matches!(result, Err(Fail::Suspended)) {
        return Ok(());
    }
    machine.frames.pop();
    finish_async(session, resolve, reject, result)
}

const MAX_FRAMES: usize = 1024;

/// How much of the native stack nested calls may use before a `RangeError`.
/// The module's stack is 1 MiB, shared with QuickJS and the host calls under
/// this one, so a deep chain stops well short of it instead of trapping.
const STACK_BUDGET: usize = 880 * 1024;

#[inline(never)]
fn stack_address() -> usize {
    let marker = 0u8;
    std::hint::black_box(&marker) as *const u8 as usize
}

fn stack_used(machine: &Machine) -> usize {
    machine.stack_base.saturating_sub(stack_address())
}

enum Source<'a> {
    Script(&'a Compiled),
    Fun(u16),
}

fn drive(
    machine: &mut Machine,
    source: Source<'_>,
    index: usize,
    session: u32,
    function_body: bool,
    start_ip: usize,
) -> Result<Value, Fail> {
    let mut ip = start_ip;
    loop {
        // Drop held QuickJS values that no frame still names. The operand
        // stack and bindings are traced, so this is safe between instructions.
        unsafe { crate::sweep_held(session) };
        let op = match source {
            Source::Script(program) => program.code.get(ip).copied(),
            Source::Fun(id) => machine
                .functions
                .get(id as usize)
                .and_then(|func| func.code.get(ip).copied()),
        };
        let Some(op) = op else {
            return if function_body {
                Ok(Value::Undef)
            } else {
                Ok(machine.frames[index].stack.pop().unwrap_or(Value::Undef))
            };
        };
        charge(&mut machine.budget, session)?;
        match op {
            Op::Const(slot) => {
                let value = const_at(machine, &source, slot)?;
                machine.frames[index].stack.push(value);
            }
            Op::Load(slot) => {
                let loaded = {
                    let binding = machine.frames[index]
                        .bindings
                        .get(slot as usize)
                        .ok_or_else(oom)?;
                    if !binding.init {
                        return Err(Fail::Error(format!(
                            "ReferenceError: Cannot access '{}' before initialization",
                            binding.name
                        )));
                    }
                    if binding.live {
                        None
                    } else {
                        Some(binding.value)
                    }
                };
                let value = if let Some(value) = loaded {
                    value
                } else {
                    let name = machine.frames[index].bindings[slot as usize].name.clone();
                    machine.budget.effects = true;
                    from_js(machine, session, &name)?
                };
                machine.frames[index].stack.push(value);
            }
            Op::Store(slot) => {
                let value = pop(machine, index)?;
                let name = machine.frames[index]
                    .bindings
                    .get(slot as usize)
                    .ok_or_else(oom)?
                    .name
                    .clone();
                let kind = machine.frames[index]
                    .bindings
                    .get(slot as usize)
                    .ok_or_else(oom)?
                    .kind;
                let init = machine.frames[index]
                    .bindings
                    .get(slot as usize)
                    .ok_or_else(oom)?
                    .init;
                if kind == Kind::Const && init {
                    return Err(Fail::Error(
                        "TypeError: Assignment to constant variable.".to_string(),
                    ));
                }
                let mut rejected = false;
                if index == 0 && kind == Kind::Var {
                    match unsafe { crate::global_assign_kind(session, &name) }? {
                        2 => rejected = true,
                        3 => {
                            machine.budget.effects = true;
                            unsafe { crate::write_global_property(session, &name, value) }?;
                            rejected = true;
                            if let Some(binding) =
                                machine.frames[index].bindings.get_mut(slot as usize)
                            {
                                binding.live = true;
                                binding.dirty = false;
                            }
                        }
                        _ => {}
                    }
                }
                if !rejected {
                    let binding = machine.frames[index]
                        .bindings
                        .get_mut(slot as usize)
                        .ok_or_else(oom)?;
                    binding.value = value;
                    binding.init = true;
                    binding.opaque = false;
                    binding.live = false;
                    binding.dirty = true;
                }
                machine.frames[index].stack.push(value);
            }
            Op::Uninit(slot) => {
                let binding = machine.frames[index]
                    .bindings
                    .get_mut(slot as usize)
                    .ok_or_else(oom)?;
                binding.value = Value::Undef;
                binding.init = false;
            }
            Op::LoadGlobal(slot) => {
                let name = name_at(machine, &source, slot)?;
                let value = load_global(machine, index, session, &name)?;
                machine.frames[index].stack.push(value);
            }
            Op::StoreGlobal(slot) => {
                let value = *machine.frames[index].stack.last().ok_or_else(oom)?;
                let name = name_at(machine, &source, slot)?;
                store_global(machine, session, &name, value)?;
            }
            Op::Pop => {
                pop(machine, index)?;
            }
            Op::Dup => {
                let value = *machine.frames[index].stack.last().ok_or_else(oom)?;
                machine.frames[index].stack.push(value);
            }
            Op::Add => {
                let right = pop(machine, index)?;
                let left = pop(machine, index)?;
                let value = add(machine, session, left, right)?;
                machine.frames[index].stack.push(value);
            }
            Op::ToNumeric => numeric_step(machine, index, session, 14, 0.0)?,
            Op::Inc => numeric_step(machine, index, session, 12, 1.0)?,
            Op::Dec => numeric_step(machine, index, session, 13, -1.0)?,
            Op::Await => {
                let func = match source {
                    Source::Fun(func) => func,
                    Source::Script(_) => return Err(Fail::Unsupported),
                };
                return Err(await_step(machine, index, session, func, ip + 1));
            }
            Op::SetTop => {
                let value = pop(machine, index)?;
                match machine.frames[index].stack.last_mut() {
                    Some(top) => *top = value,
                    None => machine.frames[index].stack.push(value),
                }
            }
            Op::Sub => bin_num(machine, index, session, 1, |a, b| a - b)?,
            Op::Mul => bin_num(machine, index, session, 2, |a, b| a * b)?,
            Op::Div => bin_num(machine, index, session, 3, |a, b| a / b)?,
            Op::Rem => bin_num(machine, index, session, 4, |a, b| a % b)?,
            Op::Neg => {
                let raw = pop(machine, index)?;
                if scalar(session, raw) {
                    let value = delegate(machine, index, session, 5, raw, Value::Undef)?;
                    machine.frames[index].stack.push(value);
                } else {
                    let value = number(machine, session, raw)?;
                    machine.frames[index].stack.push(Value::Num(-value));
                }
            }
            Op::Not => {
                let value = pop(machine, index)?;
                let bit = !truth(machine, session, value)?;
                machine.frames[index].stack.push(Value::Bool(bit));
            }
            Op::Lt => rel(machine, index, session, RelOp::Lt)?,
            Op::Gt => rel(machine, index, session, RelOp::Gt)?,
            Op::Le => rel(machine, index, session, RelOp::Le)?,
            Op::Ge => rel(machine, index, session, RelOp::Ge)?,
            Op::LooseEq => {
                let right = pop(machine, index)?;
                let left = pop(machine, index)?;
                let bit = rooted(machine, index, left, right, |machine| {
                    loose_equal(machine, session, left, right)
                })?;
                machine.frames[index].stack.push(Value::Bool(bit));
            }
            Op::LooseNe => {
                let right = pop(machine, index)?;
                let left = pop(machine, index)?;
                let bit = rooted(machine, index, left, right, |machine| {
                    loose_equal(machine, session, left, right)
                })?;
                machine.frames[index].stack.push(Value::Bool(!bit));
            }
            Op::NewObject => {
                let object = unsafe { crate::new_object(session) }?;
                machine.frames[index].stack.push(object);
            }
            Op::This => {
                let received = machine.frames[index].this;
                let value = unsafe { crate::this_object(session, received) }?;
                // Box a primitive receiver once per call, so `this.x = 7`
                // and a later `this.x` see the same wrapper. The frame
                // traces `this`, so the wrapper stays alive.
                machine.frames[index].this = value;
                machine.frames[index].stack.push(value);
            }
            Op::ToKey => {
                // The value stays on the stack while user code may run.
                let raw = *machine.frames[index].stack.last().ok_or_else(oom)?;
                // A symbol is its own property key; leave it as it is.
                if !unsafe { crate::is_symbol_value(session, raw) } {
                    let key = match raw {
                        Value::Opaque(held) => {
                            let converted = unsafe { crate::property_key_of(session, held) }?;
                            machine.budget.effects = true;
                            match converted {
                                Ok(text) => machine
                                    .alloc_text(text, &[])
                                    .map_err(|_| Fail::Error("out of memory".to_string()))?,
                                Err(symbol) => Value::Opaque(symbol),
                            }
                        }
                        _ => {
                            let text = property_key(machine, session, raw)?;
                            machine
                                .alloc_text(text, &[])
                                .map_err(|_| Fail::Error("out of memory".to_string()))?
                        }
                    };
                    pop(machine, index)?;
                    machine.frames[index].stack.push(key);
                }
            }
            Op::InitDyn => {
                let value = pop(machine, index)?;
                let key = pop(machine, index)?;
                let base = pop(machine, index)?;
                if unsafe { crate::is_symbol_value(session, key) } {
                    unsafe { crate::define_own_symbol(session, base, key, value) }?;
                    machine.budget.effects = true;
                } else {
                    let Value::Str(id) = key else {
                        return Err(Fail::Unsupported);
                    };
                    let name = machine.heap.text(id).to_string();
                    unsafe { crate::define_own(session, base, &name, value) }?;
                }
            }
            Op::InitGet(slot) | Op::InitSet(slot) => {
                let name = name_at(machine, &source, slot)?;
                let function = pop(machine, index)?;
                let base = pop(machine, index)?;
                let setter = matches!(op, Op::InitSet(_));
                unsafe { crate::define_accessor(session, base, &name, function, setter) }?;
            }
            Op::InitProp(slot) => {
                let name = name_at(machine, &source, slot)?;
                let value = pop(machine, index)?;
                let base = pop(machine, index)?;
                unsafe { crate::define_own(session, base, &name, value) }?;
            }
            Op::LoadBox(slot) => {
                let id = frame_box(machine, index, slot, false)?;
                let value = read_box(machine, id)?;
                machine.frames[index].stack.push(value);
            }
            Op::StoreBox(slot) => {
                let id = frame_box(machine, index, slot, false)?;
                let value = *machine.frames[index].stack.last().ok_or_else(oom)?;
                write_box(machine, id, value, false)?;
            }
            Op::InitBox(slot) => {
                let id = frame_box(machine, index, slot, false)?;
                let value = *machine.frames[index].stack.last().ok_or_else(oom)?;
                write_box(machine, id, value, true)?;
            }
            Op::LoadEnv(slot) => {
                let id = frame_box(machine, index, slot, true)?;
                let value = read_box(machine, id)?;
                machine.frames[index].stack.push(value);
            }
            Op::StoreEnv(slot) => {
                let id = frame_box(machine, index, slot, true)?;
                let value = *machine.frames[index].stack.last().ok_or_else(oom)?;
                write_box(machine, id, value, false)?;
            }
            Op::MakeClosure(spec) => {
                let Source::Fun(fid) = source else {
                    return Err(oom());
                };
                let closure = machine
                    .functions
                    .get(fid as usize)
                    .and_then(|func| func.closures.get(spec as usize))
                    .cloned()
                    .ok_or_else(oom)?;
                let mut env = Vec::with_capacity(closure.env.len());
                for source_of in &closure.env {
                    let id = match *source_of {
                        EnvSrc::Box(slot) => frame_box(machine, index, slot, false)?,
                        EnvSrc::Env(slot) => frame_box(machine, index, slot, true)?,
                    };
                    env.push(id);
                }
                let closure = machine.new_closure(closure.func, env);
                machine.frames[index].stack.push(Value::Closure(closure));
            }
            Op::LoadCell(id) => {
                let cell = *machine.cells.get(id as usize).ok_or_else(oom)?;
                if !cell.init {
                    return Err(Fail::Error(
                        "ReferenceError: Cannot access lexical binding before initialization"
                            .to_string(),
                    ));
                }
                machine.frames[index]
                    .stack
                    .push(cell.value.unwrap_or(Value::Undef));
            }
            Op::StoreCell(id) => {
                let value = *machine.frames[index].stack.last().ok_or_else(oom)?;
                let cell = machine.cells.get_mut(id as usize).ok_or_else(oom)?;
                if cell.constant && cell.init {
                    return Err(Fail::Error(
                        "TypeError: Assignment to constant variable.".to_string(),
                    ));
                }
                cell.value = Some(value);
                cell.init = true;
            }
            Op::Eq => {
                let right = pop(machine, index)?;
                let left = pop(machine, index)?;
                let bit = if scalar(session, left) && scalar(session, right) {
                    let value = delegate(machine, index, session, 11, left, right)?;
                    matches!(value, Value::Bool(true))
                } else {
                    strict_equal(&machine.heap, left, right)
                };
                machine.frames[index].stack.push(Value::Bool(bit));
            }
            Op::Ne => {
                let right = pop(machine, index)?;
                let left = pop(machine, index)?;
                let bit = if scalar(session, left) && scalar(session, right) {
                    let value = delegate(machine, index, session, 11, left, right)?;
                    matches!(value, Value::Bool(true))
                } else {
                    strict_equal(&machine.heap, left, right)
                };
                machine.frames[index].stack.push(Value::Bool(!bit));
            }
            Op::Jump(target) => {
                ip = target as usize;
                continue;
            }
            Op::JumpIfFalse(target) => {
                let value = pop(machine, index)?;
                if !truth(machine, session, value)? {
                    ip = target as usize;
                    continue;
                }
            }
            Op::ReTest(slot) => {
                let arg = pop(machine, index)?;
                let Value::Str(pattern_id) = const_at(machine, &source, slot)? else {
                    return Err(Fail::Unsupported);
                };
                let Value::Str(text_id) = arg else {
                    return Err(Fail::Unsupported);
                };
                let matched = crate::regexp::is_match(
                    machine.heap.text(pattern_id),
                    machine.heap.text(text_id),
                )
                .ok_or(Fail::Unsupported)?;
                machine.frames[index].stack.push(Value::Bool(matched));
            }
            Op::Call(argc) => {
                let value = call_on_stack(machine, index, session, argc, false)?;
                machine.frames[index].stack.push(value);
            }
            Op::CallThis(argc) => {
                let value = call_on_stack(machine, index, session, argc, true)?;
                machine.frames[index].stack.push(value);
            }
            Op::Get(slot) => {
                let name = name_at(machine, &source, slot)?;
                let base = *machine.frames[index].stack.last().ok_or_else(oom)?;
                let value = member_get(machine, session, base, &name)?;
                pop(machine, index)?;
                machine.frames[index].stack.push(value);
            }
            Op::Set(slot) => {
                let name = name_at(machine, &source, slot)?;
                let len = machine.frames[index].stack.len();
                if len < 2 {
                    return Err(oom());
                }
                let value = machine.frames[index].stack[len - 1];
                let base = machine.frames[index].stack[len - 2];
                member_set(machine, session, base, &name, value)?;
                let value = pop(machine, index)?;
                pop(machine, index)?;
                machine.frames[index].stack.push(value);
            }
            Op::Return => {
                return Ok(pop(machine, index).unwrap_or(Value::Undef));
            }
        }
        ip += 1;
    }
}

fn charge(budget: &mut Budget, session: u32) -> Result<(), Fail> {
    budget.steps = budget.steps.saturating_add(1);
    if budget.steps > budget.limit {
        return Err(Fail::Error("instruction budget exceeded".to_string()));
    }
    if budget.steps % 64 == 0 && unsafe { crate::qg_should_interrupt(session) } != 0 {
        return Err(Fail::Error("interrupted".to_string()));
    }
    Ok(())
}

fn const_at(machine: &Machine, source: &Source<'_>, slot: u16) -> Result<Value, Fail> {
    let value = match source {
        Source::Script(program) => program.consts.get(slot as usize).copied(),
        Source::Fun(id) => machine
            .functions
            .get(*id as usize)
            .and_then(|func| func.consts.get(slot as usize).copied()),
    };
    value.ok_or_else(oom)
}

fn name_at(machine: &Machine, source: &Source<'_>, slot: u16) -> Result<String, Fail> {
    let name = match source {
        Source::Script(program) => program.names.get(slot as usize).cloned(),
        Source::Fun(id) => machine
            .functions
            .get(*id as usize)
            .and_then(|func| func.names.get(slot as usize).cloned()),
    };
    name.ok_or_else(oom)
}

fn call_on_stack(
    machine: &mut Machine,
    index: usize,
    session: u32,
    argc: u16,
    with_this: bool,
) -> Result<Value, Fail> {
    let extra = if with_this { 2 } else { 1 };
    let len = machine.frames[index].stack.len();
    let need = argc as usize + extra;
    if len < need {
        return Err(oom());
    }
    let start = len - need;
    let this = if with_this {
        Some(machine.frames[index].stack[start])
    } else {
        None
    };
    let callee_at = if with_this { start + 1 } else { start };
    let callee = machine.frames[index].stack[callee_at];
    let args = machine.frames[index].stack[callee_at + 1..].to_vec();
    let value = dispatch(machine, session, callee, this, &args)?;
    machine.frames[index].stack.truncate(start);
    Ok(value)
}

#[inline(never)]
fn dispatch(
    machine: &mut Machine,
    session: u32,
    callee: Value,
    this: Option<Value>,
    args: &[Value],
) -> Result<Value, Fail> {
    match callee {
        Value::Fun(id) => invoke(machine, session, id, this.unwrap_or(Value::Undef), args),
        Value::Closure(id) => call_closure_id(machine, session, id, this.unwrap_or(Value::Undef), args),
        Value::Host(HostFn::Sync) => host_sync(machine, session, args),
        Value::Host(HostFn::Print) => host_print(machine, session, args),
        Value::Host(HostFn::Call) => host_call(machine, session, args),
        Value::Opaque(id) => {
            let value = unsafe { crate::call_opaque(session, id, this, args) }?;
            machine.budget.effects = true;
            Ok(value)
        }
        _ => Err(Fail::Error("TypeError: not a function".to_string())),
    }
}

#[inline(never)]
fn member_get(machine: &mut Machine, session: u32, base: Value, name: &str) -> Result<Value, Fail> {
    if unsafe { crate::is_global_object(session, base) } {
        if let Some(value) = bound_var(machine, name)? {
            return Ok(value);
        }
    }
    let read = unsafe { crate::get_member(session, base, name) }?;
    if read.observed {
        machine.budget.effects = true;
    }
    Ok(read.value)
}

#[inline(never)]
fn member_set(
    machine: &mut Machine,
    session: u32,
    base: Value,
    name: &str,
    value: Value,
) -> Result<(), Fail> {
    let global = unsafe { crate::is_global_object(session, base) };
    let stored = unsafe { crate::set_member(session, base, name, value) }?;
    if stored {
        machine.budget.effects = true;
        if global {
            write_bound_var(machine, name, value);
        }
    }
    Ok(())
}

fn bound_var(machine: &Machine, name: &str) -> Result<Option<Value>, Fail> {
    let Some(frame) = machine.frames.first() else {
        return Ok(None);
    };
    let Some(binding) = frame
        .bindings
        .iter()
        .find(|binding| binding.name == name && binding.kind == Kind::Var)
    else {
        return Ok(None);
    };
    if binding.opaque {
        return Err(Fail::Unsupported);
    }
    if binding.live || !binding.init {
        return Ok(None);
    }
    Ok(Some(binding.value))
}

fn write_bound_var(machine: &mut Machine, name: &str, value: Value) {
    let Some(frame) = machine.frames.first_mut() else {
        return;
    };
    let Some(binding) = frame.bindings.iter_mut().find(|binding| {
        binding.name == name && binding.kind == Kind::Var && !binding.opaque && !binding.live
    }) else {
        return;
    };
    binding.value = value;
    binding.init = true;
    binding.dirty = true;
    binding.live = false;
}

#[inline(never)]
fn host_call(machine: &mut Machine, session: u32, args: &[Value]) -> Result<Value, Fail> {
    let reference = arg_text(machine, args.first().copied())?;
    let arg = args.get(1).copied();
    let value = unsafe { crate::host_call_value(session, &reference, arg) }?;
    machine.budget.effects = true;
    Ok(value)
}

#[inline(never)]
fn loose_equal(
    machine: &mut Machine,
    session: u32,
    mut left: Value,
    mut right: Value,
) -> Result<bool, Fail> {
    if scalar(session, left) || scalar(session, right) {
        let frame = machine.frames.len() - 1;
        let value = delegate(machine, frame, session, 10, left, right)?;
        return Ok(matches!(value, Value::Bool(true)));
    }
    loop {
        if std::mem::discriminant(&left) == std::mem::discriminant(&right) {
            return Ok(strict_equal(&machine.heap, left, right));
        }
        match (left, right) {
            (Value::Null, Value::Undef) | (Value::Undef, Value::Null) => return Ok(true),
            (Value::Num(number), Value::Str(id)) | (Value::Str(id), Value::Num(number)) => {
                return Ok(number == to_number_string(machine.heap.text(id)));
            }
            (Value::Bool(bit), other) => {
                left = Value::Num(if bit { 1.0 } else { 0.0 });
                right = other;
            }
            (other, Value::Bool(bit)) => {
                left = other;
                right = Value::Num(if bit { 1.0 } else { 0.0 });
            }
            (Value::Opaque(id), other) | (other, Value::Opaque(id))
                if matches!(other, Value::Num(_) | Value::Str(_)) =>
            {
                let converted = primitive(machine, session, Value::Opaque(id), 1)?;
                machine.budget.effects = true;
                let value = loose_prim(machine, &converted)?;
                if matches!(left, Value::Opaque(_)) {
                    left = value;
                } else {
                    right = value;
                }
            }
            (Value::Fun(_) | Value::Closure(_), _)
            | (_, Value::Fun(_) | Value::Closure(_))
            | (Value::Host(_), _)
            | (_, Value::Host(_)) => {
                return Err(Fail::Unsupported);
            }
            _ => return Ok(false),
        }
    }
}

fn loose_prim(machine: &mut Machine, value: &crate::JsPrim) -> Result<Value, Fail> {
    match value {
        crate::JsPrim::Undef => Ok(Value::Undef),
        crate::JsPrim::Null => Ok(Value::Null),
        crate::JsPrim::Bool(bit) => Ok(Value::Bool(*bit)),
        crate::JsPrim::Num(number) => Ok(Value::Num(*number)),
        crate::JsPrim::Str(text) => machine
            .alloc_text(text.clone(), &[])
            .map_err(|_| Fail::Error("out of memory".to_string())),
    }
}

#[inline(never)]
fn host_sync(machine: &mut Machine, session: u32, args: &[Value]) -> Result<Value, Fail> {
    let op = arg_text(machine, args.first().copied())?;
    let arg = arg_text(machine, args.get(1).copied())?;
    machine.budget.effects = true;
    let bytes = unsafe { crate::call_host_sync(session, op.as_bytes(), arg.as_bytes()) };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    machine
        .alloc_text(text, &[])
        .map_err(|_| Fail::Error("out of memory".to_string()))
}

#[inline(never)]
fn host_print(machine: &mut Machine, session: u32, args: &[Value]) -> Result<Value, Fail> {
    let mut parts = Vec::with_capacity(args.len());
    for arg in args {
        parts.push(display(&machine.heap, *arg).map_err(|_| Fail::Unsupported)?);
    }
    let line = parts.join(" ");
    machine.budget.effects = true;
    unsafe { crate::call_host_print(session, &line) };
    Ok(Value::Undef)
}

fn arg_text(machine: &Machine, value: Option<Value>) -> Result<String, Fail> {
    match value {
        None => Ok(String::new()),
        Some(value) => display(&machine.heap, value).map_err(|_| Fail::Unsupported),
    }
}

/// A value whose `+` or comparison runs `ToPrimitive`: an object, or a function
/// whose `toString` is its source text.
/// The box a frame names: one of its own (`env` false) or one it captured.
fn frame_box(machine: &Machine, index: usize, at: u16, env: bool) -> Result<u32, Fail> {
    let frame = &machine.frames[index];
    let list = if env { &frame.env } else { &frame.boxes };
    list.get(at as usize).copied().ok_or_else(oom)
}

fn read_box(machine: &mut Machine, id: u32) -> Result<Value, Fail> {
    let cell = machine.box_cell(id).ok_or_else(oom)?;
    if !cell.init {
        return Err(Fail::Error(
            "ReferenceError: Cannot access lexical binding before initialization".to_string(),
        ));
    }
    Ok(cell.value.unwrap_or(Value::Undef))
}

/// `init` is the declaration's own first write. Any other write needs the
/// binding to be initialized already.
fn write_box(machine: &mut Machine, id: u32, value: Value, init: bool) -> Result<(), Fail> {
    let cell = machine.box_cell(id).ok_or_else(oom)?;
    if !init && !cell.init {
        return Err(Fail::Error(
            "ReferenceError: Cannot access lexical binding before initialization".to_string(),
        ));
    }
    if cell.constant && cell.init {
        return Err(Fail::Error(
            "TypeError: Assignment to constant variable.".to_string(),
        ));
    }
    cell.value = Some(value);
    cell.init = true;
    Ok(())
}

fn converts(value: Value) -> bool {
    matches!(value, Value::Opaque(_) | Value::Fun(_) | Value::Closure(_))
}

/// A QuickJS BigInt or Symbol. Operators on one follow rules the number path
/// does not, so QuickJS runs the whole operation.
fn scalar(session: u32, value: Value) -> bool {
    match value {
        Value::Opaque(id) => unsafe { crate::opaque_is_scalar(session, id) },
        _ => false,
    }
}

#[inline(never)]
fn delegate(
    machine: &mut Machine,
    index: usize,
    session: u32,
    op: i32,
    left: Value,
    right: Value,
) -> Result<Value, Fail> {
    let roots = [left, right];
    let (value, effects) = rooted(machine, index, left, right, |_| unsafe {
        crate::opaque_op(session, op, left, right, &roots)
    })?;
    if effects {
        machine.budget.effects = true;
    }
    Ok(value)
}

#[inline(never)]
fn add(machine: &mut Machine, session: u32, left: Value, right: Value) -> Result<Value, Fail> {
    if scalar(session, left) || scalar(session, right) {
        let frame = machine.frames.len() - 1;
        return delegate(machine, frame, session, 0, left, right);
    }
    if !converts(left) && !converts(right) {
        if matches!(left, Value::Str(_)) || matches!(right, Value::Str(_)) {
            let mut text = display(&machine.heap, left).map_err(|_| Fail::Unsupported)?;
            text.push_str(&display(&machine.heap, right).map_err(|_| Fail::Unsupported)?);
            return machine
                .alloc_text(text, &[left, right])
                .map_err(|_| Fail::Error("out of memory".to_string()));
        }
        return Ok(Value::Num(
            number(machine, session, left)? + number(machine, session, right)?,
        ));
    }
    let frame = machine.frames.len() - 1;
    rooted(machine, frame, left, right, |machine| {
        let left_p = primitive(machine, session, left, 0)?;
        if matches!(left, Value::Opaque(_)) {
            machine.budget.effects = true;
        }
        let right_p = primitive(machine, session, right, 0)?;
        if matches!(right, Value::Opaque(_)) {
            machine.budget.effects = true;
        }
        if matches!(left_p, crate::JsPrim::Str(_)) || matches!(right_p, crate::JsPrim::Str(_)) {
            let mut text = prim_text(session, &left_p);
            text.push_str(&prim_text(session, &right_p));
            return machine
                .alloc_text(text, &[left, right])
                .map_err(|_| Fail::Error("out of memory".to_string()));
        }
        Ok(Value::Num(prim_number(&left_p) + prim_number(&right_p)))
    })
}

fn primitive(
    machine: &Machine,
    session: u32,
    value: Value,
    hint: u8,
) -> Result<crate::JsPrim, Fail> {
    match value {
        Value::Opaque(id) => unsafe { crate::to_primitive(session, id, hint) },
        Value::Fun(_) | Value::Closure(_) => unsafe { crate::fun_primitive(session, value, hint) },
        Value::Undef => Ok(crate::JsPrim::Undef),
        Value::Null => Ok(crate::JsPrim::Null),
        Value::Bool(bit) => Ok(crate::JsPrim::Bool(bit)),
        Value::Num(number) => Ok(crate::JsPrim::Num(number)),
        Value::Str(id) => Ok(crate::JsPrim::Str(machine.heap.text(id).to_string())),
        _ => Err(Fail::Unsupported),
    }
}

/// `ToPropertyKey` for the values this machine can convert without guessing.
/// A symbol key is not a string, so it stays with QuickJS.
#[inline(never)]
fn property_key(machine: &mut Machine, session: u32, value: Value) -> Result<String, Fail> {
    let prim = match value {
        Value::Opaque(_) => {
            let prim = primitive(machine, session, value, 2)?;
            machine.budget.effects = true;
            prim
        }
        Value::Fun(_) | Value::Closure(_) | Value::Host(_) => return Err(Fail::Unsupported),
        _ => primitive(machine, session, value, 2)?,
    };
    Ok(prim_text(session, &prim))
}

fn prim_text(session: u32, value: &crate::JsPrim) -> String {
    match value {
        crate::JsPrim::Str(text) => text.clone(),
        crate::JsPrim::Num(number) => unsafe { crate::number_text(session, *number) },
        crate::JsPrim::Bool(bit) => {
            if *bit {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        crate::JsPrim::Null => "null".to_string(),
        crate::JsPrim::Undef => "undefined".to_string(),
    }
}

fn prim_number(value: &crate::JsPrim) -> f64 {
    match value {
        crate::JsPrim::Num(number) => *number,
        crate::JsPrim::Bool(bit) => {
            if *bit {
                1.0
            } else {
                0.0
            }
        }
        crate::JsPrim::Null => 0.0,
        crate::JsPrim::Undef => f64::NAN,
        crate::JsPrim::Str(text) => super::value::to_number_string(text),
    }
}

/// `ToBoolean`. A QuickJS value is asked, since a `0n` is falsy.
fn truth(machine: &Machine, session: u32, value: Value) -> Result<bool, Fail> {
    if let Value::Opaque(id) = value {
        return unsafe { crate::opaque_truthy(session, id) };
    }
    Ok(truthy(&machine.heap, value))
}

fn number(machine: &mut Machine, session: u32, value: Value) -> Result<f64, Fail> {
    if let Value::Opaque(id) = value {
        let number = unsafe { crate::opaque_to_number(session, id) }?;
        machine.budget.effects = true;
        return Ok(number);
    }
    Ok(to_number(&machine.heap, value))
}

#[inline(never)]
fn bin_num(
    machine: &mut Machine,
    index: usize,
    session: u32,
    code: i32,
    op: impl Fn(f64, f64) -> f64,
) -> Result<(), Fail> {
    let right_raw = pop(machine, index)?;
    let left_raw = pop(machine, index)?;
    if scalar(session, left_raw) || scalar(session, right_raw) {
        let value = delegate(machine, index, session, code, left_raw, right_raw)?;
        machine.frames[index].stack.push(value);
        return Ok(());
    }
    let converted = rooted(machine, index, left_raw, right_raw, |machine| {
        let left = number(machine, session, left_raw)?;
        let right = number(machine, session, right_raw)?;
        Ok((left, right))
    })?;
    machine.frames[index]
        .stack
        .push(Value::Num(op(converted.0, converted.1)));
    Ok(())
}

/// `ToNumeric` of the top of the stack, then add `step`. A BigInt or Symbol is
/// handled by QuickJS with its own `code`.
#[inline(never)]
fn numeric_step(
    machine: &mut Machine,
    index: usize,
    session: u32,
    code: i32,
    step: f64,
) -> Result<(), Fail> {
    let raw = pop(machine, index)?;
    let value = if scalar(session, raw) {
        delegate(machine, index, session, code, raw, Value::Undef)?
    } else {
        let number = rooted_one(machine, index, raw, |machine| number(machine, session, raw))?;
        Value::Num(number + step)
    };
    machine.frames[index].stack.push(value);
    Ok(())
}

fn rooted_one<T>(
    machine: &mut Machine,
    index: usize,
    value: Value,
    body: impl FnOnce(&mut Machine) -> Result<T, Fail>,
) -> Result<T, Fail> {
    machine.frames[index].stack.push(value);
    let result = body(machine);
    let _ = machine.frames[index].stack.pop();
    result
}

fn rooted<T>(
    machine: &mut Machine,
    index: usize,
    left: Value,
    right: Value,
    body: impl FnOnce(&mut Machine) -> Result<T, Fail>,
) -> Result<T, Fail> {
    machine.frames[index].stack.push(left);
    machine.frames[index].stack.push(right);
    let result = body(machine);
    let _ = machine.frames[index].stack.pop();
    let _ = machine.frames[index].stack.pop();
    result
}

#[inline(never)]
fn rel(machine: &mut Machine, index: usize, session: u32, op: RelOp) -> Result<(), Fail> {
    let right = pop(machine, index)?;
    let left = pop(machine, index)?;
    let frame = machine.frames.len() - 1;
    if scalar(session, left) || scalar(session, right) {
        let code = match op {
            RelOp::Lt => 6,
            RelOp::Gt => 7,
            RelOp::Le => 8,
            RelOp::Ge => 9,
        };
        let value = delegate(machine, frame, session, code, left, right)?;
        machine.frames[index].stack.push(value);
        return Ok(());
    }
    let bit = if converts(left) || converts(right) {
        let compared = rooted(machine, frame, left, right, |machine| {
            let left_p = primitive(machine, session, left, 1)?;
            if matches!(left, Value::Opaque(_)) {
                machine.budget.effects = true;
            }
            let right_p = primitive(machine, session, right, 1)?;
            if matches!(right, Value::Opaque(_)) {
                machine.budget.effects = true;
            }
            Ok(match (&left_p, &right_p) {
                (crate::JsPrim::Str(left_text), crate::JsPrim::Str(right_text)) => {
                    let order = cmp_text(left_text, right_text);
                    match op {
                        RelOp::Lt => order.is_lt(),
                        RelOp::Gt => order.is_gt(),
                        RelOp::Le => order.is_le(),
                        RelOp::Ge => order.is_ge(),
                    }
                }
                _ => {
                    let left_n = prim_number(&left_p);
                    let right_n = prim_number(&right_p);
                    if left_n.is_nan() || right_n.is_nan() {
                        false
                    } else {
                        match op {
                            RelOp::Lt => left_n < right_n,
                            RelOp::Gt => left_n > right_n,
                            RelOp::Le => left_n <= right_n,
                            RelOp::Ge => left_n >= right_n,
                        }
                    }
                }
            })
        })?;
        compared
    } else {
        relate(&machine.heap, left, right, op)
    };
    machine.frames[index].stack.push(Value::Bool(bit));
    Ok(())
}

fn cmp_text(left: &str, right: &str) -> std::cmp::Ordering {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    left.cmp(&right)
}

#[inline(never)]
fn load_global(
    machine: &mut Machine,
    index: usize,
    session: u32,
    name: &str,
) -> Result<Value, Fail> {
    if let Some(value) = var_here(machine, index, name)? {
        return Ok(value);
    }
    if index != 0 {
        if let Some(value) = var_here(machine, 0, name)? {
            return Ok(value);
        }
    }
    from_js(machine, session, name)
}

#[inline(never)]
fn from_js(machine: &mut Machine, session: u32, name: &str) -> Result<Value, Fail> {
    match unsafe { crate::lookup_global(session, name) } {
        Ok(crate::HostPrim::Undef) => Ok(Value::Undef),
        Ok(crate::HostPrim::Null) => Ok(Value::Null),
        Ok(crate::HostPrim::Bool(value)) => Ok(Value::Bool(value)),
        Ok(crate::HostPrim::Num(value)) => Ok(Value::Num(value)),
        Ok(crate::HostPrim::Str(text)) => machine
            .alloc_text(text, &[])
            .map_err(|_| Fail::Error("out of memory".to_string())),
        Ok(crate::HostPrim::Fun(id)) => {
            if machine.functions.get(id as usize).is_some() {
                Ok(Value::Fun(id))
            } else {
                Err(Fail::Unsupported)
            }
        }
        Ok(crate::HostPrim::Object(js)) => {
            let id = unsafe { crate::hold_owned(session, js) };
            Ok(Value::Opaque(id))
        }
        Err(Fail::Unsupported) => match session_var(machine, name) {
            Some(Value::Host(kind)) => Ok(Value::Host(kind)),
            Some(Value::Fun(id)) if machine.functions.get(id as usize).is_some() => {
                Ok(Value::Fun(id))
            }
            _ => Err(Fail::Unsupported),
        },
        Err(error) => Err(error),
    }
}

fn session_var(machine: &Machine, name: &str) -> Option<Value> {
    machine
        .bindings
        .iter()
        .find(|binding| {
            binding.name == name
                && binding.kind == Kind::Var
                && binding.init
                && !binding.opaque
                && !binding.live
        })
        .map(|binding| binding.value)
}

fn var_here(machine: &Machine, index: usize, name: &str) -> Result<Option<Value>, Fail> {
    let Some(binding) = machine.frames[index]
        .bindings
        .iter()
        .find(|binding| binding.name == name && binding.kind == Kind::Var)
    else {
        return Ok(None);
    };
    if binding.live {
        return Ok(None);
    }
    if !binding.init {
        return Err(Fail::Error(format!(
            "ReferenceError: Cannot access '{name}' before initialization"
        )));
    }
    if binding.opaque {
        return Err(Fail::Unsupported);
    }
    Ok(Some(binding.value))
}

#[inline(never)]
fn store_global(machine: &mut Machine, session: u32, name: &str, value: Value) -> Result<(), Fail> {
    if let Some(binding) = machine.frames[0]
        .bindings
        .iter_mut()
        .find(|binding| binding.name == name && binding.kind == Kind::Var)
    {
        if binding.opaque {
            return Err(Fail::Unsupported);
        }
        binding.value = value;
        binding.init = true;
        binding.opaque = false;
        binding.live = false;
        binding.dirty = true;
        return Ok(());
    }
    if matches!(value, Value::Host(_) | Value::Fun(_) | Value::Closure(_)) {
        return Err(Fail::Unsupported);
    }
    let text;
    let borrowed = match value {
        Value::Str(id) => {
            text = machine.heap.text(id).to_string();
            Some(text.as_str())
        }
        _ => None,
    };
    let changed = unsafe { crate::store_global(session, name, value, borrowed) }?;
    if changed {
        machine.budget.effects = true;
    }
    Ok(())
}

fn pop(machine: &mut Machine, index: usize) -> Result<Value, Fail> {
    machine.frames[index].stack.pop().ok_or_else(oom)
}

fn oom() -> Fail {
    Fail::Error("out of memory".to_string())
}
