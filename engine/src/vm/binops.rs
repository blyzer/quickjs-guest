//! Operator semantics shared by the fused stack ops and (under the `spike` feature)
//! the register ops, so the two machines run the same code for the same operator.

use crate::value::Value;
use crate::vm::bigint::NumOp;
use crate::vm::code::{Bk, Op};
use crate::vm::ops::js_rem;
use crate::vm::{Vm, R};

/// A comparison operator on two Numbers.
#[inline(always)]
pub(in crate::vm) fn cmp_num(bk: Bk, x: f64, y: f64) -> bool {
    match bk {
        Bk::Lt => x < y,
        Bk::Gt => x > y,
        Bk::Le => x <= y,
        Bk::Ge => x >= y,
        Bk::StrictEq => x == y,
        _ => x != y,
    }
}

impl Vm {
    /// `a op b` for the specialised operators.
    #[inline(always)]
    pub(in crate::vm) fn bin_bk(&mut self, bk: Bk, a: Value, b: Value) -> R<Value> {
        match bk {
            Bk::Add => match (a, b) {
                (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x + y)),
                _ => self.add(a, b),
            },
            Bk::Sub | Bk::Mul | Bk::Div | Bk::Rem => match (a, b) {
                (Value::Number(x), Value::Number(y)) => Ok(Value::Number(match bk {
                    Bk::Sub => x - y,
                    Bk::Mul => x * y,
                    Bk::Div => x / y,
                    _ => js_rem(x, y),
                })),
                _ => self.numeric_op(NumOp::from_bk(bk), a, b),
            },
            _ => Ok(Value::Bool(self.cmp_bk(bk, a, b)?)),
        }
    }

    /// `bin_bk` and `cmp_bk` where the loop has dealt with two numbers.
    #[inline(never)]
    pub(in crate::vm) fn bin_apart(&mut self, bk: Bk, a: Value, b: Value) -> R<Value> {
        self.bin_bk(bk, a, b)
    }

    #[inline(never)]
    pub(in crate::vm) fn cmp_apart(&mut self, bk: Bk, a: Value, b: Value) -> R<bool> {
        self.cmp_bk(bk, a, b)
    }

    /// `cmp_bk` for operands the caller already took off the stack: they go back on it while user
    /// code may run, so a collection keeps them.
    #[inline(never)]
    pub(in crate::vm) fn cmp_rooted(&mut self, bk: Bk, a: Value, b: Value) -> R<bool> {
        let n = self.stack.len();
        self.stack.push(a);
        self.stack.push(b);
        let r = self.cmp_bk(bk, a, b);
        self.stack.truncate(n);
        r
    }

    // The slow paths of the stack machine's operators: not a Number on both sides. Each is
    // out of line so the hot loop keeps only the Number path. The right operand goes back on
    // the stack first, so a collection that user code (a `valueOf`) triggers sees it.

    /// `a + b` when not both Numbers.
    #[inline(never)]
    pub(in crate::vm) fn slow_add(&mut self, a: Value, b: Value) -> R<Value> {
        self.stack.push(b);
        let r = self.add(a, b);
        self.stack.pop();
        r
    }

    /// An arithmetic, shift or bitwise operator when not both Numbers.
    #[inline(never)]
    pub(in crate::vm) fn slow_numeric(&mut self, op: NumOp, a: Value, b: Value) -> R<Value> {
        self.stack.push(b);
        let r = self.numeric_op(op, a, b);
        self.stack.pop();
        r
    }

    /// The same with both operands on the stack: the result takes their place.
    #[inline(never)]
    pub(in crate::vm) fn numeric_apart(&mut self, op: Op) -> R<()> {
        let n = self.stack.len();
        let (a, b) = (self.stack[n - 2], self.stack[n - 1]);
        self.stack.truncate(n - 1);
        self.stack[n - 2] = self.slow_numeric(NumOp::from_op(op), a, b)?;
        Ok(())
    }

    /// `<`, `>`, `<=` or `>=` when not both Numbers.
    #[inline(never)]
    pub(in crate::vm) fn slow_relational(&mut self, bk: Bk, a: Value, b: Value) -> R<bool> {
        self.stack.push(b);
        let r = match bk {
            Bk::Lt => self.less_than(a, b, true).map(|o| o == Some(true)),
            Bk::Gt => self.less_than(b, a, false).map(|o| o == Some(true)),
            Bk::Le => self.less_than(b, a, false).map(|o| o == Some(false)),
            _ => self.less_than(a, b, true).map(|o| o == Some(false)),
        };
        self.stack.pop();
        r
    }

    /// `a == b` when not both Numbers.
    #[inline(never)]
    pub(in crate::vm) fn slow_loose_eq(&mut self, a: Value, b: Value) -> R<bool> {
        self.stack.push(b);
        let r = self.loose_equals(a, b);
        self.stack.pop();
        r
    }

    /// `key in obj` with both operands still on the stack; pops them.
    #[inline(never)]
    pub(in crate::vm) fn slow_in(&mut self) -> R<bool> {
        let n = self.stack.len();
        let (k, o) = (self.stack[n - 2], self.stack[n - 1]);
        let r = self.in_operator(k, o);
        self.stack.truncate(n - 2);
        r
    }

    /// `v instanceof c` with both operands still on the stack; pops them.
    #[inline(never)]
    pub(in crate::vm) fn slow_instanceof(&mut self) -> R<bool> {
        let n = self.stack.len();
        let (v, c) = (self.stack[n - 2], self.stack[n - 1]);
        let r = self.instance_of(v, c);
        self.stack.truncate(n - 2);
        r
    }

    /// The comparison operators.
    #[inline(always)]
    pub(in crate::vm) fn cmp_bk(&mut self, bk: Bk, a: Value, b: Value) -> R<bool> {
        if let (Value::Number(x), Value::Number(y)) = (a, b) {
            return Ok(cmp_num(bk, x, y));
        }
        Ok(match bk {
            Bk::Lt => self.less_than(a, b, true)? == Some(true),
            Bk::Gt => self.less_than(b, a, false)? == Some(true),
            Bk::Le => self.less_than(b, a, false)? == Some(false),
            Bk::Ge => self.less_than(a, b, true)? == Some(false),
            Bk::StrictEq => self.strict_equals(a, b)?,
            Bk::StrictNe => !self.strict_equals(a, b)?,
            _ => unreachable!("not a comparison"),
        })
    }
}
