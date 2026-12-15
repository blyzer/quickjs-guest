// Same program as engine/bench/programs/string-concat.js, one declarator per var (the Rust machine refuses a comma list). Scaled: 20k appends.
// Repeated concatenation: ropes, flattening, allocation.
var s = '';
var i = 0;
while (i < 20000) { s = s + 'abcdefghij'; i = i + 1; }
s.length
