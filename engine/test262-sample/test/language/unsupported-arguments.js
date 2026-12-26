/*---
description: a function named arguments in a block of an arrow function is not built, so it is unsupported and never guessed
flags: [raw]
---*/
var f = () => { { function arguments() {} } return arguments; };
