//! The outline of a flow: its chart as a nested list, above the chart.

use crate::chart::{note_text, undrawn};
use crate::model::{Comment, Flow, NotDrawn, Project, Step};
use crate::names::Names;
use crate::render::{call_target, inline_code};
use std::collections::BTreeMap;

/// The **Outline** of `flow`, in the file at `path`: one item per step the
/// chart draws, two spaces deeper per level, then a blank line.
pub(crate) fn outline(p: &Project, names: &Names, path: &str, flow: &Flow) -> String {
    let mut o = Outline {
        p,
        names,
        path,
        undrawn: undrawn(flow),
        out: String::new(),
    };
    o.steps(&flow.steps, 0);
    if o.out.is_empty() {
        o.out.push_str("- nothing to outline\n");
    }
    format!("**Outline**\n{}\n", o.out)
}

struct Outline<'a> {
    p: &'a Project,
    names: &'a Names,
    path: &'a str,
    undrawn: BTreeMap<(usize, usize), NotDrawn>,
    out: String,
}

impl Outline<'_> {
    fn item(&mut self, depth: usize, text: &str) {
        self.out
            .push_str(&format!("{}- {text}\n", "  ".repeat(depth)));
    }

    fn comment(&mut self, depth: usize, c: Option<&Comment>) {
        if let Some(text) = c.and_then(|c| note_text(c, self.path)) {
            self.item(depth, &format!("comment: {}", inline_code(&text)));
        }
    }

    fn steps(&mut self, steps: &[Step], depth: usize) {
        for s in steps {
            self.step(s, depth);
        }
    }

    fn step(&mut self, s: &Step, d: usize) {
        match s {
            // Drawn in line: no item of its own.
            Step::Branch {
                arms, unseen: true, ..
            } => {
                for a in arms {
                    self.steps(&a.pre, d);
                    self.steps(&a.body, d);
                    self.steps(&a.after, d);
                }
            }
            Step::Branch { head, arms, .. } => {
                let d = match head {
                    Some(h) => {
                        self.item(d, &inline_code(h));
                        d + 1
                    }
                    None => d,
                };
                for a in arms {
                    self.steps(&a.pre, d);
                    self.item(d, &a.cond.as_deref().map_or("else".into(), inline_code));
                    self.comment(d + 1, a.comment.as_ref());
                    self.steps(&a.body, d + 1);
                    self.steps(&a.after, d + 1);
                }
            }
            Step::Loop {
                header,
                comment,
                pre,
                body,
                post,
                orelse,
                ..
            } => {
                self.steps(pre, d);
                self.item(d, &format!("loop {}", inline_code(header)));
                self.comment(d + 1, comment.as_ref());
                self.steps(body, d + 1);
                self.steps(post, d + 1);
                if !orelse.is_empty() {
                    self.item(d, "loop else");
                    self.steps(orelse, d + 1);
                }
            }
            Step::Call(c) if self.undrawn.contains_key(&(c.bytes.start, c.bytes.end)) => {}
            Step::Call(c) => {
                let to = call_target(self.p, self.names, c);
                self.item(d, &format!("call {} → {to}", inline_code(&c.text)));
            }
            Step::Exit { text, .. } => self.item(d, &format!("exit {}", inline_code(text))),
            Step::Nested { name, flow, .. } => {
                self.item(d, &format!("nested {}", inline_code(name)));
                self.steps(&flow.steps, d + 1);
            }
            Step::Finally { body, .. } => {
                self.item(d, "finally");
                self.steps(body, d + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::testutil::{arm, branch, call, flow_of};
    use crate::model::Step;

    /// The outline of `steps` in an empty project.
    fn outline_of(steps: Vec<Step>) -> String {
        let r = crate::resolve::resolve(crate::source::project(std::iter::empty()));
        outline(
            r.project(),
            &crate::names::names(&r),
            "a.rs",
            &flow_of(steps),
        )
    }

    #[test]
    fn arms_of_one_branch_are_siblings() {
        let arms = (0..131)
            .map(|i| arm(Some(&format!("x == {i}")), vec![call("g")], false))
            .collect();
        let text = outline_of(vec![branch(arms, false)]);
        assert_eq!(
            text.lines().filter(|l| l.starts_with("- `x == ")).count(),
            131
        );
        assert!(
            !text.lines().any(|l| l.starts_with("    ")),
            "no arm nests under another"
        );
    }

    #[test]
    fn hostile_text_stays_in_its_code_span() {
        let text = outline_of(vec![branch(
            vec![arm(Some("a`|[[b]]#c\nd"), vec![], false)],
            false,
        )]);
        assert_eq!(text.lines().nth(1).unwrap(), "- ``a`|[[b]]#c d``");
    }
}
