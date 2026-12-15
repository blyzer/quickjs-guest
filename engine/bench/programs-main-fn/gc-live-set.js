// Same program as engine/bench/programs-fn/gc-live-set.js, one declarator per var (the Rust machine refuses a comma list).
// bench/programs/gc-live-set.js inside a function.
function main() {
  var head = null;
  var i = 0;
  while (i < 20000) { head = {next: head, n: i}; i = i + 1; }
  var g = 0;
  var junk;
  while (g < 200000) { junk = {x: g, y: 'y' + g}; g = g + 1; }
  return head.n + g;
}
main()
