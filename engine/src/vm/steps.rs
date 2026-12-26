//! A program in steps that run one after another on one machine, and its text form, which the command-line
//! runner, the wasm32 probe and the test corpora share. A line that starts with `//@@` begins a step:
//!
//! ```text
//! //@@                  what follows is a script
//! //@@ module KEY URL   what follows is the source of a module, which is JSON if the key ends in .json;
//!                       it does not run by itself. The URL can be left out
//! //@@ alias NAME KEY   another name for a module
//! //@@ run KEY          run a module
//! ```
//!
//! Text before the first such line is a script.

use super::module::{ModuleConfig, ModuleEntry, ModuleKind};

#[derive(Clone, Debug)]
pub enum Step {
    Script(String),
    /// Run the module of this key.
    Module(String),
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub modules: ModuleConfig,
    pub steps: Vec<Step>,
    /// Give scripts a global function `evalScript(text)` that runs a text as another script, which test262 needs.
    pub eval_script: bool,
}

impl Program {
    pub fn scripts(sources: &[&str]) -> Program {
        Program {
            modules: ModuleConfig::default(),
            steps: sources.iter().map(|s| Step::Script(s.to_string())).collect(),
            eval_script: false,
        }
    }

    /// Read the text form. The error names the line that could not be read.
    pub fn parse(text: &str) -> Result<Program, String> {
        let mut out = Program::default();
        let mut head = "";
        let mut lines: Vec<&str> = Vec::new();
        let mut first = true;
        for line in text.split('\n').map(Some).chain([None]) {
            let next = match line {
                Some(l) => match l.strip_prefix("//@@") {
                    Some(rest) if rest.is_empty() || rest.starts_with(' ') => Some(rest),
                    _ => {
                        lines.push(l);
                        continue;
                    }
                },
                None => None,
            };
            let body = lines.join("\n");
            lines.clear();
            let words: Vec<&str> = head.split_whitespace().collect();
            match words[..] {
                // Nothing before the first line of a program that starts with one.
                [] if first && body.is_empty() && next.is_some() => {}
                [] => out.steps.push(Step::Script(body)),
                ["module", key] | ["module", key, _] => out.modules.entries.push(ModuleEntry {
                    key: key.to_string(),
                    source: body,
                    kind: match key.ends_with(".json") {
                        true => ModuleKind::Json,
                        false => ModuleKind::JavaScript,
                    },
                    url: words.get(2).map(|u| u.to_string()),
                }),
                ["alias", name, key] => out.modules.aliases.push((name.to_string(), key.to_string())),
                ["run", key] => out.steps.push(Step::Module(key.to_string())),
                _ => return Err(format!("//@@{head}")),
            }
            first = false;
            head = next.unwrap_or("");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(text: &str) -> String {
        let p = Program::parse(text).unwrap();
        let mut out: Vec<String> = Vec::new();
        out.extend(p.modules.entries.iter().map(|e| format!("{}={}", e.key, e.source)));
        out.extend(p.modules.aliases.iter().map(|(a, b)| format!("{a}->{b}")));
        out.extend(p.steps.iter().map(|s| match s {
            Step::Script(s) => format!("script {s:?}"),
            Step::Module(k) => format!("run {k}"),
        }));
        out.join("; ")
    }

    #[test]
    fn programs_are_read() {
        assert_eq!(shape("1"), r#"script "1""#);
        assert_eq!(shape("1\n2\n"), r#"script "1\n2\n""#);
        assert_eq!(shape("1\n//@@\n2"), r#"script "1"; script "2""#);
        assert_eq!(shape("//@@@ 1"), r#"script "//@@@ 1""#);
        assert_eq!(
            shape("//@@ module a.js\nexport {}\n//@@ alias a a.js\n//@@ run a.js"),
            "a.js=export {}; a->a.js; run a.js"
        );
        assert_eq!(
            shape("1\n//@@ module a\n//@@ run a\n//@@\n2"),
            r#"a=; script "1"; run a; script "2""#
        );
        assert!(Program::parse("//@@ nonsense").is_err());
    }
}
