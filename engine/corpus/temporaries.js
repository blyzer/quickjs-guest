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
