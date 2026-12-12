//! Stack interpreter. Garbage collection runs during allocation and traces
//! the stack, bindings, and constants. The host interrupt is polled so a
//! loop stops here instead of falling through to QuickJS.

use super::compile::{Compiled, Op};
use super::value::{display, strict_equal, truthy, Heap, Kind, Roots, Value};
use super::Fail;

unsafe extern "C" {
    fn qg_should_interrupt(session: u32) -> i32;
}

const STEP_LIMIT: u32 = 2_000_000;

pub fn run(
    program: &Compiled,
    heap: &mut Heap,
    bindings: &mut [super::value::Binding],
    session: u32,
) -> Result<Value, Fail> {
    let mut stack: Vec<Value> = Vec::new();
    let mut ip = 0;
    let mut steps = 0u32;
    while ip < program.code.len() {
        steps += 1;
        if steps > STEP_LIMIT {
            return Err(Fail::Error("out of memory".to_string()));
        }
        if steps % 64 == 0 && unsafe { qg_should_interrupt(session) } != 0 {
            return Err(Fail::Error("interrupted".to_string()));
        }
        match program.code[ip] {
            Op::Const(index) => stack.push(*program.consts.get(index as usize).ok_or_else(oom)?),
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
                let value = add(heap, bindings, &program.consts, &stack, &extra, left, right)?;
                stack.push(value);
            }
            Op::Sub => bin_num(&mut stack, heap, |a, b| a - b)?,
            Op::Mul => bin_num(&mut stack, heap, |a, b| a * b)?,
            Op::Div => bin_num(&mut stack, heap, |a, b| a / b)?,
            Op::Rem => bin_num(&mut stack, heap, |a, b| a % b)?,
            Op::Neg => {
                let value = as_num(heap, stack.pop().ok_or_else(oom)?)?;
                stack.push(Value::Num(-value));
            }
            Op::Not => {
                let value = stack.pop().ok_or_else(oom)?;
                stack.push(Value::Bool(!truthy(heap, value)));
            }
            Op::Lt => rel(&mut stack, heap, |a, b| a < b)?,
            Op::Gt => rel(&mut stack, heap, |a, b| a > b)?,
            Op::Le => rel(&mut stack, heap, |a, b| a <= b)?,
            Op::Ge => rel(&mut stack, heap, |a, b| a >= b)?,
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
                let Value::Str(pattern_id) = program
                    .consts
                    .get(index as usize)
                    .copied()
                    .ok_or_else(oom)?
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
        }
        ip += 1;
    }
    Ok(stack.pop().unwrap_or(Value::Undef))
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
    Ok(Value::Num(as_num(heap, left)? + as_num(heap, right)?))
}

fn bin_num(stack: &mut Vec<Value>, heap: &Heap, op: impl Fn(f64, f64) -> f64) -> Result<(), Fail> {
    let right = as_num(heap, stack.pop().ok_or_else(oom)?)?;
    let left = as_num(heap, stack.pop().ok_or_else(oom)?)?;
    stack.push(Value::Num(op(left, right)));
    Ok(())
}

fn rel(stack: &mut Vec<Value>, heap: &Heap, op: impl Fn(f64, f64) -> bool) -> Result<(), Fail> {
    let right = as_num(heap, stack.pop().ok_or_else(oom)?)?;
    let left = as_num(heap, stack.pop().ok_or_else(oom)?)?;
    stack.push(Value::Bool(op(left, right)));
    Ok(())
}

fn as_num(heap: &Heap, value: Value) -> Result<f64, Fail> {
    match value {
        Value::Num(number) => Ok(number),
        Value::Bool(value) => Ok(if value { 1.0 } else { 0.0 }),
        Value::Null => Ok(0.0),
        Value::Undef => Ok(f64::NAN),
        Value::Str(id) => Ok(heap.text(id).parse().unwrap_or(f64::NAN)),
    }
}

fn oom() -> Fail {
    Fail::Error("out of memory".to_string())
}
