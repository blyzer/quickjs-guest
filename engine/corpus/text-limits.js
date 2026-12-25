// Results of the text built-ins and of sorting on the paths that count and charge for their work: replacement
// templates, texts that change nothing, sorts with undefined values, the symbol registry.
//// template: every form with a string pattern
["$$","$&","$`","$'","$1","$01","$0","$00","$<n>","$<","$","$x","a$","$$$","$&$&","$'$`","","é$&\u4e00"].map(t=>["xaby".replace("ab",t),"xaby".replaceAll("ab",()=>t).length,"abxab".replaceAll("ab",t)].join("|")).join("\n")
//// template: at the start and the end of the text
["ab".replace("a","[$`][$']"),"ab".replace("b","[$`][$']"),"ab".replace("","[$`][$']"),"ab".replaceAll("","[$`$']"),"".replace("","$&$`$'x"),"".replaceAll("","$$")].join()
//// template: groups by number
["$1","$2","$3","$0","$00","$01","$02","$03","$10","$11","$1$2","$1a","$001","$"].map(t=>"xaby".replace(/(a)(b)/,t)+" "+"xaby".replace(/(a)(c)?/,t)+" "+"xaby".replace(/a/,t)).join("\n")
//// template: two digits
var r=/(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)/;["$1","$9","$10","$11","$12","$011","$100","$110","$99"].map(t=>"abcdefghijklm".replace(r,t)).join()
//// template: named groups
["$<n>","$<n","$<","$<>","$<m>","$<n>$<","$<$<n>","$<n>>","a$<n>b$<m>c","$<x","$<x$1$&","$<$<$<"].map(t=>["xay".replace(/(?<n>a)(?<m>b)?/,t),"xay".replace(/(a)/,t)].join("|")).join("\n")
//// template: many openings of a name that is never closed
"xay".replace(/(?<n>a)/,"$<".repeat(5000)+"$1").length
//// template: a long template and a long text
var s="ab".repeat(400),t="[$&$1$`]";[s.replace(/(b)/g,"$1$&").length,s.replaceAll("b","$&$&").length,s.replace("b",t.repeat(50)).length,s.replace(/a(b)/,t.repeat(50)).length].join()
//// replace: matches that go back add nothing
var n=0,log=[];var r={flags:"g",lastIndex:0,exec(){return [{0:"b",index:2,length:1},{0:"a",index:1,length:2,1:"q",get groups(){log.push("g");return {get k(){log.push("k");return 1}}}},{0:"d",index:4,length:1},null][n++]}};[RegExp.prototype[Symbol.replace].call(r,"abbdde","<$&$`$<k>>"),log.join()].join("|")
//// replace: the same with a function
var n=0,log=[];var r={flags:"g",lastIndex:0,exec(){return [{0:"b",index:2,length:1},{0:"a",index:1,length:2,1:"q"},{0:"d",index:4,length:1},null][n++]}};[RegExp.prototype[Symbol.replace].call(r,"abbdde",(...a)=>{log.push(a.join("-"));return "X"+a.length}),log.join()].join("|")
//// replace: a match longer than the text
RegExp.prototype[Symbol.replace].call({flags:"",exec(){return {0:"longer than it",index:2,length:1}}},"abc","[$'$&]")
//// replace: groups of every type
RegExp.prototype[Symbol.replace].call({flags:"",exec(){return {0:"a",index:0,length:5,1:1,2:null,3:undefined,4:true}}},"abc","$1$2$3$4$5")
//// replace: nested in its own replacer
var d=0;function f(m){return d++<6?"ab".repeat(20).replaceAll("a",f).length+m:m}["abcab".replaceAll("a",f),d,"abcab".replace(/a/g,f)].join()
//// replace: the function throws in the middle
var out=[];for(let i=0;i<3;i++)try{"aXaXa".repeat(10).replaceAll("X",()=>{if(out.length%2==0)throw new Error("stop"+i);return "y"})}catch(e){out.push(e.message)}out.push("a-b".replace("-","+"));out.join()
//// raw: pieces that throw and nested calls
var o={raw:{length:3,0:"a",get 1(){return String.raw({raw:["x","y"]},1)},2:"c"}};var p={raw:{length:3,0:"a",get 1(){throw new Error("one")}}};var e;try{String.raw(p)}catch(x){e=x.message}[String.raw(o,"<",">"),e,String.raw({raw:"abc"},1,2,3)].join()
//// match: results of an exec of the user
var n=0;var r={flags:"g",exec(){return n++<4?{0:n}:null}};var m=RegExp.prototype[Symbol.match].call(r,"a");[JSON.stringify(m),Array.isArray(m),m.length,Object.keys(m).join(),Object.getPrototypeOf(m)===Array.prototype].join()
//// match: an array that can grow
var m="a1b2".match(/\d/g);m.push("x");m.length=2;m[5]=1;[JSON.stringify(m),m.length,"abc".match(/\d/g)].join()
//// split: by a regexp, with groups and limits
[["a1b2c",/\d/],["a1b2c",/(\d)/],["a1b2c",/(\d)/,2],["a1b2c",/(\d)/,3],["",/a/],["",/(?:)/],["abc",/(?:)/],["abc",/(?:)/,2],["abc",/(x)?/],["aXbxc",/x/i],["ab",/$/]].map(a=>JSON.stringify(a[0].split(a[1],a[2]))).join("\n")
//// split: flags as the constructor sees them
var log=[];class R extends RegExp{constructor(p,f){super(p,f);log.push(String(f))}};"a-b".split(new R("-","i"));"a-b".split(new R("-","y"));"a-b".split(new R("-"));[..."a-b".matchAll(new R("-","gu"))];log.join()
//// split: an array that can grow
var a="a,b".split(/,/);a.push("c");[a.join("+"),a.length,"a,b,,c".split(",").length,"a,b,,c".split(",",2).join("+"),"a\u4e00b".split("").length,"ab".split(undefined).length].join()
//// flags: odd values
[()=>RegExp.prototype[Symbol.match].call({flags:"xgx".repeat(50),exec(){return null}},"a"),()=>"a".replaceAll({flags:"xyz",[Symbol.match]:1},""),()=>"a".replaceAll({flags:"ag",[Symbol.match]:1,[Symbol.replace](){return "r"}},""),()=>"a".matchAll({flags:undefined,[Symbol.match]:1})].map(f=>{try{return String(f())}catch(e){return e.name}}).join()
//// case: what changes and what does not
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");["abc","ABC","aBc1","","é","É","ß","ŉ","İ","ǅ","\ud801\udc00\ud801\udc28","\ud800a\udc00","\u4e00a","ΑΣ","ΑΣ.","ΑΣ.Β","Σ","ΣΣ","Α\u0301Σ\u0301","Α:Σ:Α","\ud801\udc00Σ","Σ\ud801\udc00","ﬃ","ΐ"].map(s=>hex(s.toUpperCase())+" "+hex(s.toLowerCase())).join("\n")
//// case: many sigmas between characters the rule skips
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");var s=("Α"+"\u0301".repeat(30)+"Σ").repeat(40);[hex(s.toLowerCase().slice(-3)),s.toLowerCase().split("ς").length,s.toLowerCase().split("σ").length].join()
//// trim: every side, and nothing to do
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");["  a b ","a","   ","","\u00a0\ufeff\u2028x\u3000\n","\u180ex"," \u4e00 "].map(s=>[s.trim(),s.trimStart(),s.trimEnd()].map(hex).join("|")).join("\n")
//// trim: a long margin
var s=" \t".repeat(20000);[(s+"a"+s).trim(),(s+"a"+s).trimStart().length,(s+"a"+s).trimEnd().length,s.trim().length].join()
//// localeCompare and normalize on plain text
[..."ab"].map(a=>["a","b","aa",""].map(b=>a.localeCompare(b))).join()+["NFC","NFD","NFKC","NFKD",undefined].map(f=>"ab".normalize(f)).join()+["nfc","","NFCNFC","NFC ",null].map(f=>{try{return "ab".normalize(f)}catch(e){return e.name}}).join()
//// well formed: pairs, halves and plain text
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");["a","","\ud800","\udc00","\ud83d\ude00","\ude00\ud83d","a\ud800b\udc00","\u4e00".repeat(50)+"\ud800"].map(s=>s.isWellFormed()+" "+hex(s.toWellFormed().slice(-4))).join("\n")
//// padStart, padEnd, repeat
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");[5,3,2,10,0,-1].map(n=>["","x","xy","\u4e00-","abcdefgh"].map(f=>hex("abc".padStart(n,f))+"|"+hex("abc".padEnd(n,f))).join()).join("\n")+["a","ab","\u4e00b","abcdefghijklmnopqrstuvw"].map(s=>[0,1,2,3,7].map(n=>hex(s.repeat(n))).join()).join("\n")
//// html methods with quotes
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");["\"","a\"b","","\"\"\"","\u4e00\"",1].map(v=>["x".anchor(v),"\u4e00".link(v),"x".fontsize(v),"".fontcolor(v)].map(hex).join()).join("\n")+"x".bold()+"".sup()
//// RegExp.escape and source
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");["a.b","1a"," a","\u2028","/","\ud800","a\nb","-","x\u00a0"].map(s=>hex(RegExp.escape(s))).join()
//// source: every escape
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");["/","[/]","\\/","\n","[\n]","\\[/","","a/b/c","[\\]/]/"].map(p=>hex(new RegExp(p).source)+" "+hex(String(new RegExp(p,"g")))).join("\n")
//// groups: the object with the names
var m=/(?<a>x)(?<b>y)?(?<c>z)/.exec("xz");[Object.keys(m.groups).join(),m.groups.b,m.groups.c].join()
//// receivers: the text of an object, with arguments that run script
var o={toString(){return "abcabc"+[]}},v=x=>({valueOf(){"z".repeat(50);return x},toString(){return "c"+[]}});["indexOf","lastIndexOf","includes","startsWith","endsWith"].map(m=>String.prototype[m].call(o,v(1),v(2))).concat(["slice","substring","substr"].map(m=>String.prototype[m].call(o,v(1),v(4))),["at","charAt","charCodeAt","codePointAt"].map(m=>String.prototype[m].call(o,v(1))),String.prototype.split.call(o,v(1),v(2)).join("/"),String.prototype.anchor.call(o,v(1)),String.prototype.localeCompare.call(o,v(1))).join()
//// receivers: a call inside the conversion of an argument
var d=0;function f(){return d++>8?1:String.prototype.indexOf.call({toString(){return "ab".repeat(d+20)+d}},{toString(){return String(d)}},{valueOf(){return f()&&0}})}[f(),d].join()
//// sort: undefined values and holes go last
[[3,undefined,1,,2],[undefined],[,],[],[undefined,undefined,,"b","a"],[,,1]].map(a=>[JSON.stringify(a.toSorted()),JSON.stringify(a.toSorted((x,y)=>y>x?1:-1)),JSON.stringify(a.sort()),a.length,Object.keys(a).join("")].join(" ")).join("\n")
//// sort: one element is not converted or compared
var n=0,o={toString(){n++;return "x"}};[[o].sort().length,[o,undefined].toSorted().length,[o].toSorted(()=>n++).length,n].join()
//// sort: a symbol
[[Symbol("a")],[Symbol("a"),undefined],[Symbol("a"),1]].map(a=>{try{return a.sort().length}catch(e){return e.name}}).join()
//// sort: mixed values by text, stable
var a=[10,9,"9",1,"b",true,null,[2],{},"a",-1,1n,"10"];a.sort().map(x=>typeof x+String(x)).join()
//// sort: texts with a common start, narrow and wide
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");var a=[];for(let i=0;i<300;i++)a.push("common start "+(i*37%300)+(i%3?"":"\u4e00"));var b=a.toSorted();[b[0],b[1],hex(b[299]),b.every((x,i)=>!i||b[i-1]<=x),a.length].join()
//// sort: a comparator, stable, with ties
var a=[];for(let i=0;i<500;i++)a.push([i*7919%50,i]);a.sort((x,y)=>x[0]-y[0]);a.every((x,i)=>!i||a[i-1][0]<x[0]||a[i-1][0]==x[0]&&a[i-1][1]<x[1])
//// sort: comparators that are inconsistent, throw, or change the array
var a=[5,3,1,4,2];var r=[];r.push([3,1,2].sort(()=>1).length);try{a.sort((x,y)=>{if(x==4||y==4)throw new Error("four");return x-y})}catch(e){r.push(e.message)}r.push(a.join());a.sort((x,y)=>{a[0]=9;return x-y});r.push(a.join());r.push([1,2,3].sort(()=>NaN).join(),[1,2,3].sort((x,y)=>"1").join());r.join("|")
//// sort: an array-like, seen through a proxy
var log=[];var t={length:4,0:"c",1:undefined,3:"a"};var p=new Proxy(t,{get(t,k){log.push("g"+String(k));return t[k]},has(t,k){log.push("h"+String(k));return k in t},set(t,k,v){log.push("s"+String(k));t[k]=v;return true},deleteProperty(t,k){log.push("d"+String(k));return delete t[k]}});[].sort.call(p);[log.join(),JSON.stringify(t),[].toSorted.call(t).join("-")].join("|")
//// sort: toSorted reads holes as undefined
[JSON.stringify([3,,1].toSorted()),0 in [,1].toSorted(),1 in [,1].toSorted(),[].toSorted.call({length:3}).length,[].toSorted.call({length:2,1:"x"}).join()].join()
//// symbols: the registry
var a=Symbol.for("a"),n=0;for(let i=0;i<200;i++)n+=Symbol.for("k"+i)===Symbol.for("k"+i);[n,a===Symbol.for("a"),a===Symbol("a"),Symbol.keyFor(a),Symbol.keyFor(Symbol("a")),Symbol.keyFor(Symbol.iterator),Symbol.keyFor(Symbol.for("")),Symbol.for().toString(),Symbol.keyFor(Symbol.for("\u4e00a"))==="\u4e00a",Symbol.for("k5").description].join()
//// symbols: registered ones are not held weakly
var w=new WeakMap;[()=>w.set(Symbol.for("a"),1),()=>w.set(Symbol("a"),1).constructor.name,()=>w.set(Symbol.iterator,1).constructor.name].map(f=>{try{return f()}catch(e){return e.name}}).join()
//// symbols: their text
var hex=s=>Array.from({length:s.length},(_,i)=>s.charCodeAt(i).toString(16)).join(".");[Symbol("a"),Symbol(),Symbol(""),Symbol("\u4e00b"),Symbol("x".repeat(40))].map(s=>hex(s.toString())+hex(String(s))).join()
