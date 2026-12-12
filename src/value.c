#include "quickjs.h"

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

JSValue fg_bind_rust_fun(JSContext *ctx, const char *name, int length, int magic) {
    return JS_NewCFunctionMagic(ctx, fg_rust_fun, name, length, JS_CFUNC_generic_magic, magic);
}

int fg_same(JSContext *ctx, JSValue a, JSValue b) {
    return JS_IsStrictEqual(ctx, a, b) ? 1 : 0;
}

JSValue fg_throw_type(JSContext *ctx, const char *msg) {
    return JS_ThrowTypeError(ctx, "%s", msg);
}

int fg_has_property(JSContext *ctx, JSValue obj, const char *name) {
    JSAtom atom = JS_NewAtom(ctx, name);
    int ret = JS_HasProperty(ctx, obj, atom);
    JS_FreeAtom(ctx, atom);
    return ret;
}
