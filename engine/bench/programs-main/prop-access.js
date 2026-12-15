// Same program as engine/bench/programs/prop-access.js, one declarator per var (the Rust machine refuses a comma list).
// Property reads and writes on one hot object: shape lookup.
var o = {a: 1, b: 2, c: 3, d: 4, e: 5, f: 6};
var i = 0;
var t = 0;
while (i < 1000000) { o.a = o.a + 1; t = t + o.f + o.c; i = i + 1; }
t + o.a
