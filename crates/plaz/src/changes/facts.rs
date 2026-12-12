//! Per-function facts as compared: decisions, exits and calls, each with
//! the texts of its ancestors, and the function's identity.

use crate::model::{CodeHash, ExitKind, FnId, Step, Target};
use crate::resolve::Resolved;
use std::collections::BTreeMap;

/// A function's identity: file path, qualified name, parameter list, and
/// its position among charted functions sharing the first three (1-based;
/// 0 for an item without a chart, such as a declaration).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FnKey {
    pub path: String,
    pub qual: String,
    pub params: String,
    pub nth: usize,
}

/// One step of an ancestor path: a condition or header text, never a line.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seg {
    Head(String),
    Arm(String),
    /// The else arm: the first condition of its branch.
    Else(String),
    Loop(String),
    LoopElse(String),
    /// A nested flow's name, a trailing ` L<n>` cut.
    Nested(String),
    Finally,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DecKind {
    Head,
    Arm,
    Loop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExitWord {
    Return,
    Break,
    Continue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub kind: DecKind,
    pub text: String,
    pub path: Vec<Seg>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub kind: ExitWord,
    pub text: String,
    pub path: Vec<Seg>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// The call as shown.
    pub text: String,
    /// The call as written, on one line: what calls compare and pair on.
    pub whole: String,
    pub target: Tgt,
    pub bytes: (usize, usize),
    pub line: usize,
}

/// A call target as compared: functions by key, so two builds compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tgt {
    Resolved(FnKey),
    /// The candidates, sorted, and whether it may be outside the project.
    OneOf(Vec<FnKey>, bool),
    Outside,
    Hidden,
    /// A closure or nested function of the same chart, called by name.
    Local {
        what: &'static str,
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnFacts {
    pub key: FnKey,
    pub id: FnId,
    pub signature: String,
    pub start: usize,
    pub end: usize,
    pub decisions: Vec<Decision>,
    pub exits: Vec<Exit>,
    pub calls: Vec<Call>,
    pub hash: CodeHash,
}

/// Every charted function of `r` (sections with a flow), keyed.
pub fn facts(r: &Resolved) -> BTreeMap<FnKey, FnFacts> {
    let keys = keys(r);
    let mut out = BTreeMap::new();
    for (path, file) in &r.project().files {
        for (&item, flow) in &file.flows {
            let it = &file.code.items[item];
            let id = FnId {
                path: path.clone(),
                item,
            };
            let key = keys[&id].clone();
            let mut f = FnFacts {
                key: key.clone(),
                id,
                signature: it.signature.clone(),
                start: it.start_line,
                end: it.end_line,
                decisions: vec![],
                exits: vec![],
                calls: vec![],
                hash: flow.hash,
            };
            walk(&mut f, &keys, &flow.steps, &mut vec![]);
            out.insert(key, f);
        }
    }
    out
}

/// The key of every item of every file of `r`, so each call target has one.
/// Only charted items count toward `nth`: a deleted declaration does not
/// shift the pairing of the definitions after it.
pub(crate) fn keys(r: &Resolved) -> BTreeMap<FnId, FnKey> {
    let mut out = BTreeMap::new();
    for (path, file) in &r.project().files {
        let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (item, it) in file.code.items.iter().enumerate() {
            let (qual, params) = (it.qualified_name(), params(&it.signature, &it.name));
            let nth = if file.flows.contains_key(&item) {
                let n = seen.entry((qual.clone(), params.clone())).or_default();
                *n += 1;
                *n
            } else {
                0
            };
            let key = FnKey {
                path: path.clone(),
                qual,
                params,
                nth,
            };
            out.insert(
                FnId {
                    path: path.clone(),
                    item,
                },
                key,
            );
        }
    }
    out
}

fn walk(f: &mut FnFacts, keys: &BTreeMap<FnId, FnKey>, steps: &[Step], path: &mut Vec<Seg>) {
    let under = |f: &mut FnFacts, seg: Seg, steps: &[&[Step]], path: &mut Vec<Seg>| {
        path.push(seg);
        for s in steps {
            walk(f, keys, s, path);
        }
        path.pop();
    };
    for s in steps {
        match s {
            Step::Branch {
                head, arms, line, ..
            } => {
                let depth = path.len();
                if let Some(h) = head {
                    f.decisions.push(decision(DecKind::Head, h, path, *line));
                    path.push(Seg::Head(h.clone()));
                }
                let first = arms
                    .first()
                    .and_then(|a| a.cond.clone())
                    .unwrap_or_default();
                for a in arms {
                    if let Some(c) = &a.cond {
                        f.decisions.push(decision(DecKind::Arm, c, path, a.line));
                    }
                    walk(f, keys, &a.pre, path);
                    let seg = a
                        .cond
                        .clone()
                        .map_or_else(|| Seg::Else(first.clone()), Seg::Arm);
                    under(f, seg, &[&a.body, &a.after], path);
                }
                path.truncate(depth);
            }
            Step::Loop {
                header,
                line,
                pre,
                body,
                orelse,
                post,
                ..
            } => {
                f.decisions
                    .push(decision(DecKind::Loop, header, path, *line));
                walk(f, keys, pre, path);
                under(f, Seg::Loop(header.clone()), &[body, post], path);
                under(f, Seg::LoopElse(header.clone()), &[orelse], path);
            }
            Step::Call(m) => {
                let key = |id: &FnId| keys[id].clone();
                let target = match (&m.local, &m.target) {
                    (Some(l), _) => Tgt::Local {
                        what: l.what,
                        name: l.name.clone(),
                    },
                    (None, Target::Resolved(id)) => Tgt::Resolved(key(id)),
                    (
                        None,
                        Target::OneOf {
                            candidates,
                            outside,
                        },
                    ) => {
                        let mut all: Vec<FnKey> = candidates.iter().map(key).collect();
                        all.sort();
                        Tgt::OneOf(all, *outside)
                    }
                    (None, Target::Outside) => Tgt::Outside,
                    (None, Target::Hidden) => Tgt::Hidden,
                };
                f.calls.push(Call {
                    text: m.text.clone(),
                    whole: m.whole.clone(),
                    target,
                    bytes: (m.bytes.start, m.bytes.end),
                    line: m.site.line,
                });
            }
            Step::Exit { text, line, kind } => f.exits.push(Exit {
                kind: match kind {
                    ExitKind::Return => ExitWord::Return,
                    ExitKind::Break(_) => ExitWord::Break,
                    ExitKind::Continue(_) => ExitWord::Continue,
                },
                text: text.clone(),
                path: path.clone(),
                line: *line,
            }),
            Step::Nested { name, flow, .. } => {
                under(
                    f,
                    Seg::Nested(unlined(name).to_string()),
                    &[&flow.steps],
                    path,
                );
            }
            Step::Finally { body, .. } => under(f, Seg::Finally, &[body], path),
        }
    }
}

fn decision(kind: DecKind, text: &str, path: &[Seg], line: usize) -> Decision {
    Decision {
        kind,
        text: text.to_string(),
        path: path.to_vec(),
        line,
    }
}

/// `name` with a trailing ` L<n>` cut (`closure L35` → `closure`).
fn unlined(name: &str) -> &str {
    match name.rsplit_once(" L") {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => name,
    }
}

/// `(a, b)` of `name(a, b) -> T`: from the first `(` after the name to its
/// match, whitespace runs one space. The name is matched as a whole word;
/// `""` when there is no such `(`.
pub fn params(signature: &str, name: &str) -> String {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let s = signature.as_bytes();
    let Some(at) = signature.match_indices(name).map(|(i, _)| i).find(|&i| {
        let j = i + name.len();
        (i == 0 || !word(s[i - 1])) && (j == s.len() || !word(s[j]))
    }) else {
        return String::new();
    };
    let Some(open) = signature[at + name.len()..]
        .find('(')
        .map(|o| at + name.len() + o)
    else {
        return String::new();
    };
    let mut depth = 0;
    let mut end = signature.len();
    for (i, b) in s.iter().enumerate().skip(open) {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    end = i + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    signature[open..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
