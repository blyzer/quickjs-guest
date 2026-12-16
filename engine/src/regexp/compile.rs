//! The tree to a program for the backtracking matcher.
//!
//! A lookbehind is matched backwards: its body is compiled in the opposite direction, so the
//! terms of a sequence come in reverse order and every consuming instruction reads the character
//! before the position and moves it down.

use super::charset::{self, Set};
use super::parse::{ClassData, Mods, Node, INF};
use super::{Error, Flags};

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
    Match,
}

pub struct Out {
    pub insts: Vec<Inst>,
    pub sets: Vec<(Set, bool)>,
    pub nregs: u32,
}

struct C<'a> {
    insts: Vec<Inst>,
    sets: Vec<(Set, bool)>,
    nregs: u32,
    /// The `i`, `m` and `s` flags in force at the node being compiled.
    cur: Mods,
    unicode: bool,
    names: &'a [(String, u32)],
    ncap: u32,
}

pub fn compile(node: &Node, ncap: u32, names: &[(String, u32)], flags: Flags) -> Result<Out, Error> {
    let mut c = C {
        insts: Vec::new(),
        sets: Vec::new(),
        nregs: 0,
        cur: Mods {
            ic: flags.ignore_case,
            multi: flags.multiline,
            dotall: flags.dot_all,
        },
        unicode: flags.unicode || flags.unicode_sets,
        names,
        ncap,
    };
    c.emit(node, false)?;
    c.insts.push(Inst::Match);
    Ok(Out {
        insts: c.insts,
        sets: c.sets,
        nregs: c.nregs,
    })
}

impl C<'_> {
    fn pc(&self) -> u32 {
        self.insts.len() as u32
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
                        self.insts.push(Inst::CharI { c: canon, back });
                        return Ok(());
                    }
                }
                self.insts.push(Inst::Char { c: ch, back });
            }
            Node::Dot => self.insts.push(Inst::Any {
                dotall: self.cur.dotall,
                back,
            }),
            Node::Class(ClassData { set, neg }) => {
                self.sets.push((set.clone(), *neg));
                self.insts.push(Inst::Class {
                    set: self.sets.len() as u32 - 1,
                    back,
                    ic: self.cur.ic,
                });
            }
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
                        self.insts.push(Inst::Split {
                            first: split + 1,
                            second: 0,
                        });
                        self.emit(a, back)?;
                        jumps.push(self.pc());
                        self.insts.push(Inst::Jmp(0));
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
                self.insts.push(Inst::Save(if back { close } else { open }));
                self.emit(inner, back)?;
                self.insts.push(Inst::Save(if back { open } else { close }));
            }
            Node::Quant {
                node,
                min,
                max,
                greedy,
                first,
                last,
            } => self.quant(node, *min, *max, *greedy, *first, *last, back)?,
            Node::Bol => self.insts.push(Inst::Bol { multi: self.cur.multi }),
            Node::Eol => self.insts.push(Inst::Eol { multi: self.cur.multi }),
            Node::WordBoundary(neg) => self.insts.push(Inst::WordB {
                neg: *neg,
                ic: self.cur.ic,
            }),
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
                self.insts.push(Inst::BackRef {
                    group: *n,
                    back,
                    ic: self.cur.ic,
                });
            }
            Node::NamedBackRef(name) => {
                // Several groups can share a name, but at most one of them took part in the match;
                // a reference to a group that did not take part matches the empty string, so a
                // run of references matches the text of the one that did.
                let groups: Vec<u32> = self.names.iter().filter(|(n, _)| n == name).map(|(_, g)| *g).collect();
                if groups.is_empty() {
                    return Err(Error::Syntax("invalid named capture referenced".into()));
                }
                for group in groups {
                    self.insts.push(Inst::BackRef {
                        group,
                        back,
                        ic: self.cur.ic,
                    });
                }
            }
            Node::Look { ahead, neg, node } => {
                let at = self.pc();
                self.insts.push(Inst::LookStart { neg: *neg, end: 0 });
                self.emit(node, !*ahead)?;
                self.insts.push(Inst::LookEnd);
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
        let caps = (2 * first, 2 * last);
        let body = |c: &mut C, mark: Option<u32>| -> Result<(), Error> {
            if caps.1 > caps.0 {
                c.insts.push(Inst::ResetCaps {
                    from: caps.0,
                    to: caps.1,
                });
            }
            if let Some(m) = mark {
                c.insts.push(Inst::MarkPos(m));
            }
            c.emit(node, back)
        };
        if min == 0 && max == 1 {
            let mark = self.reg();
            let split = self.pc();
            self.insts.push(Inst::Split { first: 0, second: 0 });
            body(self, Some(mark))?;
            self.insts.push(Inst::CheckProgress(mark));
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
            self.insts.push(Inst::Split { first: 0, second: 0 });
            body(self, Some(mark))?;
            self.insts.push(Inst::CheckProgress(mark));
            self.insts.push(Inst::Jmp(head));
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
            self.insts.push(Inst::SetReg { reg: counter, val: 0 });
            let head = self.pc();
            self.insts.push(Inst::Loop {
                counter,
                min,
                max,
                greedy,
                exit: 0,
            });
            body(self, Some(mark))?;
            self.insts.push(Inst::Next {
                counter,
                mark,
                head,
                min,
            });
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
