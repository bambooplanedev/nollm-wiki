use super::*;
use crate::flow::testutil::{arm, branch, call, exit, flow_of, looping};
use crate::model::{FnId, NotDrawn};
use wiki_code::model::CallVia;

/// The node and edge lines of the chart of `steps`.
fn drawn(steps: Vec<Step>) -> Vec<String> {
    chart("f", "a.c", &flow_of(steps))
        .lines()
        .filter(|l| l.starts_with("    n"))
        .map(|l| l.trim().to_string())
        .collect()
}

fn a_breakable_k(inside: Vec<Step>) -> Step {
    looping(
        "go",
        vec![
            branch(
                vec![
                    arm(Some("k"), inside, false),
                    arm(None, vec![call("b")], false),
                ],
                true,
            ),
            call("c"),
        ],
        Vec::new(),
        false,
    )
}

#[test]
fn a_break_in_a_breakable_branch_lands_on_what_follows_the_branch() {
    let steps = vec![a_breakable_k(vec![call("a"), exit(ExitKind::Break(None))])];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1{\"go\"}",
            "n0 --> n1",
            "n2{\"k\"}",
            "n1 -->|loop| n2",
            "n3>\"a()\"]:::hidden",
            "n2 -->|yes| n3",
            "n4[\"exit\"]",
            "n3 --> n4",
            "n5>\"b()\"]:::hidden",
            "n2 -->|no| n5",
            "n6>\"c()\"]:::hidden",
            "n5 --> n6",
            "n4 --> n6",
            "n6 --> n1",
            "n7([\"end\"])",
            "n1 -->|done| n7",
        ]
    );
}

#[test]
fn a_continue_in_a_breakable_branch_goes_to_the_loop() {
    let steps = vec![a_breakable_k(vec![
        call("a"),
        exit(ExitKind::Continue(None)),
    ])];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1{\"go\"}",
            "n0 --> n1",
            "n2{\"k\"}",
            "n1 -->|loop| n2",
            "n3>\"a()\"]:::hidden",
            "n2 -->|yes| n3",
            "n4[\"exit\"]",
            "n3 --> n4",
            "n4 --> n1",
            "n5>\"b()\"]:::hidden",
            "n2 -->|no| n5",
            "n6>\"c()\"]:::hidden",
            "n5 --> n6",
            "n6 --> n1",
            "n7([\"end\"])",
            "n1 -->|done| n7",
        ]
    );
}

#[test]
fn a_break_in_a_loop_inside_a_breakable_branch_leaves_that_loop() {
    let inner = looping(
        "again",
        vec![exit(ExitKind::Break(None))],
        Vec::new(),
        false,
    );
    let steps = vec![
        branch(vec![arm(Some("k"), vec![inner, call("w")], false)], true),
        call("c"),
    ];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1{\"k\"}",
            "n0 --> n1",
            "n2{\"again\"}",
            "n1 -->|yes| n2",
            "n3[\"exit\"]",
            "n2 -->|loop| n3",
            "n4>\"w()\"]:::hidden",
            "n3 --> n4",
            "n2 -->|done| n4",
            "n5>\"c()\"]:::hidden",
            "n4 --> n5",
            "n1 -->|no| n5",
            "n6([\"end\"])",
            "n5 --> n6",
        ]
    );
}

#[test]
fn a_labelled_break_passes_through_a_breakable_branch() {
    let mut outer = a_breakable_k(vec![exit(ExitKind::Break(Some("outer".into())))]);
    if let Step::Loop { label, .. } = &mut outer {
        *label = Some("outer".into());
    }
    assert_eq!(
        drawn(vec![outer]),
        [
            "n0([\"f\"])",
            "n1{\"go\"}",
            "n0 --> n1",
            "n2{\"k\"}",
            "n1 -->|loop| n2",
            "n3[\"exit\"]",
            "n2 -->|yes| n3",
            "n4>\"b()\"]:::hidden",
            "n2 -->|no| n4",
            "n5>\"c()\"]:::hidden",
            "n4 --> n5",
            "n5 --> n1",
            "n6([\"end\"])",
            "n3 --> n6",
            "n1 -->|done| n6",
        ]
    );
}

