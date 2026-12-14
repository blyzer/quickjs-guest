/*---
description: while loop and variables
flags: [raw]
---*/
var i = 0, sum = 0;
while (i < 100) { sum = sum + i; i = i + 1; }
if (sum !== 4950) throw "sum";
