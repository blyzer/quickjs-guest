/* Run one JavaScript file REPS times on QuickJS or QuickJS-NG, each time in a new runtime. Prints one line of
   JSON: the milliseconds of every run, the most memory the process held, and the result of the last run.
   `compare.mjs` builds it against each source; `src/bin/` has the same driver for the engines in Rust. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "quickjs.h"

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static int go_on(JSRuntime *rt, void *opaque) { return 0; }

/* From making the runtime to freeing it, under limits that no program reaches. A line `//@@` splits the program into steps: the jobs of each run before
   the next one, and the result is the last one's. */
static char *run(const char *text) {
  char *src = strdup(text), *step = src, *out = NULL;
  JSRuntime *rt = JS_NewRuntime();
  JS_SetMemoryLimit(rt, 1 << 30);
  JS_SetInterruptHandler(rt, go_on, NULL);
  JSContext *ctx = JS_NewContext(rt), *job;
  while (!out) {
    char *cut = strstr(step, "\n//@@\n");
    if (cut) *cut = 0;
    JSValue v = JS_Eval(ctx, step, strlen(step), "<input>", JS_EVAL_TYPE_GLOBAL);
    int bad = JS_IsException(v);
    if (bad) v = JS_GetException(ctx);
    if (bad || !cut) {
      const char *s = JS_ToCString(ctx, v);
      out = strdup(s ? s : "?");
      JS_FreeCString(ctx, s);
    }
    JS_FreeValue(ctx, v);
    while (JS_ExecutePendingJob(rt, &job) > 0) {}
    if (cut) step = cut + 6;
  }
  JS_FreeContext(ctx);
  JS_FreeRuntime(rt);
  free(src);
  return out;
}

int main(int argc, char **argv) {
  if (argc < 3) return 64;
  FILE *f = fopen(argv[1], "rb");
  if (!f) return 66;
  fseek(f, 0, SEEK_END);
  long n = ftell(f);
  rewind(f);
  char *text = malloc(n + 1), *out = NULL;
  if (fread(text, 1, n, f) != (size_t)n) return 66;
  text[n] = 0;
  fclose(f);
  printf("{\"ms\":[");
  for (int i = 0, reps = atoi(argv[2]); i < reps; i++) {
    free(out);
    double t = now();
    out = run(text);
    printf("%s%.4f", i ? "," : "", now() - t);
  }
  char line[256];
  long kib = 0;
  f = fopen("/proc/self/status", "r");
  while (f && fgets(line, sizeof line, f)) sscanf(line, "VmHWM: %ld", &kib);
  printf("],\"peakKiB\":%ld,\"result\":\"%s\"}\n", kib, out);
  return 0;
}
