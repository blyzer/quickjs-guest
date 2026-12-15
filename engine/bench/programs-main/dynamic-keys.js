// Same program as engine/bench/programs/dynamic-keys.js, one declarator per var (the Rust machine refuses a comma list).
// Many distinct dynamic property names: atoms, dictionary shapes.
var o = {};
var i = 0;
while (i < 40000) { o['key' + i] = i; i = i + 1; }
o.key39999 + o.key0
