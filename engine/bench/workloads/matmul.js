// Dense matrix multiply on arrays of arrays: nested indexing and float arithmetic.
function make(n, seed) {
  var m = [];
  for (var i = 0; i < n; i++) {
    var row = [];
    for (var j = 0; j < n; j++) row.push(((i * 31 + j * 17 + seed) % 23) / 7);
    m.push(row);
  }
  return m;
}
function mul(a, b, n) {
  var c = [];
  for (var i = 0; i < n; i++) {
    var row = [];
    for (var j = 0; j < n; j++) {
      var s = 0;
      for (var k = 0; k < n; k++) s += a[i][k] * b[k][j];
      row.push(s);
    }
    c.push(row);
  }
  return c;
}
var n = 60, c = mul(make(n, 1), make(n, 2), n), sum = 0;
for (var i = 0; i < n; i++) for (var j = 0; j < n; j++) sum += c[i][j];
Math_round_free(sum);
function Math_round_free(x) { return (x * 1000 - ((x * 1000) % 1)) / 1000; }
