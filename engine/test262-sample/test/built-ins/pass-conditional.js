/*---
description: ternary and logical operators
flags: [raw]
features: [conditional]
---*/
var r = true ? "yes" : "no";
if (r !== "yes" || (0 || "z") !== "z") throw "cond";
