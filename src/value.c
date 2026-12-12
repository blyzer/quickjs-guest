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

int fg_has_property(JSContext *ctx, JSValue obj, const char *name) {
    JSAtom atom = JS_NewAtom(ctx, name);
    int ret = JS_HasProperty(ctx, obj, atom);
    JS_FreeAtom(ctx, atom);
    return ret;
}
