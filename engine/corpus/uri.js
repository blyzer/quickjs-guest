//// header note
// encodeURI, encodeURIComponent, decodeURI, decodeURIComponent: the unreserved and reserved sets,
// multi-byte and surrogate-pair text, every malformed form, and conversion of the argument.
//// uri: names, lengths, and not constructible
['encodeURI', 'encodeURIComponent', 'decodeURI', 'decodeURIComponent'].map(function (n) { var r = n + ':' + globalThis[n].length + ':' + globalThis[n].name; try { new globalThis[n]('a'); r += ':ctor'; } catch (e) { r += ':' + e.name; } return r; }).join()
//// uri: property descriptors
var d = Object.getOwnPropertyDescriptor(globalThis, 'encodeURI'); [d.writable, d.enumerable, d.configurable]
//// encodeURIComponent: unreserved characters are left alone
encodeURIComponent("ABCxyz019-_.!~*'()")
//// encodeURIComponent: everything else is encoded
encodeURIComponent(' ;/?:@&=+$,#"<>[]{}|\\^`%\n\t')
//// encodeURI: reserved characters and # are left alone
encodeURI(";/?:@&=+$,#ABC-_.!~*'()")
//// encodeURI: other characters are encoded
encodeURI(' "<>[]{}|\\^`%')
//// encode: non-ASCII becomes UTF-8
[encodeURIComponent('é'), encodeURIComponent('€'), encodeURIComponent('\u0080'), encodeURIComponent('\u07ff'), encodeURIComponent('\u0800'), encodeURIComponent('\uffff')].join()
//// encode: surrogate pairs become four bytes
[encodeURIComponent('\ud83d\ude00'), encodeURI('\ud800\udc00'), encodeURI('\udbff\udfff')].join()
//// encode: a lone surrogate throws URIError
['\ud800', '\udbff', '\udc00', '\udfff', 'a\ud800b', '\ud800\ud800', '\udc00\ud800'].map(function (s) { try { return encodeURIComponent(s); } catch (e) { return e.name + ':' + (e instanceof URIError); } }).join()
//// encodeURI: a lone surrogate throws URIError
['\ud800', '\udc00', 'x\ud800'].map(function (s) { try { return encodeURI(s); } catch (e) { return e.name; } }).join()
//// encode: converts its argument to a string
[encodeURIComponent(), encodeURIComponent(null), encodeURIComponent(12.5), encodeURIComponent({toString: function () { return 'a b'; }}), encodeURIComponent([1, 2]), encodeURI(true)].join('|')
//// encode: a symbol argument throws TypeError
var r = []; [encodeURI, encodeURIComponent, decodeURI, decodeURIComponent].forEach(function (f) { try { f(Symbol()); } catch (e) { r.push(e.name); } }); r.join()
//// encode: the empty string
[encodeURI(''), encodeURIComponent(''), decodeURI(''), decodeURIComponent('')].map(function (s) { return s.length; }).join()
//// decodeURIComponent: ASCII escapes
decodeURIComponent('%41%42%43%20%3b%2F%3f%23%24%26%2b%2c%3A%40%3d')
//// decodeURI: reserved escapes stay encoded
decodeURI('%3B%2F%3F%3A%40%26%3D%2B%24%2C%23%41%20')
//// decodeURI: lower case hex of reserved characters stays as written
decodeURI('%3b%2f%3f%3a%40%26%3d%2b%24%2c%23')
//// decode: multi-byte sequences
[decodeURIComponent('%C3%A9'), decodeURIComponent('%E2%82%AC'), decodeURIComponent('%c3%a9'), decodeURI('%F0%9F%98%80').length, decodeURIComponent('%F0%90%80%80').charCodeAt(0).toString(16)].join()
//// decode: the longest and shortest legal forms
[decodeURIComponent('%C2%80').charCodeAt(0), decodeURIComponent('%DF%BF').charCodeAt(0), decodeURIComponent('%E0%A0%80').charCodeAt(0), decodeURIComponent('%EF%BF%BF').charCodeAt(0), decodeURIComponent('%F4%8F%BF%BF').length].join()
//// decode: malformed escapes throw URIError
['%', '%4', '%G0', '%0G', '%%41', 'a%', 'a%4', '%-1', '% 1', '%+1'].map(function (s) { try { return decodeURIComponent(s); } catch (e) { return e.name; } }).join()
//// decode: bad lead and continuation bytes throw URIError
['%80', '%BF', '%C0%80', '%C1%BF', '%C3', '%C3%', '%C3%41', '%E2%82', '%E2%82%41', '%F8%80%80%80%80', '%FF', '%FE'].map(function (s) { try { return decodeURIComponent(s); } catch (e) { return e.name; } }).join()
//// decode: overlong forms, surrogates and out-of-range values throw URIError
['%E0%80%80', '%E0%9F%BF', '%ED%A0%80', '%ED%BF%BF', '%F0%80%80%80', '%F0%8F%BF%BF', '%F4%90%80%80', '%F5%80%80%80', '%F7%BF%BF%BF'].map(function (s) { try { return decodeURIComponent(s); } catch (e) { return e.name; } }).join()
//// decodeURI: malformed escapes throw URIError, as for the component form
['%', '%C3', '%ED%A0%80', '%E0%80%80'].map(function (s) { try { return decodeURI(s); } catch (e) { return e.name; } }).join()
//// decode: text outside escapes is copied, even odd units
var s = 'a\ud800b\udc00c%41'; var d = decodeURIComponent(s); [d.length, d.charCodeAt(1).toString(16), d.charAt(5)].join()
//// decode: converts its argument to a string
[decodeURIComponent(), decodeURIComponent(null), decodeURIComponent(1e21), decodeURIComponent({toString: function () { return '%41'; }}), decodeURI([ '%42' ])].join('|')
//// round trip: every BMP unit but the surrogates
var bad = 0; for (var i = 0; i < 0x10000; i += 7) { if (i >= 0xd800 && i <= 0xdfff) continue; var c = String.fromCharCode(i); if (decodeURIComponent(encodeURIComponent(c)) !== c) bad++; } bad
//// round trip: astral code points
var bad = 0; for (var cp = 0x10000; cp <= 0x10ffff; cp += 0x1111) { var s = String.fromCodePoint(cp); if (decodeURIComponent(encodeURIComponent(s)) !== s || decodeURI(encodeURI(s)) !== s) bad++; } bad
//// round trip: encodeURI then decodeURI keeps reserved text
var t = 'http://a.b/c d?e=f&g=h#i é'; [encodeURI(t), decodeURI(encodeURI(t)) === t].join()
//// encode: a long string is converted in full
var s = ''; for (var i = 0; i < 200; i++) s += 'é '; var e = encodeURIComponent(s); [e.length, decodeURIComponent(e) === s].join()
//// uri: error objects
var r; try { decodeURIComponent('%'); } catch (e) { r = [e instanceof URIError, e instanceof Error, e.constructor === URIError, typeof e.message, Object.prototype.toString.call(e)].join(); } r
