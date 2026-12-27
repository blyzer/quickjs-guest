//! WASM edge of the QuickJS redesign.
//!
//! Programs the Rust parser accepts run on a bytecode interpreter in this
//! crate. Everything else still goes through QuickJS-NG. This crate also owns
//! the heap, the session table, the promise bridge, and the `qg_*` exports.

mod alloc;
mod libc;
mod regexp;
mod unicode;
mod vm;

use std::alloc::{alloc, dealloc, Layout};
use std::cell::RefCell;
use std::ffi::{c_char, c_void, CString};
use std::ptr::NonNull;

const STATE_PENDING: i32 = 0;
const STATE_OK: i32 = 1;
const STATE_ERR: i32 = 2;
const KIND_UNDEFINED: i32 = 0;
const KIND_JSON: i32 = 1;
const KIND_TEXT: i32 = 2;
const MAX_JOBS: u32 = 200_000;
/// The fewest newly held values that make a sweep of `js_held` due.
const HELD_SWEEP_MIN: usize = 64;
/// QuickJS checks in once for about this many steps (`JS_INTERRUPT_COUNTER_INIT`
/// in the vendored source).
const STEPS_PER_POLL: u32 = 10_000;
/// The steps a program may take unless the host sets another limit.
const DEFAULT_STEP_LIMIT: u32 = 100_000_000;
/// The smallest growth of the C heap that does, away from its cap.
const HEAP_SWEEP_MIN: usize = 64 * 1024;
const STACK_BYTES: usize = 256 * 1024;

#[repr(C)]
struct JsRuntime {
    _private: [u8; 0],
}

#[repr(C)]
struct JsContext {
    _private: [u8; 0],
}

type JsCFunction = unsafe extern "C" fn(*mut JsContext, u64, i32, *mut u64) -> u64;
type InterruptFn = unsafe extern "C" fn(*mut JsContext, *mut c_void) -> i32;

unsafe extern "C" {
    fn fg_undefined() -> u64;
    fn fg_is_exception(value: u64) -> i32;
    fn fg_is_undefined(value: u64) -> i32;
    fn fg_is_string(value: u64) -> i32;
    fn fg_is_promise(value: u64) -> i32;
    fn fg_float64(ctx: *mut JsContext, value: f64) -> u64;
    fn fg_null() -> u64;
    fn fg_is_null(value: u64) -> i32;
    fn fg_is_bool(value: u64) -> i32;
    fn fg_is_number(value: u64) -> i32;
    fn fg_to_bool(ctx: *mut JsContext, value: u64) -> i32;
    fn fg_bool(ctx: *mut JsContext, value: i32) -> u64;
    fn fg_to_float64(ctx: *mut JsContext, out: *mut f64, value: u64) -> i32;
    fn fg_has_property(ctx: *mut JsContext, obj: u64, name: *const c_char) -> i32;
    fn fg_bind_rust_fun(ctx: *mut JsContext, name: *const c_char, length: i32, magic: i32) -> u64;
    fn fg_bind_closure(ctx: *mut JsContext, name: *const c_char, length: i32, id: i32) -> u64;
    fn fg_bind_resume(ctx: *mut JsContext, id: i32, rejected: i32) -> u64;
    fn fg_refcount(value: u64) -> i32;
    fn fg_same(ctx: *mut JsContext, left: u64, right: u64) -> i32;
    fn fg_is_callable(ctx: *mut JsContext, value: u64) -> i32;
    fn fg_is_date(value: u64) -> i32;
    fn fg_own_kind(ctx: *mut JsContext, obj: u64, name: *const c_char, out: *mut u64) -> i32;
    fn fg_throw_type(ctx: *mut JsContext, msg: *const c_char) -> u64;
    fn fg_is_object(value: u64) -> i32;
    fn fg_is_symbol(value: u64) -> i32;
    fn fg_define_source(ctx: *mut JsContext, fun: u64, text: *const c_char, len: usize);
    fn fg_define_symbol(ctx: *mut JsContext, obj: u64, key: u64, val: u64) -> i32;
    fn fg_to_object(ctx: *mut JsContext, value: u64) -> u64;
    fn fg_define_accessor(
        ctx: *mut JsContext,
        obj: u64,
        name: *const c_char,
        function: u64,
        setter: i32,
    ) -> i32;
    fn fg_throw_named(ctx: *mut JsContext, name: *const c_char, msg: *const c_char) -> u64;
    fn fg_assign_kind(ctx: *mut JsContext, obj: u64, name: *const c_char) -> i32;
    fn fg_set_sloppy(ctx: *mut JsContext, obj: u64, name: *const c_char, val: u64) -> i32;
    fn fg_define_data(ctx: *mut JsContext, obj: u64, name: *const c_char, val: u64) -> i32;

    fn JS_NewRuntime() -> *mut JsRuntime;
    fn JS_FreeRuntime(rt: *mut JsRuntime);
    fn JS_NewContext(rt: *mut JsRuntime) -> *mut JsContext;
    fn JS_FreeContext(ctx: *mut JsContext);
    fn JS_GetRuntime(ctx: *mut JsContext) -> *mut JsRuntime;
    fn JS_SetMemoryLimit(rt: *mut JsRuntime, limit: usize);
    fn JS_SetMaxStackSize(rt: *mut JsRuntime, stack_size: usize);
    fn JS_SetRuntimeOpaque(rt: *mut JsRuntime, opaque: *mut c_void);
    fn JS_GetRuntimeOpaque(rt: *mut JsRuntime) -> *mut c_void;
    fn JS_PollNext(ctx: *mut JsContext);
    fn JS_AddPollSteps(ctx: *mut JsContext, steps: i32);
    fn JS_SetInterruptHandler(rt: *mut JsRuntime, cb: Option<InterruptFn>, opaque: *mut c_void);
    fn JS_FreeValue(ctx: *mut JsContext, value: u64);
    fn JS_DupValue(ctx: *mut JsContext, value: u64) -> u64;
    fn JS_IsStrictEqual(ctx: *mut JsContext, left: u64, right: u64) -> i32;
    fn JS_GetException(ctx: *mut JsContext) -> u64;
    fn JS_Throw(ctx: *mut JsContext, obj: u64) -> u64;
    fn JS_NewError(ctx: *mut JsContext) -> u64;
    fn JS_NewObject(ctx: *mut JsContext) -> u64;
    fn JS_NewStringLen(ctx: *mut JsContext, str: *const c_char, len: usize) -> u64;
    fn JS_ToCStringLen2(
        ctx: *mut JsContext,
        plen: *mut usize,
        val: u64,
        cesu8: i32,
    ) -> *const c_char;
    fn JS_FreeCString(ctx: *mut JsContext, ptr: *const c_char);
    fn JS_GetGlobalObject(ctx: *mut JsContext) -> u64;
    fn JS_GetPropertyStr(ctx: *mut JsContext, this_obj: u64, prop: *const c_char) -> u64;
    fn JS_GetProperty(ctx: *mut JsContext, this_obj: u64, prop: u32) -> u64;
    fn JS_ValueToAtom(ctx: *mut JsContext, val: u64) -> u32;
    fn JS_FreeAtom(ctx: *mut JsContext, atom: u32);
    fn JS_AtomToValue(ctx: *mut JsContext, atom: u32) -> u64;
    fn JS_IsInstanceOf(ctx: *mut JsContext, val: u64, obj: u64) -> i32;
    fn JS_SetPropertyStr(ctx: *mut JsContext, this_obj: u64, prop: *const c_char, val: u64) -> i32;
    fn JS_NewCFunction2(
        ctx: *mut JsContext,
        func: JsCFunction,
        name: *const c_char,
        length: i32,
        cproto: i32,
        magic: i32,
    ) -> u64;
    fn JS_Eval(
        ctx: *mut JsContext,
        input: *const c_char,
        input_len: usize,
        filename: *const c_char,
        eval_flags: i32,
    ) -> u64;
    fn JS_Call(ctx: *mut JsContext, func: u64, this_obj: u64, argc: i32, argv: *mut u64) -> u64;
    fn JS_CallConstructor(ctx: *mut JsContext, func: u64, argc: i32, argv: *mut u64) -> u64;
    fn JS_ParseJSON(
        ctx: *mut JsContext,
        buf: *const c_char,
        buf_len: usize,
        filename: *const c_char,
    ) -> u64;
    fn JS_JSONStringify(ctx: *mut JsContext, obj: u64, replacer: u64, space: u64) -> u64;
    fn JS_ExecutePendingJob(rt: *mut JsRuntime, pctx: *mut *mut JsContext) -> i32;
    fn JS_NewPromiseCapability(ctx: *mut JsContext, resolving_funcs: *mut u64) -> u64;
    fn JS_PromiseState(ctx: *mut JsContext, promise: u64) -> i32;
    fn JS_PromiseResult(ctx: *mut JsContext, promise: u64) -> u64;
    fn JS_PromiseMarkAsHandled(ctx: *mut JsContext, promise: u64);
}

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn qg_host_call(
        session: u32,
        promise_id: u32,
        ref_ptr: *const u8,
        ref_len: usize,
        args_ptr: *const u8,
        args_len: usize,
    );
    fn qg_host_sync(
        session: u32,
        op_ptr: *const u8,
        op_len: usize,
        arg_ptr: *const u8,
        arg_len: usize,
        out_ptr: *mut u8,
        out_cap: usize,
    ) -> i32;
    fn qg_host_print(session: u32, ptr: *const u8, len: usize);
    pub(crate) fn qg_should_interrupt(session: u32) -> i32;
    fn qg_now_us() -> f64;
}

struct Resolvers {
    resolve: u64,
    reject: u64,
}

struct Session {
    id: u32,
    rt: *mut JsRuntime,
    ctx: *mut JsContext,
    promises: Vec<Option<Resolvers>>,
    top: u64,
    top_live: bool,
    state: i32,
    kind: i32,
    result: Vec<u8>,
    machine: vm::Machine,
    engine: i32,
    /// One QuickJS function object per Rust function id. Zero means vacant.
    fun_js: Vec<u64>,
    /// QuickJS values held for [`vm::Value::Opaque`] ids. Zero means vacant.
    js_held: Vec<u64>,
    /// Values added to `js_held` since the last sweep, and the count or the C
    /// heap size that makes the next one due.
    held_new: usize,
    held_due: usize,
    heap_due: usize,
    /// The QuickJS function made for each closure id that QuickJS may hold, so
    /// one closure is one function object. Zero means vacant. An entry pins
    /// its closure.
    closure_funs: Vec<u64>,
    /// Entries of `closure_funs` in use, and the count that triggers a sweep.
    closure_cached: usize,
    closure_limit: usize,
    /// `Symbol.toPrimitive` captured at startup, not from the mutable global.
    to_primitive: u32,
    /// The original host functions. A script replacement is a different object.
    host_sync: u64,
    host_print: u64,
    host_call: u64,
    /// Script `let` and `const` names already declared in QuickJS's global scope.
    mirrored: Vec<String>,
    /// While a program runs on QuickJS: each mirrored binding with the value
    /// both sides last agreed on. Empty otherwise.
    tracked: Vec<(String, u64)>,
    /// How many times the tracked `let`s have been written back to QuickJS.
    write_backs: u32,
    /// Whether any program has run on QuickJS, so it may declare globals.
    qjs_ran: bool,
    /// Whether `qg_eval` offers a program to the Rust machine before QuickJS.
    /// Off unless the host asks, before its first program.
    rust_front: bool,
    evaluated: bool,
    /// Whether QuickJS was stopped since the program began, by the host or by
    /// the step limit, and whether it was the limit. Script code can turn a
    /// stop into a rejection that nothing reports, so it is remembered here.
    interrupted: bool,
    exhausted: bool,
    /// Whether one of this module's snippets holds extra steps.
    graced: bool,
    /// How often QuickJS has checked in since the host last started it, and
    /// how often it may (`0` for any number). See `qg_set_step_limit`.
    polls: u32,
    poll_limit: u32,
    /// The QuickJS function that runs one operator on BigInt or Symbol
    /// operands. Zero until first needed.
    op_fn: u64,
    /// `(value, onFulfilled, onRejected) => PromiseResolve(value).then(...)`
    /// over the intrinsics as they were at startup. Zero if it could not be made.
    await_fn: u64,
}

struct Slots {
    items: Vec<Option<NonNull<Session>>>,
}

thread_local! {
    static SLOTS: RefCell<Slots> = RefCell::new(Slots { items: vec![None] });
}

pub(crate) enum HostPrim {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Fun(u16),
    /// An owned QuickJS value that is not a primitive or a Rust function.
    Object(u64),
}