#[test]
fn a_falling_arm_joins_the_next_arms_body_and_not_the_join() {
    let steps = vec![
        branch(
            vec![
                arm(Some("1"), vec![call("a")], true),
                arm(Some("2"), vec![call("b")], true),
            ],
            false,
        ),
        call("c"),
    ];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1{\"1\"}",
            "n0 --> n1",
            "n2>\"a()\"]:::hidden",
            "n1 -->|yes| n2",
            "n3{\"2\"}",
            "n1 -->|no| n3",
            "n4>\"b()\"]:::hidden",
            "n3 -->|yes| n4",
            "n2 --> n4",
            "n5>\"c()\"]:::hidden",
            "n4 --> n5",
            "n3 -->|no| n5",
            "n6([\"end\"])",
            "n5 --> n6",
        ]
    );
}

#[test]
fn a_test_after_loop_enters_its_body_and_tests_after_it() {
    let body = vec![
        call("a"),
        branch(
            vec![arm(Some("k"), vec![exit(ExitKind::Continue(None))], false)],
            false,
        ),
        call("b"),
    ];
    let steps = vec![looping("go", body, Vec::new(), true)];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1>\"a()\"]:::hidden",
            "n0 --> n1",
            "n2{\"k\"}",
            "n1 --> n2",
            "n3[\"exit\"]",
            "n2 -->|yes| n3",
            "n4>\"b()\"]:::hidden",
            "n2 -->|no| n4",
            "n5{\"go\"}",
            "n4 --> n5",
            "n3 --> n5",
            "n5 -->|loop| n1",
            "n6([\"end\"])",
            "n5 -->|done| n6",
        ]
    );
}

#[test]
fn a_post_runs_after_the_body_and_a_continue_before_the_header() {
    let body = vec![
        call("a"),
        branch(
            vec![arm(Some("k"), vec![exit(ExitKind::Continue(None))], false)],
            false,
        ),
        call("b"),
    ];
    let steps = vec![looping("go", body, vec![call("u")], false)];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1{\"go\"}",
            "n0 --> n1",
            "n2>\"a()\"]:::hidden",
            "n1 -->|loop| n2",
            "n3{\"k\"}",
            "n2 --> n3",
            "n4[\"exit\"]",
            "n3 -->|yes| n4",
            "n5>\"b()\"]:::hidden",
            "n3 -->|no| n5",
            "n6>\"u()\"]:::hidden",
            "n5 --> n6",
            "n4 --> n6",
            "n6 --> n1",
            "n7([\"end\"])",
            "n1 -->|done| n7",
        ]
    );
}

#[test]
fn calls_and_closures_in_a_post_are_counted() {
    let mut nested = flow_of(vec![call("n")]);
    nested.not_drawn.insert(NotDrawn::Closure, 1);
    let post = vec![
        call("u"),
        Step::Nested {
            name: "g".into(),
            line: 1,
            flow: nested,
            at: 0..0,
            binds: None,
        },
    ];
    let flow = flow_of(vec![looping("go", vec![call("a")], post, false)]);
    assert_eq!(
        coverage(&flow),
        "Coverage: 3 calls: 0 resolved, 0 one of, 0 outside, 3 hidden. Not drawn: 1 closure."
    );
}

/// A call `text` at `bytes`, reaching `target` through `via`.
fn at(text: &str, bytes: std::ops::Range<usize>, target: Target, via: CallVia) -> Step {
    let Step::Call(mut c) = call(text) else {
        unreachable!()
    };
    c.text = text.to_string();
    (c.bytes, c.target, c.site.via) = (bytes, target, via);
    Step::Call(c)
}

