// One instance of a module with a host that writes down what it is asked, and answers as a case wants.
const encoder = new TextEncoder();
const KINDS = ["undefined", "json", "text"];

export const bytesOf = (x) =>
  x instanceof Uint8Array ? x : typeof x === "string" ? encoder.encode(x) : Uint8Array.from(x);

// Bytes as a printable, unambiguous text.
function show(bytes, max = 600) {
  let text;
  try {
    text = JSON.stringify(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes));
    text = text.replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
  } catch {
    text = `hex:${Buffer.from(bytes).toString("hex")}`;
  }
  return text.length > max ? `${text.slice(0, max / 2)}...${text.slice(-60)} (${bytes.length} bytes)` : text;
}

// Options: heap (memory limit of the first session), steps (its step limit), pages (most memory),
// session: false for none, checks: true to write down each qg_should_interrupt, and the host's answers:
// onCall, onSync, onPrint, onCheck.
export class Guest {
  constructor(t, module_, opts) {
    this.t = t;
    this.opts = opts;
    this.events = [];
    this.memory = new WebAssembly.Memory({ initial: 64, maximum: opts.pages ?? 1024 });
    this.now = 1_700_000_000_123_456;
    this.checks = 0;
    const read = (ptr, len) => new Uint8Array(this.memory.buffer).slice(ptr, ptr + len);
    const hook = (name, ...args) => opts[name]?.(this, ...args);
    this.instance = new WebAssembly.Instance(module_, {
      env: {
        memory: this.memory,
        qg_host_call: (s, promise, refPtr, refLen, argsPtr, argsLen) => {
          this.event(`call@${s}#${promise}(${show(read(refPtr, refLen), 200)}, ${show(read(argsPtr, argsLen), 300)})`);
          hook("onCall", promise, s);
        },
        qg_host_sync: (s, opPtr, opLen, argPtr, argLen, outPtr, outCap) => {
          const op = read(opPtr, opLen);
          const arg = read(argPtr, argLen);
          let reply = hook("onSync", outCap, new TextDecoder().decode(op), s);
          if (reply === undefined) reply = encoder.encode(`ok:${new TextDecoder().decode(op)}`);
          const n = typeof reply === "number" ? reply : reply.length;
          if (typeof reply !== "number" && outCap > 0) {
            new Uint8Array(this.memory.buffer).set(reply.subarray(0, outCap), outPtr);
          }
          const odd = outCap === 0 && outPtr !== 0 ? " NONNULL" : "";
          this.event(`sync@${s}(${show(op, 200)}, ${show(arg, 200)}, cap=${outCap}${odd}) -> ${n}`);
          return n;
        },
        qg_host_print: (s, ptr, len) => {
          const said = show(read(ptr, len), 400);
          this.event(`print@${s}(${said})`);
          hook("onPrint", said, s);
        },
        qg_should_interrupt: (s) => {
          this.checks += 1;
          if (opts.checks) this.event("check");
          return hook("onCheck", this.checks, s) ?? 0;
        },
        qg_now_us: () => hook("onClock") ?? this.now,
      },
    });
    this.wasm = this.instance.exports;
    this.s = opts.session === false ? 0 : this.wasm.qg_session_new(opts.heap ?? 8 << 20);
    if (opts.session !== false && this.s === 0) throw new Error("qg_session_new gave 0");
    if (opts.steps !== undefined) this.wasm.qg_set_step_limit(this.s, opts.steps);
  }
  event(text) {
    this.events.push(text);
  }
  // What the host was asked since the last time; the same thing many times in a row is written once.
  take() {
    const out = [];
    for (const e of this.events) {
      const last = out[out.length - 1];
      if (last && last.text === e) last.count += 1;
      else out.push({ text: e, count: 1 });
    }
    this.events = [];
    const texts = out.map((e) => (e.count > 1 ? `${e.text} x${e.count}` : e.text));
    if (texts.length > 40) texts.splice(20, texts.length - 40, `... ${texts.length - 40} more ...`);
    return texts.join(" ; ");
  }
  bytes(x, use) {
    if (x === null) return use(0, 0);
    const data = bytesOf(x);
    const ptr = this.wasm.qg_alloc(data.length);
    if (ptr === 0) throw new Error("qg_alloc gave 0");
    new Uint8Array(this.memory.buffer).set(data, ptr);
    const answer = use(ptr, data.length);
    this.wasm.qg_dealloc(ptr, data.length);
    return answer;
  }
  kind(s = this.s) {
    return KINDS[this.wasm.qg_result_kind(s)] ?? this.wasm.qg_result_kind(s);
  }
  text(s = this.s) {
    const len = this.wasm.qg_result_len(s);
    const ptr = this.wasm.qg_result_ptr(s);
    if (len === 0) return ptr === 0 ? '""' : '"" NONNULL';
    return show(new Uint8Array(this.memory.buffer).slice(ptr, ptr + len));
  }
  log(op, status, s = this.s) {
    this.t.line(op, status, this.kind(s), this.text(s), this.take());
    return status;
  }
  // The raw exports, that log nothing.
  raw = {
    eval: (src, { file = null, entry = "qg_eval", s = this.s } = {}) =>
      this.bytes(src, (p, n) => this.bytes(file, (fp, fn) => this.wasm[entry](s, p, n, fp, fn))),
    poll: (s = this.s) => this.wasm.qg_poll(s),
    settle: (id, kind = 0, payload = null, extra = null, s = this.s) =>
      this.bytes(payload, (p, n) => this.bytes(extra, (ep, en) => this.wasm.qg_settle(s, id, kind, p, n, ep, en))),
    json: (name, json, s = this.s) =>
      this.bytes(name, (p, n) => this.bytes(json, (jp, jn) => this.wasm.qg_set_json(s, p, n, jp, jn))),
    f64: (name, value, s = this.s) => this.bytes(name, (p, n) => this.wasm.qg_set_f64(s, p, n, value)),
  };
  eval(src, o = {}) {
    return this.log(o.label ?? (o.entry === "qg_eval_c" ? "eval_c" : "eval"), this.raw.eval(src, o), o.s);
  }
  poll(s) {
    return this.log("poll", this.raw.poll(s), s);
  }
  settle(...a) {
    return this.log(`settle#${a[0]} kind=${a[1] ?? 0}`, this.raw.settle(...a), a[4]);
  }
  json(...a) {
    return this.log("set_json", this.raw.json(...a), a[2]);
  }
  f64(...a) {
    return this.log("set_f64", this.raw.f64(...a), a[2]);
  }
  // A program to its end: eval, then poll while pending. One line; the status shows the way there.
  run(src, o = {}) {
    let status = this.raw.eval(src, o);
    let trace = `${status}`;
    for (let i = 0; status === 0 && i < 3; i++) {
      status = this.raw.poll(o.s);
      trace += `>${status}`;
    }
    this.log(o.label ?? "run", trace, o.s);
    return status;
  }
  // The answer of a call made from inside a host function, as an event.
  inside(name, answer) {
    this.event(`[${name} -> ${answer}, kind ${this.kind()}, ${this.text()}]`);
  }
}
