// Lists of keys that do not fit in memory: both targets stop at the same place.
//// the keys of a very long string
var s = 'x'; while (s.length < 5e8) s += s; Object.keys(new String(s)).length
//// its symbols
var s = 'x'; while (s.length < 5e8) s += s; Object.getOwnPropertySymbols(new String(s)).length
//// lists held by calls inside calls
var a = new Array(1e6).fill(1), d = 0; var t = { set 0(v) { if (d++ < 50) Object.assign(t, a); throw 1 } }; try { Object.assign(t, a) } catch (e) { } d
//// large objects emptied again and again
var b = {}, ks = []; for (var j = 0; j < 2100; j++) { ks.push('k' + j); b['k' + j] = 1 } var k = []; for (var i = 0; i < 40; i++) { var a = { ...b }; for (var x of ks) delete a[x]; k.push(a) } k.length
