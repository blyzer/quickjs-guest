// A lexer: walk a source string with charCodeAt, classify characters, slice out tokens.
var parts = [];
for (var i = 0; i < 3000; i++) parts.push("let v" + i + " = (a" + (i % 17) + " + " + i + ") * 3.5 - b" + (i % 5) + ";");
var src = parts.join("\n");
var idents = 0, numbers = 0, ops = 0, longest = 0, pos = 0, n = src.length;
while (pos < n) {
  var c = src.charCodeAt(pos);
  if (c === 32 || c === 10) { pos++; continue; }
  var start = pos;
  if ((c >= 97 && c <= 122) || (c >= 65 && c <= 90)) {
    while (pos < n) { var d = src.charCodeAt(pos); if (!((d >= 97 && d <= 122) || (d >= 48 && d <= 57))) break; pos++; }
    idents++;
  } else if (c >= 48 && c <= 57) {
    while (pos < n) { var e = src.charCodeAt(pos); if (!((e >= 48 && e <= 57) || e === 46)) break; pos++; }
    numbers++;
  } else { pos++; ops++; }
  var len = src.slice(start, pos).length;
  if (len > longest) longest = len;
}
idents * 1000000 + numbers * 1000 + ops + longest
