//! `Number`, `Boolean` and the global numeric functions (`parseInt`, `parseFloat`, `isNaN`,
//! `isFinite`).

use super::array::to_integer;
use super::{Argv, NativeFn, Vm, R};
use crate::budget::Budget;
use crate::num::{digits_fuel, number_to_string, text_fuel};
use crate::numfmt;
use crate::shape::PropFlags;
use crate::value::{Class, Value};

/// A cost in fuel for the exact-arithmetic formatters: bounded, since digits are at most 100.
const FORMAT_FUEL: u64 = 400;

impl Vm {
    pub(super) fn install_number(&mut self) -> R<()> {
        // Number.prototype is a Number object with value +0, Boolean.prototype a Boolean false.
        let np = self.realm.number_proto;
        self.heap.set_class(np, Class::Primitive(Value::Number(0.0)));
        let bp = self.realm.boolean_proto;
        self.heap.set_class(bp, Class::Primitive(Value::Bool(false)));

        // Boolean
        self.constructor("Boolean", 1, boolean_ctor, bp)?;
        self.method(bp, "toString", 0, boolean_to_string)?;
        self.method(bp, "valueOf", 0, boolean_value_of)?;

        // Number
        let number = self.constructor("Number", 1, number_ctor, np)?;
        self.mark_lazy(number);
        for (name, v) in [
            ("EPSILON", f64::EPSILON),
            ("MAX_SAFE_INTEGER", 9007199254740991.0),
            ("MIN_SAFE_INTEGER", -9007199254740991.0),
            ("MAX_VALUE", f64::MAX),
            ("MIN_VALUE", 5e-324),
            ("NaN", f64::NAN),
            ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
            ("POSITIVE_INFINITY", f64::INFINITY),
        ] {
            let a = self.heap.intern_permanent(name)?;
            self.heap
                .define(number, a, Value::Number(v), PropFlags::FROZEN_HIDDEN)?;
        }
        for (name, len, f) in [
            ("isFinite", 1, number_is_finite as NativeFn),
            ("isInteger", 1, number_is_integer),
            ("isNaN", 1, number_is_nan),
            ("isSafeInteger", 1, number_is_safe_integer),
        ] {
            self.method(number, name, len, f)?;
        }
        for (name, len, f) in [
            ("toExponential", 1, to_exponential as NativeFn),
            ("toFixed", 1, to_fixed),
            ("toLocaleString", 0, number_to_string_method),
            ("toPrecision", 1, to_precision),
            ("toString", 1, number_to_string_method),
            ("valueOf", 0, number_value_of),
        ] {
            self.method(np, name, len, f)?;
        }

        // The globals, and the very same function objects on Number.
        let g = self.global;
        let parse_float = self.method(g, "parseFloat", 1, global_parse_float)?;
        let parse_int = self.method(g, "parseInt", 2, global_parse_int)?;
        self.method(g, "isNaN", 1, global_is_nan)?;
        self.method(g, "isFinite", 1, global_is_finite)?;
        for (name, f) in [("parseFloat", parse_float), ("parseInt", parse_int)] {
            let a = self.heap.intern_permanent(name)?;
            self.heap.define(number, a, Value::Object(f), super::realm::HIDDEN)?;
        }
        Ok(())
    }
}

// ---- Boolean ---------------------------------------------------------------------------

fn boolean_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let b = vm.to_boolean(vm.arg(args, 0));
    if construct {
        if let Value::Object(o) = this {
            vm.heap.set_class(o, Class::Primitive(Value::Bool(b)));
            return Ok(this);
        }
    }
    Ok(Value::Bool(b))
}

fn this_boolean(vm: &mut Vm, this: Value) -> R<bool> {
    match this {
        Value::Bool(b) => Ok(b),
        Value::Object(h) => match vm.heap.class(h) {
            Class::Primitive(Value::Bool(b)) => Ok(*b),
            _ => Err(vm.type_error("not a boolean")),
        },
        _ => Err(vm.type_error("not a boolean")),
    }
}

fn boolean_to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let b = this_boolean(vm, this)?;
    vm.new_str(if b { "true" } else { "false" })
}

fn boolean_value_of(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Bool(this_boolean(vm, this)?))
}

// ---- Number ----------------------------------------------------------------------------

fn number_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    let n = if args.len == 0 {
        0.0
    } else {
        // A BigInt converts here (`Number(10n)` is 10); everywhere else it is a TypeError.
        match vm.to_numeric(vm.arg(args, 0))? {
            Value::BigInt(h) => vm.heap.big(h).to_f64(),
            Value::Number(n) => n,
            _ => unreachable!("ToNumeric gives a Number or a BigInt"),
        }
    };
    if construct {
        if let Value::Object(o) = this {
            vm.proto_from_nt_for(o, nt, vm.realm.number_proto)?;
            vm.heap.set_class(o, Class::Primitive(Value::Number(n)));
            return Ok(this);
        }
    }
    Ok(Value::Number(n))
}

