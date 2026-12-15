// Same program as engine/bench/programs-fn/branchy.js, one declarator per var (the Rust machine refuses a comma list).
// bench/programs/branchy.js with the variables inside a function (frame slots).
function main() {
  var i = 0;
  var evens = 0;
  var big = 0;
  while (i < 1000000) {
    if (i % 2 === 0) evens = evens + 1; else big = big + (i > 500000 ? 2 : 1);
    i = i + 1;
  }
  return evens + big;
}
main()
