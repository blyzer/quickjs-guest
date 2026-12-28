import { add } from "../define.mjs";

const once = (f) => {
  let done = false;
  return (g, ...args) => {
    if (done) return undefined;
    done = true;
    return f(g, ...args);
  };
};
// Something for each host function to be called from, with a promise 0 that waits.
const FROM = {
  host_call: ["onCall", "hostCall('trigger')", (f) => (g, id) => (id === 1 ? f(g) : undefined)],
  host_sync: ["onSync", "hostSync('trigger')", (f) => once((g) => void f(g))],
  host_print: ["onPrint", "print('trigger')", (f) => (g, said) => (said === '"trigger"' ? f(g) : undefined)],
  should_interrupt: ["onCheck", "for (var i = 0; i < 100000; i++) {}", (f) => (g) => { if (g.armed) { g.armed = false; f(g); } return 0; }],
};
export const reenter = (name, note, act, { after = "'end'", next = ["typeof o"], define = add } = {}) => {
  for (const [from, [hook, trigger, wrap]] of Object.entries(FROM)) {
    define(`inside ${from}/${name}`, note, (t) => {
      const g = t.guest({ [hook]: wrap(act) });
      g.raw.eval("var o = hostCall('open'); o.then(function (v) { print('open answered', v) }, function (e) { print('open refused', e.message) }); 0");
      g.take();
      g.armed = true;
      g.run(`Promise.resolve().then(function () { print('job') }); print('before'); ${trigger}; print('after'); ${after}`);
      for (const src of next) g.eval(src, { label: "next" });
    });
  }
};
