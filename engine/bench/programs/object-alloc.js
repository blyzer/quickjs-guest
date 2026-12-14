// Allocation of short-lived objects: collector throughput.
var i = 0, o = {};
while (i < 300000) { o = {a: i, b: 'x', c: {d: i}}; i = i + 1; }
o.c.d
