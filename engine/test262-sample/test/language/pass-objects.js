/*---
description: object literals and member access
flags: [raw]
features: [object-literals]
---*/
var o = { a: 1, b: { c: "x" } };
o.d = 2;
if (o.b.c !== "x" || o["d"] !== 2) throw "members";
