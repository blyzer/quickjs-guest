//// escape basics
[RegExp.escape('abc'), RegExp.escape('a.b'), RegExp.escape(''), RegExp.escape('1a')].join('|')
//// escape first char digit and letter
[RegExp.escape('a'), RegExp.escape('Z9'), RegExp.escape('0'), RegExp.escape('_a'), RegExp.escape('-a')].join('|')
//// escape syntax chars
RegExp.escape('^$\\.*+?()[]{}|/')
//// escape control
RegExp.escape('\t\n\v\f\r')
//// escape punctuators
RegExp.escape(',-=<>#&!%:;@~\'`"')
//// escape space and unicode space
RegExp.escape(' \u00a0\u1680\u2000\u2028\u2029\u202f\u205f\u3000\ufeff')
//// escape non string
(function () { var r = []; var vs = [1, null, undefined, {}, ['a'], Symbol(), true]; for (var i = 0; i < vs.length; i++) { try { RegExp.escape(vs[i]); r.push('ok') } catch (e) { r.push(e.name) } } return r.join() })()
//// escape shape
[typeof RegExp.escape, RegExp.escape.length, RegExp.escape.name, Object.getOwnPropertyDescriptor(RegExp, 'escape').enumerable, Object.getOwnPropertyDescriptor(RegExp, 'escape').writable].join()
//// escape roundtrip
(function () { var s = 'a.b*c+d?e^f$g{h}i(j)k|l[m]n\\o/p -q,r'; return new RegExp(RegExp.escape(s)).test(s) + ':' + new RegExp('^' + RegExp.escape(s) + '$', 'u').test(s) })()
//// escape ordinary
RegExp.escape('hello world')
//// dup names alternation
(function () { var r = /(?<a>x)|(?<a>y)/; var m = r.exec('y'); return m.groups.a + ':' + Object.keys(m.groups).join() + ':' + m.length })()
//// dup names first branch
/(?<a>x)|(?<a>y)/.exec('x').groups.a
//// dup names no match undefined
(function () { var m = /(?:(?<a>x)|(?<a>y))z?/.exec('z'); return m })()
//// dup names optional unmatched
(function () { var m = /(?:(?<a>x)|(?<a>y))?z/.exec('z'); return typeof m.groups.a + ':' + Object.keys(m.groups) })()
//// dup names backreference
[/(?:(?<a>x)|(?<a>y))\k<a>/.test('xx'), /(?:(?<a>x)|(?<a>y))\k<a>/.test('yy'), /(?:(?<a>x)|(?<a>y))\k<a>/.test('xy'), /(?:(?<a>x)|(?<a>y))\k<a>/.test('yx')].join()
//// dup names backreference forward
[/\k<a>(?:(?<a>x)|(?<a>y))/.test('x'), /\k<a>(?:(?<a>x)|(?<a>y))/.test('y')].join()
//// dup names loop resets
(function () { var m = /(?:(?<a>x)|(?<a>y))+/.exec('xy'); return m.groups.a + ':' + m[1] + ':' + m[2] })()
//// dup names loop other order
(function () { var m = /(?:(?<a>x)|(?<a>y))+/.exec('yx'); return m.groups.a + ':' + m[1] + ':' + m[2] })()
//// dup names three
(function () { var r = /(?<n>a)|(?<n>b)|(?<n>c)/; return [r.exec('a').groups.n, r.exec('b').groups.n, r.exec('c').groups.n].join() })()
//// dup names with other names
(function () { var m = /(?<p>a)(?<q>b)|(?<q>c)(?<p>d)/.exec('cd'); return Object.keys(m.groups).join() + ':' + m.groups.p + m.groups.q })()
//// dup names replace
'xay'.replace(/(?<v>a)|(?<v>b)/, '[$<v>]')
//// dup names replace function
'xby'.replace(/(?<v>a)|(?<v>b)/, function () { return JSON.stringify(arguments[arguments.length - 1]) })
//// dup names indices
(function () { var m = /(?<a>x)|(?<a>y)/d.exec('zy'); return JSON.stringify(m.indices.groups.a) + ':' + Object.keys(m.indices.groups) })()
//// dup names same alternative is an error
(function () { try { new RegExp('(?<a>x)(?<a>y)'); return 'ok' } catch (e) { return e.name } })()
//// dup names nested same branch is an error
(function () { try { new RegExp('(?<a>x(?<a>y))|z'); return 'ok' } catch (e) { return e.name } })()
//// dup names nested group in other branch
(function () { try { new RegExp('(?:(?<a>x)(?<b>y))|(?:(?<a>z))'); return 'ok' } catch (e) { return e.name } })()
//// dup names error after alternation resumes
(function () { try { new RegExp('(?<a>x)|(?<a>y)(?<a>z)'); return 'ok' } catch (e) { return e.name } })()
//// dup names group in both of nested alternations
(function () { try { new RegExp('(?:(?<a>x)|y)|(?:(?<a>z)|w)'); return 'ok' } catch (e) { return e.name } })()
//// dup names same alt inside different outer alternatives
(function () { try { new RegExp('(?:(?<a>x)|(?<a>y))(?:(?<a>z)|(?<a>w))'); return 'ok' } catch (e) { return e.name } })()
//// dup names lookbehind
(function () { var m = /(?<=(?<a>x)|(?<a>y))z/.exec('yz'); return m.groups.a })()
//// dup names lookahead
(function () { var m = /(?=(?<a>x)|(?<a>y))./.exec('y'); return m.groups.a })()
//// dup names matchAll
(function () { var out = []; for (var m of 'xy'.matchAll(/(?<a>x)|(?<a>y)/g)) out.push(m.groups.a); return out.join() })()
//// dup names split captures
'axbyc'.split(/(?<a>x)|(?<a>y)/).join('|')
//// dup names case insensitive
/(?<a>x)|(?<a>y)\k<a>/i.exec('yY')[0]
//// dup names backward lookbehind reference
/(?<=(?:(?<a>x)|(?<a>y))\k<a>)z/.test('xxz') + ':' + /(?<=(?:(?<a>x)|(?<a>y))\k<a>)z/.test('yxz')
//// mod i and m and s combos
[/(?i:a)/.test('A'), /(?m:^a)/.test('b\na'), /(?s:a.b)/.test('a\nb'), /(?is:a.b)/.test('A\nB'), /(?ims:^a.b$)/.test('x\nA\nB\ny')].join()
//// mod removing
[/(?-i:a)/i.test('A'), /(?-m:^a)/m.test('b\na'), /(?-s:a.b)/s.test('a\nb'), /(?-ims:^a.b$)/ims.test('x\nA\nB\ny'), /(?-ims:a)/ims.test('a')].join()
//// mod add and remove
[/(?i-m:^a)/m.test('b\nA'), /(?m-i:^a)/i.test('b\nA'), /(?m-i:^a)/i.test('b\na'), /(?s-i:a.)/i.test('a\n'), /(?s-i:a.)/i.test('A\n')].join()
//// mod nesting
[/(?i:a(?-i:b))/.test('Ab'), /(?i:a(?-i:b))/.test('AB'), /(?i:a(?-i:b)c)/.test('AbC'), /(?-i:a(?i:b))/i.test('aB'), /(?-i:a(?i:b))/i.test('AB')].join()
//// mod with quantifier
[/(?i:a)+/.test('aAa'), /^(?i:a)+$/.test('aAaB'), /(?i:ab){2}/.exec('abAB')[0]].join()
//// mod capture inside
(function () { var m = /(?i:(a)(b))c/.exec('ABc'); return m[1] + m[2] + m.length })()
//// mod named group inside
/(?i:(?<n>a))/.exec('A').groups.n
//// mod class
[/(?i:[a-c])/.test('B'), /(?-i:[a-c])/i.test('B'), /(?i:[^a])/.test('A'), /(?-i:[^a])/i.test('A')].join()
//// mod backreference
[/(a)(?i:\1)/.test('aA'), /(a)\1/i.test('aA'), /(a)(?-i:\1)/i.test('aA'), /(?i:(a))\1/.test('Aa')].join()
//// mod word boundary unicode
[/(?i:\w)/u.test('\u017f'), /\w/iu.test('\u017f'), /(?-i:\w)/iu.test('\u017f'), /(?i:\b)/u.test('\u017f'), /(?i:\W)/u.test('\u017f')].join()
//// mod unicode ignore case
[/(?i:\u212a)/u.test('k'), /(?i:\u212a)/.test('k'), /(?i:\u017f)/u.test('s')].join()
//// mod lookaround
[/(?i:(?=a))A/.test('A'), /(?=(?i:a))A/.test('A'), /(?<=(?i:a))b/.test('Ab'), /(?<!(?i:a))b/.test('Ab')].join()
//// mod is a non capturing group
/(?i:a)/.exec('A').length
//// mod errors
(function () { var out = []; var ps = ['(?:a)', '(?i:a)', '(?i-m:a)', '(?-i:a)', '(?ii:a)', '(?i-i:a)', '(?-:a)', '(?i-:a)', '(?--i:a)', '(?x:a)', '(?i', '(?i:', '(?I:a)', '(?imsi:a)', '(?m-s-i:a)', '(?-ims:a)', '(?ims-:a)', '(?i m:a)', '(?s-s:a)']; for (var i = 0; i < ps.length; i++) { try { new RegExp(ps[i]); out.push('ok') } catch (e) { out.push(e.name) } } return out.join() })()
//// mod group not preceded by quantifier
(function () { var out = []; for (var p of ['(?i:a)*', '(?i:a)+?', '(?i:a){2}', '(?i:a)?']) { try { new RegExp(p); out.push('ok') } catch (e) { out.push(e.name) } } return out.join() })()
//// mod in unicode mode
[/(?i:a)/u.test('A'), /(?i:\u{1F600})/u.test('\u{1F600}'), /(?s:.)/u.test('\u{1F600}')].join()
//// mod with dot all alternation
[/(?s:a|.)b/.test('\nb'), /(?s:.)|(?:x)/.exec('\n') !== null].join()
//// mod new RegExp source
[new RegExp('(?i:a)b').test('Ab'), new RegExp('(?i:a)b').source, new RegExp('(?i:a)b', 'g').flags].join()
//// mod exec index and lastIndex
(function () { var r = /(?i:a)/g; r.lastIndex = 1; var m = r.exec('xAa'); return m.index + ':' + r.lastIndex })()
//// mod replace
'aAbB'.replace(/(?i:a)/g, 'x') + ':' + 'aAbB'.replace(/(?-i:a)/gi, 'x')
//// mod sticky global
(function () { var r = /(?i:a)/y; return [r.test('A'), r.lastIndex].join() })()
//// mod many nested
(function () { var p = '', i; for (i = 0; i < 40; i++) p += '(?' + (i % 2 ? '-' : '') + 'i:'; p += 'a'; for (i = 0; i < 40; i++) p += ')'; return new RegExp(p, 'i').test('A') + ':' + new RegExp(p, 'i').test('a') })()
//// modifier inside lookbehind with backreference
/(?<=(a)(?i:\1))b/.test('aAb') + ':' + /(?<=(a)(?i:\1))b/.test('aab')
//// modifier group quantified with captures
(function () { var m = /(?:(?i:(a))|(b))+/.exec('AbA'); return JSON.stringify([m[0], m[1], m[2]]) })()
//// dup names under quantifier min zero
(function () { var m = /(?:(?<a>x)|(?<a>y)){0,2}z/.exec('xyz'); return JSON.stringify([m[0], m.groups.a, m[1], m[2]]) })()
//// dup names lazy
(function () { var m = /(?:(?<a>x)|(?<a>y))+?z/.exec('xyz'); return m.groups.a + m[0] })()
//// dup names backreference in later alternative
(function () { var m = /(?:(?<a>x)|(?<a>y))|\k<a>/.exec('q'); return m === null ? 'null' : m[0] })()
//// dup names ignoreCase backref
/(?:(?<a>x)|(?<a>y))\k<a>/i.test('xX') + ':' + /(?:(?<a>x)|(?<a>y))\k<a>/i.test('yY')
//// dup names many
(function () { var p = [], i; for (i = 0; i < 30; i++) p.push('(?<n>' + String.fromCharCode(97 + i % 26) + ')'); var m = new RegExp(p.join('|')).exec('k'); return m.groups.n + ':' + m.length })()
//// dup names unicode named groups
(function () { var m = /(?<\u{61}>x)|(?<a>y)/u.exec('y'); return m.groups.a })()
//// dup names in replace with function groups arg
'ab'.replace(/(?<p>a)|(?<p>b)/g, function (m, a, b, off, str, g) { return '[' + g.p + ']' })
//// dup names symbol.match groups
'ab'.match(/(?<p>a)|(?<p>b)/).groups.p
//// dup names exec property order
(function () { var m = /(?<z>a)|(?<y>b)|(?<z>c)/.exec('c'); return Object.keys(m.groups).join() + ':' + m.groups.z + ':' + m.groups.y })()
//// modifiers dotall dot in class stays
/(?s:[.])/.test('\n') + ':' + /(?s:[.])/.test('.')
//// modifiers multiline eol
/(?m:a$)b/.test('a\nb') + ':' + /(?m:a$)\nb/.test('a\nb') + ':' + /a(?m:$)\nb/.test('a\nb')
//// modifiers ic fold unicode canon
/(?i:\u00df)/u.test('SS') + ':' + /(?i:[\u00e0-\u00ef])/.test('\u00c1')
//// escape big
RegExp.escape('x'.repeat(5000)).length + ':' + RegExp.escape('.'.repeat(5000)).length
//// escape call with this
RegExp.escape.call(undefined, 'a.') + RegExp.escape.call(1, '^')
//// escape is not a constructor
(function () { try { new RegExp.escape('a'); return 'ok' } catch (e) { return e.name } })()
//// escape non-string objects with toString
(function () { try { RegExp.escape({ toString: function () { return 'a' } }); return 'ok' } catch (e) { return e.name } })()
