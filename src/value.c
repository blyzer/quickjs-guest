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
    JSValue fun = JS_NewCFunctionMagic(ctx, fg_rust_fun, name, length, JS_CFUNC_generic_magic, magic);
    JS_SetPropertyStr(ctx, fun, "\x01qg", JS_NewInt32(ctx, magic));
    return fun;
}

int fg_rust_magic(JSContext *ctx, JSValue value) {
    JSValue mark;
    int32_t magic = -1;
    if (!JS_IsFunction(ctx, value))
        return -1;
    mark = JS_GetPropertyStr(ctx, value, "\x01qg");
    if (JS_IsNumber(mark))
        JS_ToInt32(ctx, &magic, mark);
    JS_FreeValue(ctx, mark);
    return magic;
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
