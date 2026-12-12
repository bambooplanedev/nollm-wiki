//! The outline of a flow: its chart as a nested list, above the chart.

use crate::chart::{note_text, undrawn, walk};
use crate::model::{Arm, Comment, Flow, NotDrawn, Project, Step, Target};
use crate::names::Names;
use crate::render::{call_target, inline_code};
use std::collections::{BTreeMap, BTreeSet};

/// The **Outline** of `flow`, in the file at `path`: one item per step the
/// chart draws, two spaces deeper per level, then a blank line.
pub(crate) fn outline(p: &Project, names: &Names, path: &str, flow: &Flow) -> String {
    let (in_line, fell) = walk(flow);
    let mut o = Outline {
        p,
        names,
        path,
        undrawn: undrawn(flow),
        in_line,
        fell,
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
    /// The steps the chart draws with no node of their own (`walk`).
    in_line: BTreeSet<*const Step>,
    /// The arms the chart joins to the next arm's body (`walk`).
    fell: BTreeSet<*const Arm>,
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
        let in_line = self.in_line.contains(&std::ptr::from_ref(s));
        match s {
            // Drawn in line: no item of its own, its arms' bodies only.
            Step::Branch { arms, .. } if in_line => {
                for a in arms {
                    self.steps(&a.body, d);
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
                // `try`/`except` and `#if`/`#elif` arms are not a chain.
                let chain = head.is_none()
                    && !arms
                        .first()
                        .and_then(|a| a.cond.as_deref())
                        .is_some_and(|c| c == "try" || c.starts_with('#'));
                let text = |a: &Arm| a.cond.as_deref().map_or("else".into(), inline_code);
                for (i, a) in arms.iter().enumerate() {
                    self.steps(&a.pre, d);
                    // With no head, every arm after the first hangs off the
                    // `no` of the one before: an `else if`.
                    let item = match &a.cond {
                        Some(c) if chain && i > 0 => format!("else if {}", inline_code(c)),
                        _ => text(a),
                    };
                    self.item(d, &item);
                    self.comment(d + 1, a.comment.as_ref());
                    self.steps(&a.body, d + 1);
                    self.steps(&a.after, d + 1);
                    if let Some(next) = arms
                        .get(i + 1)
                        .filter(|_| self.fell.contains(&std::ptr::from_ref(a)))
                    {
                        self.item(d + 1, &format!("falls through to {}", text(next)));
                    }
                }
            }
            Step::Loop {
                header,
                comment,
                pre,
                body,
                post,
                orelse,
                test_after,
                once,
                endless,
                ..
            } => {
                let header = inline_code(header);
                if *test_after {
                    // The chart runs the body, then `post`, then the
                    // header's calls and its test.
                    let what = if *once {
                        "run once"
                    } else {
                        "loop, body first"
                    };
                    self.item(d, &format!("{what}: {header}"));
                    self.comment(d + 1, comment.as_ref());
                    self.steps(body, d + 1);
                    self.steps(post, d + 1);
                    self.steps(pre, d + 1);
                } else {
                    self.steps(pre, d);
                    self.item(d, &format!("loop {header}"));
                    self.comment(d + 1, comment.as_ref());
                    self.steps(body, d + 1);
                    self.steps(post, d + 1);
                }
                if !orelse.is_empty() {
                    self.item(
                        d,
                        if *endless {
                            "else, never run"
                        } else {
                            "loop else"
                        },
                    );
                    self.steps(orelse, d + 1);
                }
            }
            Step::Call(c) if self.undrawn.contains_key(&(c.bytes.start, c.bytes.end)) => {}
            Step::Call(c) => {
                let to = call_target(self.p, self.names, c);
                self.item(d, &format!("call {} → {to}", inline_code(&c.text)));
                // The chart draws an end node after it.
                if c.ends && c.target != Target::Hidden {
                    self.item(d + 1, "ends the function");
                }
            }
            Step::Exit { text, .. } => self.item(d, &format!("exit {}", inline_code(text))),
            Step::Nested { name, flow, .. } => {
                self.item(d, &format!("nested {}", inline_code(name)));
                self.steps(&flow.steps, d + 1);
            }
            Step::Finally { body, .. } if in_line => {
                self.steps(body, d);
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
    use crate::flow::testutil::{arm, branch, call, exit, flow_of, looping};
    use crate::model::{Arm, ExitKind, Local, Step, Target};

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
        assert_eq!(text.lines().filter(|l| l.contains("`x == ")).count(), 131);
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

    /// The items of the outline of `steps`, one per line.
    fn items(steps: Vec<Step>) -> Vec<String> {
        let text = outline_of(steps);
        let mut lines: Vec<String> = text.lines().skip(1).map(str::to_string).collect();
        assert_eq!(lines.pop().as_deref(), Some(""), "a blank line ends it");
        lines
    }

    const A: &str = "call `a()` → target not visible";
    const B: &str = "call `b()` → target not visible";

    fn unseen(cond: &str, body: Vec<Step>) -> Step {
        let mut a = arm(Some(cond), body, false);
        a.pre = vec![call("p")];
        a.after = vec![call("q")];
        Step::Branch {
            head: None,
            line: 1,
            arms: vec![a],
            exhaustive: false,
            breakable: false,
            unseen: true,
        }
    }

    fn finally(body: Vec<Step>) -> Step {
        Step::Finally { line: 4, body }
    }

    #[test]
    fn an_empty_body_has_nothing_to_outline() {
        assert_eq!(outline_of(vec![]), "**Outline**\n- nothing to outline\n\n");
    }

    #[test]
    fn a_loop_else_is_a_sibling_of_its_loop() {
        let mut lp = looping("go", vec![call("a")], vec![], false);
        if let Step::Loop { orelse, .. } = &mut lp {
            *orelse = vec![call("b")];
        }
        assert_eq!(
            items(vec![lp]),
            [
                "- loop `go`",
                &format!("  - {A}"),
                "- loop else",
                &format!("  - {B}")
            ]
        );
    }

    #[test]
    fn a_loop_comment_is_its_first_child() {
        let mut lp = looping("go", vec![call("a")], vec![], false);
        if let Step::Loop { comment, .. } = &mut lp {
            *comment = Some(Comment {
                text: "why".to_string(),
                start_line: 1,
                end_line: 1,
            });
        }
        assert_eq!(
            items(vec![lp]),
            ["- loop `go`", "  - comment: `why`", &format!("  - {A}")]
        );
    }

    #[test]
    fn a_nested_flow_holds_its_steps() {
        let nested = Step::Nested {
            name: "c".to_string(),
            line: 1,
            flow: flow_of(vec![call("a")]),
            at: 0..0,
            binds: None,
        };
        assert_eq!(items(vec![nested]), ["- nested `c`", &format!("  - {A}")]);
    }

    #[test]
    fn a_finally_no_path_falls_into_is_an_item() {
        let steps = vec![exit(ExitKind::Return), finally(vec![call("a")])];
        assert_eq!(
            items(steps),
            ["- exit `exit`", "- finally", &format!("  - {A}")]
        );
    }

    #[test]
    fn a_finally_a_path_falls_into_is_in_line() {
        let steps = vec![call("b"), finally(vec![call("a")])];
        assert_eq!(items(steps), [format!("- {B}"), format!("- {A}")]);
    }

    #[test]
    fn calls_the_chart_does_not_draw_are_left_out() {
        let chained = |name: &str, end: usize| {
            let mut s = call(name);
            if let Step::Call(c) = &mut s {
                c.target = Target::Outside;
                c.bytes = 0..end;
            }
            s
        };
        // `a()` is a chain step of `a().b()`.
        let steps = vec![chained("a", 3), chained("a().b", 7)];
        assert_eq!(items(steps), ["- call `a().b()` → outside the project"]);
    }

    #[test]
    fn an_unseen_branch_drawn_in_line_shows_its_bodies_only() {
        assert_eq!(
            items(vec![unseen("X", vec![call("a")])]),
            [format!("- {A}")]
        );
    }

    #[test]
    fn an_unseen_branch_that_returns_before_a_step_is_a_branch() {
        let steps = vec![unseen("X", vec![exit(ExitKind::Return)]), call("b")];
        assert_eq!(
            items(steps),
            [
                "- call `p()` → target not visible",
                "- `X`",
                "  - exit `exit`",
                "  - call `q()` → target not visible",
                &format!("- {B}"),
            ]
        );
    }

    #[test]
    fn an_arm_with_no_condition_is_else() {
        let steps = vec![branch(
            vec![
                arm(Some("k"), vec![call("a")], false),
                arm(None, vec![call("b")], false),
            ],
            false,
        )];
        assert_eq!(
            items(steps),
            ["- `k`", &format!("  - {A}"), "- else", &format!("  - {B}")]
        );
    }

    #[test]
    fn calls_in_a_condition_come_before_its_arm() {
        let mut k = arm(Some("k"), vec![call("a")], false);
        k.pre = vec![call("b")];
        assert_eq!(
            items(vec![branch(vec![k], false)]),
            [format!("- {B}"), "- `k`".to_string(), format!("  - {A}")]
        );
    }

    fn headed(head: &str, arms: Vec<Arm>) -> Step {
        Step::Branch {
            head: Some(head.to_string()),
            line: 1,
            arms,
            exhaustive: false,
            breakable: true,
            unseen: false,
        }
    }

    #[test]
    fn a_chain_reads_else_if_and_a_separate_if_does_not() {
        let chain = branch(
            vec![
                arm(Some("a"), vec![call("a")], false),
                arm(Some("b"), vec![call("b")], false),
                arm(None, vec![], false),
            ],
            false,
        );
        let apart = branch(vec![arm(Some("c"), vec![], false)], false);
        let matched = headed(
            "match x",
            vec![arm(Some("1"), vec![], false), arm(Some("2"), vec![], false)],
        );
        assert_eq!(
            items(vec![chain, apart, matched]),
            [
                "- `a`",
                &format!("  - {A}"),
                "- else if `b`",
                &format!("  - {B}"),
                "- else",
                "- `c`",
                "- `match x`",
                "  - `1`",
                "  - `2`",
            ]
        );
    }

    #[test]
    fn try_and_preprocessor_arms_are_not_an_else_if_chain() {
        let tried = branch(
            vec![
                arm(Some("try"), vec![], false),
                arm(Some("except E"), vec![], false),
            ],
            false,
        );
        let group = branch(
            vec![
                arm(Some("#if A"), vec![], false),
                arm(Some("#elif B"), vec![], false),
            ],
            false,
        );
        assert_eq!(
            items(vec![tried, group]),
            ["- `try`", "- `except E`", "- `#if A`", "- `#elif B`"]
        );
    }

    #[test]
    fn an_arm_that_falls_off_its_end_says_where_it_goes() {
        let arms = vec![
            arm(Some("case 3:"), vec![call("a")], true),
            arm(Some("case 4:"), vec![exit(ExitKind::Return)], true),
            arm(Some("case 5:"), vec![call("b")], false),
        ];
        assert_eq!(
            items(vec![headed("switch (x)", arms)]),
            [
                "- `switch (x)`",
                "  - `case 3:`",
                &format!("    - {A}"),
                "    - falls through to `case 4:`",
                "  - `case 4:`",
                "    - exit `exit`",
                "  - `case 5:`",
                &format!("    - {B}"),
            ]
        );
    }

    fn loop_with(
        f: impl FnOnce(&mut bool, &mut bool, &mut bool, &mut Vec<Step>, &mut Vec<Step>),
    ) -> Step {
        let mut lp = looping("while (go)", vec![call("a")], vec![], false);
        if let Step::Loop {
            test_after,
            once,
            endless,
            pre,
            orelse,
            ..
        } = &mut lp
        {
            f(test_after, once, endless, pre, orelse);
        }
        lp
    }

    #[test]
    fn a_loop_tested_after_its_body_lists_the_body_first() {
        let lp = loop_with(|after, _, _, pre, _| {
            *after = true;
            *pre = vec![call("b")];
        });
        assert_eq!(
            items(vec![lp]),
            [
                "- loop, body first: `while (go)`",
                &format!("  - {A}"),
                &format!("  - {B}"),
            ]
        );
        let once = loop_with(|after, once, _, _, _| (*after, *once) = (true, true));
        assert_eq!(
            items(vec![once]),
            ["- run once: `while (go)`", &format!("  - {A}")]
        );
    }

    #[test]
    fn the_else_of_an_endless_loop_is_never_run() {
        let lp = loop_with(|_, _, endless, _, orelse| {
            *endless = true;
            *orelse = vec![call("b")];
        });
        assert_eq!(
            items(vec![lp]),
            [
                "- loop `while (go)`",
                &format!("  - {A}"),
                "- else, never run",
                &format!("  - {B}"),
            ]
        );
    }

    /// `call(name)` with its call changed by `f`.
    fn call_with(name: &str, f: impl FnOnce(&mut crate::model::MapCall)) -> Step {
        let mut s = call(name);
        if let Step::Call(c) = &mut s {
            f(c);
        }
        s
    }

    #[test]
    fn a_call_that_never_returns_ends_the_function() {
        let steps = vec![
            call_with("a", |c| (c.ends, c.target) = (true, Target::Outside)),
            call_with("b", |c| c.ends = true),
        ];
        assert_eq!(
            items(steps),
            [
                "- call `a()` → outside the project",
                "  - ends the function",
                &format!("- {B}"),
            ]
        );
    }

    #[test]
    fn a_local_call_names_what_it_calls_drawn_or_not() {
        let s = call_with("c", |c| {
            c.local = Some(Local {
                name: "c".to_string(),
                what: "closure",
                at: 0..0,
            });
        });
        assert_eq!(
            items(vec![s]),
            ["- call `c()` → the closure `c` nested in this function"]
        );
    }
}
