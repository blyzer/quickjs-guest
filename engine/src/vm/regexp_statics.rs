//! What the last match was, as properties of `RegExp` itself: `RegExp.$1` to `$9`, `input` (`$_`), `lastMatch` (`$&`),
//! `lastParen` (`$+`), `leftContext` and `rightContext`. Old scripts read them after an `exec` or a `replace`. They follow
//! the proposal "Legacy RegExp features": accessors that only work on `RegExp` itself, and that throw after a match of
//! an object made by a subclass, which is not theirs to tell.

use super::symbol::CONFIG;
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::regexp::UNSET;
use crate::value::{Obj, Str, Value};

/// A text that one of the properties reads.
#[derive(Clone, Copy, Default)]
enum Text {
    /// Nothing has matched yet: every property is empty.
    #[default]
    None,
    /// The last match was by an object of a subclass.
    Hidden,
    Of(Handle<Str>),
}

/// The last successful match. It keeps the whole text it was found in, and the properties cut out their part when
/// they are read.
#[derive(Default)]
pub(crate) struct LastMatch {
    /// What `RegExp.input` is: the text of the match, or what a script has set it to.
    input: Text,
    text: Text,
    /// Start and end of the match, of its groups 1 to 9, and of its last group.
    at: [[u32; 2]; 11],
}

const PAREN: usize = 10;

impl LastMatch {
    pub fn roots(&self) -> impl Iterator<Item = Value> {
        [self.input, self.text].into_iter().filter_map(|t| match t {
            Text::Of(h) => Some(Value::String(h)),
            _ => None,
        })
    }
}

impl Vm {
    /// Keep the match with these `caps` in `s`, or if it was not by an object of `RegExp` itself, that it is hidden.
    pub(super) fn note_match(&mut self, own: bool, s: Handle<Str>, caps: &[u32]) {
        let last = &mut self.last_match;
        if !own {
            (last.input, last.text) = (Text::Hidden, Text::Hidden);
            return;
        }
        (last.input, last.text) = (Text::Of(s), Text::Of(s));
        let caps = caps.as_chunks::<2>().0;
        last.at = [[UNSET; 2]; 11];
        let n = caps.len().min(PAREN);
        last.at[..n].copy_from_slice(&caps[..n]);
        if let [_, .., paren] = caps {
            last.at[PAREN] = *paren;
        }
    }

    fn check_is_regexp_ctor(&mut self, this: Value) -> R<()> {
        match (this, self.realm.regexp_ctor) {
            (Value::Object(a), Value::Object(b)) if a == b => Ok(()),
            _ => Err(self.type_error("RegExp static property accessed on an incompatible receiver")),
        }
    }

    /// The part of the last text that `cut` gives from what is known of the match and the length of the text.
    fn of_last_match(&mut self, this: Value, cut: impl Fn(&LastMatch, usize) -> [u32; 2]) -> R<Value> {
        self.check_is_regexp_ctor(this)?;
        match self.last_match.text {
            Text::None => self.new_str(""),
            Text::Hidden => Err(self.hidden()),
            // It is a root.
            Text::Of(h) => {
                let chars = self.flat_in_room(h)?;
                let [a, b] = cut(&self.last_match, chars.len());
                match a == UNSET || b == UNSET {
                    true => self.new_str(""),
                    false => self.piece(&chars, a as usize, b as usize),
                }
            }
        }
    }

    fn hidden(&mut self) -> super::Ex {
        self.type_error("the last match was by a subclass of RegExp")
    }

    pub(super) fn install_regexp_statics(&mut self, ctor: Handle<Obj>) -> R<()> {
        for name in ["input", "$_"] {
            let get = self.native(&format!("get {name}"), 0, get_input, false)?;
            let set = self.native(&format!("set {name}"), 1, set_input, false)?;
            let key = Key::Atom(self.heap.intern_permanent(name)?);
            self.define_accessor_prop(ctor, key, Some(get), Some(set), CONFIG)?;
        }
        for (name, f) in [
            ("lastMatch", get_group::<0> as NativeFn),
            ("$&", get_group::<0>),
            ("lastParen", get_group::<PAREN>),
            ("$+", get_group::<PAREN>),
            ("leftContext", get_left),
            ("$`", get_left),
            ("rightContext", get_right),
            ("$'", get_right),
            ("$1", get_group::<1>),
            ("$2", get_group::<2>),
            ("$3", get_group::<3>),
            ("$4", get_group::<4>),
            ("$5", get_group::<5>),
            ("$6", get_group::<6>),
            ("$7", get_group::<7>),
            ("$8", get_group::<8>),
            ("$9", get_group::<9>),
        ] {
            let key = Key::Atom(self.heap.intern_permanent(name)?);
            self.getter(ctor, key, name, f)?;
        }
        Ok(())
    }
}

fn get_group<const N: usize>(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    vm.of_last_match(this, |m, _| m.at[N])
}

fn get_left(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    vm.of_last_match(this, |m, _| [0, m.at[0][0]])
}

fn get_right(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    vm.of_last_match(this, |m, len| [m.at[0][1], len as u32])
}

fn get_input(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    vm.check_is_regexp_ctor(this)?;
    match vm.last_match.input {
        Text::None => vm.new_str(""),
        Text::Hidden => Err(vm.hidden()),
        Text::Of(h) => Ok(Value::String(h)),
    }
}

fn set_input(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.check_is_regexp_ctor(this)?;
    let h = vm.to_string(vm.arg(args, 0))?;
    vm.last_match.input = Text::Of(h);
    Ok(Value::Undefined)
}
