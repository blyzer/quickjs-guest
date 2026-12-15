// Allocate and walk binary trees: object allocation, recursion, short-lived garbage.
function make(d) { return d === 0 ? { l: null, r: null } : { l: make(d - 1), r: make(d - 1) }; }
function check(t) { return t.l === null ? 1 : 1 + check(t.l) + check(t.r); }
var total = 0;
for (var i = 0; i < 40; i++) total += check(make(12));
total + check(make(15))
