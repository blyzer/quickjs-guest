// Same program as engine/bench/programs/object-alloc.js, one declarator per var (the Rust machine refuses a comma list).
// Allocation of short-lived objects: collector throughput.
var i = 0;
var o = {};
while (i < 300000) { o = {a: i, b: 'x', c: {d: i}}; i = i + 1; }
o.c.d
