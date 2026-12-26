/* Run one JavaScript file on QuickJS-NG, natively, for instruction counts (tools/irbench.mjs).
   Built from the vendored source: gcc -O2 -D_GNU_SOURCE -I vendor/quickjs qjs-main.c
   vendor/quickjs/{quickjs,libregexp,libunicode,dtoa}.c -lm -lpthread. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "quickjs.h"

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: qjs-main FILE\n"); return 64; }
  FILE *f = fopen(argv[1], "rb");
  if (!f) { perror("open"); return 66; }
  fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
  char *src = malloc(n + 1);
  if (fread(src, 1, n, f) != (size_t)n) return 66;
  src[n] = 0; fclose(f);
  JSRuntime *rt = JS_NewRuntime();
  JSContext *ctx = JS_NewContext(rt);
  /* A line `//@@` splits the program into steps; the jobs of each run before the next, and the
     value printed is the last step's. */
  char *step = src;
  for (;;) {
    char *cut = strstr(step, "\n//@@\n");
    if (cut) *cut = 0;
    JSValue v = JS_Eval(ctx, step, strlen(step), "<input>", JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(v)) {
      const char *s = JS_ToCString(ctx, JS_GetException(ctx));
      printf("error %s\n", s);
      return 1;
    }
    const char *text = cut ? NULL : JS_ToCString(ctx, v);
    JS_FreeValue(ctx, v);
    JSContext *job;
    while (JS_ExecutePendingJob(rt, &job) > 0) {}
    if (!cut) {
      printf("result %s\n", text);
      break;
    }
    step = cut + 6;
  }
  return 0;
}
