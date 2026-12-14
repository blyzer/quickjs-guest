/*---
description: arithmetic and comparison
flags: [raw]
---*/
if (1 + 2 * 3 !== 7) throw "arithmetic";
if ("a" + 1 !== "a1") throw "concat";
if (!(1 < 2)) throw "compare";
