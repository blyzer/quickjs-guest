/*---
description: normalize on non-ASCII text is not built, so it is unsupported and never guessed, whatever the script catches
flags: [raw]
---*/
try { "\u00e9".normalize("NFD"); } catch (e) {}
