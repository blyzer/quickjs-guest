// Recursion: call and return cost, argument passing, compare-and-branch.
function fib(n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }
fib(27)
