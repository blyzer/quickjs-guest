//// dispatch ten roots /v
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]", "v"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch then more /v
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]b", "v"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch backtrack /v
(function () { var r = new RegExp("^[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]+?(b|$)", "v"); var o = []; for (var s of ["abbb", "ab", "jbjb", "a", "bbb", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch in loop /v
(function () { var r = new RegExp("(?:[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]|x)+$", "v"); var o = []; for (var s of ["abjbx", "abx", "xx", "ajb"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch capture /v
(function () { var r = new RegExp("([\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}])\\1", "v"); var o = []; for (var s of ["abab", "abb", "jbjb", "jj", "aa"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch lookahead /v
(function () { var r = new RegExp("(?=[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]).", "v"); var o = []; for (var s of ["ab", "xab", "jb", "b"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch ten roots /iv
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]", "iv"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch then more /iv
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]b", "iv"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch backtrack /iv
(function () { var r = new RegExp("^[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]+?(b|$)", "iv"); var o = []; for (var s of ["abbb", "ab", "jbjb", "a", "bbb", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch in loop /iv
(function () { var r = new RegExp("(?:[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]|x)+$", "iv"); var o = []; for (var s of ["abjbx", "abx", "xx", "ajb"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch capture /iv
(function () { var r = new RegExp("([\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}])\\1", "iv"); var o = []; for (var s of ["abab", "abb", "jbjb", "jj", "aa"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch lookahead /iv
(function () { var r = new RegExp("(?=[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]).", "iv"); var o = []; for (var s of ["ab", "xab", "jb", "b"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch ten roots /vg
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]", "vg"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch then more /vg
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]b", "vg"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch backtrack /vg
(function () { var r = new RegExp("^[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]+?(b|$)", "vg"); var o = []; for (var s of ["abbb", "ab", "jbjb", "a", "bbb", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch in loop /vg
(function () { var r = new RegExp("(?:[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]|x)+$", "vg"); var o = []; for (var s of ["abjbx", "abx", "xx", "ajb"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch capture /vg
(function () { var r = new RegExp("([\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}])\\1", "vg"); var o = []; for (var s of ["abab", "abb", "jbjb", "jj", "aa"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch lookahead /vg
(function () { var r = new RegExp("(?=[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]).", "vg"); var o = []; for (var s of ["ab", "xab", "jb", "b"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch ten roots /viy
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]", "viy"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch then more /viy
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]b", "viy"); var o = []; for (var s of ["ab", "a", "jb", "j", "bbb", "xab", "zz", "aB", "AB", "Jb", "kb", "", "b", "abab", "ia"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch backtrack /viy
(function () { var r = new RegExp("^[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]+?(b|$)", "viy"); var o = []; for (var s of ["abbb", "ab", "jbjb", "a", "bbb", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch in loop /viy
(function () { var r = new RegExp("(?:[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]|x)+$", "viy"); var o = []; for (var s of ["abjbx", "abx", "xx", "ajb"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch capture /viy
(function () { var r = new RegExp("([\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}])\\1", "viy"); var o = []; for (var s of ["abab", "abb", "jbjb", "jj", "aa"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch lookahead /viy
(function () { var r = new RegExp("(?=[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j}]).", "viy"); var o = []; for (var s of ["ab", "xab", "jb", "b"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch second level /v
(function () { var r = new RegExp("[\\q{abz|acz|adz|aez|afz|agz|ahz|aiz|ajz|a}]", "v"); var o = []; for (var s of ["abz", "ajz", "aiz", "az", "a", "akz", "ABZ", "aJz"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch second level /iv
(function () { var r = new RegExp("[\\q{abz|acz|adz|aez|afz|agz|ahz|aiz|ajz|a}]", "iv"); var o = []; for (var s of ["abz", "ajz", "aiz", "az", "a", "akz", "ABZ", "aJz"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch case variants /iv
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j|Ab|AC}]", "iv"); var o = []; for (var s of ["ab", "AB", "Ab", "ac", "AC", "aB"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch k and kelvin /iv
(function () { var r = new RegExp("[\\q{kb|\\u212Ac|ib|jb|lb|mb|nb|ob|pb}]", "iv"); var o = []; for (var s of ["kb", "\u212ab", "Kb", "\u212ac", "kc", "KC"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch sharp s /iv
(function () { var r = new RegExp("[\\q{ss|ab|bb|cb|db|eb|fb|gb|hb|\\u00DFx}]", "iv"); var o = []; for (var s of ["ss", "SS", "\u00df", "\u00dfx", "\u1e9e", "sS"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch case variants /v
(function () { var r = new RegExp("[\\q{ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j|Ab|AC}]", "v"); var o = []; for (var s of ["ab", "AB", "Ab", "ac", "AC", "aB"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch k and kelvin /v
(function () { var r = new RegExp("[\\q{kb|\\u212Ac|ib|jb|lb|mb|nb|ob|pb}]", "v"); var o = []; for (var s of ["kb", "\u212ab", "Kb", "\u212ac", "kc", "KC"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// dispatch sharp s /v
(function () { var r = new RegExp("[\\q{ss|ab|bb|cb|db|eb|fb|gb|hb|\\u00DFx}]", "v"); var o = []; for (var s of ["ss", "SS", "\u00df", "\u00dfx", "\u1e9e", "sS"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji /v
(function () { var r = new RegExp("\\p{RGI_Emoji}", "v"); var o = []; for (var s of ["\ud83d\ude00", "\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67", "\ud83c\udde8\ud83c\udde6", "1\ufe0f\u20e3", "\ud83d\udc4d\ud83c\udffd", "\ud83c\udff4\udb40\udc67\udb40\udc62\udb40\udc65\udb40\udc6e\udb40\udc67\udb40\udc7f", "a", "\u231a", "\ud83d\udc68\u200d", "\ud83c\udde8", "x\ud83d\ude00y"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji loop /v
(function () { var r = new RegExp("^(?:\\p{RGI_Emoji})+$", "v"); var o = []; for (var s of ["\ud83d\ude00\ud83c\udde8\ud83c\udde6", "\ud83d\ude00a", "1\ufe0f\u20e3\ud83d\udc4d\ud83c\udffd", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji backtracks to shorter /v
(function () { var r = new RegExp("^\\p{RGI_Emoji}\ud83c\udffd$", "v"); var o = []; for (var s of ["\ud83d\udc4d\ud83c\udffd", "\ud83d\udc4d\ud83c\udffd\ud83c\udffd", "\ud83d\udc4d"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// keycap and flag classes /v
(function () { var r = new RegExp("^[\\p{Emoji_Keycap_Sequence}\\p{RGI_Emoji_Flag_Sequence}]+$", "v"); var o = []; for (var s of ["1\ufe0f\u20e3\ud83c\udde8\ud83c\udde6", "1\ufe0f", "\ud83c\udde8\ud83c\udde6\ud83c\udde8"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji /iv
(function () { var r = new RegExp("\\p{RGI_Emoji}", "iv"); var o = []; for (var s of ["\ud83d\ude00", "\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67", "\ud83c\udde8\ud83c\udde6", "1\ufe0f\u20e3", "\ud83d\udc4d\ud83c\udffd", "\ud83c\udff4\udb40\udc67\udb40\udc62\udb40\udc65\udb40\udc6e\udb40\udc67\udb40\udc7f", "a", "\u231a", "\ud83d\udc68\u200d", "\ud83c\udde8", "x\ud83d\ude00y"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji loop /iv
(function () { var r = new RegExp("^(?:\\p{RGI_Emoji})+$", "iv"); var o = []; for (var s of ["\ud83d\ude00\ud83c\udde8\ud83c\udde6", "\ud83d\ude00a", "1\ufe0f\u20e3\ud83d\udc4d\ud83c\udffd", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji backtracks to shorter /iv
(function () { var r = new RegExp("^\\p{RGI_Emoji}\ud83c\udffd$", "iv"); var o = []; for (var s of ["\ud83d\udc4d\ud83c\udffd", "\ud83d\udc4d\ud83c\udffd\ud83c\udffd", "\ud83d\udc4d"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// keycap and flag classes /iv
(function () { var r = new RegExp("^[\\p{Emoji_Keycap_Sequence}\\p{RGI_Emoji_Flag_Sequence}]+$", "iv"); var o = []; for (var s of ["1\ufe0f\u20e3\ud83c\udde8\ud83c\udde6", "1\ufe0f", "\ud83c\udde8\ud83c\udde6\ud83c\udde8"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji /vg
(function () { var r = new RegExp("\\p{RGI_Emoji}", "vg"); var o = []; for (var s of ["\ud83d\ude00", "\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67", "\ud83c\udde8\ud83c\udde6", "1\ufe0f\u20e3", "\ud83d\udc4d\ud83c\udffd", "\ud83c\udff4\udb40\udc67\udb40\udc62\udb40\udc65\udb40\udc6e\udb40\udc67\udb40\udc7f", "a", "\u231a", "\ud83d\udc68\u200d", "\ud83c\udde8", "x\ud83d\ude00y"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji loop /vg
(function () { var r = new RegExp("^(?:\\p{RGI_Emoji})+$", "vg"); var o = []; for (var s of ["\ud83d\ude00\ud83c\udde8\ud83c\udde6", "\ud83d\ude00a", "1\ufe0f\u20e3\ud83d\udc4d\ud83c\udffd", ""]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// rgi emoji backtracks to shorter /vg
(function () { var r = new RegExp("^\\p{RGI_Emoji}\ud83c\udffd$", "vg"); var o = []; for (var s of ["\ud83d\udc4d\ud83c\udffd", "\ud83d\udc4d\ud83c\udffd\ud83c\udffd", "\ud83d\udc4d"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
//// keycap and flag classes /vg
(function () { var r = new RegExp("^[\\p{Emoji_Keycap_Sequence}\\p{RGI_Emoji_Flag_Sequence}]+$", "vg"); var o = []; for (var s of ["1\ufe0f\u20e3\ud83c\udde8\ud83c\udde6", "1\ufe0f", "\ud83c\udde8\ud83c\udde6\ud83c\udde8"]) { r.lastIndex = 0; var m = r.exec(s); o.push(m ? m.index + ':' + m[0] + ':' + r.lastIndex : 'n'); } return o.join(';'); })()
