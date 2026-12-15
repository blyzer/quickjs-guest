// Same program as engine/bench/programs-fn/dynamic-keys.js, one declarator per var (the Rust machine refuses a comma list).
// bench/programs/dynamic-keys.js inside a function.
function main() {
  var o = {};
  var i = 0;
  while (i < 40000) { o['key' + i] = i; i = i + 1; }
  return o.key39999 + o.key0;
}
main()
