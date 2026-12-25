//! The completion value of a program, rendered like `JSON.stringify` (and `""`
//! for `undefined`): that is what the differential oracle prints.

use super::{Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::Trap;
use crate::chars::Chars;
use crate::num::number_to_string;
use crate::value::{Class, Obj, Value};

const MAX_SHOW_DEPTH: usize = 1000;

impl Vm {
    pub(super) fn render(&mut self, v: Value) -> R<String> {
        let mut out = String::new();
        let mut stack = Vec::new();
        let atoms = self.key_mark();
        let r = self.render_value(v, &mut stack, &mut out, false);
        self.unroot_atoms(atoms);
        r?;
        Ok(out)
    }

    /// Append `v`; false when JSON would omit it (undefined, functions).
    fn render_value(&mut self, v: Value, stack: &mut Vec<Handle<Obj>>, out: &mut String, in_array: bool) -> R<bool> {
        self.heap.budget.charge(1)?;
        match v {
            Value::Undefined | Value::Empty | Value::Symbol(_) => {
                if in_array {
                    out.push_str("null");
                    return Ok(true);
                }
                return Ok(false);
            }
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if b { "true" } else { "false" }),
            Value::Number(n) => {
                if n.is_finite() {
                    out.push_str(&number_to_string(n));
                } else {
                    out.push_str("null");
                }
            }
            Value::BigInt(_) => return Err(self.type_error("Do not know how to serialize a BigInt")),
            Value::String(s) => {
                let c = self.heap.flat(s)?;
                quote(&c, out);
            }
            Value::Object(h) => {
                if self.is_callable(v) {
                    if in_array {
                        out.push_str("null");
                        return Ok(true);
                    }
                    return Ok(false);
                }
                if stack.contains(&h) {
                    return Err(self.type_error("circular structure"));
                }
                if stack.len() >= MAX_SHOW_DEPTH {
                    return Err(Ex::Trap(Trap::TooDeep));
                }
                stack.push(h);
                // What a getter gave is held by nothing else. On an error the caller drops the root.
                self.temp_roots.push(v);
                if let Class::Array { .. } = self.heap.class(h) {
                    out.push('[');
                    let mut i = 0;
                    while i < self.heap.array_length(h) {
                        if i > 0 {
                            out.push(',');
                        }
                        let e = self.get_obj(h, Key::Index(i), v)?;
                        self.render_value(e, stack, out, true)?;
                        i += 1;
                    }
                    out.push(']');
                } else {
                    out.push('{');
                    let mut first = true;
                    let atoms = self.key_mark();
                    let keys: Vec<(Key, bool)> = if self.is_proxy(h) {
                        let ks = self.own_key_list(h, true, super::object::KeyKind::Strings)?;
                        ks.into_iter().map(|k| (k, true)).collect()
                    } else {
                        self.own_keys(h)?
                    };
                    for (k, enumerable) in keys {
                        if !enumerable {
                            continue;
                        }
                        let pv = self.get_obj(h, k, v)?;
                        let mark = out.len();
                        if !first {
                            out.push(',');
                        }
                        let text = self.key_text(k);
                        quote(&Chars::from_text(&text), out);
                        out.push(':');
                        if self.render_value(pv, stack, out, false)? {
                            first = false;
                        } else {
                            out.truncate(mark);
                        }
                    }
                    self.unroot_atoms(atoms);
                    out.push('}');
                }
                self.temp_roots.pop();
                stack.pop();
            }
        }
        Ok(true)
    }

    #[allow(dead_code)]
    fn unused_key(&self, _: Key) {}
}

fn quote(c: &Chars, out: &mut String) {
    out.push('"');
    let units = c.to_units();
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            0x0a => out.push_str("\\n"),
            0x0d => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            0..=0x1f => out.push_str(&format!("\\u{:04x}", u)),
            0xd800..=0xdbff if i + 1 < units.len() && (0xdc00..=0xdfff).contains(&units[i + 1]) => {
                let cp = 0x10000 + (((u as u32) - 0xd800) << 10) + ((units[i + 1] as u32) - 0xdc00);
                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                i += 1;
            }
            0xd800..=0xdfff => out.push_str(&format!("\\u{:04x}", u)),
            _ => out.push(char::from_u32(u as u32).unwrap_or('\u{fffd}')),
        }
        i += 1;
    }
    out.push('"');
}
