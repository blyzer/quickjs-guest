/* The host for `t262-qjs.mjs --native`: one test262 test on QuickJS or QuickJS-NG in its own process.

     t262-native FILE script|module LENGTH [no-wait] < text

   The first LENGTH bytes of the text are a script that runs first (the harness of a module), the rest is the
   test. FILE is where it comes from: imports are read from the files next to it. Prints `ok` and what an async
   test printed (its `__out`), or an error as text after `error`, or after `early` if a script does not compile. `no-wait`: Atomics.wait throws.

   `$262` has what both engines' own runners give it: global, detachArrayBuffer, evalScript, createRealm and
   agent (threads). Modules are loaded as those runners do it: a name without a slash is in the directory of the
   test, JSON modules on both, and text and bytes modules on QuickJS-NG alone. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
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
  char path[4096];
  const char *test = opaque, *slash = strrchr(test, '/');
  if (strchr(name, '/') || !slash) snprintf(path, sizeof path, "%s", name);
  else snprintf(path, sizeof path, "%.*s/%s", (int)(slash - test), test, name);
  FILE *f = fopen(path, "rb");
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
    if (s) {
      JSValue v;
      if (!strcmp(s, "json")) v = JS_ParseJSON(ctx, text, len, name);
#ifdef QUICKJS_NG
      else if (!strcmp(s, "text")) v = JS_NewStringLen(ctx, text, len);
      else if (!strcmp(s, "bytes")) {
        const char *make = "(b) => new Uint8Array(b.transferToImmutable())";
        JSValue f = JS_Eval(ctx, make, strlen(make), "host", JS_EVAL_TYPE_GLOBAL);
        JSValue b = JS_NewArrayBufferCopy(ctx, (uint8_t *)text, len);
        v = JS_Call(ctx, f, JS_UNDEFINED, 1, (JSValueConst *)&b);
      }
#endif
      else v = JS_ThrowTypeError(ctx, "unsupported module type '%s'", s);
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

/* Shared memory lives as long as the process: no agent can outlive it. */
static void *sab_alloc(void *opaque, size_t size) { return calloc(1, size ? size : 1); }
static void sab_keep(void *opaque, void *p) {}

static JSValue host_object(JSContext *ctx);

#ifdef QUICKJS_NG
#define NO_GROWTH 0,
#else
#define NO_GROWTH
#endif

/* The agents. One lock and one signal for everything they share. */
typedef struct Agent {
  struct Agent *next;
  char *script;
  int pending, value;
  uint8_t *buffer;
  size_t size;
  JSValue receive;
} Agent;
typedef struct Text { struct Text *next; char *s; } Text;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static Agent *agents;
static Text *reports;

static char *file;

static JSRuntime *runtime(void) {
  JSRuntime *rt = JS_NewRuntime();
  static const JSSharedArrayBufferFunctions sab = { sab_alloc, sab_keep, sab_keep, NULL };
  JS_SetMemoryLimit(rt, 256 << 20);
  JS_SetSharedArrayBufferFunctions(rt, &sab);
  JS_SetModuleLoaderFunc2(rt, NULL, load, NULL, file);
  JS_SetCanBlock(rt, 1);
  return rt;
}
static JSContext *realm(JSRuntime *rt, Agent *agent) {
  JSContext *ctx = JS_NewContext(rt);
  JS_SetContextOpaque(ctx, agent);
  JSValue global = JS_GetGlobalObject(ctx);
  JS_SetPropertyStr(ctx, global, "$262", host_object(ctx));
  JS_FreeValue(ctx, global);
  return ctx;
}

static void *agent_run(void *arg) {
  Agent *a = arg;
  JSRuntime *rt = runtime();
  JS_UpdateStackTop(rt);
  JSContext *ctx = realm(rt, a);
  JS_FreeValue(ctx, JS_Eval(ctx, a->script, strlen(a->script), "agent", JS_EVAL_TYPE_GLOBAL));
  jobs(rt);
  while (!JS_IsUndefined(a->receive)) {
    pthread_mutex_lock(&lock);
    while (!a->pending) pthread_cond_wait(&changed, &lock);
    a->pending = 0;
    JSValue args[2] = { JS_NewArrayBuffer(ctx, a->buffer, a->size, NO_GROWTH NULL, NULL, 1), JS_NewInt32(ctx, a->value) };
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&lock);
    JSValue f = a->receive;
    a->receive = JS_UNDEFINED;
    JS_FreeValue(ctx, JS_Call(ctx, f, JS_UNDEFINED, 2, (JSValueConst *)args));
    jobs(rt);
  }
  return NULL;
}

