//// header note
// `await` as a parameter or binding name: an early error in async code, an ordinary name elsewhere.
//// async await => 1
async await => 1
//// async (a, await) => 1
async (a, await) => 1
//// async ({await}) => 1
async ({await}) => 1
//// async ([await]) => 1
async ([await]) => 1
//// async function f(await) {}
async function f(await) {}
//// async (await = 1) => 1
async (await = 1) => 1
//// (await) => 1 sloppy
var f = (await) => 1; typeof f
//// non-async function nested in async may name a parameter await
async function g() { function inner(await) { return await; } return inner(5); } g()
//// non-async arrow nested in async function cannot
async function g() { return ((await) => 1); }
//// plain function parameters named await are fine
function f(await) { return await; } f(3)
//// plain arrow parameter named await is fine
var f = (await) => await + 1; f(2)
//// generator inside async keeps its own rules
async function g() { function* gen(await) { yield await; } return gen(4).next().value; } g()
//// class method params named await outside async
class C { m(await) { return await; } } new C().m(6)
//// async method param named await
class D { async m(await) {} }
//// object async method param named await
var o = { async m(a, await) {} }
//// await in async arrow params is a syntax error
async (await) => 1
//// declaration named await inside an async function is an error
async function f() { function await() {} }
//// await exponent
async function f() { await 2 ** 2 }
//// async function expression named await
var f = async function await() {}
//// async function declaration named await at top level is fine
async function await() { return 1; } typeof await
//// await in async function parameters
async function f(a = await 1) {}
//// await as binding in async function body
async function f() { var await = 1; }
//// await label inside async
async function f() { await: 1; }
//// function named await nested in async function expression body
var g = async function () { var f = function await() {}; }