pub(crate) enum Sync {
    Keep,
    Accessor,
    Set(vm::Value),
    Text(String),
}

/// Whether QuickJS has a global `let` or `const` of this name.
unsafe fn quickjs_lexical_exists(ctx: *mut JsContext, name: &str) -> bool {
    let Ok(c_name) = CString::new(name) else {
        return false;
    };
    let found = JS_Eval(ctx, c_name.as_ptr(), name.len(), c"lexical".as_ptr(), 0);
    let exists = fg_is_exception(found) == 0;
    if !exists {
        clear_exception(ctx);
    }
    JS_FreeValue(ctx, found);
    exists
}

pub(crate) unsafe fn lookup_global(session_id: u32, name: &str) -> Result<HostPrim, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let has = fg_has_property(ctx, global, c_name.as_ptr());
    let value = if has <= 0 {
        // Not a property. A `let` a program run on QuickJS declared is still
        // visible by name.
        let found = JS_Eval(ctx, c_name.as_ptr(), name.len(), c"lexical".as_ptr(), 0);
        if fg_is_exception(found) != 0 {
            clear_exception(ctx);
            JS_FreeValue(ctx, found);
            JS_FreeValue(ctx, global);
            return Err(vm::Fail::Error(format!(
                "ReferenceError: {name} is not defined"
            )));
        }
        found
    } else {
        JS_GetPropertyStr(ctx, global, c_name.as_ptr())
    };
    JS_FreeValue(ctx, global);
    if fg_is_exception(value) != 0 {
        JS_FreeValue(ctx, value);
        return Err(vm::Fail::Unsupported);
    }
    let prim = if fg_is_undefined(value) != 0 {
        HostPrim::Undef
    } else if fg_is_null(value) != 0 {
        HostPrim::Null
    } else if fg_is_bool(value) != 0 {
        HostPrim::Bool(fg_to_bool(ctx, value) != 0)
    } else if fg_is_number(value) != 0 {
        let mut number = 0.0;
        if fg_to_float64(ctx, &mut number, value) != 0 {
            JS_FreeValue(ctx, value);
            return Err(vm::Fail::Unsupported);
        }
        HostPrim::Num(number)
    } else if fg_is_string(value) != 0 {
        let mut len = 0;
        let ptr = JS_ToCStringLen2(ctx, &mut len, value, 0);
        if ptr.is_null() {
            JS_FreeValue(ctx, value);
            return Err(vm::Fail::Unsupported);
        }
        let text = std::slice::from_raw_parts(ptr as *const u8, len);
        let owned = String::from_utf8_lossy(text).into_owned();
        JS_FreeCString(ctx, ptr);
        HostPrim::Str(owned)
    } else if let Some(id) = fun_id(session, ctx, value) {
        HostPrim::Fun(id)
    } else {
        return Ok(HostPrim::Object(value));
    };
    JS_FreeValue(ctx, value);
    Ok(prim)
}

pub(crate) unsafe fn sync_global(
    session_id: u32,
    name: &str,
    current: vm::Value,
) -> Result<Sync, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let mut owned = 0u64;
    let kind = fg_own_kind(ctx, global, c_name.as_ptr(), &mut owned);
    JS_FreeValue(ctx, global);
    match kind {
        2 => Ok(Sync::Accessor),
        1 => adopt(session, ctx, owned, current),
        -1 => {
            let text = take_exception_text(ctx);
            Err(vm::Fail::Error(if text.is_empty() {
                "TypeError".to_string()
            } else {
                text
            }))
        }
        _ => Ok(Sync::Keep),
    }
}

unsafe fn adopt(
    session: *mut Session,
    ctx: *mut JsContext,
    value: u64,
    current: vm::Value,
) -> Result<Sync, vm::Fail> {
    if fg_is_undefined(value) != 0 {
        JS_FreeValue(ctx, value);
        return Ok(Sync::Set(vm::Value::Undef));
    }
    if fg_is_null(value) != 0 {
        JS_FreeValue(ctx, value);
        return Ok(Sync::Set(vm::Value::Null));
    }
    if fg_is_bool(value) != 0 {
        let bit = fg_to_bool(ctx, value) != 0;
        JS_FreeValue(ctx, value);
        return Ok(Sync::Set(vm::Value::Bool(bit)));
    }
    if fg_is_number(value) != 0 {
        let mut number = 0.0;
        if fg_to_float64(ctx, &mut number, value) != 0 {
            JS_FreeValue(ctx, value);
            return Err(vm::Fail::Unsupported);
        }
        JS_FreeValue(ctx, value);
        return Ok(Sync::Set(vm::Value::Num(number)));
    }
    if let Some(id) = fun_id(session, ctx, value) {
        JS_FreeValue(ctx, value);
        return Ok(Sync::Set(vm::Value::Fun(id)));
    }
    if fg_is_string(value) != 0 {
        let text = js_to_string(ctx, value);
        JS_FreeValue(ctx, value);
        return Ok(Sync::Text(text));
    }
    if let vm::Value::Host(kind) = current {
        let saved = match kind {
            vm::HostFn::Sync => (*session).host_sync,
            vm::HostFn::Print => (*session).host_print,
            vm::HostFn::Call => (*session).host_call,
        };
        if saved != 0 && (saved == value || fg_same(ctx, saved, value) != 0) {
            JS_FreeValue(ctx, value);
            return Ok(Sync::Keep);
        }
    }
    Ok(Sync::Set(vm::Value::Opaque(hold_js(session, value))))
}

pub(crate) enum JsPrim {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
}

/// Closure functions cached before the first sweep.
const CLOSURE_FUN_LIMIT: usize = 1024;

/// Whether `fg_refcount` reads a real count in this QuickJS build: a fresh
/// object has one reference, and a duplicate makes two.
unsafe fn refcount_readable(ctx: *mut JsContext) -> bool {
    let probe = JS_NewObject(ctx);
    let one = fg_refcount(probe);
    let copy = JS_DupValue(ctx, probe);
    let two = fg_refcount(probe);
    JS_FreeValue(ctx, copy);
    JS_FreeValue(ctx, probe);
    one == 1 && two == 2
}

/// Drop the cached function of every closure that only the cache still
/// references, and unpin the closure so the machine can collect it.
unsafe fn sweep_closure_funs(session: *mut Session) {
    let ctx = (*session).ctx;
    if !refcount_readable(ctx) {
        // Without a trusted count nothing is dropped; the cache only grows.
        (*session).closure_limit = (*session).closure_limit.saturating_mul(2);
        return;
    }
    let mut live = 0;
    let mut dropped: Vec<u32> = Vec::new();
    {
        let funs = &mut (*session).closure_funs;
        for (index, slot) in funs.iter_mut().enumerate() {
            if *slot == 0 {
                continue;
            }
            if fg_refcount(*slot) == 1 {
                JS_FreeValue(ctx, *slot);
                *slot = 0;
                dropped.push(index as u32);
            } else {
                live += 1;
            }
        }
    }
    for index in dropped {
        (*session).machine.unpin_closure(index);
    }
    (*session).closure_cached = live;
    (*session).closure_limit = CLOSURE_FUN_LIMIT.max(live.saturating_mul(2));
}

/// The JavaScript function for a closure, one object per closure. The closure
/// stays pinned while the function is cached, which is until QuickJS holds no
/// other reference to it and a sweep finds that.
unsafe fn closure_js(session: *mut Session, id: u32) -> u64 {
    let ctx = (*session).ctx;
    let Some(func) = (*session).machine.closure_function(id) else {
        return fg_undefined();
    };
    let existing = {
        let funs = &(*session).closure_funs;
        funs.get(id as usize).copied().unwrap_or(0)
    };
    if existing != 0 {
        return JS_DupValue(ctx, existing);
    }
    if (*session).closure_cached >= (*session).closure_limit {
        sweep_closure_funs(session);
    }
    let (name, length) = {
        let machine = &(*session).machine;
        (
            machine.function_name(func).unwrap_or("function").to_string(),
            machine.function_len(func).unwrap_or(0),
        )
    };
    let c_name = CString::new(name).unwrap_or_else(|_| c"function".into());
    let fun = fg_bind_closure(ctx, c_name.as_ptr(), length, id as i32);
    if let Some(text) = (*session).machine.function_source(func) {
        fg_define_source(ctx, fun, text.as_ptr() as *const c_char, text.len());
    }
    (*session).machine.pin_closure(id);
    let slot = id as usize;
    let kept = JS_DupValue(ctx, fun);
    {
        let funs = &mut (*session).closure_funs;
        if funs.len() <= slot {
            funs.resize(slot + 1, 0);
        }
        funs[slot] = kept;
    }
    (*session).closure_cached += 1;
    fun
}

/// `ToPrimitive` of a function made on this machine: its `toString` runs in
/// QuickJS, so the source text it carries, or an override, is what comes back.
pub(crate) unsafe fn fun_primitive(
    session_id: u32,
    value: vm::Value,
    hint: u8,
) -> Result<JsPrim, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let js = materialize(session, value);
    if fg_is_exception(js) != 0 {
        JS_FreeValue((*session).ctx, js);
        return Err(vm::Fail::Unsupported);
    }
    let id = hold_js(session, js);
    to_primitive(session_id, id, hint)
}

/// Ordinary `ToPrimitive`. `string_hint` tries `toString` before `valueOf`.
/// Addition and numeric comparison use the default order, `valueOf` first.
pub(crate) unsafe fn to_primitive(session_id: u32, id: u32, hint: u8) -> Result<JsPrim, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let object = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    // A symbol or BigInt has no `valueOf`/`toString` walk. Its conversion
    // throws or differs by operator, so QuickJS keeps it.
    if object == 0 || fg_is_object(object) == 0 {
        return Err(vm::Fail::Unsupported);
    }
    if let Some(prim) = symbol_primitive(session, ctx, object, hint)? {
        return Ok(prim);
    }
    let string_first = hint == 2 || (hint == 0 && is_date(object));
    let names: [&str; 2] = if string_first {
        ["toString", "valueOf"]
    } else {
        ["valueOf", "toString"]
    };
    for name in names {
        let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
        let method = JS_GetPropertyStr(ctx, object, c_name.as_ptr());
        if fg_is_exception(method) != 0 {
            JS_FreeValue(ctx, method);
            return Err(capture_thrown(session, ctx));
        }
        if fg_is_callable(ctx, method) == 0 {
            JS_FreeValue(ctx, method);
            continue;
        }
        let result = JS_Call(ctx, method, object, 0, std::ptr::null_mut());
        JS_FreeValue(ctx, method);
        if fg_is_exception(result) != 0 {
            JS_FreeValue(ctx, result);
            return Err(capture_thrown(session, ctx));
        }
        if let Some(prim) = js_prim(ctx, result) {
            JS_FreeValue(ctx, result);
            return Ok(prim);
        }
        JS_FreeValue(ctx, result);
    }
    Err(vm::Fail::Error(
        "TypeError: Cannot convert object to primitive value".to_string(),
    ))
}

unsafe fn symbol_primitive(
    session: *mut Session,
    ctx: *mut JsContext,
    object: u64,
    hint: u8,
) -> Result<Option<JsPrim>, vm::Fail> {
    let atom = (*session).to_primitive;
    if atom == 0 {
        return Ok(None);
    }
    let method = JS_GetProperty(ctx, object, atom);
    if fg_is_exception(method) != 0 {
        JS_FreeValue(ctx, method);
        return Err(capture_thrown(session, ctx));
    }
    if fg_is_callable(ctx, method) == 0 {
        JS_FreeValue(ctx, method);
        return Ok(None);
    }
    let hint_text = match hint {
        2 => c"string",
        1 => c"number",
        _ => c"default",
    };
    let hint_js = JS_NewStringLen(ctx, hint_text.as_ptr(), hint_text.to_bytes().len());
    let mut argv = [hint_js];
    let result = JS_Call(ctx, method, object, 1, argv.as_mut_ptr());
    JS_FreeValue(ctx, method);
    JS_FreeValue(ctx, hint_js);
    if fg_is_exception(result) != 0 {
        JS_FreeValue(ctx, result);
        return Err(capture_thrown(session, ctx));
    }
    if let Some(prim) = js_prim(ctx, result) {
        JS_FreeValue(ctx, result);
        return Ok(Some(prim));
    }
    JS_FreeValue(ctx, result);
    Err(vm::Fail::Error(
        "TypeError: Cannot convert object to primitive value".to_string(),
    ))
}

unsafe fn is_date(object: u64) -> bool {
    fg_is_date(object) != 0
}

