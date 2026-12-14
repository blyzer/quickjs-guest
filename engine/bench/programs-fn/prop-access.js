// bench/programs/prop-access.js inside a function.
function main() {
  var o = {a: 1, b: 2, c: 3, d: 4, e: 5, f: 6}, i = 0, t = 0;
  while (i < 1000000) { o.a = o.a + 1; t = t + o.f + o.c; i = i + 1; }
  return t + o.a;
}
main()
