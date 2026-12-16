//// gc lone values and aliases
[/\p{Lu}/u.test('A'), /\p{Uppercase_Letter}/u.test('A'), /\p{Lu}/u.test('a'), /\p{L}/u.test('中'), /\p{Letter}/u.test('é'), /\p{Ll}/u.test('ß')].join()
//// gc equals form
[/\p{General_Category=Lu}/u.test('A'), /\p{gc=Lu}/u.test('A'), /\p{gc=Uppercase_Letter}/u.test('a'), /\p{General_Category=Decimal_Number}/u.test('٣'), /\p{gc=digit}/u.test('7')].join()
//// gc groups
[/\p{LC}/u.test('a'), /\p{Cased_Letter}/u.test('1'), /\p{M}/u.test('́'), /\p{Mark}/u.test('ः'), /\p{N}/u.test('Ⅷ'), /\p{P}/u.test('!'), /\p{S}/u.test('$'), /\p{Z}/u.test(' '), /\p{C}/u.test('\u0000')].join()
//// gc each leaf with a member
[/\p{Cc}/u.test('\n'), /\p{Cf}/u.test('​'), /\p{Co}/u.test(''), /\p{Cn}/u.test('͸'), /\p{Lm}/u.test('ʰ'), /\p{Lo}/u.test('א'), /\p{Lt}/u.test('ǅ'), /\p{Mc}/u.test('ः'), /\p{Me}/u.test('⃝'), /\p{Mn}/u.test('́'), /\p{Nl}/u.test('Ⅷ'), /\p{No}/u.test('²'), /\p{Pc}/u.test('_'), /\p{Pd}/u.test('-'), /\p{Pe}/u.test(')'), /\p{Pf}/u.test('»'), /\p{Pi}/u.test('«'), /\p{Po}/u.test('!'), /\p{Ps}/u.test('('), /\p{Sc}/u.test('$'), /\p{Sk}/u.test('^'), /\p{Sm}/u.test('+'), /\p{So}/u.test('©'), /\p{Zl}/u.test(' '), /\p{Zp}/u.test(' '), /\p{Zs}/u.test(' ')].join()
//// gc negated
[/\P{Lu}/u.test('A'), /\P{Lu}/u.test('a'), /[^\p{Lu}]/u.test('A'), /[^\p{Lu}]/u.test('a'), /\P{L}/u.test('1')].join()
//// scripts
[/\p{Script=Latin}/u.test('a'), /\p{sc=Latn}/u.test('a'), /\p{Script=Greek}/u.test('α'), /\p{sc=Grek}/u.test('a'), /\p{Script=Han}/u.test('中'), /\p{Script=Hiragana}/u.test('あ'), /\p{Script=Cyrillic}/u.test('я'), /\p{Script=Arabic}/u.test('ب'), /\p{Script=Hebrew}/u.test('א'), /\p{Script=Thai}/u.test('ก'), /\p{Script=Common}/u.test('1'), /\p{Script=Inherited}/u.test('́'), /\p{sc=Zinh}/u.test('́'), /\p{sc=Qaai}/u.test('́')].join()
//// script extensions
[/\p{scx=Greek}/u.test('͂'), /\p{sc=Greek}/u.test('͂'), /\p{Script_Extensions=Latin}/u.test('ͣ'), /\p{scx=Hira}/u.test('〱'), /\p{scx=Kana}/u.test('〱'), /\p{scx=Deva}/u.test('।'), /\p{sc=Deva}/u.test('।'), /\p{scx=Beng}/u.test('।')].join()
//// binary properties
[/\p{Alphabetic}/u.test('a'), /\p{Alpha}/u.test('1'), /\p{White_Space}/u.test(' '), /\p{space}/u.test('　'), /\p{ASCII}/u.test('a'), /\p{ASCII}/u.test('é'), /\p{Any}/u.test('\u{10ffff}'), /\p{Assigned}/u.test('͸'), /\p{Assigned}/u.test('a'), /\p{Hex_Digit}/u.test('f'), /\p{AHex}/u.test('F'), /\p{Lowercase}/u.test('a'), /\p{Upper}/u.test('A'), /\p{Math}/u.test('+'), /\p{Dash}/u.test('-'), /\p{Diacritic}/u.test('^')].join()
//// binary properties emoji
[/\p{Emoji}/u.test('😀'), /\p{Emoji}/u.test('1'), /\p{Emoji_Presentation}/u.test('😀'), /\p{Extended_Pictographic}/u.test('😀'), /\p{ExtPict}/u.test('a'), /\p{Emoji_Modifier}/u.test('\u{1F3FB}'), /\p{EBase}/u.test('👍'), /\p{EComp}/u.test('#'), /\p{Regional_Indicator}/u.test('\u{1F1E6}'), /\p{RI}/u.test('a')].join()
//// binary properties identifiers
[/\p{ID_Start}/u.test('a'), /\p{IDS}/u.test('1'), /\p{ID_Continue}/u.test('1'), /\p{IDC}/u.test('-'), /\p{XID_Start}/u.test('中'), /\p{XIDC}/u.test('_'), /\p{Pattern_Syntax}/u.test('!'), /\p{Pat_WS}/u.test('\n'), /\p{Ideographic}/u.test('中'), /\p{Unified_Ideograph}/u.test('中'), /\p{Radical}/u.test('⺀')].join()
//// binary properties case
[/\p{Cased}/u.test('a'), /\p{Case_Ignorable}/u.test("'"), /\p{CWL}/u.test('A'), /\p{CWU}/u.test('a'), /\p{CWT}/u.test('a'), /\p{CWCF}/u.test('A'), /\p{CWCM}/u.test('a'), /\p{CWKCF}/u.test('A'), /\p{Changes_When_Lowercased}/u.test('a')].join()
//// binary properties other
[/\p{Bidi_Control}/u.test('‎'), /\p{Bidi_Mirrored}/u.test('('), /\p{Join_Control}/u.test('‍'), /\p{Noncharacter_Code_Point}/u.test('￾'), /\p{Variation_Selector}/u.test('️'), /\p{Default_Ignorable_Code_Point}/u.test('­'), /\p{Grapheme_Base}/u.test('a'), /\p{Grapheme_Extend}/u.test('́'), /\p{Extender}/u.test('·'), /\p{Quotation_Mark}/u.test('"'), /\p{Sentence_Terminal}/u.test('.'), /\p{Terminal_Punctuation}/u.test(','), /\p{Soft_Dotted}/u.test('i'), /\p{Deprecated}/u.test('ŉ'), /\p{Logical_Order_Exception}/u.test('เ')].join()
//// property in classes
[/[\p{L}\d]+/u.exec('ab12!')[0], /[^\p{L}]+/u.exec('ab12!')[0], /[\p{Lu}\p{Nd}]/u.test('5'), /[\P{L}]/u.test('a'), /[\w\p{Greek}]/u.test('β')].join()
//// property with ignoreCase
[/\p{Lu}/iu.test('a'), /\p{Ll}/iu.test('A'), /[\p{Lu}]/iu.test('a'), /\P{Lu}/iu.test('A'), /\p{Script=Greek}/iu.test('Ω')].join()
//// property quantified and global
'aé1中!'.match(/\p{L}/gu).join('') + ':' + 'aé1中!'.replace(/\p{N}/u, '#') + ':' + 'a1'.split(/\p{N}/u).join('|')
//// property matches astral
[/\p{Script=Gothic}/u.test('\u{10330}'), /\p{L}/u.test('\u{1d400}'), /^\p{L}$/u.test('\u{1d400}'), /^\p{Emoji}$/u.test('\u{1f600}'), /^.$/u.test('\u{1f600}')].join()
//// property without u flag is literal
[/\p{L}/.test('p{L}'), /\p{L}/.test('a'), /\P{L}/.test('P{L}')].join()
//// invalid names
(function () { var out = []; var ps = ['\\p{lu}', '\\p{Lu', '\\p', '\\p{}', '\\p{=Lu}', '\\p{gc=}', '\\p{Script}', '\\p{Script=latin}', '\\p{Script=Foo}', '\\p{Foo}', '\\p{Block=Basic_Latin}', '\\p{InBasicLatin}', '\\p{IsLu}', '\\p{WSpace}', '\\p{Lu=Lu}', '\\p{ASCII=Yes}', '\\p{Any=True}', '\\p{ L}', '\\p{L }', '\\p{Line_Break=Alphabetic}', '\\p{Composition_Exclusion}', '\\p{Expands_On_NFC}', '\\p{Lowercase_Letter}', '\\p{Cn}', '\\p{Assigned}', '\\p{General_Category}', '\\p{gc}', '\\p{Script_Extensions=Latn}', '\\p{scx=latn}']; for (var i = 0; i < ps.length; i++) { try { new RegExp(ps[i], 'u'); out.push('ok') } catch (e) { out.push(e.name) } } return out.join() })()
//// capture group names use the identifier tables
(function () { var out = []; var ps = ['(?<a>x)', '(?<é>x)', '(?<中>x)', '(?<$>x)', '(?<_>x)', '(?<a1>x)', '(?<1a>x)', '(?<a-b>x)', '(?<\u{1d400}>x)', '(?<a‍>x)', '(?<‍a>x)', '(?<́a>x)', '(?<á>x)', '(?<℘>x)', '(?<℮>x)', '(?<゛>x)']; for (var i = 0; i < ps.length; i++) { try { new RegExp(ps[i], 'u'); out.push('ok') } catch (e) { out.push(e.name) } } return out.join() })()
//// capture group names without u flag
(function () { var out = []; var ps = ['(?<é>x)', '(?<𝐀>x)', '(?<\\u{1d400}>x)', '(?<\\ud835\\udc00>x)', '(?<℘>x)']; for (var i = 0; i < ps.length; i++) { try { new RegExp(ps[i]); out.push('ok') } catch (e) { out.push(e.name) } } return out.join() })()
//// case folding spot checks unicode
[/ß/iu.test('ẞ'), /ẞ/iu.test('ß'), /σ/iu.test('ς'), /Σ/iu.test('ς'), /K/iu.test('k'), /ſ/iu.test('S'), /İ/iu.test('i'), /ı/iu.test('I'), /ᲀ/iu.test('в'), /Ꙋ/iu.test('ᲈ'), /Ꭰ/iu.test('ꭰ'), /ᾈ/iu.test('ᾀ')].join()
//// case folding spot checks non unicode
[/ß/i.test('ẞ'), /σ/i.test('ς'), /K/i.test('k'), /ſ/i.test('S'), /ı/i.test('I'), /ᾈ/i.test('ᾀ'), /å/i.test('Å'), /ǅ/i.test('Ǆ'), /ǅ/i.test('ǆ'), /ͅ/i.test('ι'), /ι/i.test('Ι')].join()
//// case folding classes
[/[à-ï]/i.test('Á'), /[a-z]/i.test('K'), /[a-z]/iu.test('K'), /[а-я]/i.test('Ж'), /[^а-я]/i.test('Ж'), /[α-ω]/iu.test('Σ')].join()
//// upper special
['ß','ŉ','ǰ','ΐ','ﬃ','ᾳ','ΐ','İ','ı','aßb'].map(function (s) { return s.toUpperCase(); }).join('|')
//// lower special
['İ','Σ','ΑΣ','ΑΣΑ','Α.Σ','Σ.','ΑΣ.Β','Ω','K'].map(function (s) { return s.toLowerCase(); }).join('|')
//// sigma with case ignorable and marks
['ΆΣ','Α­Σ','Α­Σ­Β','ΑΣ­','𐐀Σ','Σ𐐀'].map(function (s) { return s.toLowerCase(); }).join('|')
//// lone surrogates
['\ud800a','a\udc00B','\ud800Σ'].map(function (s) { return s.toLowerCase().length + ':' + s.toUpperCase().length; }).join('|')
//// astral
['𐐨𐐀','𞤢','𐓘'].map(function (s) { return s.toUpperCase() + s.toLowerCase(); }).join('|')
//// property escapes under ignoreCase
['a','A','ǅ','ß','K','k','ſ','İ'].map(function (s) { return [/\p{Lu}/iu.test(s), /\P{Lu}/iu.test(s), /[^\p{Lu}]/iu.test(s), /\p{Ll}/iu.test(s), /\P{Ll}/iu.test(s), /[\P{Ll}]/iu.test(s), /\p{Lt}/iu.test(s)].join(''); }).join('|')
//// negated property inside classes
[/[\P{L}]/u.test('a'), /[^\P{L}]/u.test('a'), /[\p{L}\d]/u.test('5'), /[^\p{L}\d]/u.test('5'), /^\p{Any}$/u.test('\u{10ffff}'), /^\P{Any}$/u.test('a')].join()
//// aliases and values
['\\p{L}','\\p{Letter}','\\p{gc=Lu}','\\p{General_Category=Uppercase_Letter}','\\p{sc=Grek}','\\p{Script=Greek}','\\p{scx=Grek}','\\p{Script_Extensions=Greek}','\\p{Alpha}','\\p{Alphabetic}','\\p{ID_Start}','\\p{IDS}','\\p{Emoji}','\\p{RI}','\\p{Cased_Letter}','\\p{LC}'].map(function (p) { try { return new RegExp('^' + p + '+$', 'u').test('Αβγ'); } catch (e) { return e.name; } }).join()
//// no u flag: \p is an identity escape
[/\p{L}/.test('p{L}'), /\p{L}/.test('a'), /[\p]/.test('p')].join()
//// in a lookbehind and with quantifiers
'x1y22z'.replace(/(?<=\p{L})\p{Nd}+/gu, '#') + '|' + 'ab𐐀c'.match(/\p{Lu}/u).index + '|' + /^\p{Lu}$/u.test('𐐀') + '|' + /^\p{Lu}$/.test('𐐀')
//// ID continue edges in the lexer
var \u{1d4d0} = 1; var a‍ = 2; var ℘ = 3; var x· = 4; var ꙮ = 5; \u{1d4d0} + a‍ + ℘ + x· + ꙮ
//// whitespace edges 2
(function () { var out = []; for (var cp of [0x1680, 0x2000, 0x200a, 0x202f, 0x205f, 0x3000, 0xfeff, 0x180e, 0x200b, 0x85]) { try { out.push(Function('return 1' + String.fromCodePoint(cp) + '+1')()); } catch (e) { out.push(e.name); } } return out.join(); })()
