// Closure creation and calls through captured state.
function counter() { var n = 0; return function (d) { n += d; return n; }; }
function compose(f, g) { return function (x) { return f(g(x)); }; }
var inc = function (x) { return x + 1; }, dbl = function (x) { return x * 2; };
var h = compose(inc, compose(dbl, inc)), acc = 0;
for (var i = 0; i < 60000; i++) {
  var c = counter();
  c(i); c(1);
  acc += h(c(2)) % 1000;
}
acc
