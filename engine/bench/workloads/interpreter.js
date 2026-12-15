// A switch-dispatch loop over a bytecode array with an array stack: the shape of a small interpreter.
var PUSH = 0, ADD = 1, SUB = 2, JNZ = 3, DUP = 4, SWAP = 5, POP = 6, HALT = 7, MUL = 8;
// acc = 0; n = 30000; do { acc += n * 3; n -= 1 } while (n)
var prog = [PUSH, 0, PUSH, 30000,
  DUP, PUSH, 3, MUL, SWAP, POP, SWAP, 0, 0,
  HALT];
function run(code, steps) {
  var stack = [], pc = 0, acc = 0, n = 30000, count = 0;
  for (;;) {
    count++;
    switch (code[pc]) {
      case PUSH: stack.push(code[pc + 1]); pc += 2; break;
      case ADD: stack.push(stack.pop() + stack.pop()); pc++; break;
      case SUB: var b = stack.pop(); stack.push(stack.pop() - b); pc++; break;
      case MUL: stack.push(stack.pop() * stack.pop()); pc++; break;
      case DUP: stack.push(stack[stack.length - 1]); pc++; break;
      case POP: stack.pop(); pc++; break;
      case SWAP: var t = stack.pop(), u = stack.pop(); stack.push(t); stack.push(u); pc++; break;
      case JNZ: pc = stack.pop() ? code[pc + 1] : pc + 2; break;
      case HALT: return acc + count;
      default: return -1;
    }
    if (count > steps) return count;
    if (pc >= code.length - 1) { acc += n * 3; n -= 1; pc = 0; stack.length = 0; if (n === 0) return acc + count; }
  }
}
run(prog, 4000000)
