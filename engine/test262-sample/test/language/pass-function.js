/*---
description: uses a function declaration, which the interpreter runs
flags: [raw]
---*/
function f() { return 1; }
if (f() !== 1) throw "f";
