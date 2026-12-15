// An object used as a hash map: dynamic string keys, in, reads and writes, Object.keys.
var counts = {}, seed = 7;
for (var i = 0; i < 60000; i++) {
  seed = (seed * 16807) % 2147483647;
  var key = "w" + (seed % 2000);
  if (key in counts) counts[key] = counts[key] + 1; else counts[key] = 1;
}
var keys = Object.keys(counts), best = 0;
for (var j = 0; j < keys.length; j++) if (counts[keys[j]] > best) best = counts[keys[j]];
keys.length * 1000 + best
