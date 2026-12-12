//! The change pages: what is compared, the text list and the marked charts.

use super::diff::{Diff, Line, Mark};
use super::facts::{FnFacts, FnKey, Seg, Tgt};
use super::git::Bases;
use crate::chart::{change_chart, Marks};
use crate::model::FnId;
use crate::names::{Names, CHANGES};
use crate::render::{inline_code, link, md_text, target_words, yaml_str, Form, Page};
use crate::resolve::Resolved;
use crate::write::Links;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    LastCommit,
    ThisBranch,
}

impl Which {
    fn title(self) -> &'static str {
        match self {
            Which::LastCommit => "Last commit",
            Which::ThisBranch => "This branch",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Which::LastCommit => CHANGES[0],
            Which::ThisBranch => CHANGES[1],
        }
    }
}

/// The old side of `page`, when there is one to compare with HEAD.
pub(crate) fn base(bases: &Bases, page: Which) -> Option<&str> {
    match page {
        Which::LastCommit => bases.parent.as_deref(),
        Which::ThisBranch if bases.default.is_some() && !bases.on_default => {
            bases.merge_base.as_deref()
        }
        Which::ThisBranch => None,
    }
}

pub(crate) fn sha7(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// The line under the page title that names what is compared (header or
/// one-line state).
pub(crate) fn state_line(bases: &Result<Bases, &str>, page: Which) -> String {
    let b = match bases {
        Ok(b) => b,
        Err(line) => return (*line).to_string(),
    };
    let head = sha7(&b.head);
    let shown = b.default.as_ref().map(|d| md_text(&d.0));
    let what = match (page, &shown) {
        (Which::LastCommit, _) => "parent".to_string(),
        (Which::ThisBranch, Some(s)) => format!("merge-base with {s}"),
        (Which::ThisBranch, None) => {
            return "No default branch (no remote HEAD, main or master): nothing to compare."
                .to_string()
        }
    };
    match (base(b, page), page, shown) {
        (Some(old), _, _) => {
            let detached = if b.detached { " (detached)" } else { "" };
            format!("## Changes since {} ({what}) → {head}{detached}", sha7(old))
        }
        (None, Which::LastCommit, _) if b.shallow => {
            format!("Shallow clone: the parent of `{head}` is not fetched: nothing to compare.")
        }
        (None, Which::LastCommit, _) => format!("Root commit {head}: nothing to compare."),
        (None, Which::ThisBranch, Some(s)) if b.on_default => {
            format!("On the default branch {s}: nothing to compare.")
        }
        (None, Which::ThisBranch, s) if b.shallow => format!(
            "Shallow clone: the merge-base with {} is not fetched: nothing to compare.",
            s.unwrap_or_default()
        ),
        (None, Which::ThisBranch, s) => format!(
            "No merge-base with {}: nothing to compare.",
            s.unwrap_or_default()
        ),
    }
}

/// The page `page` holding `state` and then `body`.
pub(crate) fn page(page: Which, state: &str, body: &str) -> Page {
    let title = page.title();
    Page {
        rel_path: format!("{}.md", page.id()),
        content: format!(
            "---\ntitle: {}\ntags: [\"plaz\"]\nkind: changes\n---\n# {title}\n{state}\n{body}",
            yaml_str(title)
        ),
    }
}

/// What the chart of a changed function marks, from its lines: removed
/// items by text only (their lines and bytes are the old side's).
pub(crate) fn marks<'a>(lines: impl IntoIterator<Item = &'a Line>) -> Marks {
    let mut m = Marks::default();
    for l in lines {
        match l {
            Line::Decision {
                mark: Mark::Added,
                text,
                line,
                ..
            }
            | Line::Exit {
                mark: Mark::Added,
                text,
                line,
                ..
            } => {
                m.added.insert((*line, text.clone()));
            }
            Line::Decision {
                mark: Mark::Removed,
                text,
                ..
            }
            | Line::Exit {
                mark: Mark::Removed,
                text,
                ..
            }
            | Line::Call {
                mark: Mark::Removed,
                text,
                ..
            } => m.removed.push(text.clone()),
            Line::Call {
                mark: Mark::Added,
                bytes,
                ..
            } => {
                m.calls_added.insert(*bytes);
            }
            Line::Target { bytes, .. } => {
                m.calls_changed.insert(*bytes);
            }
            Line::Paired { new, line, .. } => {
                m.changed.insert((*line, new.clone()));
            }
            Line::Signature { .. } | Line::Wrapped { .. } | Line::OutsideCode { .. } => {}
        }
    }
    m
}

/// The HEAD build a page links into.
pub(crate) struct Head<'a> {
    pub r: &'a Resolved,
    pub names: &'a Names,
    pub links: &'a Links,
    pub facts: &'a BTreeMap<FnKey, FnFacts>,
    /// The function of each key that has a heading.
    pub ids: BTreeMap<FnKey, FnId>,
}

