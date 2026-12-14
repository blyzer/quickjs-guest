#include "quickjs.h"

#include <string.h>

JSValue fg_undefined(void) { return JS_UNDEFINED; }

JSValue fg_null(void) { return JS_NULL; }

int fg_is_exception(JSValue v) { return JS_IsException(v) ? 1 : 0; }

int fg_is_undefined(JSValue v) { return JS_IsUndefined(v) ? 1 : 0; }

int fg_is_string(JSValue v) { return JS_IsString(v) ? 1 : 0; }

int fg_is_promise(JSValue v) { return JS_IsPromise(v) ? 1 : 0; }

JSValue fg_float64(JSContext *ctx, double value) { return JS_NewFloat64(ctx, value); }

int fg_is_null(JSValue v) { return JS_IsNull(v) ? 1 : 0; }

int fg_is_bool(JSValue v) { return JS_IsBool(v) ? 1 : 0; }

int fg_is_number(JSValue v) { return JS_IsNumber(v) ? 1 : 0; }

int fg_to_bool(JSContext *ctx, JSValue v) { return JS_ToBool(ctx, v); }

JSValue fg_bool(JSContext *ctx, int v) { return JS_NewBool(ctx, v); }

int fg_to_float64(JSContext *ctx, double *out, JSValue v) { return JS_ToFloat64(ctx, out, v); }

extern JSValue fg_rust_fun(JSContext *ctx, JSValue this_val, int argc, JSValue *argv, int magic);
extern JSValue fg_rust_closure(JSContext *ctx, JSValue this_val, int argc, JSValue *argv, int id);
extern JSValue fg_rust_resume(JSContext *ctx, int argc, JSValue *argv, int id, int rejected);

/* QuickJS keeps a C function's magic in 16 bits, so a closure's id travels in
 * the function's data instead. */
static JSValue closure_call(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv,
                            int magic, JSValue *data) {
    int32_t id = 0;
    (void)magic;
    if (JS_ToInt32(ctx, &id, data[0])) {
        return JS_EXCEPTION;
    }
    return fg_rust_closure(ctx, this_val, argc, (JSValue *)argv, (int)id);
}

/* References QuickJS holds on an object, or 0 for a value with none. This
 * build keeps the count in the block header before the object
 * (JSMallocBlockHeader in quickjs.c: 4 bytes of arena fields, the int count,
 * then the object at 8-byte alignment), so it sits 4 bytes before the object.
 * The Rust side probes this on a fresh object before it trusts a count. */
int fg_refcount(JSValue v) {
    if (!JS_VALUE_HAS_REF_COUNT(v)) {
        return 0;
    }
    return *(int *)((uint8_t *)JS_VALUE_GET_PTR(v) - 4);
}

JSValue fg_bind_closure(JSContext *ctx, const char *name, int length, int id) {
    JSValue data = JS_NewInt32(ctx, id);
    JSValue fun = JS_NewCFunctionData(ctx, closure_call, length, 0, 1, &data);
    JS_FreeValue(ctx, data);
    if (JS_IsException(fun)) {
        return fun;
    }
    JS_DefinePropertyValueStr(ctx, fun, "name", JS_NewString(ctx, name), JS_PROP_CONFIGURABLE);
    return fun;
}

/* The reactions an `await` registers: they carry the suspended call's id. */
static JSValue resume_call(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv,
                           int magic, JSValue *data) {
    int32_t id = 0, rejected = 0;
    (void)this_val;
    (void)magic;
    if (JS_ToInt32(ctx, &id, data[0]) || JS_ToInt32(ctx, &rejected, data[1])) {
        return JS_EXCEPTION;
    }
    return fg_rust_resume(ctx, argc, (JSValue *)argv, (int)id, (int)rejected);
}

JSValue fg_bind_resume(JSContext *ctx, int id, int rejected) {
    JSValue data[2];
    data[0] = JS_NewInt32(ctx, id);
    data[1] = JS_NewInt32(ctx, rejected);
    JSValue fun = JS_NewCFunctionData(ctx, resume_call, 1, 0, 2, data);
    JS_FreeValue(ctx, data[0]);
    JS_FreeValue(ctx, data[1]);
    return fun;
}

