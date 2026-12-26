/* The host for `t262-qjs.mjs --native`: one test262 test on QuickJS or QuickJS-NG in its own process.

     t262-native FILE script|module LENGTH < text

   The first LENGTH bytes of the text are a script that runs first (the harness of a module), the rest is the
   test. FILE is where it comes from: imports are read from the files next to it. Prints `ok` and what an async
   test printed (its `__out`), or `error` and the error as text. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "quickjs.h"

static char *slurp(FILE *f, size_t *len) {
  size_t cap = 1 << 16, n = 0, got;
  char *s = malloc(cap + 1);
  while ((got = fread(s + n, 1, cap - n, f)) > 0)
    if ((n += got) == cap) s = realloc(s, (cap *= 2) + 1);
  s[n] = 0;
  *len = n;
  return s;
}

static void answer(JSContext *ctx, const char *kind, JSValue v) {
  const char *s = JS_ToCString(ctx, v);
  printf("%s\n%s", kind, s ? s : "?");
  fflush(stdout);
  /* The process ends here: what is left behind is not looked at. */
  _Exit(0);
}
static void failed(JSContext *ctx) { answer(ctx, "error", JS_GetException(ctx)); }

static int json_init(JSContext *ctx, JSModuleDef *m) {
  return JS_SetModuleExport(ctx, m, "default", JS_GetModulePrivateValue(ctx, m));
}

static JSModuleDef *load(JSContext *ctx, const char *name, void *opaque, JSValueConst attributes) {
  FILE *f = fopen(name, "rb");
  if (!f) {
    JS_ThrowReferenceError(ctx, "could not load module '%s'", name);
    return NULL;
  }
  size_t len;
  char *text = slurp(f, &len);
  fclose(f);
  if (JS_IsObject(attributes)) {
    JSValue type = JS_GetPropertyStr(ctx, attributes, "type");
    const char *s = JS_IsUndefined(type) ? NULL : JS_ToCString(ctx, type);
    if (s && strcmp(s, "json")) {
      JS_ThrowTypeError(ctx, "unsupported module type '%s'", s);
      return NULL;
    }
    if (s) {
      JSValue v = JS_ParseJSON(ctx, text, len, name);
      if (JS_IsException(v)) return NULL;
      JSModuleDef *m = JS_NewCModule(ctx, name, json_init);
      JS_AddModuleExport(ctx, m, "default");
      JS_SetModulePrivateValue(ctx, m, v);
      return m;
    }
  }
  JSValue v = JS_Eval(ctx, text, len, name, JS_EVAL_TYPE_MODULE | JS_EVAL_FLAG_COMPILE_ONLY);
  if (JS_IsException(v)) return NULL;
  JSModuleDef *m = JS_VALUE_GET_PTR(v);
  JS_FreeValue(ctx, v);
  return m;
}

static void jobs(JSRuntime *rt) {
  JSContext *job;
  while (JS_ExecutePendingJob(rt, &job) != 0) {}
}

int main(int argc, char **argv) {
  if (argc < 4) return 64;
  size_t len, first = atol(argv[3]);
  char *text = slurp(stdin, &len);
  JSRuntime *rt = JS_NewRuntime();
  JS_SetMemoryLimit(rt, 256 << 20);
  JS_SetModuleLoaderFunc2(rt, NULL, load, NULL, NULL);
  JSContext *ctx = JS_NewContext(rt);
  if (first) {
    char *harness = strndup(text, first);
    if (JS_IsException(JS_Eval(ctx, harness, first, "harness", JS_EVAL_TYPE_GLOBAL))) failed(ctx);
  }
  int module = !strcmp(argv[2], "module");
  JSValue v = JS_Eval(ctx, text + first, len - first, argv[1], module ? JS_EVAL_TYPE_MODULE : JS_EVAL_TYPE_GLOBAL);
  if (JS_IsException(v)) failed(ctx);
  jobs(rt);
  if (module) {
    JSPromiseStateEnum state = JS_PromiseState(ctx, v);
    if (state == JS_PROMISE_REJECTED) answer(ctx, "error", JS_PromiseResult(ctx, v));
    if (state == JS_PROMISE_PENDING) answer(ctx, "error", JS_NewString(ctx, "the module still waits"));
  }
  const char *out = "typeof __out === 'string' ? __out : ''";
  v = JS_Eval(ctx, out, strlen(out), "out", JS_EVAL_TYPE_GLOBAL);
  if (JS_IsException(v)) failed(ctx);
  answer(ctx, "ok", v);
}
