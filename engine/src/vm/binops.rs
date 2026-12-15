//! Operator semantics shared by the fused stack ops and (under the `spike` feature)
//! the register ops, so the two machines run the same code for the same operator.

use crate::value::Value;
use crate::vm::code::Bk;
use crate::vm::ops::js_rem;
use crate::vm::{Vm, R};

impl Vm {
    #[inline(always)]
    pub(in crate::vm) fn num2(&mut self, a: Value, b: Value) -> R<(f64, f64)> {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => Ok((x, y)),
            _ => {
                let x = self.to_number(a)?;
                let y = self.to_number(b)?;
                Ok((x, y))
            }
        }
    }

    /// `a op b` for the specialised operators.
    #[inline(always)]
    pub(in crate::vm) fn bin_bk(&mut self, bk: Bk, a: Value, b: Value) -> R<Value> {
        match bk {
            Bk::Add => match (a, b) {
                (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x + y)),
                _ => self.add(a, b),
            },
            Bk::Sub | Bk::Mul | Bk::Div | Bk::Rem => {
                let (x, y) = self.num2(a, b)?;
                Ok(Value::Number(match bk {
                    Bk::Sub => x - y,
                    Bk::Mul => x * y,
                    Bk::Div => x / y,
                    _ => js_rem(x, y),
                }))
            }
            _ => Ok(Value::Bool(self.cmp_bk(bk, a, b)?)),
        }
    }

    /// The comparison operators.
    #[inline(always)]
    pub(in crate::vm) fn cmp_bk(&mut self, bk: Bk, a: Value, b: Value) -> R<bool> {
        if let (Value::Number(x), Value::Number(y)) = (a, b) {
            return Ok(match bk {
                Bk::Lt => x < y,
                Bk::Gt => x > y,
                Bk::Le => x <= y,
                Bk::Ge => x >= y,
                Bk::StrictEq => x == y,
                _ => x != y,
            });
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