JSValue fg_bind_rust_fun(JSContext *ctx, const char *name, int length, int magic) {
    return JS_NewCFunctionMagic(ctx, fg_rust_fun, name, length, JS_CFUNC_generic_magic, magic);
}

int fg_same(JSContext *ctx, JSValue a, JSValue b) {
    return JS_IsStrictEqual(ctx, a, b) ? 1 : 0;
}

int fg_is_callable(JSContext *ctx, JSValue value) {
    return JS_IsFunction(ctx, value) ? 1 : 0;
}

/* JS_CLASS_DATE in quickjs.c: OBJECT=1, ARRAY, ERROR, NUMBER, STRING,
   BOOLEAN, SYMBOL, ARGUMENTS, MAPPED_ARGUMENTS, DATE. */
int fg_is_date(JSValue value) {
    return JS_GetClassID(value) == 10 ? 1 : 0;
}

/* 0 missing, 1 data value in *out, 2 accessor (not invoked), -1 exception. */
int fg_own_kind(JSContext *ctx, JSValue obj, const char *name, JSValue *out) {
    JSAtom atom = JS_NewAtom(ctx, name);
    JSPropertyDescriptor desc;
    int ret = JS_GetOwnProperty(ctx, &desc, obj, atom);
    JS_FreeAtom(ctx, atom);
    if (ret <= 0)
        return ret;
    if ((desc.flags & JS_PROP_GETSET) != 0) {
        JS_FreeValue(ctx, desc.value);
        JS_FreeValue(ctx, desc.getter);
        JS_FreeValue(ctx, desc.setter);
        return 2;
    }
    *out = desc.value;
    JS_FreeValue(ctx, desc.getter);
    JS_FreeValue(ctx, desc.setter);
    return 1;
}

JSValue fg_throw_type(JSContext *ctx, const char *msg) {
    return JS_ThrowTypeError(ctx, "%s", msg);
}

JSValue fg_throw_named(JSContext *ctx, const char *name, const char *msg) {
    if (strcmp(name, "ReferenceError") == 0)
        return JS_ThrowReferenceError(ctx, "%s", msg);
    if (strcmp(name, "SyntaxError") == 0)
        return JS_ThrowSyntaxError(ctx, "%s", msg);
    if (strcmp(name, "RangeError") == 0)
        return JS_ThrowRangeError(ctx, "%s", msg);
    return JS_ThrowTypeError(ctx, "%s", msg);
}

int fg_has_property(JSContext *ctx, JSValue obj, const char *name) {
    JSAtom atom = JS_NewAtom(ctx, name);
    int ret = JS_HasProperty(ctx, obj, atom);
    JS_FreeAtom(ctx, atom);
    return ret;
}

int fg_is_proxy(JSValue value) {
    return JS_IsProxy(value) ? 1 : 0;
}

/* 0 absent, 1 writable data, 2 read-only data, 3 accessor or proxy, -1 error.
   Does not call getters or setters. */
int fg_assign_kind(JSContext *ctx, JSValue obj, const char *name) {
    JSValue cur = JS_ToObject(ctx, obj);
    if (JS_IsException(cur)) {
        JS_FreeValue(ctx, cur);
        return -1;
    }
    int guard;
    for (guard = 0; guard < 64; guard++) {
        JSAtom atom;
        JSPropertyDescriptor desc;
        int ret;
        JSValue proto;
        if (JS_IsProxy(cur)) {
            JS_FreeValue(ctx, cur);
            return 3;
        }
        atom = JS_NewAtom(ctx, name);
        ret = JS_GetOwnProperty(ctx, &desc, cur, atom);
        JS_FreeAtom(ctx, atom);
        if (ret < 0) {
            JS_FreeValue(ctx, cur);
            return -1;
        }
        if (ret > 0) {
            int kind = 2;
            if ((desc.flags & JS_PROP_GETSET) != 0)
                kind = 3;
            else if ((desc.flags & JS_PROP_WRITABLE) != 0)
                kind = 1;
            JS_FreeValue(ctx, desc.value);
            JS_FreeValue(ctx, desc.getter);
            JS_FreeValue(ctx, desc.setter);
            JS_FreeValue(ctx, cur);
            return kind;
        }
        proto = JS_GetPrototype(ctx, cur);
        JS_FreeValue(ctx, cur);
        if (JS_IsException(proto)) {
            JS_FreeValue(ctx, proto);
            return -1;
        }
        if (JS_IsNull(proto) || JS_IsUndefined(proto)) {
            JS_FreeValue(ctx, proto);
            return 0;
        }
        cur = proto;
    }
    JS_FreeValue(ctx, cur);
    return 3;
}

