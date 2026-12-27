// Makes a copy of an omp-fabric checkout record what its tests send to the sandbox.
// Usage: node record.mjs <copy of omp-fabric>. Edits that copy only; then run its tests with
// OMP_RECORD=<file> set, and give the file to replay.mjs.
import { readFileSync, writeFileSync } from "node:fs";
const path = process.argv[2] + "/src/runtime/quickjs-runtime.ts";
let source = readFileSync(path, "utf8");
function replace(from, to) {
  if (source.split(from).length !== 2) throw new Error("expected exactly one of: " + from);
  source = source.replace(from, () => to);
}
replace(`    const module = await quickJsModule();
    const context = module.newContext();`,
`    const __rec: any = { payloads: options.payloads ?? {}, proxyNames: options.proxyNames ?? {}, tokenBudget: options.tokenBudget ?? null, calls: [], sync: [] };
    const module = await quickJsModule();
    const context = module.newContext();`);
replace(`          extendExecutionTimeout(reference, args);
`, `          extendExecutionTimeout(reference, args);
          const __entry: any = { ref: reference };
          if (reference !== "fabric.$timer") __rec.calls.push(__entry);
`);
replace(`            .then((value) => {
              if (closing`, `            .then((value) => {
              __entry.ok = JSON.stringify(value) ?? null;
              if (closing`);
replace(`            .catch((error) => {
              if (closing`, `            .catch((error) => {
              __entry.error = error instanceof Error ? error.message : String(error);
              __entry.exit = reference === "omp.bash" ? ompBashExitMetadata(error) : undefined;
              if (closing`);
replace(`          return context.newString(
            operation === "source" ? GUEST_WEB_GLOBALS_SOURCE : fabricSyncCall(operation, context.getString(argsHandle)),
          );`, `          const __a = context.getString(argsHandle);
          const __r = operation === "source" ? GUEST_WEB_GLOBALS_SOURCE : fabricSyncCall(operation, __a);
          __rec.sync.push({ key: operation + "\\u0000" + __a, reply: operation === "source" ? null : __r });
          return context.newString(__r);`);
replace(`      const value = context.dump(resolution.value);
      resolution.value.dispose();
`, `      const value = context.dump(resolution.value);
      resolution.value.dispose();
      __rec.code = guestBundle.code; __rec.value = JSON.stringify(value) ?? null;
      (await import("node:fs")).appendFileSync(process.env.OMP_RECORD!, JSON.stringify({ ...__rec, setup: GUEST_SETUP, web: GUEST_WEB_GLOBALS_SOURCE }) + "\\n");
`);
writeFileSync(path, source);
