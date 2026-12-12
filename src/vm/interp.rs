//! Stack interpreter. Garbage collection runs during allocation and traces
//! the stack, bindings, and constants. The host interrupt is polled so a
//! loop stops here instead of falling through to QuickJS.

use super::compile::{Compiled, Func, Op};
use super::value::{
    display, relate, strict_equal, to_number, truthy, Heap, Kind, RelOp, Roots, Value,
};
use super::Fail;

pub fn run(
    program: &Compiled,
    heap: &mut Heap,
    bindings: &mut [super::value::Binding],
    session: u32,
    step_limit: u32,
) -> Result<Value, Fail> {
    exec(
        &program.code,
        &program.consts,
        &program.names,
        &program.functions,
        heap,
        bindings,
        &[],
        session,
        step_limit,
        false,
    )
}

fn exec(
    code: &[Op],
    consts: &[Value],
    names: &[String],
    functions: &[Func],
    heap: &mut Heap,
    bindings: &mut [super::value::Binding],
    outer: &[(String, Value)],
    session: u32,
    step_limit: u32,
    function_body: bool,
) -> Result<Value, Fail> {
    let mut stack: Vec<Value> = Vec::new();
    let mut ip = 0;
    let mut steps = 0u32;
    while ip < code.len() {
        steps += 1;
        if steps > step_limit {
            return Err(Fail::Error("instruction budget exceeded".to_string()));
        }
        if steps % 64 == 0 && unsafe { crate::qg_should_interrupt(session) } != 0 {
            return Err(Fail::Error("interrupted".to_string()));
        }
        match code[ip] {
            Op::Const(index) => stack.push(*consts.get(index as usize).ok_or_else(oom)?),
            Op::Load(slot) => {
                let binding = bindings.get(slot as usize).ok_or_else(oom)?;
                if !binding.init {
                    return Err(Fail::Error(format!(
                        "ReferenceError: Cannot access '{}' before initialization",
                        binding.name
                    )));
                }
                stack.push(binding.value);
            }
            Op::Store(slot) => {
                let value = stack.pop().ok_or_else(oom)?;
                let binding = bindings.get_mut(slot as usize).ok_or_else(oom)?;
                if binding.kind == Kind::Const && binding.init {
                    return Err(Fail::Error(
                        "TypeError: Assignment to constant variable.".to_string(),
                    ));
                }
                binding.value = value;
                binding.init = true;
                stack.push(value);
            }
            Op::Uninit(slot) => {
                let binding = bindings.get_mut(slot as usize).ok_or_else(oom)?;
                binding.value = Value::Undef;
                binding.init = false;
            }
            Op::LoadGlobal(index) => {
                let name = names.get(index as usize).ok_or_else(oom)?;
                stack.push(load_global(
                    session, heap, bindings, consts, &stack, outer, name,
                )?);
            }
            Op::StoreGlobal(index) => {
                let value = stack.last().copied().ok_or_else(oom)?;
                let name = names.get(index as usize).ok_or_else(oom)?;
                store_global(session, heap, name, value)?;
            }
            Op::Pop => {
                stack.pop().ok_or_else(oom)?;
            }
            Op::Dup => {
                let value = *stack.last().ok_or_else(oom)?;
                stack.push(value);
            }
            Op::Add => {
                let right = stack.pop().ok_or_else(oom)?;
                let left = stack.pop().ok_or_else(oom)?;
                let extra = [left, right];
                let value = add(heap, bindings, consts, &stack, &extra, left, right)?;
                stack.push(value);
            }
            Op::Sub => bin_num(&mut stack, heap, |a, b| a - b)?,
            Op::Mul => bin_num(&mut stack, heap, |a, b| a * b)?,
            Op::Div => bin_num(&mut stack, heap, |a, b| a / b)?,
            Op::Rem => bin_num(&mut stack, heap, |a, b| a % b)?,
            Op::Neg => {
                let value = to_number(heap, stack.pop().ok_or_else(oom)?);
                stack.push(Value::Num(-value));
            }
            Op::Not => {
                let value = stack.pop().ok_or_else(oom)?;
                stack.push(Value::Bool(!truthy(heap, value)));
            }
            Op::Lt => rel(&mut stack, heap, RelOp::Lt)?,
            Op::Gt => rel(&mut stack, heap, RelOp::Gt)?,
            Op::Le => rel(&mut stack, heap, RelOp::Le)?,
            Op::Ge => rel(&mut stack, heap, RelOp::Ge)?,
            Op::Eq => {
                let right = stack.pop().ok_or_else(oom)?;
                let left = stack.pop().ok_or_else(oom)?;
                stack.push(Value::Bool(strict_equal(heap, left, right)));
            }
            Op::Ne => {
                let right = stack.pop().ok_or_else(oom)?;
                let left = stack.pop().ok_or_else(oom)?;
                stack.push(Value::Bool(!strict_equal(heap, left, right)));
            }
            Op::Jump(target) => {
                ip = target as usize;
                continue;
            }
            Op::JumpIfFalse(target) => {
                let value = stack.pop().ok_or_else(oom)?;
                if !truthy(heap, value) {
                    ip = target as usize;
                    continue;
                }
            }
            Op::ReTest(index) => {
                let arg = stack.pop().ok_or_else(oom)?;
                let Value::Str(pattern_id) = consts.get(index as usize).copied().ok_or_else(oom)?
                else {
                    return Err(Fail::Unsupported);
                };
                let Value::Str(text_id) = arg else {
                    return Err(Fail::Unsupported);
                };
                let matched = crate::regexp::is_match(heap.text(pattern_id), heap.text(text_id))
                    .ok_or(Fail::Unsupported)?;
                stack.push(Value::Bool(matched));
            }
            Op::Call(argc) => {
                let argc = argc as usize;
                let mut args = Vec::with_capacity(argc);
                for _ in 0..argc {
                    args.push(stack.pop().ok_or_else(oom)?);
                }
                args.reverse();
                let callee = stack.pop().ok_or_else(oom)?;
                let Value::Fun(id) = callee else {
                    return Err(Fail::Unsupported);
                };
                let func = functions.get(id as usize).ok_or_else(oom)?;
                let captured = capture_vars(bindings);
                let result = call_func(func, &args, &captured, heap, session, step_limit)?;
                stack.push(result);
            }
            Op::HostSync => {
                let arg = stack.pop().ok_or_else(oom)?;
                let op = stack.pop().ok_or_else(oom)?;
                let op_text = display(heap, op).map_err(|_| Fail::Unsupported)?;
                let arg_text = display(heap, arg).map_err(|_| Fail::Unsupported)?;
                let bytes = unsafe {
                    crate::call_host_sync(session, op_text.as_bytes(), arg_text.as_bytes())
                };
                let extra = [op, arg];
                let roots = Roots {
                    stack: &stack,
                    bindings,
                    consts,
                    extra: &extra,
                };
                let value = heap
                    .alloc(String::from_utf8_lossy(&bytes).into_owned(), &roots)
                    .map_err(|_| Fail::Error("out of memory".to_string()))?;
                stack.push(value);
            }
            Op::Print(argc) => {
                let argc = argc as usize;
                let mut parts = Vec::with_capacity(argc);
                for _ in 0..argc {
                    parts.push(
                        display(heap, stack.pop().ok_or_else(oom)?)
                            .map_err(|_| Fail::Unsupported)?,
                    );
                }
                parts.reverse();
                let line = parts.join(" ");
                unsafe { crate::call_host_print(session, &line) };
                stack.push(Value::Undef);
            }
            Op::Return => {
                return Ok(stack.pop().unwrap_or(Value::Undef));
            }
        }
        ip += 1;
    }
    if function_body {
        Ok(Value::Undef)
    } else {
        Ok(stack.pop().unwrap_or(Value::Undef))
    }
}

