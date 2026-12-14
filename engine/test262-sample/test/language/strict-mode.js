/*---
description: assignment to an undeclared name throws in strict code only
flags: [onlyStrict, raw]
negative:
  phase: runtime
  type: ReferenceError
---*/
neverDeclared = 1;
