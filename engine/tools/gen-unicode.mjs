// Generates src/unicode/tables.rs from a directory holding the Unicode Character Database files.
//
//   node tools/gen-unicode.mjs <ucd-dir> [out-file]
//
// The directory needs UnicodeData.txt, Scripts.txt, ScriptExtensions.txt, PropList.txt,
// DerivedCoreProperties.txt, DerivedNormalizationProps.txt, emoji-data.txt, CaseFolding.txt,
// SpecialCasing.txt, PropertyAliases.txt and PropertyValueAliases.txt of one UCD version. The
// generated file records the version and the SHA-256 of every input, so the tables are pinned to
// the data and not to the toolchain: the same sources always give the same bytes.

import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const dir = process.argv[2];
const out = process.argv[3] ?? new URL("../src/unicode/tables.rs", import.meta.url).pathname;
if (!dir) {
  console.error("usage: node tools/gen-unicode.mjs <ucd-dir> [out-file]");
  process.exit(2);
}

const FILES = [
  "UnicodeData.txt",
  "Scripts.txt",
  "ScriptExtensions.txt",
  "PropList.txt",
  "DerivedCoreProperties.txt",
  "DerivedNormalizationProps.txt",
  "emoji-data.txt",
  "CaseFolding.txt",
  "SpecialCasing.txt",
  "PropertyAliases.txt",
  "PropertyValueAliases.txt",
  "emoji-sequences.txt",
  "emoji-zwj-sequences.txt",
];
const text = {};
const hashes = [];
for (const f of FILES) {
  const buf = readFileSync(join(dir, f));
  text[f] = buf.toString("utf8");
  hashes.push([f, createHash("sha256").update(buf).digest("hex")]);
}
const version = /^# \w+-(\d+\.\d+\.\d+)\.txt/m.exec(text["Scripts.txt"])?.[1];
if (!version) throw new Error("cannot read the UCD version from Scripts.txt");
for (const f of FILES) {
  if (f === "UnicodeData.txt" || f === "emoji-data.txt") continue; // these two carry no version in their header
  if (f.startsWith("emoji-") && f.endsWith("sequences.txt")) {
    // "# Version: 17.0": the emoji files are versioned as major.minor
    const ev = /^# Version: (\d+\.\d+)/m.exec(text[f])?.[1];
    if (ev !== version.replace(/\.0$/, "")) throw new Error(`${f} is ${ev}, not ${version}`);
    continue;
  }
  const v = /^# \S+-(\d+\.\d+\.\d+)\.txt/m.exec(text[f])?.[1];
  if (v !== version) throw new Error(`${f} is ${v}, not ${version}`);
}