#[test]
fn a_hidden_chain_step_is_not_drawn_only_on_an_outside_receiver() {
    let member = || CallVia::Member(None);
    // `h(1)` is the hidden head of the chain: drawn. `h(1).a()` is outside,
    // `h(1).a().b()` hidden on it, both steps of `h(1).a().b().c()`.
    let steps = vec![
        at("h(1)", 0..4, Target::Hidden, CallVia::Bare),
        at("h(1).a()", 0..8, Target::Outside, member()),
        at("h(1).a().b()", 0..12, Target::Hidden, member()),
        at("h(1).a().b().c()", 0..16, Target::Outside, member()),
    ];
    let lines = drawn(steps.clone());
    assert!(
        lines.contains(&"n1>\"h(1)\"]:::hidden".to_string()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"n2[/\"h(1).a().b().c()\"/]".to_string()),
        "{lines:?}"
    );
    assert_eq!(lines.iter().filter(|l| !l.contains("-->")).count(), 4);
    assert_eq!(
        coverage(&flow_of(steps)),
        "Coverage: 4 calls: 0 resolved, 0 one of, 2 outside, 2 hidden. Not drawn: 2 chain step."
    );
}

fn outside(text: &str) -> Step {
    at(text, 0..0, Target::Outside, CallVia::Bare)
}

#[test]
fn a_run_of_calls_of_one_unlinked_form_is_one_node() {
    let sure = Target::Resolved(FnId {
        path: "a.rs".into(),
        item: 0,
    });
    let steps = vec![
        outside("a()"),
        outside("b()"),
        // A certain call breaks the run, as does a call of another form.
        at("c()", 0..0, sure, CallVia::Bare),
        outside("d()"),
        outside("e()"),
        call("h"),
        call("i"),
        // A decision breaks it; so does the join after it.
        branch(
            vec![arm(Some("k"), vec![outside("f()"), outside("g()")], false)],
            false,
        ),
        outside("x()"),
        outside("y()"),
    ];
    assert_eq!(
        drawn(steps),
        [
            "n0([\"f\"])",
            "n1[/\"a()<br/>b()\"/]",
            "n0 --> n1",
            "n2[\"c()\"]",
            "n1 --> n2",
            "n3[/\"d()<br/>e()\"/]",
            "n2 --> n3",
            "n4>\"h()<br/>i()\"]:::hidden",
            "n3 --> n4",
            "n5{\"k\"}",
            "n4 --> n5",
            "n6[/\"f()<br/>g()\"/]",
            "n5 -->|yes| n6",
            "n7[/\"x()<br/>y()\"/]",
            "n6 --> n7",
            "n5 -->|no| n7",
            "n8([\"end\"])",
            "n7 --> n8",
        ]
    );
}

#[test]
fn a_run_longer_than_eight_calls_is_split() {
    let steps = (0..10).map(|i| outside(&format!("s{i}()"))).collect();
    let lines = drawn(steps);
    assert_eq!(
        lines[1],
        "n1[/\"s0()<br/>s1()<br/>s2()<br/>s3()<br/>s4()<br/>s5()<br/>s6()<br/>s7()\"/]"
    );
    assert_eq!(lines[3], "n2[/\"s8()<br/>s9()\"/]");
}

#[test]
fn readable_is_the_node_cap_and_the_character_limit() {
    assert!(readable(MAX_NODES, 50_000));
    assert!(!readable(MAX_NODES + 1, 10));
    assert!(!readable(5, 50_001));
}

#[test]
fn a_chart_over_the_cap_is_one_line() {
    // start + k exits (an exit leaves no open end, so no `end` node): k + 1 nodes
    let exits = |k: usize| flow_of((0..k).map(|_| exit(ExitKind::Return)).collect());
    let at_cap = chart("f", "a.rs", &exits(MAX_NODES - 1));
    assert!(at_cap.starts_with("```mermaid\n"));
    let over = chart("f", "a.rs", &exits(MAX_NODES));
    assert_eq!(
        over,
        format!(
            "chart not drawn: 0 decisions, {} nodes; read the outline\n",
            MAX_NODES + 1
        )
    );
}

