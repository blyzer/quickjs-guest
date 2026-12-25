//! The tree to a program for the backtracking matcher.
//!
//! A lookbehind is matched backwards: its body is compiled in the opposite direction, so the
//! terms of a sequence come in reverse order and every consuming instruction reads the character
//! before the position and moves it down.

use super::charset::{self, Set};
use super::parse::{ClassData, Mods, Node, INF};
use super::{Error, Flags, INST_BYTES, NODE_BYTES};
use crate::budget::Meter;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub enum Inst {
    Char {
        c: u32,
        back: bool,
    },
    /// A character compared by its canonical form (`/i`); `c` is already canonical.
    CharI {
        c: u32,
        back: bool,
    },
    Any {
        dotall: bool,
        back: bool,
    },
    /// `ic` is `/i` where the class is written, which a modifier group can change.
    Class {
        set: u32,
        back: bool,
        ic: bool,
    },
    /// Try `first`; on failure, `second`.
    Split {
        first: u32,
        second: u32,
    },
    Jmp(u32),
    Save(u32),
    /// Clear the capture slots `from..to`.
    ResetCaps {
        from: u32,
        to: u32,
    },
    SetReg {
        reg: u32,
        val: u32,
    },
    /// The head of a counted loop: iterate while `counter < min`, then up to `max`, preferring
    /// another iteration when `greedy`; leave to `exit`.
    Loop {
        counter: u32,
        min: u32,
        max: u32,
        greedy: bool,
        exit: u32,
    },
    /// The end of an iteration of a counted loop.
    Next {
        counter: u32,
        mark: u32,
        head: u32,
        min: u32,
    },
    MarkPos(u32),
    /// Fail when the position is where `MarkPos` put it: an iteration that matched nothing.
    CheckProgress(u32),
    /// `multi` is `/m` where the anchor is written.
    Bol {
        multi: bool,
    },
    Eol {
        multi: bool,
    },
    WordB {
        neg: bool,
        ic: bool,
    },
    BackRef {
        group: u32,
        back: bool,
        ic: bool,
    },
    LookStart {
        neg: bool,
        end: u32,
    },
    LookEnd,
    /// A loop over one character-matching instruction (the next one): it takes as many as it can
    /// (greedy) or as few as it must (lazy) in one go and keeps one backtrack entry for the whole
    /// run, where a loop of general code keeps a few per iteration. Forward only.
    Run {
        min: u32,
        max: u32,
        greedy: bool,
    },
    /// Pick the alternative that starts with the next character: `table` indexes a sorted list of
    /// (character, target); no entry, or an alternative that fails, goes on to `fallback`.
    Switch {
        table: u32,
        fallback: u32,
        ic: bool,
    },
    Match,
}

pub struct Out {
    pub insts: Vec<Inst>,
    pub sets: Vec<(Set, bool)>,
    pub switches: Vec<Vec<(u32, u32)>>,
    pub nregs: u32,
}

struct C<'a> {
    insts: Vec<Inst>,
    sets: Vec<(Set, bool)>,
    switches: Vec<Vec<(u32, u32)>>,
    nregs: u32,
    /// The `i`, `m` and `s` flags in force at the node being compiled.
    cur: Mods,
    unicode: bool,
    /// The groups of each name.
    names: BTreeMap<&'a str, Vec<u32>>,
    ncap: u32,
    meter: &'a Meter,
}

pub fn compile(node: &Node, ncap: u32, names: &[(String, u32)], flags: Flags, meter: &Meter) -> Result<Out, Error> {
    let mut groups: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for (n, g) in names {
        groups.entry(n).or_default().push(*g);
    }
    let mut c = C {
        insts: Vec::new(),
        sets: Vec::new(),
        switches: Vec::new(),
        nregs: 0,
        cur: Mods {
            ic: flags.ignore_case,
            multi: flags.multiline,
            dotall: flags.dot_all,
        },
        unicode: flags.unicode || flags.unicode_sets,
        names: groups,
        ncap,
        meter,
    };
    c.emit(node, false)?;
    c.push(Inst::Match)?;
    Ok(Out {
        insts: c.insts,
        sets: c.sets,
        switches: c.switches,
        nregs: c.nregs,
    })
}