const MAX = 0x10ffff;
const lines = (f) =>
  text[f]
    .split("\n")
    .map((l) => l.replace(/#.*/, "").trim())
    .filter(Boolean);
const hex = (s) => parseInt(s, 16);
const rangeOf = (s) => {
  const [a, b] = s.trim().split("..");
  return [hex(a), hex(b ?? a)];
};

// ---- encoding -----------------------------------------------------------------------------

const varint = (n) => {
  if (n < 0) throw new Error("negative varint");
  const bytes = [];
  while (n >= 0x80) {
    bytes.push((n & 0x7f) | 0x80);
    n = Math.floor(n / 128);
  }
  bytes.push(n);
  return bytes;
};
const zigzag = (n) => (n >= 0 ? 2 * n : -2 * n - 1);

/** A sorted list of disjoint, non-adjacent ranges as (gap since the last end, length - 1). */
function encodeRanges(ranges) {
  const bytes = [];
  let next = 0;
  for (const [lo, hi] of ranges) {
    if (lo < next) throw new Error("ranges overlap or are unsorted");
    bytes.push(...varint(lo - next), ...varint(hi - lo));
    next = hi + 1;
  }
  return bytes;
}

/** Merge a per-code-point boolean list into ranges. */
function toRanges(set) {
  const out = [];
  let start = -1;
  for (let c = 0; c <= MAX + 1; c++) {
    const on = c <= MAX && set[c];
    if (on && start < 0) start = c;
    if (!on && start >= 0) {
      out.push([start, c - 1]);
      start = -1;
    }
  }
  return out;
}

/** A value for every code point as runs of (length - 1, value). */
function encodeRuns(values) {
  const bytes = [];
  let c = 0;
  while (c <= MAX) {
    let e = c;
    while (e < MAX && values[e + 1] === values[c]) e++;
    bytes.push(...varint(e - c), ...varint(values[c]));
    c = e + 1;
  }
  return bytes;
}

/**
 * A mapping as runs of consecutive code points whose targets move by one step each (stride 1 or
 * 2) from a shared delta: (gap, length - 1, stride - 1, zigzag delta).
 */
function encodeMap(map) {
  const keys = [...map.keys()].sort((a, b) => a - b);
  const bytes = [];
  let next = 0;
  let i = 0;
  while (i < keys.length) {
    const k = keys[i];
    const delta = map.get(k) - k;
    let best = { len: 1, stride: 1 };
    for (const stride of [1, 2]) {
      let len = 1;
      while (i + len < keys.length && keys[i + len] === k + stride * len && map.get(keys[i + len]) - keys[i + len] === delta) {
        len++;
      }
      if (len > best.len || (len === best.len && stride < best.stride)) best = { len, stride };
    }
    bytes.push(...varint(k - next), ...varint(best.len - 1), ...varint(best.stride - 1), ...varint(zigzag(delta)));
    next = k + best.stride * (best.len - 1) + 1;
    i += best.len;
  }
  return bytes;
}

const rs = (bytes) => {
  const rows = [];
  for (let i = 0; i < bytes.length; i += 32) rows.push("    " + bytes.slice(i, i + 32).join(", ") + ",");
  return `&[\n${rows.join("\n")}\n]`;
};
const str = (s) => JSON.stringify(s);

// ---- UnicodeData: general categories, the simple case maps, Bidi_Mirrored ---------------------

const GC_LEAVES = ["Cn", "Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe", "Pi", "Pf", "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co"];
const gcIndex = new Map(GC_LEAVES.map((n, i) => [n, i]));
const gc = new Uint8Array(MAX + 1); // 0 = Cn
const upperSimple = new Map();
const lowerSimple = new Map();
const mirrored = new Uint8Array(MAX + 1);
{
  let first = null;
  for (const l of text["UnicodeData.txt"].split("\n")) {
    if (!l) continue;
    const f = l.split(";");
    const cp = hex(f[0]);
    const name = f[1];
    let lo = cp;
    let hi = cp;
    if (name.endsWith(", First>")) {
      first = cp;
      continue;
    }
    if (name.endsWith(", Last>")) {
      lo = first;
      first = null;
    }
    if (!gcIndex.has(f[2])) throw new Error(`unknown category ${f[2]}`);
    for (let c = lo; c <= hi; c++) {
      gc[c] = gcIndex.get(f[2]);
      if (f[9] === "Y") mirrored[c] = 1;
    }
    if (f[12]) upperSimple.set(cp, hex(f[12]));
    if (f[13]) lowerSimple.set(cp, hex(f[13]));
  }
}

// ---- aliases ----------------------------------------------------------------------------------

// The value aliases of a property in PropertyValueAliases.txt, one array of names per value.
function valueAliases(prop) {
  return lines("PropertyValueAliases.txt")
    .map((l) => l.split(";").map((s) => s.trim()))
    .filter((f) => f[0] === prop)
    .map((f) => f.slice(1));
}

// General_Category: every name a value has, and the leaves it stands for.
const GROUPS = {
  C: ["Cc", "Cf", "Cn", "Co", "Cs"],
  L: ["Ll", "Lm", "Lo", "Lt", "Lu"],
  LC: ["Ll", "Lt", "Lu"],
  M: ["Mc", "Me", "Mn"],
  N: ["Nd", "Nl", "No"],
  P: ["Pc", "Pd", "Pe", "Pf", "Pi", "Po", "Ps"],
  S: ["Sc", "Sk", "Sm", "So"],
  Z: ["Zl", "Zp", "Zs"],
};
const gcValues = valueAliases("gc").map((names) => {
  const mask = (GROUPS[names[0]] ?? [names[0]]).reduce((m, leaf) => {
    if (!gcIndex.has(leaf)) throw new Error(`unknown leaf ${leaf}`);
    return m | (1 << gcIndex.get(leaf));
  }, 0);
  return { names, mask: mask >>> 0 };
});

// Scripts: index 0 is Unknown.
const scriptRows = valueAliases("sc").map((names) => names); // [short, long, ...aliases]
scriptRows.sort((a, b) => (a[0] === "Zzzz" ? -1 : b[0] === "Zzzz" ? 1 : a[1] < b[1] ? -1 : 1));
if (scriptRows[0][0] !== "Zzzz") throw new Error("Zzzz is not first");
if (scriptRows.length > 255) throw new Error("more scripts than a byte holds");
const scriptByName = new Map();
scriptRows.forEach((names, i) => names.forEach((n) => scriptByName.set(n, i)));

const script = new Uint8Array(MAX + 1); // 0 = Unknown
for (const l of lines("Scripts.txt")) {
  const [r, name] = l.split(";").map((s) => s.trim());
  const [lo, hi] = rangeOf(r);
  if (!scriptByName.has(name)) throw new Error(`unknown script ${name}`);
  for (let c = lo; c <= hi; c++) script[c] = scriptByName.get(name);
}

// Script_Extensions: only where it is not just the script.
const scxSets = [];
const scxSetIndex = new Map();
const scxAt = new Map(); // cp -> set index
for (const l of lines("ScriptExtensions.txt")) {
  const [r, names] = l.split(";").map((s) => s.trim());
  const [lo, hi] = rangeOf(r);
  const set = [...new Set(names.split(/\s+/).map((n) => {
    if (!scriptByName.has(n)) throw new Error(`unknown script ${n} in ScriptExtensions.txt`);
    return scriptByName.get(n);
  }))].sort((a, b) => a - b);
  const key = set.join(",");
  if (!scxSetIndex.has(key)) {
    scxSetIndex.set(key, scxSets.length);
    scxSets.push(set);
  }
  for (let c = lo; c <= hi; c++) scxAt.set(c, scxSetIndex.get(key));
}
const scxEntries = [];
{
  let next = 0;
  const cps = [...scxAt.keys()].sort((a, b) => a - b);
  let i = 0;
  while (i < cps.length) {
    let j = i;
    while (j + 1 < cps.length && cps[j + 1] === cps[j] + 1 && scxAt.get(cps[j + 1]) === scxAt.get(cps[i])) j++;
    scxEntries.push(...varint(cps[i] - next), ...varint(cps[j] - cps[i]), ...varint(scxAt.get(cps[i])));
    next = cps[j] + 1;
    i = j + 1;
  }
}

// ---- binary properties ------------------------------------------------------------------------

// The properties ECMAScript names, with the aliases it allows (ECMA-262, "Binary Unicode property
// aliases and their canonical property names"). `White_Space` has only `space`, not `WSpace`.
const ES_BINARY = [
  ["ASCII_Hex_Digit", "AHex"], ["Alphabetic", "Alpha"], ["Bidi_Control", "Bidi_C"], ["Bidi_Mirrored", "Bidi_M"],
  ["Case_Ignorable", "CI"], ["Cased"], ["Changes_When_Casefolded", "CWCF"], ["Changes_When_Casemapped", "CWCM"],
  ["Changes_When_Lowercased", "CWL"], ["Changes_When_NFKC_Casefolded", "CWKCF"], ["Changes_When_Titlecased", "CWT"],
  ["Changes_When_Uppercased", "CWU"], ["Dash"], ["Default_Ignorable_Code_Point", "DI"], ["Deprecated", "Dep"],
  ["Diacritic", "Dia"], ["Emoji"], ["Emoji_Component", "EComp"], ["Emoji_Modifier", "EMod"],
  ["Emoji_Modifier_Base", "EBase"], ["Emoji_Presentation", "EPres"], ["Extended_Pictographic", "ExtPict"],
  ["Extender", "Ext"], ["Grapheme_Base", "Gr_Base"], ["Grapheme_Extend", "Gr_Ext"], ["Hex_Digit", "Hex"],
  ["IDS_Binary_Operator", "IDSB"], ["IDS_Trinary_Operator", "IDST"], ["ID_Continue", "IDC"], ["ID_Start", "IDS"],
  ["Ideographic", "Ideo"], ["Join_Control", "Join_C"], ["Logical_Order_Exception", "LOE"], ["Lowercase", "Lower"],
  ["Math"], ["Noncharacter_Code_Point", "NChar"], ["Pattern_Syntax", "Pat_Syn"], ["Pattern_White_Space", "Pat_WS"],
  ["Quotation_Mark", "QMark"], ["Radical"], ["Regional_Indicator", "RI"], ["Sentence_Terminal", "STerm"],
  ["Soft_Dotted", "SD"], ["Terminal_Punctuation", "Term"], ["Unified_Ideograph", "UIdeo"], ["Uppercase", "Upper"],
  ["Variation_Selector", "VS"], ["White_Space", "space"], ["XID_Continue", "XIDC"], ["XID_Start", "XIDS"],
];
// Cross-check the aliases against PropertyAliases.txt: each must be a name of that property there.
{
  const fromFile = new Map();
  for (const l of lines("PropertyAliases.txt")) {
    const f = l.split(";").map((s) => s.trim());
    fromFile.set(f[1], f);
  }
  for (const [canon, alias] of ES_BINARY) {
    const f = fromFile.get(canon);
    if (!f) throw new Error(`${canon} is not in PropertyAliases.txt`);
    if (alias && !f.includes(alias)) throw new Error(`${alias} is not an alias of ${canon}: ${f}`);
  }
}

const binary = new Map(ES_BINARY.map(([n]) => [n, new Uint8Array(MAX + 1)]));
for (const f of ["PropList.txt", "DerivedCoreProperties.txt", "DerivedNormalizationProps.txt", "emoji-data.txt"]) {
  for (const l of lines(f)) {
    const fields = l.split(";").map((s) => s.trim());
    if (fields.length !== 2) continue;
    const set = binary.get(fields[1]);
    if (!set) continue;
    const [lo, hi] = rangeOf(fields[0]);
    for (let c = lo; c <= hi; c++) set[c] = 1;
  }
}
binary.set("Bidi_Mirrored", mirrored);
for (const [name, set] of binary) {
  if (!set.includes(1)) throw new Error(`${name} came out empty`);
}

// ---- case -------------------------------------------------------------------------------------

const foldSimple = new Map();
for (const l of lines("CaseFolding.txt")) {
  const f = l.split(";").map((s) => s.trim());
  if (f[1] === "C" || f[1] === "S") foldSimple.set(hex(f[0]), hex(f[2]));
}
// SpecialCasing: the unconditional full mappings only. Entries with a condition (Final_Sigma and
// the language-specific ones) are not locale-independent; Final_Sigma is applied in code.
const specialLower = [];
const specialUpper = [];
for (const l of lines("SpecialCasing.txt")) {
  const f = l.split(";").map((s) => s.trim());
  if (f.length > 4 && f[4] !== "") continue;
  const cp = hex(f[0]);
  const seq = (s) => s.split(/\s+/).filter(Boolean).map(hex);
  const [lower, , upper] = [seq(f[1]), seq(f[2]), seq(f[3])];
  if (lower.length !== 1 || lower[0] !== (lowerSimple.get(cp) ?? cp)) specialLower.push([cp, lower]);
  if (upper.length !== 1 || upper[0] !== (upperSimple.get(cp) ?? cp)) specialUpper.push([cp, upper]);
}
// SpecialCasing.txt is grouped by topic, not sorted; the lookup is a binary search.
specialLower.sort((a, b) => a[0] - b[0]);
specialUpper.sort((a, b) => a[0] - b[0]);
const seqRs = (list) =>
  "&[\n" + list.map(([cp, s]) => `    (0x${cp.toString(16).toUpperCase()}, &[${s.map((c) => "0x" + c.toString(16).toUpperCase()).join(", ")}]),`).join("\n") + "\n]";

// ---- properties of strings (emoji sequences) -----------------------------------------------

// The seven properties of strings ES2024 names. A line is "cp [cp...] or cp..cp ; Type ; name".
const STRING_TYPES = [
  "Basic_Emoji",
  "Emoji_Keycap_Sequence",
  "RGI_Emoji_Modifier_Sequence",
  "RGI_Emoji_Flag_Sequence",
  "RGI_Emoji_Tag_Sequence",
  "RGI_Emoji_ZWJ_Sequence",
];
const emojiSeqs = new Map(STRING_TYPES.map((t) => [t, []]));
for (const f of ["emoji-sequences.txt", "emoji-zwj-sequences.txt"]) {
  for (const line of text[f].split("\n")) {
    const body = line.replace(/#.*/, "").trim();
    if (!body) continue;
    const [cps, type] = body.split(";").map((x) => x.trim());
    if (!emojiSeqs.has(type)) throw new Error(`unknown emoji sequence type ${type}`);
    if (cps.includes("..")) {
      const [lo, hi] = rangeOf(cps);
      for (let c = lo; c <= hi; c++) emojiSeqs.get(type).push([c]);
    } else {
      emojiSeqs.get(type).push(cps.split(/\s+/).map(hex));
    }
  }
}
// The code points the sequences use, in order, so a sequence is a list of small indices.
const emojiDict = [...new Set([...emojiSeqs.values()].flat(2))].sort((a, b) => a - b);
const emojiIndex = new Map(emojiDict.map((c, i) => [c, i]));
function encodeEmoji() {
  const bytes = [];
  // The dictionary: count, then gaps between consecutive code points.
  bytes.push(...varint(emojiDict.length));
  let prev = 0;
  for (const c of emojiDict) {
    bytes.push(...varint(c - prev));
    prev = c;
  }
  // Each type: sequence count, then (length, indices...) per sequence. Sorted so the output is stable.
  for (const t of STRING_TYPES) {
    const seqs = emojiSeqs.get(t).map((q) => q.slice());
    seqs.sort((a, b) => {
      for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) return a[i] - b[i];
      return a.length - b.length;
    });
    bytes.push(...varint(seqs.length));
    for (const q of seqs) bytes.push(...varint(q.length), ...q.flatMap((c) => varint(emojiIndex.get(c))));
  }
  return bytes;
}

// ---- write ------------------------------------------------------------------------------------

const parts = [];
parts.push(`// @generated by tools/gen-unicode.mjs from the Unicode Character Database ${version}. Do not edit.
//
// The tables are pinned to that data and not to the Rust toolchain: regenerate them with
//   node tools/gen-unicode.mjs <ucd-dir>
// A run list is (length - 1, value) varints that cover every code point in order; a range list is
// (gap since the previous end, length - 1) varints; a map is (gap, length - 1, stride - 1, zigzag
// delta) varints. See src/unicode/mod.rs for the decoders.
`);
parts.push(`pub const VERSION: &str = ${str(version)};\n`);
parts.push(`/// The SHA-256 of each source file the tables were generated from.\npub static SOURCES: &[(&str, &str)] = &[\n${hashes.map(([f, h]) => `    (${str(f)}, ${str(h)}),`).join("\n")}\n];\n`);
parts.push(`/// General_Category leaves, in the order of the values in \`GC_RUNS\` (0 is Cn).\npub static GC_LEAVES: &[&str] = &[${GC_LEAVES.map(str).join(", ")}];\n`);
parts.push(`/// Every name of a General_Category value, and the set of leaves (bit per \`GC_LEAVES\` entry) it stands for.\npub static GC_VALUES: &[(&[&str], u32)] = &[\n${gcValues.map((v) => `    (&[${v.names.map(str).join(", ")}], 0x${v.mask.toString(16)}),`).join("\n")}\n];\n`);
parts.push(`pub static GC_RUNS: &[u8] = ${rs(encodeRuns(gc))};\n`);
parts.push(`/// Every name of each script, index 0 first (Unknown).\npub static SCRIPT_NAMES: &[&[&str]] = &[\n${scriptRows.map((n) => `    &[${n.map(str).join(", ")}],`).join("\n")}\n];\n`);
parts.push(`pub static SCRIPT_RUNS: &[u8] = ${rs(encodeRuns(script))};\n`);
parts.push(`/// The script sets of Script_Extensions, as script indices.\npub static SCX_SETS: &[&[u8]] = &[\n${scxSets.map((s) => `    &[${s.join(", ")}],`).join("\n")}\n];\n`);
parts.push(`/// Where Script_Extensions is not the script alone: (gap, length - 1, set) varints.\npub static SCX_ENTRIES: &[u8] = ${rs(scxEntries)};\n`);
parts.push(`/// The binary properties ECMAScript names: canonical name, alias, ranges.\npub static BINARY: &[(&str, &str, &[u8])] = &[\n${ES_BINARY.map(([n, a]) => `    (${str(n)}, ${str(a ?? "")}, ${rs(encodeRanges(toRanges(binary.get(n))))}),`).join("\n")}\n];\n`);
parts.push(`pub static UPPER_SIMPLE: &[u8] = ${rs(encodeMap(upperSimple))};\n`);
parts.push(`pub static LOWER_SIMPLE: &[u8] = ${rs(encodeMap(lowerSimple))};\n`);
parts.push(`/// Simple case folding (status C and S of CaseFolding.txt).\npub static FOLD_SIMPLE: &[u8] = ${rs(encodeMap(foldSimple))};\n`);
parts.push(`/// Unconditional full lower-case mappings that are not the simple one.\npub static SPECIAL_LOWER: &[(u32, &[u32])] = ${seqRs(specialLower)};\n`);
parts.push(`/// The names of the properties of strings, in the order of the lists in \`EMOJI\` (RGI_Emoji is their union).\npub static EMOJI_TYPES: &[&str] = &[${STRING_TYPES.map(str).join(", ")}];\n`);
parts.push(`/// Emoji sequences: the dictionary of code points (count, gaps) and, per type, the sequences (count, then length and dictionary indices each).\npub static EMOJI: &[u8] = ${rs(encodeEmoji())};\n`);
parts.push(`/// Unconditional full upper-case mappings that are not the simple one.\npub static SPECIAL_UPPER: &[(u32, &[u32])] = ${seqRs(specialUpper)};\n`);

writeFileSync(out, parts.join("\n"));
const total = parts.join("\n").length;
console.log(`UCD ${version}: ${gcValues.length} category names, ${scriptRows.length} scripts, ${scxSets.length} extension sets, ${binary.size} binary properties`);
console.log(`emoji: ${[...emojiSeqs].map(([t, q]) => `${t} ${q.length}`).join(', ')}; ${emojiDict.length} distinct code points`);
console.log(`maps: upper ${upperSimple.size}, lower ${lowerSimple.size}, fold ${foldSimple.size}; special: upper ${specialUpper.length}, lower ${specialLower.length}`);
console.log(`wrote ${out} (${total} bytes of source)`);
