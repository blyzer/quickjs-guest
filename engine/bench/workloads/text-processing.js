// split, map, join, indexOf, toUpperCase and replace over a few hundred KB of text.
var words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];
var text = [];
for (var i = 0; i < 40000; i++) text.push(words[(i * 7 + (i >> 3)) % words.length]);
var s = text.join(" ");
var toks = s.split(" ");
var up = toks.map(function (w) { return w.toUpperCase(); }).join(",");
var count = 0, at = 0;
while ((at = up.indexOf("GAMMA", at)) !== -1) { count++; at += 5; }
var r = s.replace("alpha", "ALPHA");
toks.length * 1000 + count + r.length + up.length