unsafe fn capture_intrinsics(ctx: *mut JsContext) -> u32 {
    let global = JS_GetGlobalObject(ctx);
    let symbol = JS_GetPropertyStr(ctx, global, c"Symbol".as_ptr());
    let key = JS_GetPropertyStr(ctx, symbol, c"toPrimitive".as_ptr());
    JS_FreeValue(ctx, symbol);
    JS_FreeValue(ctx, global);
    if fg_is_exception(key) != 0 {
        JS_FreeValue(ctx, key);
        clear_exception(ctx);
        return 0;
    }
    let atom = JS_ValueToAtom(ctx, key);
    JS_FreeValue(ctx, key);
    atom
}

const AWAIT_SOURCE: &std::ffi::CStr = c"(function () { var P = Promise, resolve = P.resolve, then = P.prototype.then; return function (v, f, g) { return then.call(resolve.call(P, v), f, g); }; })()";

/// The function an `await` calls, built before a script can change `Promise`.
unsafe fn capture_await(ctx: *mut JsContext) -> u64 {
    let made = JS_Eval(
        ctx,
        AWAIT_SOURCE.as_ptr(),
        AWAIT_SOURCE.to_bytes().len(),
        c"await".as_ptr(),
        0,
    );
    if fg_is_exception(made) != 0 {
        JS_FreeValue(ctx, made);
        clear_exception(ctx);
        return 0;
    }
    made
}

/// A new promise for an `async` call: its held id, and the ids of its resolve
/// and reject functions.
pub(crate) unsafe fn promise_new(
    session_id: u32,
) -> Result<(vm::Value, (u32, u32, u32)), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let mut funcs = [0u64; 2];
    let promise = JS_NewPromiseCapability(ctx, funcs.as_mut_ptr());
    if fg_is_exception(promise) != 0 {
        JS_FreeValue(ctx, promise);
        return Err(capture_thrown(session, ctx));
    }
    let promise_id = hold_js(session, promise);
    let resolve = hold_js(session, funcs[0]);
    let reject = hold_js(session, funcs[1]);
    Ok((vm::Value::Opaque(promise_id), (promise_id, resolve, reject)))
}

unsafe fn held_function(session: *mut Session, id: u32) -> Option<u64> {
    let table = &(*session).js_held;
    let held = table.get(id as usize).copied().unwrap_or(0);
    if held == 0 {
        None
    } else {
        Some(held)
    }
}

unsafe fn call_settler(session: *mut Session, id: u32, arg: u64) -> Result<(), vm::Fail> {
    let ctx = (*session).ctx;
    let Some(func) = held_function(session, id) else {
        JS_FreeValue(ctx, arg);
        return Ok(());
    };
    let mut argv = [arg];
    let ret = JS_Call(ctx, func, fg_undefined(), 1, argv.as_mut_ptr());
    JS_FreeValue(ctx, arg);
    if fg_is_exception(ret) != 0 {
        JS_FreeValue(ctx, ret);
        return Err(capture_thrown(session, ctx));
    }
    JS_FreeValue(ctx, ret);
    Ok(())
}

/// Resolve an `async` call's promise. QuickJS's own resolve function follows a
/// thenable, as the language says.
pub(crate) unsafe fn promise_resolve(
    session_id: u32,
    resolve: u32,
    value: vm::Value,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let arg = value_to_js(session, "function", value, None);
    call_settler(session, resolve, arg)
}

pub(crate) unsafe fn promise_reject_held(
    session_id: u32,
    reject: u32,
    reason: u32,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let arg = dup_held(session, reason);
    let arg = if arg == 0 { fg_undefined() } else { arg };
    call_settler(session, reject, arg)
}

pub(crate) unsafe fn promise_reject_text(
    session_id: u32,
    reject: u32,
    text: &str,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let thrown = throw_named(ctx, text);
    JS_FreeValue(ctx, thrown);
    let error = JS_GetException(ctx);
    call_settler(session, reject, error)
}

/// `await value`: wait on it with QuickJS's own promise machinery, then run the
/// suspended call `id` again from a job.
pub(crate) unsafe fn await_register(
    session_id: u32,
    id: u32,
    value: vm::Value,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let func = (*session).await_fn;
    if func == 0 {
        return Err(vm::Fail::Unsupported);
    }
    let mut args = [
        value_to_js(session, "function", value, None),
        fg_bind_resume(ctx, id as i32, 0),
        fg_bind_resume(ctx, id as i32, 1),
    ];
    let ret = JS_Call(ctx, func, fg_undefined(), 3, args.as_mut_ptr());
    for arg in args {
        JS_FreeValue(ctx, arg);
    }
    if fg_is_exception(ret) != 0 {
        JS_FreeValue(ctx, ret);
        return Err(capture_thrown(session, ctx));
    }
    JS_FreeValue(ctx, ret);
    Ok(())
}

/// A job found the value an `await` was waiting on. `rejected` says it is the
/// reason of a rejection, which ends the function: this machine has no
/// `catch`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_rust_resume(
    ctx: *mut JsContext,
    argc: i32,
    argv: *mut u64,
    id: i32,
    rejected: i32,
) -> u64 {
    let session = session_of(ctx);
    if session.is_null() || id < 0 {
        return fg_undefined();
    }
    let arg = if argc > 0 { *argv } else { fg_undefined() };
    let session_id = (*session).id;
    if rejected != 0 {
        if let Some(reject) = (*session).machine.abandon(id as u32) {
            let _ = call_settler(session, reject, JS_DupValue(ctx, arg));
        }
        release_if_due(session);
        return fg_undefined();
    }
    let value = match js_arg(session, arg, &[]) {
        Ok(value) => value,
        Err(()) => {
            set_error(session, "out of memory");
            return fg_undefined();
        }
    };
    // A program running on QuickJS may have changed a `let` this call reads.
    let synced = !(*session).tracked.is_empty();
    if synced {
        sync_lexicals_to_rust(session);
    }
    let outcome = (*session).machine.resume(session_id, id as u32, value);
    if synced {
        sync_lexicals_to_quickjs(session);
    }
    match outcome {
        Ok(()) => {}
        Err(vm::Fail::Error(text)) => set_error(session, &text),
        Err(vm::Fail::Unsupported) => {
            set_error(session, "cannot fall back after a host effect");
        }
        Err(vm::Fail::Thrown(_)) | Err(vm::Fail::Suspended) => {}
    }
    release_if_due(session);
    fg_undefined()
}

unsafe fn js_prim(ctx: *mut JsContext, value: u64) -> Option<JsPrim> {
    if fg_is_undefined(value) != 0 {
        return Some(JsPrim::Undef);
    }
    if fg_is_null(value) != 0 {
        return Some(JsPrim::Null);
    }
    if fg_is_bool(value) != 0 {
        return Some(JsPrim::Bool(fg_to_bool(ctx, value) != 0));
    }
    if fg_is_number(value) != 0 {
        let mut number = 0.0;
        if fg_to_float64(ctx, &mut number, value) != 0 {
            return None;
        }
        return Some(JsPrim::Num(number));
    }
    if fg_is_string(value) != 0 {
        return Some(JsPrim::Str(js_to_string(ctx, value)));
    }
    None
}

/// Whether a QuickJS value is truthy. A `0n` is not, and the machine cannot see
/// that from the id. The test runs no user code, so it is no host effect.
pub(crate) unsafe fn opaque_truthy(session_id: u32, id: u32) -> Result<bool, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let held = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    if held == 0 {
        return Err(vm::Fail::Unsupported);
    }
    match fg_to_bool((*session).ctx, held) {
        -1 => Err(capture_thrown(session, (*session).ctx)),
        bit => Ok(bit != 0),
    }
}

/// Whether a value is a QuickJS BigInt or Symbol. Their operators differ from
/// the number rules, so the machine hands the whole operation to QuickJS.
pub(crate) unsafe fn opaque_is_scalar(session_id: u32, id: u32) -> bool {
    let session = raw_session(session_id);
    if session.is_null() {
        return false;
    }
    let held = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    held != 0 && fg_is_object(held) == 0
}

const OP_SOURCE: &std::ffi::CStr = c"(function (op, a, b) { switch (op) { \
case 0: return a + b; case 1: return a - b; case 2: return a * b; \
case 3: return a / b; case 4: return a % b; case 5: return -a; \
case 6: return a < b; case 7: return a > b; case 8: return a <= b; \
case 9: return a >= b; case 10: return a == b; case 11: return a === b; \
case 12: return ++a; case 13: return --a; \
case 14: return typeof a === 'bigint' ? a : +a; } })";

/// Run one operator in QuickJS. `op` numbers: 0 `+`, 1 `-`, 2 `*`, 3 `/`,
/// 4 `%`, 5 unary `-`, 6 `<`, 7 `>`, 8 `<=`, 9 `>=`, 10 `==`, 11 `===`.
/// `effects` says an operand may run user code, which a replay would repeat.
pub(crate) unsafe fn opaque_op(
    session_id: u32,
    op: i32,
    left: vm::Value,
    right: vm::Value,
    roots: &[vm::Value],
) -> Result<(vm::Value, bool), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    if (*session).op_fn == 0 {
        let made = JS_Eval(
            ctx,
            OP_SOURCE.as_ptr(),
            OP_SOURCE.to_bytes().len(),
            c"operator".as_ptr(),
            0,
        );
        if fg_is_exception(made) != 0 {
            JS_FreeValue(ctx, made);
            return Err(vm::Fail::Unsupported);
        }
        (*session).op_fn = made;
    }
    let runs_code = |value: vm::Value| match value {
        vm::Value::Opaque(id) => !opaque_is_scalar(session_id, id),
        vm::Value::Fun(_) | vm::Value::Closure(_) => true,
        _ => false,
    };
    if matches!(left, vm::Value::Host(_)) || matches!(right, vm::Value::Host(_)) {
        return Err(vm::Fail::Unsupported);
    }
    let effects = runs_code(left) || runs_code(right);
    let mut args = [
        fg_float64(ctx, op as f64),
        value_to_js(session, "function", left, None),
        value_to_js(session, "function", right, None),
    ];
    let func = (*session).op_fn;
    let result = JS_Call(ctx, func, fg_undefined(), 3, args.as_mut_ptr());
    for arg in args {
        JS_FreeValue(ctx, arg);
    }
    if fg_is_exception(result) != 0 {
        JS_FreeValue(ctx, result);
        return Err(capture_thrown(session, ctx));
    }
    let converted = js_arg(session, result, roots);
    JS_FreeValue(ctx, result);
    match converted {
        Ok(value) => Ok((value, effects)),
        Err(()) => Err(vm::Fail::Error("out of memory".to_string())),
    }
}

pub(crate) unsafe fn opaque_to_number(session_id: u32, id: u32) -> Result<f64, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let held = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    // `-1n` is valid and `Number(Symbol())` throws; neither is a plain object
    // conversion, so a non-object belongs to QuickJS.
    if held == 0 || fg_is_object(held) == 0 {
        return Err(vm::Fail::Unsupported);
    }
    let mut number = 0.0;
    if fg_to_float64(ctx, &mut number, held) != 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(number)
}

pub(crate) unsafe fn new_object(session_id: u32) -> Result<vm::Value, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let object = JS_NewObject(ctx);
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    Ok(vm::Value::Opaque(hold_js(session, object)))
}

pub(crate) unsafe fn define_own(
    session_id: u32,
    base: vm::Value,
    name: &str,
    value: vm::Value,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let object = materialize(session, base);
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    let js = materialize(session, value);
    let defined = fg_define_data(ctx, object, c_name.as_ptr(), js);
    JS_FreeValue(ctx, object);
    if defined < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(())
}

/// Whether a value is a held symbol, which an object literal may use as a key.
pub(crate) unsafe fn is_symbol_value(session_id: u32, value: vm::Value) -> bool {
    let session = raw_session(session_id);
    let vm::Value::Opaque(id) = value else {
        return false;
    };
    if session.is_null() {
        return false;
    }
    let table = &(*session).js_held;
    let held = table.get(id as usize).copied().unwrap_or(0);
    held != 0 && fg_is_symbol(held) != 0
}

/// A computed key that is an object: `ToPropertyKey` runs once, in QuickJS,
/// so a boxed symbol or an object with `Symbol.toPrimitive` is exact. Returns
/// the text of a string key, or the held id of a symbol key.
pub(crate) unsafe fn property_key_of(
    session_id: u32,
    id: u32,
) -> Result<Result<String, u32>, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let held = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    if held == 0 {
        return Err(vm::Fail::Unsupported);
    }
    let atom = JS_ValueToAtom(ctx, held);
    if atom == 0 {
        return Err(capture_thrown(session, ctx));
    }
    let key = JS_AtomToValue(ctx, atom);
    JS_FreeAtom(ctx, atom);
    if fg_is_exception(key) != 0 {
        JS_FreeValue(ctx, key);
        return Err(capture_thrown(session, ctx));
    }
    if fg_is_symbol(key) != 0 {
        return Ok(Err(hold_js(session, key)));
    }
    let text = js_to_string(ctx, key);
    JS_FreeValue(ctx, key);
    Ok(Ok(text))
}

