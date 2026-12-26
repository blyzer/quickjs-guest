// Promises without async syntax: chains, all, a rejection that is caught.
function step(v) { return new Promise(function (resolve) { resolve(v + 1); }); }
function chain(n) {
  var p = Promise.resolve(n);
  for (var i = 0; i < 20; i++) p = p.then(step);
  return p.then(function (v) { if (v % 7 === 0) throw v; return v; }).catch(function (e) { return e * 2; });
}
var total = 0;
function round(r) {
  var all = [];
  for (var i = 0; i < 100; i++) all.push(chain(r + i));
  return Promise.all(all).then(function (values) {
    for (var j = 0; j < values.length; j++) total += values[j];
    return r < 29 ? round(r + 1) : total;
  });
}
var result;
round(0).then(function (v) { result = v; });
//@@
result
