// Same program as engine/bench/programs-fn/loop-sum.js, one declarator per var (the Rust machine refuses a comma list). Scaled: 1M iterations, inside the 50M-step budget.
// bench/programs/loop-sum.js inside a function.
function main() {
  var i = 0;
  var sum = 0;
  while (i < 1000000) { sum = sum + i % 7; i = i + 1; }
  return sum;
}
main()