#define HOST(name) static JSValue name(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv)
HOST(agent_start) {
  const char *s = JS_ToCString(ctx, argv[0]);
  if (!s) return JS_EXCEPTION;
  Agent *a = calloc(1, sizeof *a);
  a->script = strdup(s);
  a->receive = JS_UNDEFINED;
  a->next = agents;
  agents = a;
  pthread_t id;
  pthread_attr_t attr;
  pthread_attr_init(&attr);
  pthread_attr_setstacksize(&attr, 8 << 20);
  if (pthread_create(&id, &attr, agent_run, a)) return JS_ThrowInternalError(ctx, "no thread");
  return JS_UNDEFINED;
}
/* Returns once every agent has taken the buffer. */
HOST(agent_broadcast) {
  size_t size;
  int value = 0;
  uint8_t *buffer = JS_GetArrayBuffer(ctx, &size, argv[0]);
  if (!buffer || JS_ToInt32(ctx, &value, argv[1])) return JS_EXCEPTION;
  pthread_mutex_lock(&lock);
  for (Agent *a = agents; a; a = a->next) a->pending = 1, a->buffer = buffer, a->size = size, a->value = value;
  pthread_cond_broadcast(&changed);
  for (Agent *a = agents; a;)
    if (a->pending) pthread_cond_wait(&changed, &lock);
    else a = a->next;
  pthread_mutex_unlock(&lock);
  return JS_UNDEFINED;
}
HOST(agent_receive) {
  Agent *a = JS_GetContextOpaque(ctx);
  if (!a) return JS_ThrowTypeError(ctx, "not in an agent");
  a->receive = JS_DupValue(ctx, argv[0]);
  return JS_UNDEFINED;
}
HOST(agent_report) {
  const char *s = JS_ToCString(ctx, argv[0]);
  if (!s) return JS_EXCEPTION;
  Text *t = calloc(1, sizeof *t), **end = &reports;
  t->s = strdup(s);
  pthread_mutex_lock(&lock);
  while (*end) end = &(*end)->next;
  *end = t;
  pthread_mutex_unlock(&lock);
  return JS_UNDEFINED;
}
HOST(agent_get_report) {
  pthread_mutex_lock(&lock);
  Text *t = reports;
  if (t) reports = t->next;
  pthread_mutex_unlock(&lock);
  return t ? JS_NewString(ctx, t->s) : JS_NULL;
}
HOST(agent_leaving) { return JS_UNDEFINED; }
HOST(agent_sleep) {
  int ms = 0;
  if (JS_ToInt32(ctx, &ms, argv[0])) return JS_EXCEPTION;
  usleep(ms * 1000);
  return JS_UNDEFINED;
}
HOST(agent_now) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return JS_NewInt64(ctx, t.tv_sec * 1000LL + t.tv_nsec / 1000000);
}

HOST(detach) {
  JS_DetachArrayBuffer(ctx, argv[0]);
  return JS_UNDEFINED;
}
HOST(eval_script) {
  size_t len;
  const char *s = JS_ToCStringLen(ctx, &len, argv[0]);
  return s ? JS_Eval(ctx, s, len, "evalScript", JS_EVAL_TYPE_GLOBAL) : JS_EXCEPTION;
}
HOST(create_realm) {
  JSContext *other = realm(JS_GetRuntime(ctx), JS_GetContextOpaque(ctx));
  JSValue global = JS_GetGlobalObject(other), host = JS_GetPropertyStr(other, global, "$262");
  JS_FreeValue(other, global);
  return host;
}

static JSValue host_object(JSContext *ctx) {
  JSValue host = JS_NewObject(ctx), agent = JS_NewObject(ctx);
#define ADD(o, name, f, n) JS_SetPropertyStr(ctx, o, name, JS_NewCFunction(ctx, f, name, n))
  ADD(agent, "start", agent_start, 1);
  ADD(agent, "broadcast", agent_broadcast, 2);
  ADD(agent, "receiveBroadcast", agent_receive, 1);
  ADD(agent, "report", agent_report, 1);
  ADD(agent, "getReport", agent_get_report, 0);
  ADD(agent, "leaving", agent_leaving, 0);
  ADD(agent, "sleep", agent_sleep, 1);
  ADD(agent, "monotonicNow", agent_now, 0);
  JS_SetPropertyStr(ctx, host, "agent", agent);
  JS_SetPropertyStr(ctx, host, "global", JS_GetGlobalObject(ctx));
  ADD(host, "detachArrayBuffer", detach, 1);
  ADD(host, "evalScript", eval_script, 1);
  ADD(host, "createRealm", create_realm, 0);
  return host;
}

int main(int argc, char **argv) {
  if (argc < 4) return 64;
  size_t len, first = atol(argv[3]);
  file = argv[1];
  char *text = slurp(stdin, &len);
  JSRuntime *rt = runtime();
  JS_SetCanBlock(rt, argc < 5);
  JSContext *ctx = realm(rt, NULL);
  if (first) {
    char *harness = strndup(text, first);
    if (JS_IsException(JS_Eval(ctx, harness, first, "harness", JS_EVAL_TYPE_GLOBAL))) failed(ctx);
  }
  int module = !strcmp(argv[2], "module");
  int how = module ? JS_EVAL_TYPE_MODULE : JS_EVAL_TYPE_GLOBAL | JS_EVAL_FLAG_COMPILE_ONLY;
  JSValue v = JS_Eval(ctx, text + first, len - first, argv[1], how);
  if (!module) {
    if (JS_IsException(v)) answer(ctx, "early", JS_GetException(ctx));
    v = JS_EvalFunction(ctx, v);
  }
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
