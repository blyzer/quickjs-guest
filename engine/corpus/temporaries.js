//// proxy for-of
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};var n=0;for(var x of new Proxy([1,2,3],h))n+=x;n
//// proxy spread
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};[...new Proxy([1,2,3],h)].join()
//// proxy spread arguments
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};Math.max(...new Proxy([1,2,3],h))
//// proxy destructured
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};var [a,b]=new Proxy([1,2,3],h);a+b
//// proxy object destructured
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};var {a,...r}=new Proxy({a:1,b:2},h);a+r.b
//// proxy yield star
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};function*g(){yield*new Proxy([1,2,3],h)};[...g()].join()
//// proxy as key: read, write, change, delete
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};var p=()=>new Proxy({toString(){return 'k'}},h);var o={k:5};var r=[o[p()],o[p()]=6,o[p()]++,o.k,delete o[p()],o.k];r.join()
//// proxy as computed names
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};var p=()=>new Proxy({toString(){return 'k'}},h);var o={[p()]:1};var q={get [p()](){return 2}};class C{static [p()]=3};[o.k,q.k,C.k].join()
//// proxy in a template, a length, arithmetic
var h={get(t,k){for(var i=0;i<6000;i++)({i});return t[k]}};var p=()=>new Proxy({toString(){return '2'}},h);var a=[1,2,3];a.length=p();[`${p()}`,a.length,p()*3,p()+'x',p()<3,-p()].join()
//// a bound getter does not keep its receiver
var burn=()=>{for(var i=0;i<6000;i++)({i})};var mk=()=>Object.defineProperty({valueOf(){return 7}},'toString',{get:(function(){burn();return undefined}).bind(null)});var o={7:'ok'};[o[mk()],`${mk()}`,mk()+1].join()
//// a bound conversion method does not keep its receiver
var burn=()=>{for(var i=0;i<6000;i++)({i})};var mk=()=>({toString:(function(){burn();return {}}).bind(null),valueOf(){return 7}});var o={7:'ok'};[o[mk()],`${mk()}`].join()
//// a bound getter for the iterator method
var burn=()=>{for(var i=0;i<6000;i++)({i})};var mk=()=>Object.defineProperty([1,2],Symbol.iterator,{get:(function(){burn();return Array.prototype.values}).bind(null)});var n=0;for(var x of mk())n+=x;n+[...mk()].length
//// a bound next getter
var burn=()=>{for(var i=0;i<6000;i++)({i})};var mk=()=>({[Symbol.iterator]:(function(){burn();var k=0;return Object.defineProperty({},'next',{get:(function(){burn();return ()=>({done:k++>2,value:k})}).bind(null)})}).bind(null)});var n=0;for(var x of mk())n+=x;n
//// a receiver whose prototype is a proxy
var h={get(t,k,r){for(var i=0;i<6000;i++)({i});return t[k]},set(t,k,v,r){for(var i=0;i<6000;i++)({i});return Reflect.set(t,k,v,r)}};var mk=()=>Object.create(new Proxy({toString(){return 'k'}},h));var o={k:5};(mk().z=3);[o[mk()],mk()+'',mk().q=4].join()
//// a handler whose traps come from a bound getter
var burn=()=>{for(var i=0;i<6000;i++)({i})};var H=()=>Object.defineProperties({},{get:{get:(function(){burn()}).bind(null)},set:{get:(function(){burn()}).bind(null)},ownKeys:{get:(function(){burn()}).bind(null)}});var q=Object.assign({},new Proxy({a:1,get b(){burn();return 2}},H()));(new Proxy({},H())).x={y:1};q.a+q.b
//// instanceof, in, typeof on temporaries
var h={get(t,k){for(var i=0;i<6000;i++)({i});return Reflect.get(t,k)},has(t,k){for(var i=0;i<6000;i++)({i});return k in t},getPrototypeOf(t){for(var i=0;i<6000;i++)({i});return Array.prototype}};[({}) instanceof new Proxy(Object,h),'a' in new Proxy({a:1},h),new Proxy({},h) instanceof Array].join()
//// a proxy called with a temporary `this`
var burn=()=>{for(var i=0;i<6000;i++)({i})};var f=new Proxy(function(){return {}},Object.defineProperty({},'apply',{get(){burn()}}));var mk=()=>({toString:f,valueOf(){return 7}});var o={7:'ok'};[o[mk()],`${mk()}`].join()
//// bound functions of bound functions and of built-ins
var burn=()=>{for(var i=0;i<6000;i++)({i})};var f=(function(){burn();return {}}).bind(1).bind(2).bind(3);var g=Reflect.apply.bind(null,()=>{burn();return {}},null,[]);var mk=t=>({toString:t,valueOf(){return 7}});var o={7:'ok'};[o[mk(f)],o[mk(g)],`${mk(f)}`,mk(g)+''].join()
//// a length written to an array nothing else holds
var burn=()=>{for(var i=0;i<6000;i++)({i})};([1,2,3]).length={valueOf(){burn();return 1}};var a=[1,2,3];(function(){'use strict';a['length']={valueOf:(function(){burn();return 2}).bind(0)}})();var r=Reflect.set([1,2],'length',{valueOf(){burn();return 1}});[a.length,r,Reflect.defineProperty([1,2],'length',{value:{valueOf(){burn();return 1}}})].join()
//// a length written to an array nothing else holds, short
var burn=()=>{for(var i=0;i<9;i++)({i})};([1,2,3]).length={valueOf(){burn();return 1}};var a=[1,2,3];(function(){'use strict';a['length']={valueOf:(function(){burn();return 2}).bind(0)}})();var r=Reflect.set([1,2],'length',{valueOf(){burn();return 1}});[a.length,r,Reflect.defineProperty([1,2],'length',{value:{valueOf(){burn();return 1}}})].join()
//// generator methods through bound functions
var burn=()=>{for(var i=0;i<6000;i++)({i})};var G=function*(){burn();yield 1};var mk=m=>({toString:G()[m].bind(G()),valueOf(){return 7}});var deep=()=>({toString:G().next.bind(G()).bind(1).bind(2),valueOf(){return 7}});var o={7:'ok'};var t=()=>({toString:G().throw.bind(G(),1),valueOf(){return 7}});var e;try{`${t()}`}catch(x){e=x}[`${mk('next')}`,`${mk('return')}`,`${deep()}`,o[mk('next')],mk('next')+1,o[mk('return')]='w',o[deep()]++,o[7],delete o[mk('next')],e].join()
//// generator methods through bound functions, short
var burn=()=>{for(var i=0;i<9;i++)({i})};var G=function*(){burn();yield 1};var mk=m=>({toString:G()[m].bind(G()),valueOf(){return 7}});var deep=()=>({toString:G().next.bind(G()).bind(1).bind(2),valueOf(){return 7}});var o={7:'ok'};var t=()=>({toString:G().throw.bind(G(),1),valueOf(){return 7}});var e;try{`${t()}`}catch(x){e=x}[`${mk('next')}`,`${mk('return')}`,`${deep()}`,o[mk('next')],mk('next')+1,o[mk('return')]='w',o[deep()]++,o[7],delete o[mk('next')],e].join()
//// a prototype from a new target and a typed array's source
var burn=()=>{for(var i=0;i<6000;i++)({i})};var mk=()=>Object.defineProperty(function(){}.bind(),'prototype',{get(){return {z:'proto'}}});[Reflect.construct(Uint8Array,[{*[Symbol.iterator](){burn();yield 1}}],mk()).z,Reflect.construct(Uint8Array,[{get length(){burn();return 2},get 0(){burn();return 3}}],mk()).z,Reflect.construct(Uint8Array,[new ArrayBuffer(8),{valueOf(){burn();return 2}},{valueOf(){burn();return 2}}],mk()).z,Reflect.construct(Uint8Array,[{get [Symbol.iterator](){burn()},length:1}],mk()).z].join()
//// a prototype from a new target and a typed array's source, short
var burn=()=>{for(var i=0;i<9;i++)({i})};var mk=()=>Object.defineProperty(function(){}.bind(),'prototype',{get(){return {z:'proto'}}});[Reflect.construct(Uint8Array,[{*[Symbol.iterator](){burn();yield 1}}],mk()).z,Reflect.construct(Uint8Array,[{get length(){burn();return 2},get 0(){burn();return 3}}],mk()).z,Reflect.construct(Uint8Array,[new ArrayBuffer(8),{valueOf(){burn();return 2}},{valueOf(){burn();return 2}}],mk()).z,Reflect.construct(Uint8Array,[{get [Symbol.iterator](){burn()},length:1}],mk()).z].join()
//// a field of an object that a proxy stands for
var burn=()=>{for(var i=0;i<9;i++)({i})};class A{constructor(){return new Proxy(this,{get defineProperty(){burn();return undefined}})}}class B extends A{f={x:1}}new B().f.x
//// descriptors that a proxy takes part in
var burn=()=>{for(var i=0;i<9;i++)({i})};JSON.stringify(Object.getOwnPropertyDescriptors(Object.defineProperties({},{get a(){return Object.setPrototypeOf({},new Proxy({},{has(){burn();return false}}))}})))
//// a proxy that takes a prototype, a descriptor and a new target
var burn=()=>{for(var i=0;i<9;i++)({i})};var h=()=>Object.defineProperties({},Object.fromEntries(['setPrototypeOf','defineProperty','construct','set','getOwnPropertyDescriptor'].map(k=>[k,{get(){burn()}}])));var p=new Proxy({},h());Object.setPrototypeOf(p,{q:1});Object.defineProperty(p,'d',{value:{v:2}});p.s={w:3};[p.q,p.d.v,p.s.w,new (new Proxy(function(a){this.a=a},h()))({b:4}).a.b].join()
//// replacers' results
var burn=()=>{for(var i=0;i<9;i++)({i})};var f=()=>{burn();return {toString(){burn();return 'xy'.repeat(2)}}};['abab'.replace(/b/g,f),'abab'.replaceAll('b',f),String.raw({raw:{length:3,get 0(){burn();return f()},get 1(){return f()},2:'e'}},f(),f()),RegExp.prototype[Symbol.replace].call({flags:'',lastIndex:0,exec(){return {length:1,get 0(){return f()},index:1,get groups(){burn();return {get x(){return f()}}}}}},'abcdefg','<$<x>$<x>$&>')].join()
//// what a serialiser is given
var burn=()=>{for(var i=0;i<9;i++)({i})};JSON.stringify({get a(){return {toJSON(){burn();return 'z'.repeat(5)}}},get b(){burn();return [{get c(){burn();return 'y'+1}}]}},(k,v)=>{burn();return typeof v=='string'?v+'!':v},' ')
//// names that are made one after another
var burn=()=>{for(var i=0;i<9;i++)({i});return 1};var {['a'+burn()]:x,['b'+burn()]:y,['c'+burn()]:z,...r}={a1:[1],b1:[2],c1:[3],d1:[4]};JSON.stringify([x,y,z,r])
//// named groups and their places
var m=/(?<ab>x)(?<cd>y)?(?<ef>z)?/d.exec('ax'+'y');[m.groups.ab,m.groups.cd,m.groups.ef,m.indices.groups.cd,m.input,'ab'.replace(/(?<k>b)/,'[$<k>]')].join()
//// a text stored in a typed array nothing else holds
var burn=()=>{for(var i=0;i<9;i++)({i});return 1};var v=(new Float64Array(2)[''+burn()]='4'+'2'),w=(new Uint8Array(3)[burn()]='3'+burn());[v,w].join()
//// a long name that a proxy is asked for
var p=new Proxy({},{get(t,k){for(var i=0;i<9;i++)({i});return [k.length,[t]]},has(t,k){return k.length==301}});[p['q'.repeat(300)+1][0],('q'.repeat(300)+1) in p].join()
//// places that an array-like does not have
var o={length:50000,2:'x',49999:'y'};[Array.prototype.shift.call(o),o.length,o[1],o[49998],Array.prototype.splice.call(o,0,2)[1],o[49996],Object.keys(o).join()].join()
//// a joined iterator of temporaries
var burn=()=>{for(var i=0;i<9;i++)({i});return 1};[(function*(){yield 'x'+burn();yield {toString(){return 'y'+burn()}};yield null;yield 7})().join({toString(){return '-'+burn()}})].join()
//// the wrapper of a rope is kept while its properties are listed
function R() { let s = 'x'.repeat(40); for (let i = 0; i < 30; i++) s += 'b'.repeat(40) + i; return s } [Object.values(R()).length, Object.entries(R()).length, Object.keys(Object.getOwnPropertyDescriptors(R())).length, Object.keys(R()).length, Object.getOwnPropertyNames(R()).length, Object.assign({}, R())[41], Object.getOwnPropertyDescriptor(R(), 5).value, Reflect.ownKeys(Object(R())).length].join()
//// copies of arrays ask for room with everything they use kept
var A = Array.from({ length: 300 }, (_, i) => ({ i })); var f = function (a, ...r) { return arguments.length + r.length }; [A.toReversed()[0].i, A.with(1, 7)[299].i, A.toSpliced(1, 2, { i: 9 }, { i: 8 }, { i: 7 })[3].i, A.slice(1)[0].i, A.concat([{ i: 3 }], A)[599].i, [A, [A]].flat(2)[599].i, A.splice(290, 5, ...A.slice(0, 9)).length, A.unshift(...A.slice(0, 40)), f.apply(null, A), Reflect.apply(f, null, A), Reflect.construct(function () { this.n = arguments.length }, A).n, new Array(300).fill({ i: 2 })[299].i, new Array(...A)[3].i].join()
//// JSON.stringify with a rope for a gap
var g = ''; for (var i = 0; i < 60; i++) g += '-' + i; JSON.stringify([1, { a: [2] }], null, g)
//// the value of an element write that a String object on the chain refuses
var S = () => Object('abcdefghijklmnopqrst' + ('uvwxyzABCDEFGHIJKLMN' + 0)), o = Object.create(S()); [(o[3] = { a: 1 }).a, (o['3'] = { a: 2 }).a, (S()[3] = { a: 3 }).a, o[3] = 'q' + 1, (o[{ toString: () => '4' }] = [5])[0], Object.setPrototypeOf([], S())[2] = 'r' + 2].join()
//// splice and unshift of more elements than an array may skip
var A = Array.from({ length: 5000 }, (_, i) => i), q = [7, , 9]; q.unshift(...A); var r = [q.length, q[4999], q[5000], 5001 in q, q[5002]]; q = [7, , 9, 10]; q.splice(1, 1, ...A); r.concat(q.length, q[1], q[5000], q[5001], q[5002], Object.keys(q).length, q.indexOf(9)).join()
//// a template object of many pieces
var t = x => [x.length, x.raw.length, Object.isFrozen(x), Object.isFrozen(x.raw), x[299], x.raw[300]].join(); eval('t`' + 'a${0}'.repeat(300) + '`')
//// a symbol finds its prototype after Symbol is gone
const it = Symbol.iterator, d = Symbol('d'); delete globalThis.Symbol; for (let i = 0; i < 300; i++) new Array(4000).fill(i); [it.toString(), d.description, d.nothing].join()
//// a symbol finds its prototype after Symbol was replaced
var s = Symbol.iterator; Symbol = 0; for (var i = 0; i < 300; i++) new Array(4000).fill(i); s.description
