// The files of answers: a case starts with "## name", then one line per observation. A listed difference
// has "because: " and the reason first. Lines before the first case, and empty ones, are for the reader.
export function parse(text, file) {
  const entries = new Map();
  let entry;
  for (const line of text.split("\n")) {
    if (line.startsWith("## ")) {
      const name = line.slice(3);
      if (entries.has(name)) throw new Error(`${file} has two entries for ${name}`);
      entries.set(name, (entry = { lines: [] }));
    } else if (entry && line.startsWith("because: ")) entry.because = line.slice(9);
    else if (entry && line !== "") entry.lines.push(line);
  }
  return entries;
}

export const print = (head, entries) =>
  [...(head ? [`# ${head}\n`] : []), ...entries.map((e) => `## ${e.name}\n${e.lines.join("\n")}\n`)].join("\n");
