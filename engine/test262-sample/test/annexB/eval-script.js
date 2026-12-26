/*---
description: The host's evalScript runs a text as another script, whose let stays
flags: [noStrict]
---*/
$262.evalScript('let kept = 1; function f() {}');
if (kept !== 1 || typeof f !== 'function') throw "not a script of its own";
if (typeof evalScript !== 'undefined') throw "the hook is still there";
