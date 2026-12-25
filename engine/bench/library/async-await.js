// Async functions awaiting each other, an async generator and for await.
async function leaf(v) { return v * 2; }
async function mid(v) { return (await leaf(v)) + (await leaf(v + 1)); }
async function* numbers(n) { for (var i = 0; i < n; i++) yield mid(i); }
async function main() {
  var total = 0;
  for (var r = 0; r < 120; r++) {
    for await (var v of numbers(200)) total += v;
    var both = await Promise.all([mid(r), mid(r + 1), leaf(r)]);
    total += both[0] + both[1] + both[2];
    try { await Promise.reject(r); } catch (e) { total += e; }
  }
  return total;
}
var result;
main().then(function (v) { result = v; });
//@@
result