/* Sloppy assignment: a rejected write returns 0 and does not throw. */
int fg_set_sloppy(JSContext *ctx, JSValue obj, const char *name, JSValue val) {
    JSValue prop = JS_NewString(ctx, name);
    if (JS_IsException(prop)) {
        JS_FreeValue(ctx, val);
        return -1;
    }
    return JS_SetPropertyValue(ctx, obj, prop, val, 0);
}

int fg_define_data(JSContext *ctx, JSValue obj, const char *name, JSValue val) {
    return JS_DefinePropertyValueStr(ctx, obj, name, val, JS_PROP_C_W_E);
}

static JSValue source_text(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv,
                           int magic, JSValueConst *data) {
    (void)this_val; (void)argc; (void)argv; (void)magic;
    return JS_DupValue(ctx, data[0]);
}

/* Gives a function made on the Rust machine the source text it was written
 * with. An own, non-enumerable `toString`, so `String(fn)` and `fn.toString()`
 * show it. `Function.prototype.toString.call(fn)` still shows native code. */
void fg_define_source(JSContext *ctx, JSValue fun, const char *text, size_t len) {
    JSValue str = JS_NewStringLen(ctx, text, len);
    JSValue method;
    if (JS_IsException(str)) {
        JS_FreeValue(ctx, JS_GetException(ctx));
        return;
    }
    method = JS_NewCFunctionData(ctx, source_text, 0, 0, 1, &str);
    JS_FreeValue(ctx, str);
    if (JS_IsException(method)) {
        JS_FreeValue(ctx, JS_GetException(ctx));
        return;
    }
    JS_DefinePropertyValueStr(ctx, fun, "toString", method, JS_PROP_CONFIGURABLE | JS_PROP_WRITABLE);
}

int fg_is_symbol(JSValue v) { return JS_IsSymbol(v) ? 1 : 0; }

/* A data property under a symbol key, as an object literal defines it. Takes `val`. */
int fg_define_symbol(JSContext *ctx, JSValue obj, JSValue key, JSValue val) {
    JSAtom atom = JS_ValueToAtom(ctx, key);
    int ret;
    if (atom == JS_ATOM_NULL) {
        JS_FreeValue(ctx, val);
        return -1;
    }
    ret = JS_DefinePropertyValue(ctx, obj, atom, val, JS_PROP_C_W_E);
    JS_FreeAtom(ctx, atom);
    return ret;
}

int fg_is_object(JSValue v) { return JS_IsObject(v) ? 1 : 0; }

JSValue fg_to_object(JSContext *ctx, JSValue v) { return JS_ToObject(ctx, v); }

/* An accessor defined as an object literal does: enumerable and configurable.
 * A getter keeps an existing setter and the other way round. Takes `fn`. */
int fg_define_accessor(JSContext *ctx, JSValue obj, const char *name, JSValue fn, int setter) {
    JSAtom atom = JS_NewAtom(ctx, name);
    int flags = JS_PROP_HAS_CONFIGURABLE | JS_PROP_CONFIGURABLE | JS_PROP_HAS_ENUMERABLE |
                JS_PROP_ENUMERABLE | (setter ? JS_PROP_HAS_SET : JS_PROP_HAS_GET);
    int ret;
    if (atom == JS_ATOM_NULL) {
        JS_FreeValue(ctx, fn);
        return -1;
    }
    ret = JS_DefineProperty(ctx, obj, atom, JS_UNDEFINED, setter ? JS_UNDEFINED : fn,
                            setter ? fn : JS_UNDEFINED, flags);
    JS_FreeAtom(ctx, atom);
    JS_FreeValue(ctx, fn);
    return ret;
}
