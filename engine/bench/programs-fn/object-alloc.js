// bench/programs/object-alloc.js inside a function.
function main() {
  var i = 0, o = {};
  while (i < 300000) { o = {a: i, b: 'x', c: {d: i}}; i = i + 1; }
  return o.c.d;
}
main()
