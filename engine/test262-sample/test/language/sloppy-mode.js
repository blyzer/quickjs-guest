/*---
description: the same assignment is fine in sloppy code
flags: [noStrict, raw]
---*/
neverDeclared = 1;
if (neverDeclared !== 1) throw "global";