fn capture_vars(bindings: &[super::value::Binding]) -> Vec<(String, Value)> {
    bindings
        .iter()
        .filter(|binding| binding.kind == Kind::Var && binding.init && !binding.opaque)
        .map(|binding| (binding.name.clone(), binding.value))
        .collect()
}

fn call_func(
    func: &Func,
    args: &[Value],
    outer: &[(String, Value)],
    heap: &mut Heap,
    session: u32,
    step_limit: u32,
) -> Result<Value, Fail> {
    let mut frame = func.slots.clone();
    for (index, arg) in args.iter().enumerate().take(func.param_count) {
        frame[index].value = *arg;
        frame[index].init = true;
    }
    exec(
        &func.code,
        &func.consts,
        &func.names,
        &func.functions,
        heap,
        &mut frame,
        outer,
        session,
        step_limit,
        true,
    )
}

fn add(
    heap: &mut Heap,
    bindings: &[super::value::Binding],
    consts: &[Value],
    stack: &[Value],
    extra: &[Value],
    left: Value,
    right: Value,
) -> Result<Value, Fail> {
    if matches!(left, Value::Str(_)) || matches!(right, Value::Str(_)) {
        let mut text = display(heap, left).map_err(|_| Fail::Unsupported)?;
        text.push_str(&display(heap, right).map_err(|_| Fail::Unsupported)?);
        let roots = Roots {
            stack,
            bindings,
            consts,
            extra,
        };
        return heap
            .alloc(text, &roots)
            .map_err(|_| Fail::Error("out of memory".to_string()));
    }
    Ok(Value::Num(to_number(heap, left) + to_number(heap, right)))
}

