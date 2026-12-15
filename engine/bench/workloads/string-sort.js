// Sort an array of strings with the default comparison, then walk it.
var seed = 5, a = [];
for (var i = 0; i < 12000; i++) { seed = (seed * 16807) % 2147483647; a.push("k" + (seed % 100000)); }
a.sort();
var runs = 0;
for (var j = 1; j < a.length; j++) if (a[j].charCodeAt(1) !== a[j - 1].charCodeAt(1)) runs++;
a[0].length * 100000 + runs + a.length
