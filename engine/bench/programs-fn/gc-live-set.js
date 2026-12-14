// bench/programs/gc-live-set.js inside a function.
function main() {
  var head = null, i = 0;
  while (i < 20000) { head = {next: head, n: i}; i = i + 1; }
  var g = 0, junk;
  while (g < 200000) { junk = {x: g, y: 'y' + g}; g = g + 1; }
  return head.n + g;
}
main()
