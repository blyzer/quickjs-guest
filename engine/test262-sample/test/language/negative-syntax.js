/*---
description: a syntax error is expected at parse time
flags: [raw]
negative:
  phase: parse
  type: SyntaxError
---*/
var 1 = 2;