/// `{[symbol]: value}`: a data property under a symbol key.
pub(crate) unsafe fn define_own_symbol(
    session_id: u32,
    base: vm::Value,
    key: vm::Value,
    value: vm::Value,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let object = materialize(session, base);
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    let js_key = materialize(session, key);
    let js = materialize(session, value);
    let defined = fg_define_symbol(ctx, object, js_key, js);
    JS_FreeValue(ctx, js_key);
    JS_FreeValue(ctx, object);
    if defined < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(())
}

/// The receiver as sloppy-mode code sees `this`: the global object for
/// `undefined` and `null`, a wrapper object for a primitive.
pub(crate) unsafe fn this_object(
    session_id: u32,
    value: vm::Value,
) -> Result<vm::Value, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let object = match value {
        vm::Value::Undef | vm::Value::Null => JS_GetGlobalObject(ctx),
        vm::Value::Bool(_) | vm::Value::Num(_) | vm::Value::Str(_) => {
            let primitive = materialize(session, value);
            let object = fg_to_object(ctx, primitive);
            JS_FreeValue(ctx, primitive);
            object
        }
        vm::Value::Opaque(id) => {
            let held = {
                let table = &(*session).js_held;
                table.get(id as usize).copied().unwrap_or(0)
            };
            if held == 0 {
                return Err(vm::Fail::Unsupported);
            }
            if fg_is_object(held) != 0 {
                return Ok(value);
            }
            // A symbol or BigInt receiver is wrapped like any primitive.
            fg_to_object(ctx, held)
        }
        _ => return Ok(value),
    };
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    Ok(vm::Value::Opaque(hold_js(session, object)))
}

/// Define a getter or setter the way an object literal does.
pub(crate) unsafe fn define_accessor(
    session_id: u32,
    base: vm::Value,
    name: &str,
    function: vm::Value,
    setter: bool,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let object = materialize(session, base);
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    let js = materialize(session, function);
    let defined = fg_define_accessor(ctx, object, c_name.as_ptr(), js, i32::from(setter));
    JS_FreeValue(ctx, object);
    if defined < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(())
}

pub(crate) unsafe fn hold_owned(session_id: u32, value: u64) -> u32 {
    let session = raw_session(session_id);
    hold_js(session, value)
}

pub(crate) unsafe fn store_global(
    session_id: u32,
    name: &str,
    value: vm::Value,
    text: Option<&str>,
) -> Result<bool, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let has = fg_has_property(ctx, global, c_name.as_ptr());
    if has < 0 {
        JS_FreeValue(ctx, global);
        return Err(capture_thrown(session, ctx));
    }
    if has == 0 && quickjs_lexical_exists(ctx, name) {
        // A `let` a program run on QuickJS declared. Its owner writes it.
        JS_FreeValue(ctx, global);
        return Err(vm::Fail::Unsupported);
    }
    if has == 0 {
        // Sloppy code creates the global. A program that opens with
        // "use strict" never reaches this machine.
        let js = value_to_js(session, name, value, text);
        let wrote = fg_set_sloppy(ctx, global, c_name.as_ptr(), js);
        JS_FreeValue(ctx, global);
        if wrote < 0 {
            return Err(capture_thrown(session, ctx));
        }
        return Ok(wrote > 0);
    }
    let kind = fg_assign_kind(ctx, global, c_name.as_ptr());
    if kind < 0 {
        JS_FreeValue(ctx, global);
        return Err(capture_thrown(session, ctx));
    }
    if kind == 3 {
        JS_FreeValue(ctx, global);
        return Err(vm::Fail::Unsupported);
    }
    if kind == 2 {
        JS_FreeValue(ctx, global);
        return Ok(false);
    }
    let js = value_to_js(session, name, value, text);
    let wrote = fg_set_sloppy(ctx, global, c_name.as_ptr(), js);
    JS_FreeValue(ctx, global);
    if wrote < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(wrote > 0)
}

pub(crate) unsafe fn is_global_object(session_id: u32, value: vm::Value) -> bool {
    let vm::Value::Opaque(id) = value else {
        return false;
    };
    let session = raw_session(session_id);
    if session.is_null() {
        return false;
    }
    let ctx = (*session).ctx;
    let held = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    if held == 0 {
        return false;
    }
    let global = JS_GetGlobalObject(ctx);
    let same = fg_same(ctx, held, global) != 0;
    JS_FreeValue(ctx, global);
    same
}

pub(crate) unsafe fn write_global_property(
    session_id: u32,
    name: &str,
    value: vm::Value,
) -> Result<(), vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let owned;
    let text = match value {
        vm::Value::Str(id) => {
            owned = (*session).machine.string(id).to_string();
            Some(owned.as_str())
        }
        _ => None,
    };
    let js = value_to_js(session, name, value, text);
    let wrote = fg_set_sloppy(ctx, global, c_name.as_ptr(), js);
    JS_FreeValue(ctx, global);
    if wrote < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(())
}

pub(crate) unsafe fn global_assign_kind(session_id: u32, name: &str) -> Result<i32, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let kind = fg_assign_kind(ctx, global, c_name.as_ptr());
    JS_FreeValue(ctx, global);
    if kind < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(kind)
}

unsafe fn publish_vars(session: *mut Session) {
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let exports = (*session).machine.export_vars();
    for (name, value) in exports {
        let Ok(c_name) = CString::new(name.as_str()) else {
            continue;
        };
        let text;
        let borrowed = match value {
            vm::Value::Str(id) => {
                text = (*session).machine.string(id).to_string();
                Some(text.as_str())
            }
            _ => None,
        };
        let js = value_to_js(session, &name, value, borrowed);
        let wrote = fg_set_sloppy(ctx, global, c_name.as_ptr(), js);
        if wrote < 0 {
            let _ = take_exception_text(ctx);
        }
    }
    JS_FreeValue(ctx, global);
}

unsafe fn value_to_js(
    session: *mut Session,
    name: &str,
    value: vm::Value,
    text: Option<&str>,
) -> u64 {
    let ctx = (*session).ctx;
    if let vm::Value::Fun(id) = value {
        return cached_fun(session, id, name);
    }
    if let vm::Value::Closure(id) = value {
        return closure_js(session, id);
    }
    if let vm::Value::Opaque(id) = value {
        let held = {
            let table = &(*session).js_held;
            table.get(id as usize).copied().unwrap_or(0)
        };
        if held == 0 {
            return fg_undefined();
        }
        return JS_DupValue(ctx, held);
    }
    let owned;
    let text = match value {
        vm::Value::Str(id) if text.is_none() => {
            owned = (*session).machine.string(id).to_string();
            Some(owned.as_str())
        }
        _ => text,
    };
    vm_to_js(ctx, value, text)
}

unsafe fn cached_fun(session: *mut Session, id: u16, name: &str) -> u64 {
    let ctx = (*session).ctx;
    let slot = id as usize;
    let existing = {
        let table = &(*session).fun_js;
        table.get(slot).copied().unwrap_or(0)
    };
    if existing != 0 {
        return JS_DupValue(ctx, existing);
    }
    let len = {
        let machine = &(*session).machine;
        machine.function_len(id).unwrap_or(0)
    };
    let declared = {
        let machine = &(*session).machine;
        machine.function_name(id).unwrap_or(name).to_string()
    };
    let c_name = CString::new(declared).unwrap_or_else(|_| c"function".into());
    let fun = fg_bind_rust_fun(ctx, c_name.as_ptr(), len, id as i32);
    {
        let machine = &(*session).machine;
        if let Some(text) = machine.function_source(id) {
            fg_define_source(ctx, fun, text.as_ptr() as *const c_char, text.len());
        }
    }
    let kept = JS_DupValue(ctx, fun);
    {
        let table = &mut (*session).fun_js;
        if table.len() <= slot {
            table.resize(slot + 1, 0);
        }
        table[slot] = kept;
    }
    fun
}

unsafe fn fun_id(session: *mut Session, ctx: *mut JsContext, value: u64) -> Option<u16> {
    if fg_is_callable(ctx, value) == 0 {
        return None;
    }
    let table = &(*session).fun_js;
    for (index, &held) in table.iter().enumerate() {
        if held != 0 && (held == value || fg_same(ctx, held, value) != 0) {
            return Some(index as u16);
        }
    }
    None
}

unsafe fn hold_js(session: *mut Session, value: u64) -> u32 {
    let ctx = (*session).ctx;
    let table = &mut (*session).js_held;
    if let Some(index) = table
        .iter()
        .position(|&held| held != 0 && (held == value || fg_same(ctx, held, value) != 0))
    {
        JS_FreeValue(ctx, value);
        return index as u32;
    }
    (*session).held_new += 1;
    if let Some(index) = table.iter().position(|slot| *slot == 0) {
        table[index] = value;
        return index as u32;
    }
    table.push(value);
    (table.len() - 1) as u32
}

pub(crate) unsafe fn sweep_held(session_id: u32) {
    let session = raw_session(session_id);
    if !session.is_null() {
        release_if_due(session);
    }
}

/// A sweep reads every binding and frame and the whole table, too much to do
/// after each instruction or call. It is due once as many values were held as
/// survived the last one, or the C heap grew by a quarter since then, so dead
/// values stay in proportion to the live ones by count and by size. Near the
/// cap the heap may grow only by half of what is left.
unsafe fn release_if_due(session: *mut Session) {
    if (*session).held_new > 0
        && ((*session).held_new >= (*session).held_due || alloc::used() >= (*session).heap_due)
    {
        release_unbound(session);
    }
}

unsafe fn release_unbound(session: *mut Session) {
    let ctx = (*session).ctx;
    let held_len = {
        let table = &(*session).js_held;
        table.len()
    };
    let mut live = vec![false; held_len];
    let ids = {
        let machine = &(*session).machine;
        machine.opaque_ids()
    };
    for id in ids {
        if let Some(slot) = live.get_mut(id as usize) {
            *slot = true;
        }
    }
    let frame_ids = {
        let machine = &(*session).machine;
        machine.frame_opaque_ids()
    };
    for id in frame_ids {
        if let Some(slot) = live.get_mut(id as usize) {
            *slot = true;
        }
    }
    let table = &mut (*session).js_held;
    let mut kept = 0;
    for (index, slot) in table.iter_mut().enumerate() {
        if *slot != 0 && !live[index] {
            JS_FreeValue(ctx, *slot);
            *slot = 0;
        }
        kept += usize::from(*slot != 0);
    }
    (*session).held_new = 0;
    (*session).held_due = kept.max(HELD_SWEEP_MIN);
    let used = alloc::used();
    let mut growth = (used / 4).max(HEAP_SWEEP_MIN);
    if alloc::limit() != 0 {
        growth = growth.min(alloc::limit().saturating_sub(used) / 2);
    }
    (*session).heap_due = used + growth;
}

unsafe fn throw_named(ctx: *mut JsContext, text: &str) -> u64 {
    let (name, message) = if let Some(message) = text.strip_prefix("ReferenceError: ") {
        ("ReferenceError", message)
    } else if let Some(message) = text.strip_prefix("SyntaxError: ") {
        ("SyntaxError", message)
    } else if let Some(message) = text.strip_prefix("RangeError: ") {
        ("RangeError", message)
    } else if let Some(message) = text.strip_prefix("TypeError: ") {
        ("TypeError", message)
    } else {
        ("TypeError", text)
    };
    let c_name = CString::new(name).unwrap_or_else(|_| c"TypeError".into());
    let c_message = CString::new(message).unwrap_or_else(|_| c"error".into());
    fg_throw_named(ctx, c_name.as_ptr(), c_message.as_ptr())
}

