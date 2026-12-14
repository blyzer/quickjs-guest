/*---
description: a test the engine fails on purpose (wrong expectation)
flags: [raw]
---*/
if (1 + 1 !== 3) throw "expected to throw: this is the failing sample";
