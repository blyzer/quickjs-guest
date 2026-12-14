// Repeated concatenation: ropes, flattening, allocation.
var s = '', i = 0;
while (i < 200000) { s = s + 'abcdefghij'; i = i + 1; }
s.length