pub(crate) unsafe fn call_opaque(
    session_id: u32,
    callee: u32,
    this_value: Option<vm::Value>,
    args: &[vm::Value],
) -> Result<vm::Value, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let func = {
        let table = &(*session).js_held;
        table.get(callee as usize).copied().unwrap_or(0)
    };
    if func == 0 || fg_is_callable(ctx, func) == 0 {
        return Err(vm::Fail::Unsupported);
    }
    let func = JS_DupValue(ctx, func);
    let this_js = match this_value {
        Some(value) => materialize(session, value),
        None => fg_undefined(),
    };
    let mut argv = Vec::with_capacity(args.len());
    for arg in args {
        argv.push(materialize(session, *arg));
    }
    let result = if argv.is_empty() {
        JS_Call(ctx, func, this_js, 0, std::ptr::null_mut())
    } else {
        JS_Call(ctx, func, this_js, argv.len() as i32, argv.as_mut_ptr())
    };
    JS_FreeValue(ctx, func);
    JS_FreeValue(ctx, this_js);
    for arg in argv {
        JS_FreeValue(ctx, arg);
    }
    adopt_result(session, result)
}

pub(crate) struct MemberRead {
    pub value: vm::Value,
    /// A getter or proxy trap ran. A data read leaves this false.
    pub observed: bool,
}

pub(crate) unsafe fn get_member(
    session_id: u32,
    base: vm::Value,
    name: &str,
) -> Result<MemberRead, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let object = materialize(session, base);
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    let kind = fg_assign_kind(ctx, object, c_name.as_ptr());
    if kind < 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    let result = JS_GetPropertyStr(ctx, object, c_name.as_ptr());
    JS_FreeValue(ctx, object);
    Ok(MemberRead {
        value: adopt_result(session, result)?,
        observed: kind == 3,
    })
}

/// `Ok(true)` when the write changed the object or ran a setter.
pub(crate) unsafe fn set_member(
    session_id: u32,
    base: vm::Value,
    name: &str,
    value: vm::Value,
) -> Result<bool, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let ctx = (*session).ctx;
    let c_name = CString::new(name).map_err(|_| vm::Fail::Unsupported)?;
    let object = materialize(session, base);
    if fg_is_exception(object) != 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    let kind = fg_assign_kind(ctx, object, c_name.as_ptr());
    if kind < 0 {
        JS_FreeValue(ctx, object);
        return Err(capture_thrown(session, ctx));
    }
    if kind == 2 {
        JS_FreeValue(ctx, object);
        return Ok(false);
    }
    let js = materialize(session, value);
    let wrote = fg_set_sloppy(ctx, object, c_name.as_ptr(), js);
    JS_FreeValue(ctx, object);
    if wrote < 0 {
        return Err(capture_thrown(session, ctx));
    }
    Ok(wrote > 0 || kind == 3)
}

pub(crate) unsafe fn host_call_value(
    session_id: u32,
    reference: &str,
    arg: Option<vm::Value>,
) -> Result<vm::Value, vm::Fail> {
    let session = raw_session(session_id);
    if session.is_null() {
        return Err(vm::Fail::Error("session is gone".to_string()));
    }
    let args_json = match arg {
        None => "{}".to_string(),
        Some(value) => {
            let ctx = (*session).ctx;
            let js = materialize(session, value);
            let text = stringify_args(ctx, js).map_err(vm::Fail::Error)?;
            JS_FreeValue(ctx, js);
            text
        }
    };
    let promise = start_host_call(session, reference, &args_json)?;
    Ok(vm::Value::Opaque(hold_js(session, promise)))
}

unsafe fn adopt_result(session: *mut Session, result: u64) -> Result<vm::Value, vm::Fail> {
    let ctx = (*session).ctx;
    if fg_is_exception(result) != 0 {
        JS_FreeValue(ctx, result);
        return Err(capture_thrown(session, ctx));
    }
    if let Some(prim) = js_prim(ctx, result) {
        JS_FreeValue(ctx, result);
        return prim_to_value(session, prim);
    }
    if let Some(id) = fun_id(session, ctx, result) {
        JS_FreeValue(ctx, result);
        return Ok(vm::Value::Fun(id));
    }
    Ok(vm::Value::Opaque(hold_js(session, result)))
}

unsafe fn materialize(session: *mut Session, value: vm::Value) -> u64 {
    if let vm::Value::Host(kind) = value {
        let name = match kind {
            vm::HostFn::Sync => c"hostSync",
            vm::HostFn::Print => c"print",
            vm::HostFn::Call => c"hostCall",
        };
        let ctx = (*session).ctx;
        let global = JS_GetGlobalObject(ctx);
        let fun = JS_GetPropertyStr(ctx, global, name.as_ptr());
        JS_FreeValue(ctx, global);
        return fun;
    }
    value_to_js(session, "value", value, None)
}

unsafe fn start_host_call(
    session: *mut Session,
    reference: &str,
    args_json: &str,
) -> Result<u64, vm::Fail> {
    let ctx = (*session).ctx;
    let mut funcs = [fg_undefined(), fg_undefined()];
    let promise = JS_NewPromiseCapability(ctx, funcs.as_mut_ptr());
    if fg_is_exception(promise) != 0 {
        clear_exception(ctx);
        JS_FreeValue(ctx, promise);
        return Err(vm::Fail::Error("out of memory".to_string()));
    }
    let promise_id = {
        let promises = &mut (*session).promises;
        let promise_id = promises.len() as u32;
        promises.push(Some(Resolvers {
            resolve: funcs[0],
            reject: funcs[1],
        }));
        promise_id
    };
    let session_id = (*session).id;
    qg_host_call(
        session_id,
        promise_id,
        reference.as_ptr(),
        reference.len(),
        args_json.as_ptr(),
        args_json.len(),
    );
    Ok(promise)
}

unsafe fn prim_to_value(session: *mut Session, prim: JsPrim) -> Result<vm::Value, vm::Fail> {
    Ok(match prim {
        JsPrim::Undef => vm::Value::Undef,
        JsPrim::Null => vm::Value::Null,
        JsPrim::Bool(bit) => vm::Value::Bool(bit),
        JsPrim::Num(number) => vm::Value::Num(number),
        JsPrim::Str(text) => {
            let machine = &mut (*session).machine;
            machine
                .alloc_text(text, &[])
                .map_err(|_| vm::Fail::Error("out of memory".to_string()))?
        }
    })
}

pub(crate) unsafe fn number_text(session_id: u32, number: f64) -> String {
    let session = raw_session(session_id);
    if session.is_null() {
        return "NaN".to_string();
    }
    let ctx = (*session).ctx;
    let value = fg_float64(ctx, number);
    let text = js_to_string(ctx, value);
    JS_FreeValue(ctx, value);
    text
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_rust_fun(
    ctx: *mut JsContext,
    this: u64,
    argc: i32,
    argv: *mut u64,
    magic: i32,
) -> u64 {
    rust_call(ctx, this, argc, argv, magic, false)
}

/// A closure's JavaScript function, called with the closure's id.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fg_rust_closure(
    ctx: *mut JsContext,
    this: u64,
    argc: i32,
    argv: *mut u64,
    id: i32,
) -> u64 {
    rust_call(ctx, this, argc, argv, id, true)
}

unsafe fn rust_call(
    ctx: *mut JsContext,
    this: u64,
    argc: i32,
    argv: *mut u64,
    target: i32,
    closure: bool,
) -> u64 {
    let session = session_of(ctx);
    if session.is_null() || target < 0 {
        return fg_throw_type(ctx, c"function is gone".as_ptr());
    }
    let mut args = Vec::new();
    // The receiver goes first so the arguments' roots cover it.
    let receiver = match js_arg(session, this, &[]) {
        Ok(value) => value,
        Err(()) => {
            release_if_due(session);
            return fg_throw_type(ctx, c"unsupported receiver".as_ptr());
        }
    };
    args.push(receiver);
    let count = argc.max(0) as usize;
    for index in 0..count {
        match js_arg(session, *argv.add(index), &args) {
            Ok(value) => args.push(value),
            Err(()) => {
                release_if_due(session);
                let msg = CString::new("unsupported argument").unwrap_or_else(|_| c"error".into());
                return fg_throw_type(ctx, msg.as_ptr());
            }
        }
    }
    let receiver = args.remove(0);
    // A program running on QuickJS may have changed a `let` the Rust function
    // reads, or the function may change one the program goes on to read.
    let synced = !(*session).tracked.is_empty();
    if synced {
        sync_lexicals_to_rust(session);
    }
    let outcome = if closure {
        (*session)
            .machine
            .call_closure((*session).id, target as u32, receiver, &args)
    } else {
        (*session)
            .machine
            .call_fun((*session).id, target as u16, receiver, &args)
    };
    if synced {
        sync_lexicals_to_quickjs(session);
    }
    match outcome {
        Ok(value) => {
            let js = value_to_js(session, "function", value, None);
            // Frame stacks and bindings are traced, so a nested call can drop
            // held values that no frame still names.
            release_if_due(session);
            js
        }
        Err(vm::Fail::Thrown(id)) => {
            let exception = dup_held(session, id);
            release_if_due(session);
            JS_Throw(ctx, exception)
        }
        Err(vm::Fail::Error(text)) => throw_named(ctx, &text),
        Err(vm::Fail::Unsupported | vm::Fail::Suspended) => {
            fg_throw_type(ctx, c"unsupported".as_ptr())
        }
    }
}

unsafe fn js_arg(session: *mut Session, value: u64, roots: &[vm::Value]) -> Result<vm::Value, ()> {
    let ctx = (*session).ctx;
    if fg_is_undefined(value) != 0 {
        return Ok(vm::Value::Undef);
    }
    if fg_is_null(value) != 0 {
        return Ok(vm::Value::Null);
    }
    if fg_is_bool(value) != 0 {
        return Ok(vm::Value::Bool(fg_to_bool(ctx, value) != 0));
    }
    if fg_is_number(value) != 0 {
        let mut number = 0.0;
        if fg_to_float64(ctx, &mut number, value) != 0 {
            return Err(());
        }
        return Ok(vm::Value::Num(number));
    }
    if fg_is_string(value) != 0 {
        let text = js_to_string(ctx, value);
        let machine = &mut (*session).machine;
        return machine.alloc_text(text, roots).map_err(|_| ());
    }
    if let Some(id) = fun_id(session, ctx, value) {
        return Ok(vm::Value::Fun(id));
    }
    let held = JS_DupValue(ctx, value);
    Ok(vm::Value::Opaque(hold_js(session, held)))
}

unsafe fn vm_to_js(ctx: *mut JsContext, value: vm::Value, text: Option<&str>) -> u64 {
    match value {
        vm::Value::Undef => fg_undefined(),
        vm::Value::Null => fg_null(),
        vm::Value::Bool(value) => fg_bool(ctx, i32::from(value)),
        vm::Value::Num(value) => fg_float64(ctx, value),
        vm::Value::Fun(id) => fg_bind_rust_fun(ctx, c"function".as_ptr(), 0, id as i32),
        // value_to_js makes closures, since they need the session.
        vm::Value::Closure(_) | vm::Value::Host(_) | vm::Value::Opaque(_) => fg_undefined(),
        vm::Value::Str(_) => {
            let bytes = text.unwrap_or("");
            JS_NewStringLen(ctx, bytes.as_ptr() as *const c_char, bytes.len())
        }
    }
}

fn insert_session(ptr: *mut Session) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let pointer = NonNull::new(ptr).expect("session pointer");
        if let Some((index, slot)) = slots
            .items
            .iter_mut()
            .enumerate()
            .skip(1)
            .find(|(_, slot)| slot.is_none())
        {
            *slot = Some(pointer);
            return index as u32;
        }
        slots.items.push(Some(pointer));
        (slots.items.len() - 1) as u32
    })
}

fn raw_session(id: u32) -> *mut Session {
    SLOTS.with(|slots| {
        slots
            .borrow()
            .items
            .get(id as usize)
            .and_then(|slot| *slot)
            .map(|ptr| ptr.as_ptr())
            .unwrap_or(std::ptr::null_mut())
    })
}

fn take_session(id: u32) -> *mut Session {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let Some(slot) = slots.items.get_mut(id as usize) else {
            return std::ptr::null_mut();
        };
        slot.take()
            .map(|ptr| ptr.as_ptr())
            .unwrap_or(std::ptr::null_mut())
    })
}

unsafe fn session_of(ctx: *mut JsContext) -> *mut Session {
    JS_GetRuntimeOpaque(JS_GetRuntime(ctx)) as *mut Session
}

unsafe fn clear_exception(ctx: *mut JsContext) {
    let exception = JS_GetException(ctx);
    JS_FreeValue(ctx, exception);
}

unsafe fn js_to_string(ctx: *mut JsContext, value: u64) -> String {
    let mut len = 0usize;
    let ptr = JS_ToCStringLen2(ctx, &mut len, value, 0);
    if ptr.is_null() {
        clear_exception(ctx);
        return String::new();
    }
    let bytes = std::slice::from_raw_parts(ptr as *const u8, len);
    let text = String::from_utf8_lossy(bytes).into_owned();
    JS_FreeCString(ctx, ptr);
    text
}