#[test]
fn a_chart_over_the_cap_counts_its_decisions() {
    // start + 25 diamonds + end
    let ifs = (0..25).map(|i| branch(vec![arm(Some(&format!("x == {i}")), vec![], false)], false));
    assert_eq!(
        chart("f", "a.rs", &flow_of(ifs.collect())),
        "chart not drawn: 25 decisions, 27 nodes; read the outline\n"
    );
}

#[test]
fn a_chart_names_its_function() {
    let text = chart("A::f<T>", "a.rs", &flow_of(vec![]));
    assert!(
        text.starts_with("```mermaid\nflowchart TD\n    accTitle: A::f<T>\n"),
        "{text}"
    );
    let text = chart("a\r\nb", "a.rs", &flow_of(vec![]));
    assert!(text.contains("    accTitle: a  b\n"), "{text}");
}

/// The node, edge, class and subgraph lines of `text`, trimmed.
fn body_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| {
            l.starts_with("    ")
                && !l.starts_with("    accTitle")
                && !l.starts_with("    classDef")
        })
        .map(|l| l.trim().to_string())
        .collect()
}

/// A certain call `name()` at bytes `i..i + 1`.
fn sure(name: &str, i: usize) -> Step {
    let target = Target::Resolved(FnId {
        path: "a.rs".into(),
        item: 0,
    });
    at(&format!("{name}()"), i..i + 1, target, CallVia::Bare)
}

#[test]
fn marks_are_in_the_node_text() {
    let mut l = looping("go", vec![], Vec::new(), false);
    if let Step::Loop { line, .. } = &mut l {
        *line = 2;
    }
    let steps = vec![
        branch(
            vec![
                arm(Some("x"), vec![call("g")], false),
                arm(None, vec![exit(ExitKind::Return)], false),
            ],
            false,
        ),
        l,
    ];
    let marks = Marks {
        added: BTreeSet::from([(1, "x".to_string()), (1, "exit".to_string())]),
        changed: BTreeSet::from([(2, "go".to_string())]),
        removed: vec!["y > 2".to_string()],
        ..Marks::default()
    };
    let text = change_chart("f", "a.rs", &flow_of(steps), &marks).unwrap();
    let lines = body_lines(&text);
    for want in [
        "n1{\"+ x\"}",
        "class n1 added",
        "n3([\"+ exit\"])",
        "class n3 added",
        "n4{\"~ go\"}",
        "class n4 changed",
        "subgraph removed [\"removed\"]",
        "n7[\"− y #gt; 2\"]:::removed",
        "end",
    ] {
        assert!(lines.contains(&want.to_string()), "{want} not in {lines:?}");
    }
    assert!(
        text.starts_with("```mermaid\nflowchart TD\n    accTitle: f\n"),
        "{text}"
    );
    for def in [
        "classDef added stroke-width:3px\n",
        "classDef changed stroke-width:3px,stroke-dasharray: 6 3\n",
        "classDef removed stroke-dasharray: 2 2,color:#666\n",
    ] {
        assert!(text.contains(def), "{def} not in {text}");
    }
}

#[test]
fn a_mark_class_is_declared_only_when_used() {
    let marks = Marks {
        calls_added: BTreeSet::from([(1, 2)]),
        ..Marks::default()
    };
    let text = change_chart("f", "a.rs", &flow_of(vec![sure("g", 1)]), &marks).unwrap();
    assert!(text.contains("classDef added"), "{text}");
    assert!(
        !text.contains("classDef changed") && !text.contains("classDef removed"),
        "{text}"
    );
}

