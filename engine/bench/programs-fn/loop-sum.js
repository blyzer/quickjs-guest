// bench/programs/loop-sum.js inside a function.
function main() {
  var i = 0, sum = 0;
  while (i < 3000000) { sum = sum + i % 7; i = i + 1; }
  return sum;
}
main()