unsafe fn describe(ctx: *mut JsContext, value: u64) -> String {
    if fg_is_exception(value) != 0 {
        return "unknown exception".to_string();
    }
    let message = js_to_string(ctx, value);
    let stack_value = JS_GetPropertyStr(ctx, value, c"stack".as_ptr());
    let stack = if fg_is_string(stack_value) != 0 {
        js_to_string(ctx, stack_value)
    } else {
        String::new()
    };
    JS_FreeValue(ctx, stack_value);
    if stack.is_empty() {
        return if message.is_empty() {
            "Error".to_string()
        } else {
            message
        };
    }
    if message.is_empty() || stack.contains(&message) {
        return stack;
    }
    let mut text = message;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&stack);
    text
}

unsafe fn capture_thrown(session: *mut Session, ctx: *mut JsContext) -> vm::Fail {
    let exception = JS_GetException(ctx);
    vm::Fail::Thrown(hold_js(session, exception))
}

pub(crate) unsafe fn describe_thrown(session_id: u32, id: u32) -> String {
    let session = raw_session(session_id);
    if session.is_null() {
        return "Error".to_string();
    }
    let ctx = (*session).ctx;
    let held = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    if held == 0 {
        return "Error".to_string();
    }
    describe(ctx, held)
}

unsafe fn dup_held(session: *mut Session, id: u32) -> u64 {
    let ctx = (*session).ctx;
    let value = {
        let table = &(*session).js_held;
        table.get(id as usize).copied().unwrap_or(0)
    };
    if value == 0 {
        return 0;
    }
    JS_DupValue(ctx, value)
}

unsafe fn take_exception_text(ctx: *mut JsContext) -> String {
    let exception = JS_GetException(ctx);
    let text = describe(ctx, exception);
    JS_FreeValue(ctx, exception);
    text
}

unsafe fn set_error(session: *mut Session, text: &str) {
    (*session).state = STATE_ERR;
    (*session).kind = KIND_TEXT;
    (*session).result = text.as_bytes().to_vec();
}

unsafe fn call_discard(ctx: *mut JsContext, func: u64, arg: u64) {
    let this = fg_undefined();
    let mut argv = [arg];
    let ret = JS_Call(ctx, func, this, 1, argv.as_mut_ptr());
    if fg_is_exception(ret) != 0 {
        clear_exception(ctx);
    }
    JS_FreeValue(ctx, ret);
}

unsafe fn make_error(ctx: *mut JsContext, message: &str) -> u64 {
    let global = JS_GetGlobalObject(ctx);
    let ctor = JS_GetPropertyStr(ctx, global, c"Error".as_ptr());
    JS_FreeValue(ctx, global);
    let msg = JS_NewStringLen(ctx, message.as_ptr() as *const c_char, message.len());
    if fg_is_exception(ctor) != 0 || fg_is_exception(msg) != 0 {
        clear_exception(ctx);
        JS_FreeValue(ctx, ctor);
        JS_FreeValue(ctx, msg);
        return JS_NewError(ctx);
    }
    let mut argv = [msg];
    let err = JS_CallConstructor(ctx, ctor, 1, argv.as_mut_ptr());
    JS_FreeValue(ctx, msg);
    JS_FreeValue(ctx, ctor);
    if fg_is_exception(err) != 0 {
        clear_exception(ctx);
        JS_FreeValue(ctx, err);
        return JS_NewError(ctx);
    }
    err
}

unsafe fn thrown(ctx: *mut JsContext, message: &str) -> u64 {
    let err = make_error(ctx, message);
    JS_Throw(ctx, err)
}

unsafe fn parse_json(ctx: *mut JsContext, bytes: &[u8]) -> u64 {
    let mut buf = Vec::with_capacity(bytes.len() + 1);
    buf.extend_from_slice(bytes);
    buf.push(0);
    JS_ParseJSON(
        ctx,
        buf.as_ptr() as *const c_char,
        bytes.len(),
        c"<json>".as_ptr(),
    )
}

unsafe fn capture_success(session: *mut Session, value: u64) {
    let ctx = (*session).ctx;
    if fg_is_undefined(value) != 0 {
        (*session).state = STATE_OK;
        (*session).kind = KIND_UNDEFINED;
        (*session).result.clear();
        JS_FreeValue(ctx, value);
        return;
    }
    let undef = fg_undefined();
    let json = JS_JSONStringify(ctx, value, undef, undef);
    JS_FreeValue(ctx, value);
    if fg_is_exception(json) != 0 {
        let text = take_exception_text(ctx);
        JS_FreeValue(ctx, json);
        set_error(session, &text);
        return;
    }
    if fg_is_undefined(json) != 0 {
        JS_FreeValue(ctx, json);
        (*session).state = STATE_OK;
        (*session).kind = KIND_UNDEFINED;
        (*session).result.clear();
        return;
    }
    let text = js_to_string(ctx, json);
    JS_FreeValue(ctx, json);
    (*session).state = STATE_OK;
    (*session).kind = KIND_JSON;
    (*session).result = text.into_bytes();
}

unsafe fn reset_eval(session: *mut Session) {
    let ctx = (*session).ctx;
    if (*session).top_live {
        JS_FreeValue(ctx, (*session).top);
        (*session).top_live = false;
    }
    (*session).state = STATE_PENDING;
    (*session).kind = KIND_UNDEFINED;
    (*session).result.clear();
    (*session).interrupted = false;
    (*session).exhausted = false;
    (*session).polls = 0;
}

/// Why QuickJS was stopped from outside the program.
unsafe fn stop_reason(session: *mut Session) -> &'static str {
    if (*session).exhausted {
        "instruction budget exceeded"
    } else {
        "interrupted"
    }
}

unsafe fn drain(session: *mut Session) -> bool {
    let rt = (*session).rt;
    let id = (*session).id;
    let mut steps = 0u32;
    while steps < MAX_JOBS {
        if qg_should_interrupt(id) != 0 {
            return false;
        }
        let mut ctx = std::ptr::null_mut();
        let ran = JS_ExecutePendingJob(rt, &mut ctx);
        if ran == 0 {
            return true;
        }
        steps += 1;
    }
    false
}

unsafe fn poll_session(session: *mut Session) -> i32 {
    if (*session).state != STATE_PENDING {
        return (*session).state;
    }
    let finished = drain(session);
    if (*session).state == STATE_PENDING && (!finished || (*session).interrupted) {
        set_error(session, stop_reason(session));
        return (*session).state;
    }
    if (*session).state != STATE_PENDING {
        return (*session).state;
    }
    if !(*session).top_live {
        set_error(session, "guest produced no result");
        return (*session).state;
    }
    let ctx = (*session).ctx;
    let top = (*session).top;
    let state = JS_PromiseState(ctx, top);
    if state == 0 {
        return STATE_PENDING;
    }
    JS_PromiseMarkAsHandled(ctx, top);
    let result = JS_PromiseResult(ctx, top);
    JS_FreeValue(ctx, top);
    (*session).top_live = false;
    if state == 2 {
        let text = describe(ctx, result);
        JS_FreeValue(ctx, result);
        set_error(session, &text);
    } else if state < 0 {
        JS_FreeValue(ctx, result);
        set_error(session, "guest result was not a promise");
    } else {
        capture_success(session, result);
    }
    // Turning the result into text runs script too.
    if (*session).interrupted {
        set_error(session, stop_reason(session));
    }
    (*session).state
}

/// Run one program, then the promise jobs it queued, as a host does after a
/// script. A pending result is polled instead, which runs them too. Without this
/// a program that ends in a plain value left its continuations queued until some
/// later poll, out of order with the evaluations in between.
unsafe fn eval_session(session: *mut Session, source: &[u8], filename: &[u8]) -> i32 {
    let state = eval_session_inner(session, source, filename);
    if state != STATE_PENDING {
        run_queued_jobs(session);
    }
    (*session).state
}

/// Run the jobs a finished program queued. Its result is already captured, so
/// a failed program keeps its own error. A job that overruns its budget or is
/// interrupted sets the error of a program that had succeeded, and a runaway
/// chain stops at the cap.
unsafe fn run_queued_jobs(session: *mut Session) {
    // The limit's own error is uncatchable and reads "interrupted".
    if (*session).state == STATE_ERR && (*session).exhausted {
        set_error(session, stop_reason(session));
    }
    let failed = if (*session).state == STATE_ERR {
        Some(((*session).kind, (*session).result.clone()))
    } else {
        None
    };
    let finished = drain(session);
    release_unbound(session);
    if let Some((kind, result)) = failed {
        (*session).state = STATE_ERR;
        (*session).kind = kind;
        (*session).result = result;
    } else if (!finished || (*session).interrupted) && (*session).state == STATE_OK {
        set_error(session, stop_reason(session));
    }
}

unsafe fn eval_session_inner(session: *mut Session, source: &[u8], filename: &[u8]) -> i32 {
    reset_eval(session);
    (*session).evaluated = true;
    let tried = if (*session).rust_front {
        let quickjs_ran = (*session).qjs_ran;
        let foreign = move |name: &str| quickjs_ran && quickjs_global_lexical(session, name);
        (*session).machine.eval((*session).id, source, &foreign)
    } else {
        vm::EvalResult::Unsupported
    };
    match tried {
        vm::EvalResult::Done(vm::Outcome::Undefined) => {
            (*session).engine = 1;
            (*session).state = STATE_OK;
            (*session).kind = KIND_UNDEFINED;
            publish_vars(session);
            return (*session).state;
        }
        vm::EvalResult::Done(vm::Outcome::Json(bytes)) => {
            (*session).engine = 1;
            (*session).state = STATE_OK;
            (*session).kind = KIND_JSON;
            (*session).result = bytes;
            publish_vars(session);
            return (*session).state;
        }
        vm::EvalResult::Held(id) => {
            (*session).engine = 1;
            let held = {
                let table = &(*session).js_held;
                table.get(id as usize).copied().unwrap_or(0)
            };
            if held == 0 {
                set_error(session, "missing value");
                return (*session).state;
            }
            let owned = JS_DupValue((*session).ctx, held);
            if fg_is_promise(owned) != 0 {
                (*session).top = owned;
                (*session).top_live = true;
                (*session).state = STATE_PENDING;
                publish_vars(session);
                return STATE_PENDING;
            }
            capture_success(session, owned);
            publish_vars(session);
            return (*session).state;
        }
        vm::EvalResult::Error(text) => {
            (*session).engine = 1;
            publish_vars(session);
            set_error(session, &text);
            return (*session).state;
        }
        vm::EvalResult::Unsupported => {
            (*session).engine = 2;
            (*session).qjs_ran = true;
            // Without the Rust machine its copies of host globals only age.
            if (*session).rust_front {
                publish_vars(session);
            }
        }
    }
    let ctx = (*session).ctx;
    let mut src = Vec::with_capacity(source.len() + 1);
    src.extend_from_slice(source);
    src.push(0);
    let file = CString::new(filename.to_vec()).unwrap_or_else(|_| c"eval.js".into());
    (*session).tracked = mirror_lexicals_in(session);
    let value = JS_Eval(
        ctx,
        src.as_ptr() as *const c_char,
        source.len(),
        file.as_ptr(),
        0,
    );
    mirror_lexicals_out(session);
    if fg_is_exception(value) != 0 {
        let text = take_exception_text(ctx);
        JS_FreeValue(ctx, value);
        set_error(session, &text);
        return (*session).state;
    }
    if fg_is_promise(value) != 0 {
        (*session).top = value;
        (*session).top_live = true;
        (*session).state = STATE_PENDING;
        return STATE_PENDING;
    }
    capture_success(session, value);
    (*session).state
}

/// Whether QuickJS declares a global `let` or `const` of this name. A name that
/// is a property of the global object, including an inherited one, is not.
unsafe fn quickjs_global_lexical(session: *mut Session, name: &str) -> bool {
    let _grace = Grace::new(session);
    let ctx = (*session).ctx;
    let code = format!(
        "(function(n){{ if (n in globalThis) return false; \
         try {{ (0, eval)(n); return true; }} catch (e) {{ \
         return !(e instanceof ReferenceError && /is not defined/.test(e.message)); }} }})(\"{name}\")"
    );
    let Ok(text) = CString::new(code.clone()) else {
        return false;
    };
    let value = JS_Eval(ctx, text.as_ptr(), code.len(), c"lexical".as_ptr(), 0);
    if fg_is_exception(value) != 0 {
        clear_exception(ctx);
        JS_FreeValue(ctx, value);
        return false;
    }
    let found = fg_to_bool(ctx, value) != 0;
    JS_FreeValue(ctx, value);
    found
}

