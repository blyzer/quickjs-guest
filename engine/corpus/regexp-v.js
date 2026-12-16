//// flags and getters
var r = /x/v; [r.flags, r.unicodeSets, r.unicode, /x/u.unicodeSets, new RegExp('x', 'v').source].join()
//// both u and v is a SyntaxError
try { new RegExp('x', 'uv'); 'no' } catch (e) { e.name }
//// subtraction and intersection of ranges
[/^[[a-z]--[aeiou]]+$/v.test('bcd'), /^[[a-z]--[aeiou]]+$/v.test('bad'), /^[[a-m]&&[h-z]]+$/v.test('hijklm'), /^[[a-m]&&[h-z]]+$/v.test('a')].join()
//// a chain of operators
[/^[a-z--[aeiou]--[xyz]]+$/v.test('bcd'), /^[a-z--[aeiou]--[xyz]]$/v.test('x'), /^[\w&&\d&&[0-5]]+$/v.test('0123'), /^[\w&&\d&&[0-5]]$/v.test('7')].join()
//// nested classes
[/^[a[b[c]]]+$/v.test('abc'), /^[[[a]]]$/v.test('a'), /^[[^a]b]$/v.test('b'), /^[[^a]b]$/v.test('a'), /^[[^a]b]$/v.test('z')].join()
//// negated class with a nested class
[/^[^[a-c]d]$/v.test('e'), /^[^[a-c]d]$/v.test('b'), /^[^[a-c]d]$/v.test('d'), /^[^\d]$/v.test('x'), /^[^[^a]]$/v.test('a')].join()
//// empty and full classes
[/[]/v.test('a'), /[^]/v.test('a'), /^[^]$/v.test('\n'), /^[^]$/v.test('\u{1F600}'), /[[]]/v.test('a'), /^[^[]]$/v.test('x')].join()
//// escapes inside a class
[/^[\d--[5]]+$/v.test('0123'), /^[\d--[5]]+$/v.test('5'), /^[\w--\d]+$/v.test('abc_'), /^[\w--\d]$/v.test('5'), /^[\S--\w]$/v.test('-'), /^[\D&&\W]$/v.test('-'), /^[\s&&\S]$/v.test(' ')].join()
//// reserved punctuators and escapes
[/^[\&\-\!\#\%\,\:\;\<\=\>\@\`\~]+$/v.test('&-!#%,:;<=>@`~'), /^[\b]$/v.test('\b'), /^[\q{\b}]$/v.test('\b'), /^[\x41B\u{43}\cJ]+$/v.test('ABC\n')].join()
//// syntax characters that must be escaped
['[(]', '[)]', '[{]', '[}]', '[/]', '[-]', '[|]', '[a-]', '[-a]', '[a-b-c]'].map(function (p) { try { new RegExp(p, 'v'); return 'ok'; } catch (e) { return e.name; } }).join()
//// reserved double punctuators
['[&&]', '[a&&&b]', '[!!]', '[##]', '[$$]', '[%%]', '[**]', '[++]', '[,,]', '[..]', '[::]', '[;;]', '[<<]', '[==]', '[>>]', '[??]', '[@@]', '[^^]', '[``]', '[~~]', '[a!b]', '[a&b]', '[a&]'].map(function (p) { try { new RegExp(p, 'v'); return 'ok'; } catch (e) { return e.name; } }).join()
//// mixing operators needs a nested class
['[a&&b--c]', '[a--b&&c]', '[ab&&c]', '[a&&bc]', '[a-z&&b]', '[a&&b-d]', '[[a]&&[b]--[c]]', '[a--]', '[--a]', '[&&a]', '[a&&]'].map(function (p) { try { new RegExp(p, 'v'); return 'ok'; } catch (e) { return e.name; } }).join()
//// ranges
[/^[a-cx-z]+$/v.test('abcxyz'), /^[a-cx-z]$/v.test('m'), /^[\u{1F600}-\u{1F64F}]$/v.test('\u{1F610}')].join()
//// range errors
['[z-a]', '[\\d-a]', '[a-\\d]', '[a-[b]]', '[[a]-b]', '[\\q{a}-b]'].map(function (p) { try { new RegExp(p, 'v'); return 'ok'; } catch (e) { return e.name; } }).join()
//// string disjunction
[/^[\q{abc|d}]+$/v.test('abcdabc'), /^[\q{abc|d}]$/v.test('ab'), /^[\q{abc|d|}x]+$/v.test('abcxd'), /^\q{a}$/.test('q{a}')].join()
//// strings are tried longest first
['abcd'.match(/[\q{a|ab|abc}]/v)[0], 'abcd'.match(/[\q{abc|ab|a}]/v)[0], 'xabcd'.match(/[\q{a|ab|abc|abcd}x]+/v)[0]].join()
//// the empty string
['abc'.match(/[\q{}]/v)[0].length, 'abc'.match(/^[\q{|a}]/v)[0], 'abc'.replace(/[\q{}]/gv, '-'), 'abc'.split(/[\q{}]/v).length].join('|')
//// strings with a quantifier and groups
[/^([\q{ab|c}]+)(d)$/v.exec('abcabd').slice(1).join(), /^(?:[\q{ab|a}]){2}$/v.test('aab'), /^(?:[\q{ab|a}]){3}$/v.test('aab')].join()
//// backtracking into a string alternative
[/^[\q{ab|a}]b?c$/v.test('abc'), /^[\q{ab|a}]bc$/v.test('abc'), /^[\q{abc|ab|a}]+$/v.test('aabcab')].join()
//// string classes and union with ranges
[/^[a-c\q{xyz}]+$/v.test('axyzb'), /^[\q{xyz}a-c]+$/v.test('xyzabc'), /^[\w\q{ab}]+$/v.test('ab_')].join()
//// intersection of strings
[/^[\q{abc|d}&&\q{abc|e}]$/v.test('abc'), /^[\q{abc|d}&&\q{abc|e}]$/v.test('d'), /^[[a-c]\q{xy}&&[b-d]]$/v.test('b'), /^[\q{ab|cd}&&[a-z]]$/v.test('ab')].join()
//// subtraction of strings
[/^[\q{abc|d|ef}--\q{abc}]+$/v.test('def'), /^[\q{abc|d|ef}--\q{abc}]$/v.test('abc'), /^[\q{ab|a}--a]$/v.test('a'), /^[\q{ab|a}--a]$/v.test('ab')].join()
//// a negated class cannot hold strings
['[^\\q{ab}]', '[^\\q{a}]', '[^\\q{a|b}]', '[^\\q{}]', '[^[\\q{ab}]]', '[^\\q{ab}&&a]', '[^\\q{a}--\\q{ab}]', '[\\q{ab}--[^a]]', '[^[^\\q{ab}]]'].map(function (p) { try { new RegExp(p, 'v'); return 'ok'; } catch (e) { return e.name; } }).join()
//// strings and the complement escapes
['\\P{L}', '\\p{L}', '\\P{RGI_Emoji}', '\\p{RGI_Emoji}', '[\\P{RGI_Emoji}]', '[^\\p{RGI_Emoji}]', '[\\p{RGI_Emoji}--\\q{x}]', '\\p{RGI_Emoji=Yes}', '\\p{Basic_Emoji}', '\\P{Basic_Emoji}', '\\p{rgi_emoji}', '[^\\p{L}]', '[\\p{RGI_Emoji}&&\\p{L}]', '[^\\p{RGI_Emoji}&&\\p{L}]'].map(function (p) { try { new RegExp(p, 'v'); return 'ok'; } catch (e) { return e.name; } }).join()
//// a property of strings in u mode is invalid
['\\p{RGI_Emoji}', '\\p{Basic_Emoji}', '[\\p{RGI_Emoji}]'].map(function (p) { try { new RegExp(p, 'u'); return 'ok'; } catch (e) { return e.name; } }).join()
//// emoji
[/^\p{RGI_Emoji}$/v.test('\u{1F44D}'), /^\p{RGI_Emoji}$/v.test('\u{1F44D}\u{1F3FD}'), /^\p{RGI_Emoji}$/v.test('\u{1F468}‍\u{1F469}‍\u{1F467}'), /^\p{RGI_Emoji}$/v.test('\u{1F1EB}\u{1F1F7}'), /^\p{RGI_Emoji}$/v.test('1️⃣'), /^\p{RGI_Emoji}$/v.test('a'), /^\p{RGI_Emoji}$/v.test('\u{1F1EB}\u{1F1EB}')].join()
//// emoji greedy match
['\u{1F44D}\u{1F3FD}!'.match(/\p{RGI_Emoji}/v)[0].length, '\u{1F468}‍\u{1F469}‍\u{1F467}x'.match(/\p{RGI_Emoji}/v)[0].length, '\u{1F468}‍\u{1F469}x'.match(/\p{RGI_Emoji}+/v)[0].length].join()
//// emoji sequences by type
[/^\p{Emoji_Keycap_Sequence}$/v.test('#️⃣'), /^\p{Emoji_Keycap_Sequence}$/v.test('#'), /^\p{RGI_Emoji_Flag_Sequence}$/v.test('\u{1F1E9}\u{1F1EA}'), /^\p{RGI_Emoji_Modifier_Sequence}$/v.test('\u{1F44B}\u{1F3FB}'), /^\p{RGI_Emoji_Tag_Sequence}$/v.test('\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}'), /^\p{RGI_Emoji_ZWJ_Sequence}$/v.test('\u{1F469}‍\u{1F4BB}'), /^\p{Basic_Emoji}$/v.test('⌚'), /^\p{Basic_Emoji}$/v.test('©️')].join()
//// emoji in a class
[/^[\p{RGI_Emoji}a]+$/v.test('a\u{1F44D}\u{1F3FD}a'), /^[\p{RGI_Emoji}--\q{\u{1F44D}}]$/v.test('\u{1F44D}'), /^[\p{RGI_Emoji}--\q{\u{1F44D}}]$/v.test('\u{1F44D}\u{1F3FD}'), /^[\p{RGI_Emoji}&&\p{Emoji_Keycap_Sequence}]$/v.test('#️⃣'), /^[\p{RGI_Emoji}&&\p{Emoji_Keycap_Sequence}]$/v.test('\u{1F44D}')].join()
//// strings in a lookahead
[/a(?=[\q{bc|b}])/v.test('abc'), /a(?![\q{bc|b}])/v.test('ac'), /a(?=[\q{bc|d}]e)/v.test('abce'), /a(?=[\q{bc|d}]e)/v.test('abe')].join()
//// ignore case with sets
[/^[\p{Lu}--[A-Z]]$/iv.test('a'), /^[\p{Lu}--[A-Z]]$/iv.test('É'), /^[a-z&&[^k]]$/iv.test('K'), /^[a-z&&[^k]]$/iv.test('K'), /^[a-z&&[^k]]$/iv.test('j')].join()
//// ignore case and complements
[/^\P{Lu}$/iv.test('A'), /^\P{Lu}$/iv.test('a'), /^\P{Lu}$/iu.test('A'), /^[^\p{Lu}]$/iv.test('a'), /^[^\p{Lu}]$/iv.test('A'), /^[^\p{Lu}]$/iu.test('A'), /^\P{Ll}$/iv.test('a'), /^\P{Ll}$/iv.test('A'), /^\P{Ll}$/iu.test('a')].join()
//// ignore case with strings
[/^[\q{abc}]$/iv.test('ABC'), /^[\q{ABC|d}]$/iv.test('abc'), /^[\q{abc}--\q{ABC}]$/iv.test('abc'), /^[\q{abc|x}--\q{ABC}]$/iv.test('x'), /^[\q{K}]$/iv.test('k'), /^\p{RGI_Emoji}$/iv.test('\u{1F44D}')].join()
//// ignore case with the word and complement escapes
[/^\W$/iv.test('s'), /^\W$/iv.test('ſ'), /^\W$/iv.test('-'), /^[\W]$/iv.test('K'), /^[^\W]$/iv.test('K'), /^\w$/iv.test('K'), /^[\w--[a-z]]$/iv.test('a'), /^[\w--[a-z]]$/iv.test('A'), /^[\w--[a-z]]$/iv.test('5')].join()
//// the u flag still treats classes the old way
[/^[a-z&&[b]]+$/u.test('a&&[b]'), /^[[a]]$/u.test('[a]'), /[\q]/u.test('q') ].join()
//// u mode rejects what v mode allows
['[\\q{a}]', '[a--b]', '[[a]]'].map(function (p) { try { new RegExp(p, 'u'); return 'ok'; } catch (e) { return e.name; } }).join()
//// v mode outside classes
[/^\p{L}+$/v.test('abc'), /^\p{Script=Greek}+$/v.test('α'), /^\P{L}$/v.test('1'), /^\d\D\s\S\w\W$/v.test('1a 1a-'), /\u{1F600}/v.test('\u{1F600}'), /^.$/v.test('\u{1F600}'), /^.$/.test('\u{1F600}')].join()
//// lastIndex and matchAll step by code point
['\u{1F600}\u{1F600}'.match(/./gv).length, '\u{1F600}\u{1F600}'.match(/./g).length, [...'a\u{1F600}'.matchAll(/[^a]/gv)].length, '\u{1F600}'.replace(/(?:)/gv, '-')].join()
//// sticky and global with strings
[/[\q{ab|b}]/gvy.test('abb'), 'abbab'.replace(/[\q{ab|b}]/gv, '-'), 'abbab'.match(/[\q{ab|b}]/gv).join()].join('|')
//// named groups and backreferences with strings
['abab'.match(/(?<x>[\q{ab|a}])\k<x>/v)[0], /^(?<x>[\q{ab|a}])\k<x>$/v.test('abab'), /^(?<x>[\q{ab|a}])\k<x>$/v.test('abb')].join()
//// modifiers with the v flag
[/(?i:[a-z&&[^k]])/v.test('K'), /(?-i:[a-z])/iv.test('A'), /(?i:[^\p{Lu}])/v.test('a'), /(?i:[\q{ab}])/v.test('AB'), /(?-i:[\q{ab}])/iv.test('AB')].join()
//// deep nesting
var d = 50, a = '', b = ''; for (var i = 0; i < d; i++) { a += '['; b += ']'; } [new RegExp(a + 'x' + b, 'v').test('x'), new RegExp('[^' + a + 'x' + b + ']', 'v').test('y')].join()
//// too deep
var d = 5000, a = '', b = ''; for (var i = 0; i < d; i++) { a += '['; b += ']'; } try { new RegExp(a + 'x' + b, 'v'); 'ok' } catch (e) { e.name }
//// toString and source with the v flag
[String(/[\q{a}--b]/v), /[\q{a}--b]/v.source, /a/dgimsvy.flags].join()
//// Symbol.replace and split with the v flag
['a1b22c'.replace(/[\d--[2]]+/gv, '#'), 'a,b;c'.split(/[,;]/v).join('|'), 'abcd'.split(/[\q{bc|x}]/v).join('|')].join()