impl Head<'_> {
    /// A link to the function `k` in HEAD, else its name as code.
    fn link(&self, k: &FnKey) -> String {
        match self.ids.get(k) {
            Some(id) => link(self.r.project(), self.names, id),
            None => inline_code(&k.qual),
        }
    }

    fn words(&self, t: &Tgt) -> String {
        let form = match t {
            Tgt::Local { what, name } => Form::Local(what, name),
            Tgt::Resolved(k) => Form::Resolved(k),
            Tgt::OneOf(ks, outside) => Form::OneOf(ks, *outside),
            Tgt::Outside => Form::Outside,
            Tgt::Hidden => Form::Hidden,
        };
        target_words(&form, |k| self.link(k))
    }
}

/// `n word`, with an `s` unless `n` is 1.
fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// An ancestor path as a list line shows it.
fn path_text(path: &[Seg]) -> String {
    let seg = |s: &Seg| match s {
        Seg::Head(t) | Seg::Arm(t) | Seg::Loop(t) | Seg::Nested(t) => inline_code(t),
        Seg::Else(t) | Seg::LoopElse(t) => format!("else of {}", inline_code(t)),
        Seg::Finally => "finally".to_string(),
    };
    path.iter().map(seg).collect::<Vec<_>>().join(" › ")
}

/// `in <path> › `, or nothing at the top.
fn under(path: &[Seg]) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!("in {} › ", path_text(path))
    }
}

fn sign(m: Mark) -> &'static str {
    match m {
        Mark::Added => "+",
        Mark::Removed => "−",
    }
}

fn line_text(l: &Line, key: &FnKey, head: &Head) -> String {
    let code = inline_code;
    match l {
        Line::Signature { old, new } => format!("signature: {} → {}", code(old), code(new)),
        Line::Decision {
            mark, path, text, ..
        } => format!("{} decision: {}{}", sign(*mark), under(path), code(text)),
        Line::Paired { path, old, new, .. } => {
            format!("~ decision: {}{} → {}", under(path), code(old), code(new))
        }
        Line::Wrapped {
            at,
            inside,
            outside,
            decisions,
            exits,
        } => {
            let what: Vec<String> = [(*decisions, "decision"), (*exits, "exit")]
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, w)| count(n, w))
                .collect();
            let way = if *outside { "outside" } else { "inside" };
            format!(
                "{}now {way} {}: {}",
                under(at),
                path_text(inside),
                what.join(" and ")
            )
        }
        Line::Exit {
            mark, path, text, ..
        } => format!("{} exit: {}{}", sign(*mark), under(path), code(text)),
        Line::Call {
            mark: Mark::Added,
            text,
            target,
            ..
        } => format!("+ call: {} → {}", code(text), head.words(target)),
        Line::Call {
            mark: Mark::Removed,
            text,
            ..
        } => format!("− call: {}", code(text)),
        Line::Target { text, old, new, .. } => format!(
            "~ call: {}: {} → {}",
            code(text),
            head.words(old),
            head.words(new)
        ),
        Line::OutsideCode { start, end } => format!(
            "code changed outside decisions and calls: {}",
            head.links.code(&key.path, *start, *end)
        ),
    }
}

/// The last `::` segment of a qualified name.
fn short(qual: &str) -> &str {
    qual.rsplit("::").next().unwrap_or(qual)
}