/// Replace the value remembered for a tracked `let`, and drop the one that is
/// there now. A script reached while the two sides are being synced, through a
/// getter or a setter, can call a Rust function and sync them again, so a value
/// read before then may already have been dropped.
unsafe fn retrack(session: *mut Session, index: usize, value: u64) {
    let tracked = &mut (*session).tracked;
    let old = std::mem::replace(&mut tracked[index].1, value);
    JS_FreeValue((*session).ctx, old);
}

/// Before a Rust function runs for QuickJS: take in each tracked `let` that
/// QuickJS changed since both sides last agreed.
unsafe fn sync_lexicals_to_rust(session: *mut Session) {
    let ctx = (*session).ctx;
    for index in 0..(*session).tracked.len() {
        let _grace = Grace::new(session);
        let (name, before) = {
            let tracked = &(*session).tracked;
            tracked[index].clone()
        };
        let Ok(c_name) = CString::new(name.clone()) else {
            continue;
        };
        let now = JS_Eval(ctx, c_name.as_ptr(), name.len(), c"lexical".as_ptr(), 0);
        if fg_is_exception(now) != 0 {
            clear_exception(ctx);
            JS_FreeValue(ctx, now);
            continue;
        }
        if fg_same(ctx, before, now) != 0 {
            JS_FreeValue(ctx, now);
            continue;
        }
        retrack(session, index, JS_DupValue(ctx, now));
        if let Ok(value) = adopt_result(session, now) {
            let _ = (*session).machine.store_lexical(&name, value);
        }
    }
}

/// After a Rust function runs for QuickJS: write each tracked `let` the
/// function changed back, so the rest of the program reads the new value.
unsafe fn sync_lexicals_to_quickjs(session: *mut Session) {
    let ctx = (*session).ctx;
    let current = {
        let machine = &(*session).machine;
        machine.lexical_values()
    };
    let global = JS_GetGlobalObject(ctx);
    (*session).write_backs = (*session).write_backs.wrapping_add(1);
    let this_one = (*session).write_backs;
    for index in 0..(*session).tracked.len() {
        let _grace = Grace::new(session);
        let name = {
            let tracked = &(*session).tracked;
            tracked[index].0.clone()
        };
        let Some(value) = current
            .iter()
            .find(|item| item.0 == name)
            .and_then(|item| item.2)
        else {
            continue;
        };
        let js = materialize(session, value);
        // Making `js` may run a getter, which may call a Rust function and so
        // drop what is tracked. Read it only now, and only if none did.
        if (*session).write_backs != this_one {
            JS_FreeValue(ctx, js);
            break;
        }
        let before = {
            let tracked = &(*session).tracked;
            tracked[index].1
        };
        if fg_same(ctx, before, js) != 0 {
            JS_FreeValue(ctx, js);
            continue;
        }
        let keep = JS_DupValue(ctx, js);
        JS_SetPropertyStr(ctx, global, c"__qg_lex".as_ptr(), js);
        // A setter may have called a Rust function, which wrote back all that
        // was left to write, with values newer than the ones held here.
        if (*session).write_backs != this_one {
            JS_FreeValue(ctx, keep);
            break;
        }
        if run_global(session, &format!("{name} = globalThis.__qg_lex;")) {
            retrack(session, index, keep);
        } else {
            JS_FreeValue(ctx, keep);
        }
    }
    run_global(session, "delete globalThis.__qg_lex;");
    JS_FreeValue(ctx, global);
}

/// Run a snippet in QuickJS's global scope and drop its result.
unsafe fn run_global(session: *mut Session, code: &str) -> bool {
    let _grace = Grace::new(session);
    let ctx = (*session).ctx;
    let Ok(text) = CString::new(code) else {
        return false;
    };
    let value = JS_Eval(ctx, text.as_ptr(), code.len(), c"lexical".as_ptr(), 0);
    let failed = fg_is_exception(value) != 0;
    if failed {
        clear_exception(ctx);
    }
    JS_FreeValue(ctx, value);
    !failed
}

/// Before a program runs on QuickJS, give it the script `let` and `const`
/// bindings this machine owns, so it sees and can change them. Returns what was
/// pushed, to tell later which ones QuickJS changed.
unsafe fn mirror_lexicals_in(session: *mut Session) -> Vec<(String, u64)> {
    let ctx = (*session).ctx;
    let lexicals = {
        let machine = &(*session).machine;
        machine.lexical_values()
    };
    let mut pushed = Vec::new();
    if lexicals.is_empty() {
        return pushed;
    }
    let global = JS_GetGlobalObject(ctx);
    for (name, constant, value) in lexicals {
        let _grace = Grace::new(session);
        let Some(value) = value else {
            continue;
        };
        let first = !(*session).mirrored.contains(&name);
        if !first && constant {
            continue;
        }
        let js = materialize(session, value);
        let keep = JS_DupValue(ctx, js);
        JS_SetPropertyStr(ctx, global, c"__qg_lex".as_ptr(), js);
        let code = if first {
            let word = if constant { "const" } else { "let" };
            format!("{word} {name} = globalThis.__qg_lex;")
        } else {
            format!("{name} = globalThis.__qg_lex;")
        };
        if run_global(session, &code) {
            if first {
                let mirrored = &mut (*session).mirrored;
                mirrored.push(name.clone());
            }
            pushed.push((name, keep));
        } else {
            JS_FreeValue(ctx, keep);
        }
    }
    run_global(session, "delete globalThis.__qg_lex;");
    JS_FreeValue(ctx, global);
    pushed
}

/// After a program ran on QuickJS, take back any `let` it changed. A binding
/// QuickJS left alone keeps the value the machine has, which a Rust function
/// called from the program may have written.
unsafe fn mirror_lexicals_out(session: *mut Session) {
    let ctx = (*session).ctx;
    let pushed = std::mem::take(&mut (*session).tracked);
    for (name, before) in pushed {
        let _grace = Grace::new(session);
        let code = CString::new(name.clone()).unwrap_or_default();
        let now = JS_Eval(ctx, code.as_ptr(), name.len(), c"lexical".as_ptr(), 0);
        if fg_is_exception(now) != 0 {
            clear_exception(ctx);
            JS_FreeValue(ctx, now);
            JS_FreeValue(ctx, before);
            continue;
        }
        let unchanged = fg_same(ctx, before, now) != 0;
        JS_FreeValue(ctx, before);
        if unchanged {
            JS_FreeValue(ctx, now);
            continue;
        }
        if let Ok(value) = adopt_result(session, now) {
            let machine = &mut (*session).machine;
            let _ = machine.store_lexical(&name, value);
        }
    }
}

unsafe fn stringify_args(ctx: *mut JsContext, value: u64) -> Result<String, String> {
    if fg_is_undefined(value) != 0 {
        return Ok("{}".to_string());
    }
    let undef = fg_undefined();
    let json = JS_JSONStringify(ctx, value, undef, undef);
    if fg_is_exception(json) != 0 {
        let text = take_exception_text(ctx);
        JS_FreeValue(ctx, json);
        return Err(if text.is_empty() {
            "host arguments are not JSON".to_string()
        } else {
            text
        });
    }
    if fg_is_undefined(json) != 0 {
        JS_FreeValue(ctx, json);
        return Ok("{}".to_string());
    }
    let text = js_to_string(ctx, json);
    JS_FreeValue(ctx, json);
    Ok(text)
}

unsafe fn print_arg(ctx: *mut JsContext, value: u64) -> String {
    if fg_is_undefined(value) != 0 {
        return "undefined".to_string();
    }
    if fg_is_string(value) != 0 {
        return js_to_string(ctx, value);
    }
    let undef = fg_undefined();
    let json = JS_JSONStringify(ctx, value, undef, undef);
    if fg_is_exception(json) != 0 {
        clear_exception(ctx);
        JS_FreeValue(ctx, json);
        return js_to_string(ctx, value);
    }
    if fg_is_undefined(json) != 0 {
        JS_FreeValue(ctx, json);
        return js_to_string(ctx, value);
    }
    let text = js_to_string(ctx, json);
    JS_FreeValue(ctx, json);
    text
}

unsafe extern "C" fn on_interrupt(ctx: *mut JsContext, _opaque: *mut c_void) -> i32 {
    let session = session_of(ctx);
    if session.is_null() {
        return 1;
    }
    (*session).polls = (*session).polls.saturating_add(1);
    if (*session).poll_limit != 0 && (*session).polls > (*session).poll_limit {
        (*session).exhausted = true;
    }
    // The host is asked even past the limit: it may stop a script its own way.
    let host = qg_should_interrupt((*session).id);
    if !(*session).exhausted && host == 0 {
        return 0;
    }
    (*session).interrupted = true;
    JS_PollNext(ctx);
    1
}

/// Enough steps for any snippet of this module's own.
const SNIPPET_STEPS: i32 = 1_000;

/// Held while this module runs a snippet of its own, so that a stopped program
/// does not cut it short: it is given a few steps before the next check. Only
/// the outermost snippet is given them. A program that has not been stopped is
/// given nothing, so a script that gets itself run from inside a snippet,
/// through a getter, gains nothing by it.
struct Grace(*mut Session, bool);

impl Grace {
    unsafe fn new(session: *mut Session) -> Self {
        let give = (*session).interrupted && !(*session).graced;
        if give {
            (*session).graced = true;
            JS_AddPollSteps((*session).ctx, SNIPPET_STEPS);
        }
        Grace(session, give)
    }
}

impl Drop for Grace {
    fn drop(&mut self) {
        if self.1 {
            unsafe {
                (*self.0).graced = false;
                JS_AddPollSteps((*self.0).ctx, -SNIPPET_STEPS);
            }
        }
    }
}

unsafe extern "C" fn host_call(ctx: *mut JsContext, _this: u64, argc: i32, argv: *mut u64) -> u64 {
    let session = session_of(ctx);
    if session.is_null() {
        return thrown(ctx, "session is gone");
    }
    let reference = if argc >= 1 {
        js_to_string(ctx, *argv)
    } else {
        String::new()
    };
    let args_json = if argc >= 2 {
        match stringify_args(ctx, *argv.add(1)) {
            Ok(json) => json,
            Err(text) => return thrown(ctx, &text),
        }
    } else {
        "{}".to_string()
    };
    match start_host_call(session, &reference, &args_json) {
        Ok(promise) => promise,
        Err(_) => thrown(ctx, "hostCall failed"),
    }
}

pub(crate) unsafe fn call_host_sync(session_id: u32, op: &[u8], arg: &[u8]) -> Vec<u8> {
    read_sync(session_id, op, arg)
}

pub(crate) unsafe fn call_host_print(session_id: u32, text: &str) {
    qg_host_print(session_id, text.as_ptr(), text.len());
}

unsafe fn read_sync(session_id: u32, op: &[u8], arg: &[u8]) -> Vec<u8> {
    // A zero-capacity call is a size query and must not perform the host operation.
    // The following call writes the bytes once, so a short buffer is not retried.
    let need = qg_host_sync(
        session_id,
        op.as_ptr(),
        op.len(),
        arg.as_ptr(),
        arg.len(),
        std::ptr::null_mut(),
        0,
    );
    if need <= 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; need as usize];
    let wrote = qg_host_sync(
        session_id,
        op.as_ptr(),
        op.len(),
        arg.as_ptr(),
        arg.len(),
        buf.as_mut_ptr(),
        buf.len(),
    );
    if wrote < 0 {
        return Vec::new();
    }
    buf.truncate((wrote as usize).min(buf.len()));
    buf
}

unsafe extern "C" fn host_sync(ctx: *mut JsContext, _this: u64, argc: i32, argv: *mut u64) -> u64 {
    let session = session_of(ctx);
    if session.is_null() {
        return JS_NewStringLen(ctx, c"".as_ptr(), 0);
    }
    let op = if argc >= 1 {
        js_to_string(ctx, *argv)
    } else {
        String::new()
    };
    let arg = if argc >= 2 {
        js_to_string(ctx, *argv.add(1))
    } else {
        String::new()
    };
    let bytes = read_sync((*session).id, op.as_bytes(), arg.as_bytes());
    JS_NewStringLen(ctx, bytes.as_ptr() as *const c_char, bytes.len())
}

