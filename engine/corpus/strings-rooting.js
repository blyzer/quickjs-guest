// A collection inside a conversion or a callback, while a built-in still holds what it made before.
// Each program makes enough garbage to collect; every value on the right is new, so nothing else keeps it.
//// concat: each later argument collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
"a".concat({toString(){return "x"+1}}, {toString(){gc();return "x"+2}}, {toString(){gc();return "x"+3}})
//// normalize: the form collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
({toString(){return "ab"+1}}, String.prototype.normalize.call({toString(){return "ab"+1}}, {toString(){gc();return "NF"+"C"}}))
//// padEnd: the length collects and nothing is added
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.padEnd.call({toString(){return "ab"+1}}, {valueOf(){gc();return 1}})
//// padStart: an empty filler that collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.padStart.call({toString(){return "ab"+1}}, 9, {toString(){gc();return ""}})
//// repeat: a count of one that collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.repeat.call({toString(){return "ab"+1}}, {valueOf(){gc();return 1}})
//// replace: the pattern collects and does not occur
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.replace.call({toString(){return "ab"+1}}, {toString(){gc();return "z"}}, "q")
//// replaceAll: the replacement collects and nothing occurs
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.replaceAll.call({toString(){return "ab"+1}}, "z", {toString(){gc();return "z"}})
//// replaceAll: the replacer collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.replaceAll.call({toString(){return "ab"+"ab"}}, "a", function(m,p,s){s=null;gc();return arguments.length+m})+String.prototype.replaceAll.call({toString(){return "ab"+"ab"}}, "a", function(m,p,s){gc();return s})
//// replaceAll: the replacer drops the text it was given and collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.replaceAll.call({toString(){return "ab"+"ab"}}, "a", function(m,p,s){var l=s.length+s;s=null;gc();return l})
//// matchPat: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
"xa1".match({toString(){gc();return "a"+1}, [Symbol.match]: undefined}).index
//// matchAll: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
Array.from("xa1a1".matchAll({toString(){gc();return "a"+1}, [Symbol.matchAll]: undefined})).length
//// search: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.search.call({toString(){return "xa"+1}}, {toString(){gc();return "a"+1}, [Symbol.search]: undefined})
//// RegExp: the flags collect after the pattern was converted
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var r=new RegExp({toString(){return "a"+1}, [Symbol.match]: undefined}, {toString(){gc();return "g"+"i"}}); r.source+r.flags
//// split: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.split.call({toString(){return "a,b"+1}}, {toString(){gc();return ","}, [Symbol.split]: undefined}, {valueOf(){gc();return 5}}).join("|")
//// filter: the callback drops the element and collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[0]; Object.defineProperty(a,0,{get(){return {n:5}}}); a.filter(function(x){x=null;gc();return true})[0].n
//// find: the callback drops the element and collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[0]; Object.defineProperty(a,0,{get(){return {n:5}}}); a.find(function(x){x=null;gc();return true}).n
//// findLast: the callback empties the array and collects
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[{n:5}]; a.findLast(function(x){a[0]=null;x=null;gc();return true}).n
//// Array.from: the constructor collects after a getter made the iterator method
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
function C(){gc();} var o={get [Symbol.iterator](){return function(){return [1,2][Symbol.iterator]()}}}; Array.from.call(C,o).length
//// fromMap: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var o={length:2,get 0(){return "q"+1},1:"b"}; Array.from(o,function(x){gc();return x+1}).join()
//// flatMap: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
[1,2].flatMap(function(x){gc();return ["v"+x,["w"+x]]}).length
//// join: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[1,{toString(){gc();return "m"+1}},{toString(){gc();return "m"+2}}]; a.join({toString(){return "-"+"-"}})
//// reduce: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
[1,2,3].reduce(function(p,c){gc();return p+"r"+c},"s"+1)
//// sortKeys: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
[{toString(){gc();return "b"+1}},{toString(){gc();return "a"+1}},{toString(){gc();return "a"+0}}].sort().map(String).join()
//// sortCmp: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[{n:3},{n:1},{n:2}]; a.sort(function(x,y){a[0]=a[1]=a[2]=null;var r=x.n-y.n;x=y=null;gc();return {valueOf(){gc();return r}}}).map(function(o){return o.n}).join()
//// toSorted: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[{n:3},{n:1},{n:2}]; a.toSorted(function(x,y){a.length=0;var r=x.n-y.n;x=y=null;gc();return r}).map(function(o){return o.n}).join()
//// indexOf: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.indexOf.call({toString(){return "abc"+1}}, {toString(){gc();return "c"+1}}, {valueOf(){gc();return 1}})
//// lastIndexOf: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.lastIndexOf.call({toString(){return "abc"+1}}, {toString(){gc();return "c"+1}}, {valueOf(){gc();return 9}})
//// at: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.at.call({toString(){return "abc"+1}}, {valueOf(){gc();return -1}})+String.prototype.charCodeAt.call({toString(){return "abc"+1}}, {valueOf(){gc();return 1}})
//// slice: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.slice.call({toString(){return "abc"+1}}, {valueOf(){gc();return 1}}, {valueOf(){gc();return 3}})+String.prototype.substr.call({toString(){return "abc"+1}}, {valueOf(){gc();return 1}}, {valueOf(){gc();return 3}})
//// localeCompare: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.localeCompare.call({toString(){return "abc"+1}}, {toString(){gc();return "abc"+2}})
//// startsWith: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.startsWith.call({toString(){return "abc"+1}}, {toString(){gc();return "bc"+1}, [Symbol.match]: undefined}, {valueOf(){gc();return 1}})
//// anchor: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.prototype.anchor.call({toString(){return "abc"+1}}, {toString(){gc();return "n\""+1}})
//// raw: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
String.raw({get raw(){return {length:3,get 0(){gc();return "a"+1},get 1(){gc();return "b"+1},get 2(){gc();return "c"+1}}}}, {toString(){gc();return "-"+1}}, {toString(){gc();return "-"+2}})
//// template: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var o={toString(){gc();return "x"+1}}; `${"p"+1}${o}${o}q`
//// toLocaleString: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
[{toLocaleString(){gc();return "a"+1}},{toLocaleString(){gc();return "b"+1}}].toLocaleString()
//// splice: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[1,2,3]; a.splice({valueOf(){gc();return 1}},{valueOf(){gc();return 1}},"n"+1,"n"+2); a.join()
//// concatArr: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var a=[1]; Object.defineProperty(a,0,{get(){return {n:5}}}); [0].concat(a,{get [Symbol.isConcatSpreadable](){gc();return false}},"t"+1).length
//// key: collections in the conversions
function gc(){for(var i=0;i<30000;i++)({a:i,b:i});}
var o={x1:1},k={toString(){return "x"+1}}; var v={get y1(){gc();return 2}}; v["y"+1]; gc(); o[k]+v["y"+1]+o["x"+1]
