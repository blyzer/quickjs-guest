// Array.prototype map, filter, reduce and sort with callbacks on generated data.
var seed = 42;
function next() { seed = (seed * 16807) % 2147483647; return seed; }
var data = [];
for (var i = 0; i < 40000; i++) data.push(next() % 100000);
var sq = data.map(function (x) { return x % 977; });
var odd = sq.filter(function (x) { return x % 2 === 1; });
var sum = odd.reduce(function (s, x) { return s + x; }, 0);
var sorted = data.slice(0, 15000).sort(function (a, b) { return a - b; });
sum + sorted[0] + sorted[sorted.length - 1] + sorted[7500]