unsafe extern "C" fn host_print(ctx: *mut JsContext, _this: u64, argc: i32, argv: *mut u64) -> u64 {
    let session = session_of(ctx);
    if session.is_null() {
        return fg_undefined();
    }
    let mut line = String::new();
    let count = argc.max(0) as usize;
    for index in 0..count {
        if index > 0 {
            line.push(' ');
        }
        line.push_str(&print_arg(ctx, *argv.add(index)));
    }
    qg_host_print((*session).id, line.as_ptr(), line.len());
    fg_undefined()
}

unsafe fn install_functions(session: *mut Session) {
    let ctx = (*session).ctx;
    let global = JS_GetGlobalObject(ctx);
    let host = JS_NewCFunction2(ctx, host_call, c"hostCall".as_ptr(), 2, 0, 0);
    (*session).host_call = JS_DupValue(ctx, host);
    JS_SetPropertyStr(ctx, global, c"hostCall".as_ptr(), host);
    let sync = JS_NewCFunction2(ctx, host_sync, c"hostSync".as_ptr(), 2, 0, 0);
    (*session).host_sync = JS_DupValue(ctx, sync);
    JS_SetPropertyStr(ctx, global, c"hostSync".as_ptr(), sync);
    let print = JS_NewCFunction2(ctx, host_print, c"print".as_ptr(), 1, 0, 0);
    (*session).host_print = JS_DupValue(ctx, print);
    JS_SetPropertyStr(ctx, global, c"print".as_ptr(), print);
    JS_FreeValue(ctx, global);
}

unsafe fn free_js(session: *mut Session) {
    let ctx = (*session).ctx;
    for (_, value) in (*session).tracked.drain(..) {
        JS_FreeValue(ctx, value);
    }
    {
        let promises = &mut (*session).promises;
        for slot in promises.iter_mut() {
            if let Some(resolvers) = slot.take() {
                JS_FreeValue(ctx, resolvers.resolve);
                JS_FreeValue(ctx, resolvers.reject);
            }
        }
    }
    if (*session).top_live {
        JS_FreeValue(ctx, (*session).top);
        (*session).top_live = false;
    }
    {
        let funs = &mut (*session).fun_js;
        for slot in funs.iter_mut() {
            if *slot != 0 {
                JS_FreeValue(ctx, *slot);
                *slot = 0;
            }
        }
    }
    {
        let held = &mut (*session).js_held;
        for slot in held.iter_mut() {
            if *slot != 0 {
                JS_FreeValue(ctx, *slot);
                *slot = 0;
            }
        }
    }
    {
        let funs = &mut (*session).closure_funs;
        for slot in funs.iter_mut() {
            if *slot != 0 {
                JS_FreeValue(ctx, *slot);
                *slot = 0;
            }
        }
    }
    if (*session).to_primitive != 0 {
        JS_FreeAtom(ctx, (*session).to_primitive);
        (*session).to_primitive = 0;
    }
    for slot in [
        &mut (*session).op_fn,
        &mut (*session).await_fn,
        &mut (*session).host_sync,
        &mut (*session).host_print,
        &mut (*session).host_call,
    ] {
        if *slot != 0 {
            JS_FreeValue(ctx, *slot);
            *slot = 0;
        }
    }
}

unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 || ptr.is_null() {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_alloc(len: usize) -> *mut u8 {
    let size = len.max(1);
    let layout = Layout::from_size_align(size, 1).unwrap();
    unsafe { alloc(layout) }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    let size = len.max(1);
    let layout = Layout::from_size_align(size, 1).unwrap();
    unsafe { dealloc(ptr, layout) }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_session_new(memory_limit: u32) -> u32 {
    unsafe {
        alloc::set_limit(memory_limit as usize);
        let rt = JS_NewRuntime();
        if rt.is_null() {
            return 0;
        }
        let ctx = JS_NewContext(rt);
        if ctx.is_null() {
            JS_FreeRuntime(rt);
            return 0;
        }
        JS_SetMemoryLimit(rt, memory_limit as usize);
        JS_SetMaxStackSize(rt, STACK_BYTES);
        let to_primitive = capture_intrinsics(ctx);
        let await_fn = capture_await(ctx);
        let session = Box::new(Session {
            id: 0,
            rt,
            ctx,
            promises: Vec::new(),
            top: 0,
            top_live: false,
            state: STATE_PENDING,
            kind: KIND_UNDEFINED,
            result: Vec::new(),
            machine: vm::Machine::new(memory_limit as usize),
            engine: 0,
            fun_js: Vec::new(),
            js_held: Vec::new(),
            held_new: 0,
            held_due: HELD_SWEEP_MIN,
            heap_due: 0,
            closure_funs: Vec::new(),
            closure_cached: 0,
            closure_limit: CLOSURE_FUN_LIMIT,
            to_primitive,
            host_sync: 0,
            host_print: 0,
            host_call: 0,
            mirrored: Vec::new(),
            tracked: Vec::new(),
            write_backs: 0,
            qjs_ran: false,
            rust_front: false,
            evaluated: false,
            interrupted: false,
            exhausted: false,
            graced: false,
            polls: 0,
            poll_limit: DEFAULT_STEP_LIMIT.div_ceil(STEPS_PER_POLL),
            op_fn: 0,
            await_fn,
        });
        let ptr = Box::into_raw(session);
        let id = insert_session(ptr);
        (*ptr).id = id;
        JS_SetRuntimeOpaque(rt, ptr as *mut c_void);
        JS_SetInterruptHandler(rt, Some(on_interrupt), ptr as *mut c_void);
        install_functions(ptr);
        id
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_session_free(id: u32) {
    unsafe {
        let session = take_session(id);
        if session.is_null() {
            return;
        }
        let rt = (*session).rt;
        let ctx = (*session).ctx;
        free_js(session);
        JS_SetInterruptHandler(rt, None, std::ptr::null_mut());
        JS_SetRuntimeOpaque(rt, std::ptr::null_mut());
        JS_FreeContext(ctx);
        JS_FreeRuntime(rt);
        drop(Box::from_raw(session));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_set_json(
    id: u32,
    name_ptr: *const u8,
    name_len: usize,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return -1;
        }
        let ctx = (*session).ctx;
        let name = match CString::new(bytes(name_ptr, name_len).to_vec()) {
            Ok(name) => name,
            Err(_) => {
                set_error(session, "global name is not a C string");
                return -1;
            }
        };
        let value = parse_json(ctx, bytes(json_ptr, json_len));
        if fg_is_exception(value) != 0 {
            let text = take_exception_text(ctx);
            JS_FreeValue(ctx, value);
            set_error(session, &text);
            return -1;
        }
        let global = JS_GetGlobalObject(ctx);
        JS_SetPropertyStr(ctx, global, name.as_ptr(), value);
        JS_FreeValue(ctx, global);
        if let Ok(owned) = std::str::from_utf8(bytes(name_ptr, name_len)) {
            if !(*session)
                .machine
                .set_json(owned, bytes(json_ptr, json_len))
            {
                (*session).machine.mark_opaque(owned);
            }
        }
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_set_f64(id: u32, name_ptr: *const u8, name_len: usize, value: f64) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return -1;
        }
        let ctx = (*session).ctx;
        let name = match CString::new(bytes(name_ptr, name_len).to_vec()) {
            Ok(name) => name,
            Err(_) => return -1,
        };
        let number = fg_float64(ctx, value);
        let global = JS_GetGlobalObject(ctx);
        JS_SetPropertyStr(ctx, global, name.as_ptr(), number);
        JS_FreeValue(ctx, global);
        if let Ok(owned) = std::str::from_utf8(bytes(name_ptr, name_len)) {
            (*session).machine.set_f64(owned, value);
        }
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_eval_c(
    id: u32,
    ptr: *const u8,
    len: usize,
    file_ptr: *const u8,
    file_len: usize,
) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return STATE_ERR;
        }
        reset_eval(session);
        (*session).evaluated = true;
        (*session).engine = 2;
        let ctx = (*session).ctx;
        let source = bytes(ptr, len);
        let mut src = Vec::with_capacity(source.len() + 1);
        src.extend_from_slice(source);
        src.push(0);
        let file =
            CString::new(bytes(file_ptr, file_len).to_vec()).unwrap_or_else(|_| c"eval.js".into());
        let value = JS_Eval(
            ctx,
            src.as_ptr() as *const c_char,
            source.len(),
            file.as_ptr(),
            0,
        );
        if fg_is_exception(value) != 0 {
            let text = take_exception_text(ctx);
            JS_FreeValue(ctx, value);
            set_error(session, &text);
            // A stopped program's jobs are stopped now, not left for the next.
            if (*session).interrupted {
                run_queued_jobs(session);
            }
            return (*session).state;
        }
        capture_success(session, value);
        run_queued_jobs(session);
        (*session).state
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_last_engine(id: u32) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            0
        } else {
            (*session).engine
        }
    }
}

/// Set the most steps QuickJS may take for one program, about one for each
/// time it loops or calls; `0` removes the limit. It is counted 10,000 at a
/// time, from each `qg_eval`, `qg_eval_c` and `qg_settle`, and a program over it
/// fails with `instruction budget exceeded`. It bounds how often a script loops
/// and calls, not how long it runs. The Rust front end keeps its own budget.
#[unsafe(no_mangle)]
pub extern "C" fn qg_set_step_limit(id: u32, steps: u32) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return -1;
        }
        (*session).poll_limit = steps.div_ceil(STEPS_PER_POLL);
        0
    }
}

/// Choose whether this session's `qg_eval` offers programs to the Rust machine
/// (`on != 0`) or runs them all on QuickJS, the default. The two keep globals
/// differently, so this returns -1, changing nothing, once a program has run.
#[unsafe(no_mangle)]
pub extern "C" fn qg_set_rust_front(id: u32, on: i32) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() || (*session).evaluated {
            return -1;
        }
        (*session).rust_front = on != 0;
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_eval(
    id: u32,
    ptr: *const u8,
    len: usize,
    file_ptr: *const u8,
    file_len: usize,
) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return STATE_ERR;
        }
        eval_session(session, bytes(ptr, len), bytes(file_ptr, file_len))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_poll(id: u32) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return STATE_ERR;
        }
        poll_session(session)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_result_kind(id: u32) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            KIND_TEXT
        } else {
            (*session).kind
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_result_ptr(id: u32) -> *const u8 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() || (*session).result.is_empty() {
            return std::ptr::null();
        }
        (*session).result.as_ptr()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_result_len(id: u32) -> usize {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            0
        } else {
            {
                let result = &(*session).result;
                result.len()
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_settle(
    id: u32,
    promise_id: u32,
    kind: i32,
    ptr: *const u8,
    len: usize,
    extra_ptr: *const u8,
    extra_len: usize,
) -> i32 {
    unsafe {
        let session = raw_session(id);
        if session.is_null() {
            return -1;
        }
        let ctx = (*session).ctx;
        let Some(index) = usize::try_from(promise_id).ok() else {
            return -1;
        };
        let resolvers = {
            let promises = &mut (*session).promises;
            promises.get_mut(index).and_then(|slot| slot.take())
        };
        let Some(resolvers) = resolvers else {
            return 0;
        };
        // The host answered, so what follows gets the steps of a new program.
        (*session).polls = 0;
        let payload = bytes(ptr, len);
        match kind {
            0 => call_discard(ctx, resolvers.resolve, fg_undefined()),
            1 => {
                let value = parse_json(ctx, payload);
                if fg_is_exception(value) != 0 {
                    let text = take_exception_text(ctx);
                    JS_FreeValue(ctx, value);
                    let err = make_error(ctx, &text);
                    call_discard(ctx, resolvers.reject, err);
                    JS_FreeValue(ctx, err);
                } else {
                    call_discard(ctx, resolvers.resolve, value);
                    JS_FreeValue(ctx, value);
                }
            }
            2 | 3 => {
                let message = String::from_utf8_lossy(payload).into_owned();
                let err = make_error(ctx, &message);
                if kind == 3 {
                    let meta = parse_json(ctx, bytes(extra_ptr, extra_len));
                    if fg_is_exception(meta) != 0 {
                        clear_exception(ctx);
                        JS_FreeValue(ctx, meta);
                    } else {
                        JS_SetPropertyStr(ctx, err, c"cause".as_ptr(), meta);
                    }
                }
                call_discard(ctx, resolvers.reject, err);
                JS_FreeValue(ctx, err);
            }
            _ => {
                let err = make_error(ctx, "unknown host settlement");
                call_discard(ctx, resolvers.reject, err);
                JS_FreeValue(ctx, err);
            }
        }
        JS_FreeValue(ctx, resolvers.resolve);
        JS_FreeValue(ctx, resolvers.reject);
        0
    }
}

#[allow(dead_code)]
fn _clock_link_use() -> f64 {
    unsafe { qg_now_us() }
}
