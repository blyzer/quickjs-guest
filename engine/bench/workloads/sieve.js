// Sieve of Eratosthenes: dense array reads and writes, nested loops.
function sieve(n) {
  var flags = [];
  for (var i = 0; i <= n; i++) flags.push(true);
  flags[0] = false; flags[1] = false;
  for (var p = 2; p * p <= n; p++) {
    if (flags[p]) { for (var m = p * p; m <= n; m += p) flags[m] = false; }
  }
  var count = 0;
  for (var k = 0; k <= n; k++) if (flags[k]) count++;
  return count;
}
sieve(400000)
