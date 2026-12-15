// Same program as engine/bench/programs-fn/object-alloc.js, one declarator per var (the Rust machine refuses a comma list).
// bench/programs/object-alloc.js inside a function.
function main() {
  var i = 0;
  var o = {};
  while (i < 300000) { o = {a: i, b: 'x', c: {d: i}}; i = i + 1; }
  return o.c.d;
}
main()
