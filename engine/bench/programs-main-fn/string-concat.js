// Same program as engine/bench/programs-fn/string-concat.js, one declarator per var (the Rust machine refuses a comma list). Scaled: 20k appends.
// bench/programs/string-concat.js inside a function.
function main() {
  var s = '';
  var i = 0;
  while (i < 20000) { s = s + 'abcdefghij'; i = i + 1; }
  return s.length;
}
main()
