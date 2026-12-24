//// header note
// Iterator.prototype.includes, join, chunks and windows: argument checks and the order of reads
// and closes, SameValueZero, partial and sliding windows, return forwarding, and the states of a
// helper. Every case is compared with QuickJS.
//// inc-nan
var r=[]; [NaN,'a',-1,2**53,1.5,Infinity,undefined,null,'2',true,{}].forEach(function(s){var c=0; var it={__proto__:Iterator.prototype,next(){return {done:true}},return(){c++;return {}}}; try{r.push(String(it.includes(1,s)))}catch(e){r.push(e.name)} r.push(c)}); r.join()
//// inc-lengths
[Iterator.prototype.includes.length, Iterator.prototype.includes.name, Iterator.prototype.join.length, Iterator.prototype.chunks.length, Iterator.prototype.windows.length].join()
//// chunks-arg
var r=[]; [NaN,'a',0,-1,2**32,2**32-1,1.5,Infinity,undefined,null,'2',true,2**53].forEach(function(s){var c=0; var it={__proto__:Iterator.prototype,next(){return {done:true}},return(){c++;return {}}}; try{var x=it.chunks(s); r.push('ok')}catch(e){r.push(e.name)} r.push(c)}); r.join()
//// windows-arg
var r=[]; [NaN,'a',0,-1,2**32,2**32-1,1.5,Infinity,undefined,null,'2',true,2**53].forEach(function(s){var c=0; var it={__proto__:Iterator.prototype,next(){return {done:true}},return(){c++;return {}}}; try{var x=it.windows(s); r.push('ok')}catch(e){r.push(e.name)} r.push(c)}); r.join()
//// chunks-basic
[[1,2,3,4,5].values().chunks(2).toArray().join('|'), [1,2,3,4].values().chunks(2).toArray().join('|'), [].values().chunks(3).toArray().length, [1,2].values().chunks(5).toArray().join('|'), Object.prototype.toString.call([1].values().chunks(1)), [1,2,3].values().chunks(1).toArray().join('|')].join(';')
//// windows-basic
[[1,2,3,4,5].values().windows(2).toArray().join('|'), [1,2,3].values().windows(3).toArray().join('|'), [1,2].values().windows(3).toArray().length, [1,2,3,4].values().windows(1).toArray().join('|')].join(';')
//// join-basic
[[1,2,3].values().join(), [1,2,3].values().join('-'), [].values().join(), [1,null,undefined,3].values().join(), [1,2].values().join(undefined), [1,2].values().join(null), [[1,2],3].values().join(';'), [1,2].values().join(''), [1].values().join('x')].join('#')
//// join-sep-order
var l=[]; var it={__proto__:Iterator.prototype,get next(){l.push('next');return function(){return {done:true}}},return(){l.push('return');return {}}}; try{it.join({toString(){l.push('sep');return '-'}})}catch(e){l.push(e.name)} l.join()
//// join-sep-throws
var l=[]; var it={__proto__:Iterator.prototype,get next(){l.push('next');return function(){return {done:true}}},return(){l.push('return');return {}}}; try{it.join({toString(){throw new Error('x')}})}catch(e){l.push(e.message)} try{it.join(Symbol())}catch(e){l.push(e.name)} l.join()
//// join-value-throws
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){return this.i++<2?{done:false,value:{toString(){l.push('v'+this.i);throw new Error('boom')}}}:{done:true}},return(){l.push('return');return {}}}; try{it.join()}catch(e){l.push(e.message)} l.join()
//// join-sym-value
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){return this.i++<2?{done:false,value:Symbol()}:{done:true}},return(){l.push('return');return {}}}; try{it.join()}catch(e){l.push(e.name)} l.join()
//// chunks-return
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){l.push('next');return this.i++<5?{done:false,value:this.i}:{done:true}},return(){l.push('return');return {}}}; var c=it.chunks(2); var a=c.next().value; l.push(a.join()); var r=c.return(); l.push(JSON.stringify(r)); l.push(JSON.stringify(c.next())); l.join()
//// windows-yields-distinct
var w=[1,2,3,4].values().windows(2); var a=w.next().value, b=w.next().value; [a===b, a.join(), b.join()].join()
//// chunks-partial-on-throw
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){l.push('n');if(this.i++===3) throw new Error('t'); return {done:false,value:this.i}},return(){l.push('return');return {}}}; var c=it.chunks(3); l.push(c.next().value.join()); try{c.next()}catch(e){l.push(e.message)} l.push(JSON.stringify(c.next())); l.join()
//// next-before-validate
var l=[]; var it={__proto__:Iterator.prototype,get next(){l.push('getnext');return function(){return {done:true}}},return(){l.push('return');return {}}}; try{ it.chunks(0) }catch(e){l.push(e.name)} try{ it.chunks(1) }catch(e){l.push(e.name)} l.join()
//// inc-edges
var r=[]; [-1.5,-Infinity,-0,1e300,2**53-1,0.5,-0.5,new Number(1)].forEach(function(s){var c=0; var it={__proto__:Iterator.prototype,next(){return {done:true}},return(){c++;return {}}}; try{r.push(String(it.includes(1,s)))}catch(e){r.push(e.name)} r.push(c)}); r.join()
//// chunks-edges
var r=[]; [1e300,-Infinity,-0,0.5,2**32-1+0.5,new Number(2),4294967295,4294967296].forEach(function(s){var c=0; var it={__proto__:Iterator.prototype,next(){return {done:true}},return(){c++;return {}}}; try{it.chunks(s); r.push('ok')}catch(e){r.push(e.name)} r.push(c)}); r.join()
//// inc-skip-semantic
var l=[]; var i=0; var it={__proto__:Iterator.prototype,next(){i++;return i<=5?{done:false,value:i}:{done:true}},return(){l.push('return');return {}}}; [it.includes(2,2), it.includes(1,0)].concat(l).join()
//// inc-skip-then-match
var l=[]; var i=0; var it={__proto__:Iterator.prototype,next(){i++;return i<=5?{done:false,value:i}:{done:true}},return(){l.push('return');return {}}}; [it.includes(3,2), i].concat(l).join()
//// inc-nan-value
[[NaN].values().includes(NaN), ['1'].values().includes(1), [undefined].values().includes(undefined), [1n].values().includes(1n)].join()
//// join-get-next-throws
var l=[]; var it={__proto__:Iterator.prototype,get next(){throw new Error('gn')},return(){l.push('return');return {}}}; try{it.join()}catch(e){l.push(e.message)} try{it.chunks(1)}catch(e){l.push(e.message)} try{it.includes(1)}catch(e){l.push(e.message)} l.join()
//// join-nonobj-result
var l=[]; var it={__proto__:Iterator.prototype,next(){return 1},return(){l.push('return');return {}}}; try{it.join()}catch(e){l.push(e.name)} try{it.includes(1)}catch(e){l.push(e.name)} try{it.chunks(1).next()}catch(e){l.push(e.name)} try{it.windows(1).next()}catch(e){l.push(e.name)} l.join()
//// helper-running
var h; var it={__proto__:Iterator.prototype,next(){ try{ h.next() }catch(e){ log.push(e.name) } return {done:true}}}; var log=[]; h=it.chunks(2); h.next(); h=it.windows(2); h.next(); log.join()
//// chunks-return-states
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){return {done:false,value:this.i++}},return(){l.push('return');return {}}}; var c=it.chunks(2); l.push(JSON.stringify(c.return())); l.push(JSON.stringify(c.next())); var w=it.windows(2); w.next(); l.push(JSON.stringify(w.return())); l.push(JSON.stringify(w.next())); l.join()
//// windows-last-exhaust-no-return
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){return this.i++<3?{done:false,value:this.i}:{done:true}},return(){l.push('return');return {}}}; var w=it.windows(2); var o=[]; for (var x of w) o.push(x.join()); l.push(o.join('|')); l.join()
//// chunks-this-nonobj
var r=[]; [undefined,null,1,'s',Symbol()].forEach(function(t){ ['chunks','windows','includes','join'].forEach(function(m){ try{ Iterator.prototype[m].call(t,2) }catch(e){ r.push(e.name) } }) }); r.join()
//// chunks-this-nonobj-arg-order
var l=[]; try{ Iterator.prototype.chunks.call(1, {valueOf(){l.push('arg');return 2}}) }catch(e){ l.push(e.name) } l.join()
//// chunks-next-after-error-state
var l=[]; var it={__proto__:Iterator.prototype,next(){l.push('n');return 7},return(){l.push('r');return {}}}; var c=it.chunks(2); try{c.next()}catch(e){l.push(e.name)} l.push(JSON.stringify(c.next())); l.join()
//// helper-proto
var h=[1].values().chunks(1); var hp=Object.getPrototypeOf(h); [hp===Object.getPrototypeOf([1].values().map(function(x){return x})), Object.getPrototypeOf(Object.getPrototypeOf(h))===Iterator.prototype].join()
//// w-ap
[[1,2,3].values().windows(2,'allow-partial').toArray().join('|'), [1].values().windows(2,'allow-partial').toArray().join('|'), [].values().windows(2,'allow-partial').toArray().length, [1,2,3].values().windows(5,'allow-partial').toArray().join('|'), [1,2,3].values().windows(3,'allow-partial').toArray().join('|'), [1,2,3].values().windows(2,'only-full').toArray().join('|'), [1,2,3].values().windows(2,undefined).toArray().join('|')].join(';')
//// w-ap-args
var r=[]; [null,'',0,true,{},'ALLOW-PARTIAL','only-full',undefined,'allow-partial', Symbol()].forEach(function(u){var c=0; var it={__proto__:Iterator.prototype,next(){return {done:true}},return(){c++;return {}}}; try{it.windows(1,u); r.push('ok')}catch(e){r.push(e.name)} r.push(c)}); r.join()
//// w-ap-order
var l=[]; var it={__proto__:Iterator.prototype,get next(){l.push('next');return function(){return {done:true}}},return(){l.push('return');return {}}}; try{it.windows(0,'bad')}catch(e){l.push(e.name)} try{it.windows(1,'bad')}catch(e){l.push(e.name)} try{it.windows(1,{toString(){l.push('ts');return 'allow-partial'}})}catch(e){l.push(e.name)} l.join()
//// w-ap-return
var l=[]; var it={__proto__:Iterator.prototype,i:0,next(){return this.i++<2?{done:false,value:this.i}:{done:true}},return(){l.push('return');return {}}}; var w=it.windows(5,'allow-partial'); var a=w.next(); l.push(JSON.stringify(a)); l.push(JSON.stringify(w.return())); l.join()
//// chunks and windows survive collection between steps
var big = []; for (var i = 0; i < 300; i++) big.push({n: i, pad: 'x'.repeat(50)}); var out = []; for (var c of big.values().chunks(7)) { var junk = []; for (var j = 0; j < 50; j++) junk.push({j: j}); out.push(c.length + ':' + c[0].n + ':' + c[c.length - 1].n); } for (var w of big.values().windows(3)) { var junk = []; for (var j = 0; j < 50; j++) junk.push({j: j}); if (w[2].n - w[0].n !== 2) out.push('bad'); } out.length + ',' + out[0] + ',' + out[out.length - 1]
//// join on a long iterator
var s = [1,2,3,4,5,6,7,8,9,10].values().map(function (x) { return x * 100; }).join('/'); [s, s.length].join()
//// includes with an object value and a generator
function* g() { yield {a: 1}; yield 2; yield 'x'; } var o = {}; function* h() { yield 1; yield o; } [g().includes(2), g().includes({a: 1}), h().includes(o), g().includes('x', 2), g().includes('x', 3)].join()
