// The list of cases. Each has a name, a note on what it is about, and a function that drives a guest
// and writes one line per observation.
export const cases = [];

export const add = (name, note, run) => cases.push({ name, note, run });

// Cases of one engine alone, with the answer it is held to: one string per line.
export const own = (engine, name, note, answer, run) => cases.push({ name, note, run, engine, answer });

// Programs, each in an instance of its own: [label, source, options of run].
export const programs = (group, note, list, opts = {}) => {
  for (const [label, src, more] of list) add(`${group}/${label}`, note, (t) => t.guest(opts).run(src, more));
};

export const S = String.raw;
