// Same program as engine/bench/programs/branchy.js, one declarator per var (the Rust machine refuses a comma list).
// Conditionals and comparisons in a loop.
var i = 0;
var evens = 0;
var big = 0;
while (i < 1000000) {
  if (i % 2 === 0) evens = evens + 1; else big = big + (i > 500000 ? 2 : 1);
  i = i + 1;
}
evens + big
