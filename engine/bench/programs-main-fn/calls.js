// Function calls and a for loop with locals: what the global-scope programs do not exercise.
function add(a, b) { return a + b; }
function main() {
  var s = 0;
  for (var i = 0; i < 400000; i++) { s = add(s, i % 5); }
  return s;
}
main()