#[test]
fn a_marked_call_does_not_join_a_run() {
    let steps = (0..3)
        .map(|i| at(&format!("g{i}()"), i..i + 1, Target::Hidden, CallVia::Bare))
        .collect();
    let marks = Marks {
        calls_changed: BTreeSet::from([(1, 2)]),
        ..Marks::default()
    };
    let lines = body_lines(&change_chart("f", "a.rs", &flow_of(steps), &marks).unwrap());
    assert_eq!(
        lines[1..8],
        [
            "n1>\"g0()\"]:::hidden",
            "n0 --> n1",
            "n2>\"~ g1()\"]:::hidden",
            "class n2 changed",
            "n1 --> n2",
            "n3>\"g2()\"]:::hidden",
            "n2 --> n3",
        ]
    );
}

#[test]
fn the_region_keeps_marks_their_decisions_and_neighbours() {
    let mut steps: Vec<Step> = (0..20).map(|i| sure(&format!("r{i}"), i)).collect();
    steps.push(branch(
        vec![arm(Some("c"), vec![sure("m", 100)], false)],
        false,
    ));
    steps.extend((0..20).map(|i| sure(&format!("s{i}"), 200 + i)));
    let marks = Marks {
        calls_added: BTreeSet::from([(100, 101)]),
        ..Marks::default()
    };
    let text = change_chart("f", "a.rs", &flow_of(steps), &marks).unwrap();
    assert_eq!(
        body_lines(&text),
        [
            "n0[\"…\"]",
            "n20[\"r19()\"]",
            "n0 --> n20",
            "n21{\"c\"}",
            "n20 --> n21",
            "n22[\"+ m()\"]",
            "class n22 added",
            "n21 -->|yes| n22",
            "n23[\"s0()\"]",
            "n22 --> n23",
            "n21 -->|no| n23",
            "n24[\"…\"]",
            "n23 --> n24",
        ]
    );
}

#[test]
fn over_the_cap_the_region_is_drawn_and_past_it_nothing() {
    let flow = flow_of(
        (0..MAX_NODES + 10)
            .map(|i| sure(&format!("r{i}"), i))
            .collect(),
    );
    let one = Marks {
        calls_changed: BTreeSet::from([(15, 16)]),
        ..Marks::default()
    };
    let text = change_chart("f", "a.rs", &flow, &one).unwrap();
    assert!(
        text.starts_with("```mermaid\nflowchart TD\n    accTitle: f\n"),
        "{text}"
    );
    assert_eq!(text.matches("[\"…\"]").count(), 2, "{text}");
    let all = Marks {
        calls_changed: (0..MAX_NODES + 10).map(|i| (i, i + 1)).collect(),
        ..Marks::default()
    };
    assert_eq!(change_chart("f", "a.rs", &flow, &all), None);
}

#[test]
fn a_decision_chain_holds_a_test_after_loop_and_the_arms_before() {
    // `go` is tested after its body: the marked call is still under it.
    // Neither `a` nor `go` is a neighbour of `m`.
    let body = vec![sure("p", 90), sure("m", 100), sure("q", 110)];
    let lp = looping("go", body, Vec::new(), true);
    let mut steps: Vec<Step> = (0..12).map(|i| sure(&format!("r{i}"), i)).collect();
    steps.push(branch(
        vec![
            arm(Some("a"), vec![sure("x", 50)], false),
            arm(None, vec![lp], false),
        ],
        false,
    ));
    steps.extend((0..12).map(|i| sure(&format!("s{i}"), 200 + i)));
    let marks = Marks {
        calls_added: BTreeSet::from([(100, 101)]),
        ..Marks::default()
    };
    let lines = body_lines(&change_chart("f", "a.rs", &flow_of(steps), &marks).unwrap());
    for want in ["n13{\"a\"}", "n18{\"go\"}"] {
        assert!(lines.contains(&want.to_string()), "{want} not in {lines:?}");
    }
}

#[test]
fn over_the_cap_with_only_removed_marks_there_is_no_chart() {
    let flow = flow_of(
        (0..MAX_NODES + 10)
            .map(|i| sure(&format!("r{i}"), i))
            .collect(),
    );
    let marks = Marks {
        removed: vec!["gone()".to_string()],
        ..Marks::default()
    };
    assert_eq!(change_chart("f", "a.rs", &flow, &marks), None);
}
