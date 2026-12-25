// Global replace with a function, split on a pattern, and test.
var words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];
var parts = [];
for (var i = 0; i < 1500; i++) parts.push(words[i % 6] + "_" + words[(i * 5) % 6] + "  " + i);
var text = parts.join(", ");
var total = 0;
for (var r = 0; r < 8; r++) {
  var camel = text.replace(/_(\w)/g, function (_, c) { return c.toUpperCase(); });
  var fields = camel.split(/[,\s]+/);
  var digits = /^\d+$/;
  var numbers = 0;
  for (var j = 0; j < fields.length; j++) if (digits.test(fields[j])) numbers++;
  total += camel.length + fields.length + numbers + camel.match(/[A-Z]/g).length;
}
total