impl C<'_> {
    fn push(&mut self, i: Inst) -> Result<(), Error> {
        self.meter.step(1)?;
        Ok(self.meter.push(&mut self.insts, i, INST_BYTES)?)
    }

    fn pc(&self) -> u32 {
        self.insts.len() as u32
    }

    /// Alternatives keyed by their first character, matched by looking at the next character.
    /// The table is searched by the character itself, or by its canonical form when ignoring
    /// case; an alternative that is picked and fails goes on to `fallback`, so the order the
    /// specification asks for (longer strings first) is kept.
    fn dispatch(&mut self, children: &[(u32, Node)], fallback: &Node) -> Result<(), Error> {
        let (ic, unicode) = (self.cur.ic, self.unicode);
        let key = |c: u32| {
            if !ic {
                c
            } else if unicode {
                charset::canon_unicode(c)
            } else {
                charset::canon_unit(c)
            }
        };
        let mut keys: Vec<u32> = children.iter().map(|(c, _)| key(*c)).collect();
        keys.sort_unstable();
        if keys.windows(2).any(|w| w[0] == w[1]) {
            // Two alternatives that one character can start: try them in order.
            // Copying costs less than the tree did, and it is still paid for.
            self.meter.step(children.len() as u64)?;
            let mut alts: Vec<Node> = children.iter().map(|(_, n)| n.clone()).collect();
            alts.push(fallback.clone());
            return self.emit(&Node::Alt(alts), false);
        }
        let at = self.pc();
        self.push(Inst::Switch {
            table: 0,
            fallback: 0,
            ic,
        })?;
        let mut table = Vec::with_capacity(children.len());
        let mut jumps = Vec::with_capacity(children.len());
        for (c, node) in children {
            table.push((key(*c), self.pc()));
            self.emit(node, false)?;
            jumps.push(self.pc());
            self.push(Inst::Jmp(0))?;
        }
        let fb = self.pc();
        self.emit(fallback, false)?;
        let end = self.pc();
        for j in jumps {
            self.insts[j as usize] = Inst::Jmp(end);
        }
        table.sort_unstable();
        self.switches.push(table);
        self.insts[at as usize] = Inst::Switch {
            table: self.switches.len() as u32 - 1,
            fallback: fb,
            ic,
        };
        Ok(())
    }

    fn reg(&mut self) -> u32 {
        self.nregs += 1;
        self.nregs - 1
    }

    fn emit(&mut self, node: &Node, back: bool) -> Result<(), Error> {
        match node {
            Node::Empty => {}
            Node::Char(ch) => {
                let ch = *ch;
                if self.cur.ic {
                    let mut eq = Vec::new();
                    charset::equivalents(ch, self.unicode, &mut eq);
                    if eq.len() > 1 {
                        let canon = if self.unicode {
                            charset::canon_unicode(ch)
                        } else {
                            charset::canon_unit(ch)
                        };
                        self.push(Inst::CharI { c: canon, back })?;
                        return Ok(());
                    }
                }
                self.push(Inst::Char { c: ch, back })?;
            }
            Node::Dot => self.push(Inst::Any {
                dotall: self.cur.dotall,
                back,
            })?,
            Node::Class(ClassData { set, neg }) => {
                self.sets.push((set.clone(), *neg));
                self.push(Inst::Class {
                    set: self.sets.len() as u32 - 1,
                    back,
                    ic: self.cur.ic,
                })?;
            }
            Node::Strings(singles, strings) => {
                let before = self.meter.held();
                let tree = strings_node(singles, strings, back, self.meter)?;
                let made = self.meter.held() - before;
                self.emit(&tree, back)?;
                self.meter.free(made);
            }
            Node::Dispatch(children, fallback) => self.dispatch(children, fallback)?,
            Node::Seq(items) => {
                if back {
                    for n in items.iter().rev() {
                        self.emit(n, back)?;
                    }
                } else {
                    for n in items {
                        self.emit(n, back)?;
                    }
                }
            }
            Node::Alt(alts) => {
                let mut jumps = Vec::new();
                for (i, a) in alts.iter().enumerate() {
                    if i + 1 < alts.len() {
                        let split = self.pc();
                        self.push(Inst::Split {
                            first: split + 1,
                            second: 0,
                        })?;
                        self.emit(a, back)?;
                        jumps.push(self.pc());
                        self.push(Inst::Jmp(0))?;
                        let next = self.pc();
                        self.insts[split as usize] = Inst::Split {
                            first: split + 1,
                            second: next,
                        };
                    } else {
                        self.emit(a, back)?;
                    }
                }
                let end = self.pc();
                for j in jumps {
                    self.insts[j as usize] = Inst::Jmp(end);
                }
            }
            Node::Group(idx, inner) => {
                let (open, close) = (2 * idx, 2 * idx + 1);
                self.push(Inst::Save(if back { close } else { open }))?;
                self.emit(inner, back)?;
                self.push(Inst::Save(if back { open } else { close }))?;
            }
            Node::Quant {
                node,
                min,
                max,
                greedy,
                first,
                last,
            } => self.quant(node, *min, *max, *greedy, *first, *last, back)?,
            Node::Bol => self.push(Inst::Bol { multi: self.cur.multi })?,
            Node::Eol => self.push(Inst::Eol { multi: self.cur.multi })?,
            Node::WordBoundary(neg) => self.push(Inst::WordB {
                neg: *neg,
                ic: self.cur.ic,
            })?,
            Node::Modify(mods, inner) => {
                let outer = std::mem::replace(&mut self.cur, *mods);
                let r = self.emit(inner, back);
                self.cur = outer;
                r?;
            }
            Node::BackRef(n) => {
                if *n > self.ncap {
                    return Err(Error::Syntax("invalid backreference".into()));
                }
                self.push(Inst::BackRef {
                    group: *n,
                    back,
                    ic: self.cur.ic,
                })?;
            }
            Node::NamedBackRef(name) => {
                // Several groups can share a name, but at most one of them took part in the match;
                // a reference to a group that did not take part matches the empty string, so a
                // run of references matches the text of the one that did.
                let groups = self.names.get(name.as_str()).cloned().unwrap_or_default();
                if groups.is_empty() {
                    return Err(Error::Syntax("invalid named capture referenced".into()));
                }
                for group in groups {
                    self.push(Inst::BackRef {
                        group,
                        back,
                        ic: self.cur.ic,
                    })?;
                }
            }
            Node::Look { ahead, neg, node } => {
                let at = self.pc();
                self.push(Inst::LookStart { neg: *neg, end: 0 })?;
                self.emit(node, !*ahead)?;
                self.push(Inst::LookEnd)?;
                let end = self.pc();
                self.insts[at as usize] = Inst::LookStart { neg: *neg, end };
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn quant(
        &mut self,
        node: &Node,
        min: u32,
        max: u32,
        greedy: bool,
        first: u32,
        last: u32,
        back: bool,
    ) -> Result<(), Error> {
        if max == 0 {
            return Ok(());
        }
        // A loop over one character: one instruction runs it (see `Inst::Run`).
        if !back && matches!(node, Node::Char(_) | Node::Dot | Node::Class(_)) {
            let at = self.pc();
            self.emit(node, false)?;
            if self.insts.len() == at as usize + 1 {
                self.insts.insert(at as usize, Inst::Run { min, max, greedy });
                return Ok(());
            }
            unreachable!("a single character is one instruction");
        }
        let caps = (2 * first, 2 * last);
        let body = |c: &mut C, mark: Option<u32>| -> Result<(), Error> {
            if caps.1 > caps.0 {
                c.push(Inst::ResetCaps {
                    from: caps.0,
                    to: caps.1,
                })?;
            }
            if let Some(m) = mark {
                c.push(Inst::MarkPos(m))?;
            }
            c.emit(node, back)
        };
        if min == 0 && max == 1 {
            let mark = self.reg();
            let split = self.pc();
            self.push(Inst::Split { first: 0, second: 0 })?;
            body(self, Some(mark))?;
            self.push(Inst::CheckProgress(mark))?;
            let end = self.pc();
            self.insts[split as usize] = if greedy {
                Inst::Split {
                    first: split + 1,
                    second: end,
                }
            } else {
                Inst::Split {
                    first: end,
                    second: split + 1,
                }
            };
        } else if min == 0 && max == INF {
            let mark = self.reg();
            let head = self.pc();
            self.push(Inst::Split { first: 0, second: 0 })?;
            body(self, Some(mark))?;
            self.push(Inst::CheckProgress(mark))?;
            self.push(Inst::Jmp(head))?;
            let end = self.pc();
            self.insts[head as usize] = if greedy {
                Inst::Split {
                    first: head + 1,
                    second: end,
                }
            } else {
                Inst::Split {
                    first: end,
                    second: head + 1,
                }
            };
        } else {
            let counter = self.reg();
            let mark = self.reg();
            self.push(Inst::SetReg { reg: counter, val: 0 })?;
            let head = self.pc();
            self.push(Inst::Loop {
                counter,
                min,
                max,
                greedy,
                exit: 0,
            })?;
            body(self, Some(mark))?;
            self.push(Inst::Next {
                counter,
                mark,
                head,
                min,
            })?;
            let exit = self.pc();
            self.insts[head as usize] = Inst::Loop {
                counter,
                min,
                max,
                greedy,
                exit,
            };
        }
        Ok(())
    }
}

/// Strings longer than this many code points are matched one by one, outside the trie, so a
/// huge `\q{...}` cannot make the compiler recurse as deep as the string is long.
const MAX_TRIE_DEPTH: usize = 32;

/// A place in the trie, and the nodes made from it: a search tree node has room for eleven children.
const TRIE_BYTES: u64 = 11 * 40 + 6 * NODE_BYTES;

#[derive(Default)]
struct Trie {
    kids: std::collections::BTreeMap<u32, Trie>,
    end: bool,
}

/// The matcher of a class that holds strings, as a tree of the nodes the rest of the compiler
/// already knows how to emit in either direction.
///
/// The specification tries the strings longest first and then the single code points, which is
/// the order a trie gives when each node tries its longer continuations before it ends: two
/// strings that diverge cannot both match at one position, so only the order along a path
/// matters. Strings share their prefixes (or, matching backward, their suffixes), and the
/// characters that end a string at the same place collapse into one class.
fn strings_node(singles: &Set, strings: &[Vec<u32>], back: bool, meter: &Meter) -> Result<Node, Error> {
    let mut long: Vec<Vec<u32>> = Vec::new();
    let mut root = Trie::default();
    for q in strings {
        meter.step(1 + q.len() as u64)?;
        if q.len() > MAX_TRIE_DEPTH {
            meter.hold((q.len() as u64 + 1) * (NODE_BYTES + 8))?;
        }
        let q: Vec<u32> = if back {
            q.iter().rev().copied().collect()
        } else {
            q.clone()
        };
        if q.len() > MAX_TRIE_DEPTH {
            long.push(if back { q.iter().rev().copied().collect() } else { q });
            continue;
        }
        let mut at = &mut root;
        for &c in &q {
            if !at.kids.contains_key(&c) {
                meter.hold(TRIE_BYTES)?;
            }
            at = at.kids.entry(c).or_default();
        }
        at.end = true;
    }
    // The longest strings first, then the trie, then the single code points.
    long.sort_by_key(|q| std::cmp::Reverse(q.len()));
    let mut alts: Vec<Node> = long
        .into_iter()
        .map(|q| Node::Seq(q.into_iter().map(Node::Char).collect()))
        .collect();
    // The root's children that end a string with nothing after join the single code points.
    alts.extend(trie_alts(&root, back, singles));
    Ok(match alts.len() {
        0 => Node::Class(ClassData {
            set: Set::new(),
            neg: false,
        }),
        1 => alts.pop().expect("one alternative"),
        _ => Node::Alt(alts),
    })
}

/// A node with at least this many continuing children is matched by looking at the next
/// character (`Node::Dispatch`) instead of trying the children in turn.
const DISPATCH_MIN: usize = 8;

/// The alternatives at one trie node: the children that continue, each followed by what comes
/// next, then the children that end here (and `extra`, the single code points at the root) as
/// one class, then the empty match when the node ends a string.
fn trie_alts(node: &Trie, back: bool, extra: &Set) -> Vec<Node> {
    let mut alts = Vec::new();
    let mut children = Vec::new();
    let mut ends = extra.clone();
    for (&c, kid) in &node.kids {
        if kid.kids.is_empty() {
            ends.push(c, c);
            continue;
        }
        let rest = trie_alts(kid, back, &Set::new());
        let rest = if rest.len() == 1 {
            rest.into_iter().next().expect("one alternative")
        } else {
            Node::Alt(rest)
        };
        // Matching backward the nodes are emitted in reverse, so the character goes last.
        let alt = if back {
            Node::Seq(vec![rest, Node::Char(c)])
        } else {
            Node::Seq(vec![Node::Char(c), rest])
        };
        children.push((c, alt));
    }
    ends.normalize();
    let mut tail = Vec::new();
    if !ends.is_empty() {
        tail.push(Node::Class(ClassData { set: ends, neg: false }));
    }
    if node.end {
        tail.push(Node::Empty);
    }
    // Backward the character to look at is the last one of the string, not the first.
    if !back && children.len() >= DISPATCH_MIN {
        let fallback = match tail.len() {
            0 => Node::Class(ClassData {
                set: Set::new(),
                neg: false,
            }),
            1 => tail.pop().expect("one alternative"),
            _ => Node::Alt(tail),
        };
        return vec![Node::Dispatch(children, Box::new(fallback))];
    }
    alts.extend(children.into_iter().map(|(_, n)| n));
    alts.extend(tail);
    alts
}