fn this_number(vm: &mut Vm, this: Value) -> R<f64> {
    match this {
        Value::Number(n) => Ok(n),
        Value::Object(h) => match vm.heap.class(h) {
            Class::Primitive(Value::Number(n)) => Ok(*n),
            _ => Err(vm.type_error("not a number")),
        },
        _ => Err(vm.type_error("not a number")),
    }
}

fn number_value_of(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Number(this_number(vm, this)?))
}

fn number_to_string_method(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let x = this_number(vm, this)?;
    let radix = if vm.arg(args, 0).is_undefined() {
        10.0
    } else {
        to_integer(vm, vm.arg(args, 0))?
    };
    if !(2.0..=36.0).contains(&radix) {
        return Err(vm.range_error("toString() radix must be between 2 and 36"));
    }
    if radix == 10.0 {
        vm.heap.budget.charge(text_fuel(x))?;
        return vm.new_str(&number_to_string(x));
    }
    vm.heap.budget.charge(FORMAT_FUEL)?;
    vm.new_str(&numfmt::to_radix_string(x, radix as u32))
}

/// `ToIntegerOrInfinity` of a digits argument, then the 0..=100 range check.
fn digits_arg(vm: &mut Vm, v: Value, name: &str) -> R<u32> {
    let d = to_integer(vm, v)?;
    if !(0.0..=100.0).contains(&d) {
        return Err(vm.range_error(&format!("{name}() argument must be between 0 and 100")));
    }
    Ok(d as u32)
}

fn to_fixed(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let x = this_number(vm, this)?;
    let f = digits_arg(vm, vm.arg(args, 0), "toFixed")?;
    vm.heap.budget.charge(FORMAT_FUEL)?;
    vm.new_str(&numfmt::to_fixed(x, f))
}

fn to_exponential(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let x = this_number(vm, this)?;
    let fd = vm.arg(args, 0);
    let f = to_integer(vm, fd)?;
    if !x.is_finite() {
        return vm.new_str(&number_to_string(x));
    }
    if !(0.0..=100.0).contains(&f) {
        return Err(vm.range_error("toExponential() argument must be between 0 and 100"));
    }
    vm.heap.budget.charge(FORMAT_FUEL)?;
    let digits = if fd.is_undefined() { None } else { Some(f as u32) };
    vm.new_str(&numfmt::to_exponential(x, digits))
}

fn to_precision(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let x = this_number(vm, this)?;
    let pv = vm.arg(args, 0);
    if pv.is_undefined() {
        vm.heap.budget.charge(text_fuel(x))?;
        return vm.new_str(&number_to_string(x));
    }
    let p = to_integer(vm, pv)?;
    if !x.is_finite() {
        return vm.new_str(&number_to_string(x));
    }
    if !(1.0..=100.0).contains(&p) {
        return Err(vm.range_error("toPrecision() argument must be between 1 and 100"));
    }
    vm.heap.budget.charge(FORMAT_FUEL)?;
    vm.new_str(&numfmt::to_precision(x, p as u32))
}

fn number_is_finite(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(Value::Bool(
        matches!(vm.arg(args, 0), Value::Number(n) if n.is_finite()),
    ))
}

fn number_is_nan(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(Value::Bool(matches!(vm.arg(args, 0), Value::Number(n) if n.is_nan())))
}

fn number_is_integer(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(Value::Bool(
        matches!(vm.arg(args, 0), Value::Number(n) if n.is_finite() && n.trunc() == n),
    ))
}

fn number_is_safe_integer(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(Value::Bool(
        matches!(vm.arg(args, 0), Value::Number(n) if n.is_finite() && n.trunc() == n && n.abs() <= 9007199254740991.0),
    ))
}

// ---- the globals ------------------------------------------------------------------------

fn global_is_nan(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let n = vm.to_number(vm.arg(args, 0))?;
    Ok(Value::Bool(n.is_nan()))
}

fn global_is_finite(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let n = vm.to_number(vm.arg(args, 0))?;
    Ok(Value::Bool(n.is_finite()))
}

fn global_parse_float(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.to_string(vm.arg(args, 0))?;
    let c = vm.flat_in_room(h)?;
    vm.heap.budget.charge(Budget::read_fuel(c.len() as u64))?;
    vm.room_beside(Value::String(h), 3 * c.len() as u64);
    vm.heap.budget.check_fits(3 * c.len() as u64)?;
    let units = c.to_units();
    let n = numfmt::parse_float(&units);
    vm.heap.budget.charge(digits_fuel(units.iter().copied(), n))?;
    Ok(Value::Number(n))
}

fn global_parse_int(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.to_string(vm.arg(args, 0))?;
    let radix = vm.with_root(Value::String(h), |vm| vm.to_number(vm.arg(args, 1)))?;
    let c = vm.flat_in_room(h)?;
    vm.heap.budget.charge(Budget::read_fuel(c.len() as u64))?;
    vm.room_beside(Value::String(h), 3 * c.len() as u64);
    vm.heap.budget.check_fits(3 * c.len() as u64)?;
    Ok(Value::Number(numfmt::parse_int(
        &c.to_units(),
        super::ops::to_int32(radix),
    )))
}