/// The text under the state line of a page comparing `old` with HEAD;
/// `outside`: the files whose code or comments outside functions changed, sorted.
pub(crate) fn body(
    d: &Diff,
    old: &BTreeMap<FnKey, FnFacts>,
    outside: &[String],
    head: &Head,
) -> String {
    // A renamed function's signature line that differs only by the name
    // says what the rename line says; any other change keeps it.
    let renamed: BTreeMap<&FnKey, &FnKey> = d.renamed.iter().map(|(o, n)| (n, o)).collect();
    let changed: Vec<(&FnKey, Vec<&Line>)> = (d.changed.iter())
        .map(|c| {
            let lines = (c.lines.iter())
                .filter(|l| match (l, renamed.get(&c.key)) {
                    (Line::Signature { old, new }, Some(o)) => {
                        old.replacen(short(&o.qual), short(&c.key.qual), 1) != *new
                    }
                    _ => true,
                })
                .collect();
            (&c.key, lines)
        })
        .filter(|(_, lines): &(_, Vec<_>)| !lines.is_empty())
        .collect();
    let moved: usize = d.moved.iter().map(|m| m.2).sum();
    let mut parts: Vec<String> = [
        (changed.len(), count(changed.len(), "function") + " changed"),
        (d.added.len(), format!("{} added", d.added.len())),
        (d.removed.len(), format!("{} removed", d.removed.len())),
        (moved, format!("{moved} moved")),
        (d.renamed.len(), format!("{} renamed", d.renamed.len())),
        (
            d.comment_or_spacing_only,
            format!("{} comment or spacing only", d.comment_or_spacing_only),
        ),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(_, s)| s)
    .collect();
    for n in &d.namesakes {
        parts.push(format!(
            "{} whose one-of lists gained {}",
            count(n.functions.len(), "function"),
            inline_code(&n.name.qual)
        ));
    }
    let mut out = if parts.is_empty() {
        "No changes in function logic.\n".to_string()
    } else {
        parts.join(" · ") + "\n"
    };
    if !outside.is_empty() {
        let files: Vec<String> = outside.iter().map(|f| inline_code(f)).collect();
        out.push_str(&format!(
            "Code or comments outside functions changed in: {}.\n",
            files.join(", ")
        ));
    }
    if parts.is_empty() {
        return out;
    }
    if !d.moved.is_empty() || !d.renamed.is_empty() {
        out.push_str("\n### Moves and renames\n");
        for (from, to, n) in &d.moved {
            out.push_str(&format!(
                "- moved from {} to {}: {}\n",
                inline_code(from),
                inline_code(to),
                count(*n, "function")
            ));
        }
        for (o, n) in &d.renamed {
            let (a, b) = (inline_code(&o.qual), inline_code(&n.qual));
            out.push_str(&if o.path == n.path {
                format!("- renamed: {a} → {b} in {}\n", inline_code(&n.path))
            } else {
                format!(
                    "- renamed: {a} in {} → {b} in {}\n",
                    inline_code(&o.path),
                    inline_code(&n.path)
                )
            });
        }
    }
    // (path, start, section), sorted.
    let mut sections: Vec<(&str, usize, String)> = vec![];
    let heading = |k: &FnKey| {
        format!(
            "\n### {} — {}\n",
            inline_code(&k.path),
            inline_code(&k.qual)
        )
    };
    let full = |f: &FnFacts| {
        format!(
            "→ [[{}#{}|full page]]\n",
            head.names.page(&f.id.path),
            head.names.anchor(&f.id)
        )
    };
    for (k, lines) in changed {
        let f = &head.facts[k];
        let mut s = heading(k);
        for l in &lines {
            s.push_str(&format!("- {}\n", line_text(l, k, head)));
        }
        let file = &head.r.project().files[&k.path];
        let marks = marks(lines.iter().copied());
        if let Some(chart) = file.flows.get(&f.id.item).and_then(|flow| {
            change_chart(
                &file.code.items[f.id.item].qualified_name(),
                &k.path,
                flow,
                &marks,
            )
        }) {
            s.push('\n');
            s.push_str(&chart);
        }
        s.push_str(&full(f));
        sections.push((&k.path, f.start, s));
    }
    for k in &d.added {
        let f = &head.facts[k];
        sections.push((&k.path, f.start, heading(k) + "- + function\n" + &full(f)));
    }
    for k in &d.removed {
        sections.push((&k.path, old[k].start, heading(k) + "- − function\n"));
    }
    sections.sort();
    for (_, _, s) in sections {
        out.push_str(&s);
    }
    for n in &d.namesakes {
        out.push_str(&format!(
            "\n> [!info]- new namesake {}: {} in {} now {} one of\n",
            inline_code(&n.name.qual),
            count(n.calls, "call"),
            count(n.functions.len(), "function"),
            if n.calls == 1 { "reads" } else { "read" }
        ));
        for f in &n.functions {
            out.push_str(&format!("> - {}\n", head.link(f)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::facts::DecKind;
    use std::collections::BTreeSet;

    #[test]
    fn marks_take_new_side_bytes_only_and_removed_texts() {
        let call = |mark, text: &str, bytes| Line::Call {
            mark,
            text: text.into(),
            target: Tgt::Outside,
            line: 9,
            bytes,
        };
        let lines = [
            Line::Signature {
                old: "fn f()".into(),
                new: "fn f(a: u8)".into(),
            },
            Line::Decision {
                mark: Mark::Added,
                kind: DecKind::Arm,
                path: vec![],
                text: "a > 1".into(),
                line: 2,
            },
            Line::Decision {
                mark: Mark::Removed,
                kind: DecKind::Arm,
                path: vec![],
                text: "a > 2".into(),
                line: 3,
            },
            Line::Paired {
                kind: DecKind::Loop,
                path: vec![],
                old: "x".into(),
                new: "y".into(),
                line: 4,
            },
            Line::Exit {
                mark: Mark::Added,
                path: vec![],
                text: "return".into(),
                line: 5,
            },
            Line::Exit {
                mark: Mark::Removed,
                path: vec![],
                text: "break".into(),
                line: 6,
            },
            call(Mark::Added, "g()", (10, 13)),
            call(Mark::Removed, "h()", (20, 23)),
            Line::Target {
                text: "k()".into(),
                old: Tgt::Hidden,
                new: Tgt::Outside,
                line: 7,
                bytes: (30, 33),
            },
            Line::OutsideCode { start: 1, end: 9 },
        ];
        let m = marks(&lines);
        assert_eq!(
            m.added,
            BTreeSet::from([(2, "a > 1".to_string()), (5, "return".to_string())])
        );
        assert_eq!(m.changed, BTreeSet::from([(4, "y".to_string())]));
        assert_eq!(m.calls_added, BTreeSet::from([(10, 13)]));
        assert_eq!(m.calls_changed, BTreeSet::from([(30, 33)]));
        assert_eq!(m.removed, ["a > 2", "break", "h()"]);
    }
}
