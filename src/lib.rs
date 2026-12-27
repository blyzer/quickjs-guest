//! WASM edge of the QuickJS redesign.
//!
//! Programs the Rust parser accepts run on a bytecode interpreter in this
//! crate. Everything else still goes through QuickJS-NG. This crate also owns
//! the heap, the session table, the promise bridge, and the `qg_*` exports.

mod alloc;
mod libc;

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
/// QuickJS checks in once for about this many steps (`JS_INTERRUPT_COUNTER_INIT`
/// in the vendored source).
const STEPS_PER_POLL: u32 = 10_000;
/// The steps a program may take unless the host sets another limit.
const DEFAULT_STEP_LIMIT: u32 = 100_000_000;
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
    fn JS_SetInterruptHandler(rt: *mut JsRuntime, cb: Option<InterruptFn>, opaque: *mut c_void);
    fn JS_FreeValue(ctx: *mut JsContext, value: u64);
    fn JS_DupValue(ctx: *mut JsContext, value: u64) -> u64;
    fn JS_GetException(ctx: *mut JsContext) -> u64;
    fn JS_Throw(ctx: *mut JsContext, obj: u64) -> u64;
    fn JS_NewError(ctx: *mut JsContext) -> u64;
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
    /// What ran the last program: 0 before the first, 2 QuickJS. See `qg_last_engine`.
    engine: i32,
    /// The original host functions. A script replacement is a different object.
    host_sync: u64,
    host_print: u64,
    host_call: u64,
    /// Whether QuickJS was stopped since the program began, by the host or by
    /// the step limit, and whether it was the limit. Script code can turn a
    /// stop into a rejection that nothing reports, so it is remembered here.
    interrupted: bool,
    exhausted: bool,
    /// How often QuickJS has checked in since the host last started it, and
    /// how often it may (`0` for any number). See `qg_set_step_limit`.
    polls: u32,
    poll_limit: u32,
}

struct Slots {
    items: Vec<Option<NonNull<Session>>>,
}

thread_local! {
    static SLOTS: RefCell<Slots> = RefCell::new(Slots { items: vec![None] });
}

unsafe fn start_host_call(
    session: *mut Session,
    reference: &str,
    args_json: &str,
) -> Result<u64, ()> {
    let ctx = (*session).ctx;
    let mut funcs = [fg_undefined(), fg_undefined()];
    let promise = JS_NewPromiseCapability(ctx, funcs.as_mut_ptr());
    if fg_is_exception(promise) != 0 {
        clear_exception(ctx);
        JS_FreeValue(ctx, promise);
        return Err(());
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
    (*session).engine = 2;
    let ctx = (*session).ctx;
    let mut src = Vec::with_capacity(source.len() + 1);
    src.extend_from_slice(source);
    src.push(0);
    let file = CString::new(filename.to_vec()).unwrap_or_else(|_| c"eval.js".into());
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
    for slot in [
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

/// Make one call before any program does. A new context checks for interrupts
/// at its first step, so without this the first program would get one block of
/// steps fewer than later ones. See `qg_set_step_limit`.
unsafe fn warm_up(ctx: *mut JsContext) {
    const CODE: &std::ffi::CStr = c"(function () {})()";
    let value = JS_Eval(ctx, CODE.as_ptr(), CODE.count_bytes(), c"start".as_ptr(), 0);
    if fg_is_exception(value) != 0 {
        clear_exception(ctx);
    }
    JS_FreeValue(ctx, value);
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
        warm_up(ctx);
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
            engine: 0,
            host_sync: 0,
            host_print: 0,
            host_call: 0,
            interrupted: false,
            exhausted: false,
            polls: 0,
            poll_limit: DEFAULT_STEP_LIMIT.div_ceil(STEPS_PER_POLL),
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
/// and calls, not how long it runs.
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
