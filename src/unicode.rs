//! Identifier classes for the Rust parser.
//!
//! Letters come from Rust's Unicode data. This replaces the slice of
//! QuickJS-NG's tables that the new parser needs. Programs that need the rest
//! of those tables still fall through to the C engine.

pub fn is_id_start(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_alphabetic()
}

pub fn is_id_continue(ch: char) -> bool {
    is_id_start(ch) || ch.is_numeric()
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_unicode_probe() -> i32 {
    if !is_id_start('é') || !is_id_start('_') || !is_id_start('$') || is_id_start('1') {
        return 0;
    }
    if !is_id_continue('1') || !is_id_continue('é') || is_id_continue(' ') {
        return 0;
    }
    1
}
