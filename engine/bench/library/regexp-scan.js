// Match log lines with capture groups, the usual use of a regular expression.
var lines = [];
var levels = ["info", "warn", "error"];
for (var i = 0; i < 3000; i++) {
  lines.push("2026-01-" + (10 + i % 20) + " " + levels[i % 3] + " user" + (i % 97) + "@host" + (i % 7) + ".example took " + (i * 13 % 1000) + "ms");
}
var re = /^(\d{4})-(\d\d)-(\d\d) (info|warn|error) (\w+)@([\w.]+) took (\d+)ms$/;
var errors = 0, ms = 0, days = 0;
for (var r = 0; r < 16; r++) {
  for (var j = 0; j < lines.length; j++) {
    var m = re.exec(lines[j]);
    if (!m) continue;
    if (m[4] === "error") errors++;
    ms += +m[7];
    days += +m[3];
  }
}
(ms * 100000 + errors) * 10 + days % 1000
