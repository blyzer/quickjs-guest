//! The globals a script expects of its host and not of the language: `performance`, `queueMicrotask`, `atob` and
//! `btoa`. A machine has them only if its owner asks (`Vm::install_host_globals`). They look and act as in
//! QuickJS, except that there is no `DOMException`: what `atob` and `btoa` throw is an `Error` with the same
//! `name`, `message` and `code`.

use super::bytes_text::{decode_base64, encode_base64, LastChunk};
use super::realm::HIDDEN;
use super::{Argv, Ex, NativeFn, Vm, R};
use crate::budget::Budget;
use crate::chars::{Chars, Units};
use crate::shape::PropFlags;
use crate::value::{Value, MAX_STRING_LEN, STR_BASE};

/// Seen by loops, but neither written nor deleted.
const FROZEN: PropFlags = PropFlags(PropFlags::ENUMERABLE);

impl Vm {
    /// Add the globals. `performance.now()` counts from here, so the clock has to be set before.
    pub fn install_host_globals(&mut self) -> R<()> {
        self.time_origin = self.precise_now()?;
        let performance = self.heap.new_object(Some(self.realm.object_proto))?;
        let now = self.native("now", 0, performance_now, false)?;
        for (name, v) in [
            ("now", Value::Object(now)),
            ("timeOrigin", Value::Number(self.time_origin)),
        ] {
            let name = self.heap.intern_permanent(name)?;
            self.heap.define(performance, name, v, FROZEN)?;
        }
        let name = self.heap.intern_permanent("performance")?;
        self.heap
            .define(self.global, name, Value::Object(performance), PropFlags::DEFAULT)?;
        for (name, f) in [
            ("queueMicrotask", queue_microtask as NativeFn),
            ("btoa", btoa),
            ("atob", atob),
        ] {
            self.method(self.global, name, 1, f)?;
        }
        Ok(())
    }

    /// The `InvalidCharacterError` of a host with DOM exceptions, whose `code` is 5.
    fn invalid_character(&mut self, message: &str) -> Ex {
        let made = self.make_error(self.realm.error_proto, message).and_then(|e| {
            if let Value::Object(h) = e {
                let name = self.new_str("InvalidCharacterError")?;
                self.heap.define(h, self.atoms.name, name, HIDDEN)?;
                let code = self.heap.intern_permanent("code")?;
                self.heap.define(h, code, Value::Number(5.0), HIDDEN)?;
            }
            Ok(e)
        });
        match made {
            Ok(e) => Ex::Throw(e),
            Err(e) => e,
        }
    }
}

fn performance_now(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Number(vm.precise_now()? - vm.time_origin))
}

fn queue_microtask(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let f = vm.arg(args, 0);
    if !vm.is_callable(f) {
        return Err(vm.type_error("not a function"));
    }
    vm.queue_microtask(f)?;
    Ok(Value::Undefined)
}

/// The string with a character for every byte of the base64 text.
fn atob(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let text = vm.to_string(vm.arg(args, 0))?;
    vm.with_decoded(
        Value::String(text),
        |u| decode_base64(u, false, LastChunk::Loose, usize::MAX),
        |vm, d| match d.error {
            Some(_) => Err(vm.invalid_character("The string to be decoded is not correctly encoded")),
            None => Ok(Value::String(vm.heap.new_str(Chars::from_latin1(&d.bytes))?)),
        },
    )
}

/// The base64 text of a string whose characters are bytes.
fn btoa(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let text = vm.to_string(vm.arg(args, 0))?;
    let chars = vm.flat_in_room(text)?;
    vm.heap.budget.charge(Budget::read_fuel(chars.len() as u64))?;
    // Only a string that was cut or put together can be wide without a character that is.
    if chars.is_wide() && chars.units().any(|u| u > 0xff) {
        return Err(vm.invalid_character("String contains an invalid character"));
    }
    let len = chars.len().div_ceil(3) * 4;
    if len > MAX_STRING_LEN {
        return Err(vm.range_error("output too large"));
    }
    // The text, and the bytes if they have to be copied, are outside the heap until the string is made.
    let held = (len + if chars.is_wide() { chars.len() } else { 0 }) as u64;
    vm.room_beside(Value::String(text), held + STR_BASE + len as u64);
    // The string is a copy of the text.
    vm.heap.check_real(held + len as u64)?;
    vm.heap.reserve_external(held)?;
    let encoded: Vec<u8> = match chars.view() {
        Units::Latin1(b) => encode_base64(b, false, true),
        Units::Utf16(u) => encode_base64(&u.iter().map(|&u| u as u8).collect::<Vec<u8>>(), false, true),
    };
    let r = vm.heap.new_str(Chars::from_latin1(&encoded));
    vm.heap.budget.release_external(held);
    Ok(Value::String(r?))
}
