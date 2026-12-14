// A large live linked structure while garbage is produced around it.
var head = null, i = 0;
while (i < 20000) { head = {next: head, n: i}; i = i + 1; }
var g = 0, junk;
while (g < 200000) { junk = {x: g, y: 'y' + g}; g = g + 1; }
head.n + g
