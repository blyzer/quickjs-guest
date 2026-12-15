// Build a string by concatenation, then scan it by index.
var s = "";
for (var i = 0; i < 40000; i++) s = s + (i % 3 === 0 ? "ab" : "c");
var n = 0;
for (var j = 0; j < s.length; j++) if (s[j] === "b") n++;
s.length * 10 + n
