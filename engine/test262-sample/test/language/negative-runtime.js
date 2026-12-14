/*---
description: a ReferenceError is expected at runtime
flags: [raw]
negative:
  phase: runtime
  type: ReferenceError
---*/
undeclaredName;
