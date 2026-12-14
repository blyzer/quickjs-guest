// Many distinct dynamic property names: atoms, dictionary shapes.
var o = {}, i = 0;
while (i < 40000) { o['key' + i] = i; i = i + 1; }
o.key39999 + o.key0