fn bin_num(stack: &mut Vec<Value>, heap: &Heap, op: impl Fn(f64, f64) -> f64) -> Result<(), Fail> {
    let right = to_number(heap, stack.pop().ok_or_else(oom)?);
    let left = to_number(heap, stack.pop().ok_or_else(oom)?);
    stack.push(Value::Num(op(left, right)));
    Ok(())
}

fn rel(stack: &mut Vec<Value>, heap: &Heap, op: RelOp) -> Result<(), Fail> {
    let right = stack.pop().ok_or_else(oom)?;
    let left = stack.pop().ok_or_else(oom)?;
    stack.push(Value::Bool(relate(heap, left, right, op)));
    Ok(())
}

fn load_global(
    session: u32,
    heap: &mut Heap,
    bindings: &[super::value::Binding],
    consts: &[Value],
    stack: &[Value],
    outer: &[(String, Value)],
    name: &str,
) -> Result<Value, Fail> {
    if let Some(binding) = bindings
        .iter()
        .find(|binding| binding.name == name && binding.kind == Kind::Var)
    {
        if !binding.init {
            return Err(Fail::Error(format!(
                "ReferenceError: Cannot access '{name}' before initialization"
            )));
        }
        if binding.opaque {
            return Err(Fail::Unsupported);
        }
        return Ok(binding.value);
    }
    if let Some((_, value)) = outer.iter().find(|(item, _)| item == name) {
        return Ok(*value);
    }
    match unsafe { crate::lookup_global(session, name) }? {
        crate::HostPrim::Undef => Ok(Value::Undef),
        crate::HostPrim::Null => Ok(Value::Null),
        crate::HostPrim::Bool(value) => Ok(Value::Bool(value)),
        crate::HostPrim::Num(value) => Ok(Value::Num(value)),
        crate::HostPrim::Str(text) => {
            let roots = Roots {
                stack,
                bindings,
                consts,
                extra: &[],
            };
            heap.alloc(text, &roots)
                .map_err(|_| Fail::Error("out of memory".to_string()))
        }
    }
}

fn store_global(session: u32, heap: &Heap, name: &str, value: Value) -> Result<(), Fail> {
    let text;
    let borrowed = match value {
        Value::Str(id) => {
            text = heap.text(id).to_string();
            Some(text.as_str())
        }
        _ => None,
    };
    unsafe { crate::store_global(session, name, value, borrowed) }
}

fn oom() -> Fail {
    Fail::Error("out of memory".to_string())
}
