// bench/programs/string-concat.js inside a function.
function main() {
  var s = '', i = 0;
  while (i < 200000) { s = s + 'abcdefghij'; i = i + 1; }
  return s.length;
}
main()
