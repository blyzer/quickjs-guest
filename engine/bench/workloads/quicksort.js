// Recursive quicksort on a plain array: indexing, swaps, recursion depth.
var seed = 11, a = [];
for (var i = 0; i < 30000; i++) { seed = (seed * 16807) % 2147483647; a.push(seed % 100000); }
function qs(lo, hi) {
  while (lo < hi) {
    var p = a[(lo + hi) >> 1], i = lo, j = hi;
    while (i <= j) {
      while (a[i] < p) i++;
      while (a[j] > p) j--;
      if (i <= j) { var t = a[i]; a[i] = a[j]; a[j] = t; i++; j--; }
    }
    if (j - lo < hi - i) { qs(lo, j); lo = i; } else { qs(i, hi); hi = j; }
  }
}
qs(0, a.length - 1);
a[0] * 1000000 + a[15000] * 10 + (a[1] <= a[2] ? 1 : 0)
