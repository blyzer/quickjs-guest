/*---
description: uses a function declaration
flags: [raw]
---*/
function f() { return 1; }
if (f() !== 1) throw "f";
