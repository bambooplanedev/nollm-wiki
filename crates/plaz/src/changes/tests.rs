use super::diff::{compare, diff, pair_by_identity, FnChange, Line, Mark, MIN_RENAME_BODY};
use super::facts::{facts, params, DecKind, FnFacts, FnKey, Seg, Tgt};
use std::collections::BTreeMap;

fn facts_of(files: &[(&str, &str)]) -> BTreeMap<FnKey, FnFacts> {
    let p = crate::source::project(
        files
            .iter()
            .map(|(p, t)| ((*p).to_string(), (*t).to_string())),
    );
    facts(&crate::resolve::resolve(p))
}

/// The key of the one function at `path` named `qual`.
fn key(path: &str, qual: &str) -> FnKey {
    FnKey {
        path: path.into(),
        qual: qual.into(),
        params: String::new(),
        nth: 0,
    }
}

/// `f[key(…)]` with the only `params`/`nth` present.
fn the<'a>(f: &'a BTreeMap<FnKey, FnFacts>, k: &FnKey) -> &'a FnFacts {
    let mut all = f
        .values()
        .filter(|x| x.key.path == k.path && x.key.qual == k.qual);
    let one = all.next().expect("no such function");
    assert!(all.next().is_none(), "more than one {}", k.qual);
    one
}

#[test]
fn a_decision_path_uses_texts_never_lines() {
    let f = facts_of(&[(
        "a.rs",
        "fn f(v: Vec<u8>) {\n    let c = |x: u8| {\n        if x > 1 { g(); }\n    };\n    match v.len() {\n        0 => {}\n        _ => if v[0] > 2 { return; }\n    }\n}\n",
    )]);
    let f = the(&f, &key("a.rs", "f"));
    let paths: Vec<_> = f
        .decisions
        .iter()
        .map(|d| (d.text.as_str(), d.path.clone()))
        .collect();
    assert!(
        paths.contains(&("x > 1", vec![Seg::Nested("c".into())])),
        "{paths:?}"
    );
    assert!(
        paths.contains(&(
            "v[0] > 2",
            vec![Seg::Head("match v.len()".into()), Seg::Arm("_".into())]
        )),
        "{paths:?}"
    );
    assert_eq!(
        f.exits[0].path,
        [
            Seg::Head("match v.len()".into()),
            Seg::Arm("_".into()),
            Seg::Arm("v[0] > 2".into())
        ]
    );
}

#[test]
fn a_changed_parameter_list_keeps_the_identity() {
    let p = pair_by_identity(
        &facts_of(&[("a.rs", "fn f(a: u8) {}\n")]),
        &facts_of(&[("a.rs", "fn f(a: u8, depth: u8) {}\n")]),
    );
    assert_eq!((p.pairs.len(), p.removed.len(), p.added.len()), (1, 0, 0));
}

#[test]
fn overloads_pair_by_parameters_then_position() {
    let old = facts_of(&[(
        "a.cpp",
        "int put(int v) { return v; }\nint put(double v) { return 1; }\n",
    )]);
    let new = facts_of(&[(
        "a.cpp",
        "int put(int v) { if (v) return 2; return v; }\nint put(double v) { return 1; }\n",
    )]);
    let p = pair_by_identity(&old, &new);
    assert_eq!(p.pairs.len(), 2);
    assert!(p.pairs.iter().all(|(o, n)| o.params == n.params));
}

#[test]
fn same_named_python_defs_pair_by_position() {
    let old = facts_of(&[(
        "a.py",
        "def f(x):\n    return 1\n\ndef f(x):\n    return 2\n",
    )]);
    let new = facts_of(&[(
        "a.py",
        "def f(x):\n    return 1\n\ndef f(x):\n    if x:\n        return 3\n    return 2\n",
    )]);
    let p = pair_by_identity(&old, &new);
    let nths: Vec<_> = p.pairs.iter().map(|(o, n)| (o.nth, n.nth)).collect();
    assert_eq!(
        (nths, p.removed.len(), p.added.len()),
        (vec![(1, 1), (2, 2)], 0, 0)
    );
}

#[test]
fn params_are_the_parenthesised_list_after_the_name() {
    assert_eq!(
        params("pub fn f(a: u8,\n   b: Vec<(u8, u8)>) -> u8", "f"),
        "(a: u8, b: Vec<(u8, u8)>)"
    );
}

#[test]
fn else_loop_and_finally_segments_name_their_texts() {
    let f = facts_of(&[(
        "a.py",
        "def f(xs):\n    try:\n        for x in xs:\n            if x:\n                return 1\n            else:\n                return 2\n        else:\n            return 3\n    finally:\n        return 4\n",
    ), (
        "b.rs",
        "fn g(v: Vec<u8>) {\n    v.iter().for_each(|x| { if *x > 1 { return; } });\n}\n",
    )]);
    let exits: Vec<_> = the(&f, &key("a.py", "f"))
        .exits
        .iter()
        .map(|e| (e.text.as_str(), e.path.clone()))
        .collect();
    let lp = Seg::Loop("for x in xs".into());
    assert!(
        exits
            .iter()
            .any(|(t, p)| t.ends_with('1') && p.ends_with(&[lp.clone(), Seg::Arm("x".into())])),
        "{exits:?}"
    );
    assert!(
        exits
            .iter()
            .any(|(t, p)| t.ends_with('2') && p.ends_with(&[lp.clone(), Seg::Else("x".into())])),
        "{exits:?}"
    );
    assert!(
        exits
            .iter()
            .any(|(t, p)| t.ends_with('3') && p.ends_with(&[Seg::LoopElse("for x in xs".into())])),
        "{exits:?}"
    );
    assert!(
        exits
            .iter()
            .any(|(t, p)| t.ends_with('4') && p == &[Seg::Finally]),
        "{exits:?}"
    );
    let g = the(&f, &key("b.rs", "g"));
    assert_eq!(g.decisions[0].path, [Seg::Nested("closure".into())]);
}

#[test]
fn a_deleted_declaration_keeps_the_variants_paired() {
    let body = "#ifdef A\nvoid f() { if (a) g(); }\n#else\nvoid f() { if (b) g(); }\n#endif\n";
    let old = facts_of(&[("a.cpp", &format!("void f();\n{body}"))]);
    let new = facts_of(&[("a.cpp", body)]);
    let p = pair_by_identity(&old, &new);
    let nths: Vec<_> = p.pairs.iter().map(|(o, n)| (o.nth, n.nth)).collect();
    assert_eq!(
        (nths, p.removed.len(), p.added.len()),
        (vec![(1, 1), (2, 2)], 0, 0)
    );
}

#[test]
fn walk_paths_of_case_directive_elif_loop_ends_and_try_else() {
    let f = facts_of(&[
        (
            "a.cpp",
            "void f(int v) {\n    switch (v) {\n    case 1:\n        if (v > 0) return;\n        break;\n    }\n#ifdef A\n    if (w) g2();\n#endif\n    for (int i = 0; i < v; i = [&] { if (i > 3) return 0; return i + 1; }()) {\n        g4();\n    }\n}\n",
        ),
        (
            "b.rs",
            "fn h(v: Vec<u8>) {\n    if v.is_empty() {\n    } else if v.iter().any(|x| { if *x > 1 { return true; } false }) {\n    }\n    while v.iter().any(|x| { if *x > 2 { return true; } false }) {\n    }\n}\n",
        ),
        (
            "c.py",
            "def k(x):\n    try:\n        p6()\n    except E:\n        p7()\n    else:\n        if y:\n            return 1\n",
        ),
    ]);
    let paths = |k: &FnKey| -> Vec<(String, Vec<Seg>)> {
        let fx = the(&f, k);
        let d = fx
            .decisions
            .iter()
            .map(|d| (d.text.clone(), d.path.clone()));
        d.chain(fx.exits.iter().map(|e| (e.text.clone(), e.path.clone())))
            .collect()
    };
    let sw = Seg::Head("switch (v)".into());
    let case = Seg::Arm("case 1:".into());
    let lp = Seg::Loop(
        "for (int i = 0; i < v; i = [&] { if (i > 3) return 0; return i + 1; }())".into(),
    );
    let cl = Seg::Nested("closure".into());
    let f_paths = paths(&key("a.cpp", "f"));
    let at = |all: &[(String, Vec<Seg>)], t: &str| -> Vec<Seg> {
        all.iter().find(|(x, _)| x == t).expect(t).1.clone()
    };
    assert_eq!(at(&f_paths, "v > 0"), [sw.clone(), case.clone()]);
    assert_eq!(at(&f_paths, "break;"), [sw, case]);
    assert_eq!(at(&f_paths, "w"), [Seg::Arm("#ifdef A".into())]);
    // the update of a C `for` runs under the loop
    assert_eq!(at(&f_paths, "i > 3"), [lp, cl.clone()]);
    // an `else if` condition and a `while` header run before their arm or body
    let h_paths = paths(&key("b.rs", "h"));
    assert_eq!(
        (at(&h_paths, "*x > 1"), at(&h_paths, "*x > 2")),
        (vec![cl.clone()], vec![cl])
    );
    // Python's try `else` runs after the try body, under its arm
    let try_ = Seg::Arm("try".into());
    assert_eq!(at(&paths(&key("c.py", "k")), "y"), [try_]);
}

/// `compare` of the function `qual` of `path`, paired by identity, before
/// and after.
fn change(old: &[(&str, &str)], new: &[(&str, &str)], path: &str, qual: &str) -> FnChange {
    let (o, n) = (facts_of(old), facts_of(new));
    let p = pair_by_identity(&o, &n);
    let map: BTreeMap<FnKey, FnKey> = p.pairs.iter().cloned().collect();
    let (ok, nk) = p
        .pairs
        .iter()
        .find(|(_, k)| k.path == path && k.qual == qual)
        .expect("no such pair");
    compare(&o[ok], &n[nk], &map)
}

fn rs(old: &str, new: &str) -> FnChange {
    change(&[("a.rs", old)], &[("a.rs", new)], "a.rs", "f")
}

fn bytes_of(src: &str, call: &str) -> (usize, usize) {
    let at = src.rfind(call).expect(call);
    (at, at + call.len())
}

#[test]
fn an_added_condition_is_one_added_decision_with_its_path() {
    let c = rs(
        "fn f(x: u8, y: bool) {\n    if x > 1 {\n        if y {\n            g();\n        }\n    }\n}\n",
        "fn f(x: u8, y: bool) {\n    if x > 1 {\n        if y {\n            g();\n            if z {}\n        }\n    }\n}\n",
    );
    assert_eq!(
        c.lines,
        [Line::Decision {
            mark: Mark::Added,
            kind: DecKind::Arm,
            path: vec![Seg::Arm("x > 1".into()), Seg::Arm("y".into())],
            text: "z".into(),
            line: 5,
        }]
    );
}

#[test]
fn a_line_shift_above_a_closure_changes_nothing() {
    let old = "fn f(v: Vec<u8>) {\n    let c = |x: u8| {\n        if x > 1 { g(); }\n    };\n    c(1);\n}\n";
    let c = rs(old, &format!("\n\n\n{old}"));
    assert_eq!((c.lines, c.comment_or_spacing_only), (vec![], false));
}

#[test]
fn a_changed_parameter_list_is_one_signature_line() {
    let sig = Line::Signature {
        old: "fn f(a: u8)".into(),
        new: "fn f(a: u8, depth: u8)".into(),
    };
    let c = rs("fn f(a: u8) {}\n", "fn f(a: u8, depth: u8) {}\n");
    assert_eq!(c.lines, std::slice::from_ref(&sig));
    // the body changed too: the signature does not hide it
    let c = rs(
        "fn f(a: u8) { let b = 1; }\n",
        "fn f(a: u8, depth: u8) { let b = 2; }\n",
    );
    assert_eq!(c.lines, [sig, Line::OutsideCode { start: 1, end: 1 }]);
}

#[test]
fn calls_are_a_multiset_without_paths() {
    let old = "fn f(x: bool) {\n    if x {\n        g();\n    } else {\n    }\n}\n";
    let moved = "fn f(x: bool) {\n    if x {\n    } else {\n        g();\n    }\n}\n";
    assert_eq!(
        rs(old, moved).lines,
        [Line::OutsideCode { start: 1, end: 6 }]
    );
    let twice = "fn f(x: bool) {\n    if x {\n        g();\n    } else {\n        g();\n    }\n}\n";
    assert_eq!(
        rs(old, twice).lines,
        [Line::Call {
            mark: Mark::Added,
            text: "g()".into(),
            target: Tgt::Outside,
            line: 5,
            bytes: bytes_of(twice, "g()"),
        }]
    );
}

#[test]
fn a_new_target_of_the_same_call_text_is_one_target_line() {
    let f = "fn f() {\n    helper();\n}\n";
    let c = change(
        &[("a.rs", f)],
        &[("a.rs", f), ("b.rs", "fn helper() {}\n")],
        "a.rs",
        "f",
    );
    assert_eq!(
        c.lines,
        [Line::Target {
            text: "helper()".into(),
            old: Tgt::Outside,
            new: Tgt::Resolved(FnKey {
                path: "b.rs".into(),
                qual: "helper".into(),
                params: "()".into(),
                nth: 1,
            }),
            line: 2,
            bytes: bytes_of(f, "helper()"),
        }]
    );
}

#[test]
fn old_targets_are_compared_through_the_map() {
    let src = "fn f() {\n    helper();\n}\n";
    let (mut o, mut n) = (facts_of(&[("a.rs", src)]), facts_of(&[("a.rs", src)]));
    let (o, n) = (
        o.values_mut().next().unwrap(),
        n.values_mut().next().unwrap(),
    );
    let at = |p: &str| FnKey {
        path: p.into(),
        qual: "helper".into(),
        params: "()".into(),
        nth: 1,
    };
    o.calls[0].target = Tgt::OneOf(vec![at("x.rs"), at("b.rs")], false);
    n.calls[0].target = Tgt::OneOf(vec![at("a.rs"), at("c.rs")], false);
    let map = BTreeMap::from([(at("x.rs"), at("a.rs")), (at("b.rs"), at("c.rs"))]);
    assert_eq!(compare(o, n, &map).lines, []);
    assert_eq!(compare(o, n, &BTreeMap::new()).lines.len(), 1);
}

#[test]
fn equal_decisions_are_a_multiset() {
    let one = "    v.iter().for_each(|x| if *x > 1 { g(); });\n";
    let c = rs(
        &format!("fn f(v: Vec<u8>) {{\n{one}{one}}}\n"),
        &format!("fn f(v: Vec<u8>) {{\n{one}}}\n"),
    );
    let decisions: Vec<_> = c
        .lines
        .into_iter()
        .filter(|l| matches!(l, Line::Decision { .. }))
        .collect();
    assert_eq!(
        decisions,
        [Line::Decision {
            mark: Mark::Removed,
            kind: DecKind::Arm,
            path: vec![Seg::Nested("closure".into())],
            text: "*x > 1".into(),
            line: 3,
        }]
    );
}

#[test]
fn lines_run_decisions_by_path_then_exits_then_calls() {
    let new = "fn f(x: u8) {\n    if a {\n        while c {}\n    }\n    if x > 1 {\n        return;\n    }\n    h();\n    g();\n}\n";
    let c = rs(
        "fn f(x: u8) {\n    if a {\n        if b {}\n    }\n    g();\n}\n",
        new,
    );
    let a = || vec![Seg::Arm("a".into())];
    assert_eq!(
        c.lines,
        [
            Line::Decision {
                mark: Mark::Added,
                kind: DecKind::Arm,
                path: vec![],
                text: "x > 1".into(),
                line: 5,
            },
            Line::Decision {
                mark: Mark::Removed,
                kind: DecKind::Arm,
                path: a(),
                text: "b".into(),
                line: 3,
            },
            Line::Decision {
                mark: Mark::Added,
                kind: DecKind::Loop,
                path: a(),
                text: "while c".into(),
                line: 3,
            },
            Line::Exit {
                mark: Mark::Added,
                path: vec![Seg::Arm("x > 1".into())],
                text: "return".into(),
                line: 6,
            },
            Line::Call {
                mark: Mark::Added,
                text: "h()".into(),
                target: Tgt::Outside,
                line: 8,
                bytes: bytes_of(new, "h()"),
            },
        ]
    );
}

#[test]
fn code_outside_decisions_and_calls_is_one_line() {
    let c = rs(
        "fn f() {\n    let a = 1;\n}\n",
        "fn f() {\n    let a = 2;\n}\n",
    );
    assert_eq!(c.lines, [Line::OutsideCode { start: 1, end: 3 }]);
}

#[test]
fn a_comment_or_spacing_only_change_has_no_line() {
    let c = rs(
        "fn f() {\n    // one\n    g();\n}\n",
        "fn f() {\n    // two\n    g();\n}\n",
    );
    assert_eq!((c.lines, c.comment_or_spacing_only), (vec![], true));
}

#[test]
fn a_python_dedent_is_listed() {
    let c = change(
        &[("a.py", "def f(x):\n    if x:\n        g()\n        h()\n")],
        &[("a.py", "def f(x):\n    if x:\n        g()\n    h()\n")],
        "a.py",
        "f",
    );
    assert_eq!(c.lines, [Line::OutsideCode { start: 1, end: 4 }]);
}

fn diff_of(old: &[(&str, &str)], new: &[(&str, &str)]) -> super::diff::Diff {
    diff(&facts_of(old), &facts_of(new))
}

const LIB: (&str, &str) = ("src/lib.rs", "mod a;\nmod b;\nmod c;\n");

#[test]
fn a_moved_function_is_one_line_per_file_pair_and_its_callers_are_silent() {
    let fns = "pub fn helper() {\n    let x = 1;\n}\npub fn other() {\n    let y = 2;\n}\n";
    let d = diff_of(
        &[
            LIB,
            ("src/a.rs", fns),
            (
                "src/b.rs",
                "fn run() {\n    crate::a::helper();\n    crate::a::other();\n}\n",
            ),
        ],
        &[
            LIB,
            ("src/c.rs", fns),
            (
                "src/b.rs",
                "fn run() {\n    crate::c::helper();\n    crate::c::other();\n}\n",
            ),
        ],
    );
    assert_eq!(d.moved, [("src/a.rs".into(), "src/c.rs".into(), 2)]);
    assert_eq!((d.added.len(), d.removed.len()), (0, 0));
    let [run] = &d.changed[..] else {
        panic!("{:?}", d.changed)
    };
    assert_eq!(run.key.qual, "run");
    assert!(
        run.lines.iter().all(|l| matches!(l, Line::Call { .. })),
        "{:?}",
        run.lines
    );
}

#[test]
fn a_pure_move_lists_no_caller() {
    let d = diff_of(
        &[
            LIB,
            ("src/a.rs", "pub fn helper() {\n    let x = 1;\n}\n"),
            (
                "src/b.rs",
                "use crate::a::helper;\nfn run() {\n    helper();\n}\n",
            ),
        ],
        &[
            LIB,
            ("src/c.rs", "pub fn helper() {\n    let x = 1;\n}\n"),
            (
                "src/b.rs",
                "use crate::c::helper;\nfn run() {\n    helper();\n}\n",
            ),
        ],
    );
    assert_eq!(
        (d.changed, d.moved),
        (vec![], vec![("src/a.rs".into(), "src/c.rs".into(), 1)])
    );
}

#[test]
fn a_caller_of_a_moved_prototype_is_silent() {
    let run = |h: &str| format!("#include \"{h}\"\nvoid run() {{ helper(); }}\n");
    let d = diff_of(
        &[("a.h", "void helper();\n"), ("b.cpp", &run("a.h"))],
        &[("c.h", "void helper(int x = 0);\n"), ("b.cpp", &run("c.h"))],
    );
    assert_eq!(d.changed, []);
}

/// A body of more than `MIN_RENAME_BODY` characters when `long`.
fn body(long: bool) -> String {
    let n = if long { MIN_RENAME_BODY / 5 } else { 2 };
    "    let v = 1;\n".repeat(n)
}

#[test]
fn a_rename_needs_a_unique_body_above_the_minimum() {
    for long in [true, false] {
        let b = body(long);
        let d = diff_of(
            &[("a.rs", &format!("fn f() {{\n{b}}}\n"))],
            &[("b.rs", &format!("fn g() {{\n{b}}}\n"))],
        );
        let names = |ks: &[FnKey]| ks.iter().map(|k| k.qual.clone()).collect::<Vec<_>>();
        let renamed: Vec<_> = d
            .renamed
            .iter()
            .map(|(o, n)| (o.qual.as_str(), n.path.as_str(), n.qual.as_str()))
            .collect();
        if long {
            assert_eq!(renamed, [("f", "b.rs", "g")]);
            assert!(d.added.is_empty() && d.removed.is_empty());
        } else {
            assert_eq!(renamed, []);
            assert_eq!(
                (names(&d.removed), names(&d.added)),
                (vec!["f".to_string()], vec!["g".to_string()])
            );
        }
    }
}

#[test]
fn two_bodies_alike_are_no_rename() {
    let b = body(true);
    let d = diff_of(
        &[("a.rs", &format!("fn f() {{\n{b}}}\nfn h() {{\n{b}}}\n"))],
        &[("a.rs", &format!("fn g() {{\n{b}}}\n"))],
    );
    assert_eq!((d.renamed.len(), d.removed.len(), d.added.len()), (0, 2, 1));
}

#[test]
fn an_overload_with_new_parameters_is_paired_not_moved() {
    let d = diff_of(
        &[(
            "a.cpp",
            "int put(int v) { return v; }\nint put(double v) { return 1; }\n",
        )],
        &[(
            "a.cpp",
            "int put(int v) { return v; }\nint put(long v) { return 1; }\n",
        )],
    );
    assert_eq!((d.moved, d.added, d.removed), (vec![], vec![], vec![]));
    let lines: Vec<_> = d.changed.iter().flat_map(|c| &c.lines).collect();
    assert!(
        matches!(&lines[..], [Line::Signature { new, .. }] if new == "int put(long v)"),
        "{lines:?}"
    );
}

#[test]
fn a_moved_function_with_a_new_condition_lists_it_under_the_new_key() {
    let run = |m: &str| format!("use crate::{m}::helper;\nfn run() {{\n    helper();\n}}\n");
    let d = diff_of(
        &[
            LIB,
            ("src/a.rs", "pub fn helper() {\n    let x = 1;\n}\n"),
            ("src/b.rs", &run("a")),
        ],
        &[
            LIB,
            (
                "src/c.rs",
                "pub fn helper() {\n    let x = 1;\n    if x > 1 {}\n}\n",
            ),
            ("src/b.rs", &run("c")),
        ],
    );
    assert_eq!(d.moved, [("src/a.rs".into(), "src/c.rs".into(), 1)]);
    let [c] = &d.changed[..] else {
        panic!("{:?}", d.changed)
    };
    assert_eq!(
        (c.key.path.as_str(), c.key.qual.as_str()),
        ("src/c.rs", "helper")
    );
    assert_eq!(
        c.lines,
        [Line::Decision {
            mark: Mark::Added,
            kind: DecKind::Arm,
            path: vec![],
            text: "x > 1".into(),
            line: 3,
        }]
    );
}

#[test]
fn an_edited_condition_is_paired() {
    let c = rs(
        "fn f(qty: u8, limit: u8) {\n    if qty > limit {\n        g();\n    }\n}\n",
        "fn f(qty: u8, limit: u8) {\n    if qty >= limit {\n        g();\n    }\n}\n",
    );
    assert_eq!(
        c.lines,
        [Line::Paired {
            kind: DecKind::Arm,
            path: vec![],
            old: "qty > limit".into(),
            new: "qty >= limit".into(),
            line: 2,
        }]
    );
}

#[test]
fn a_condition_whose_text_exists_elsewhere_is_not_paired() {
    let c = rs(
        "fn f() {\n    if a {}\n    if c {\n        if b {}\n    }\n}\n",
        "fn f() {\n    if b {}\n    if c {\n        if b {}\n    }\n}\n",
    );
    let dec = |mark, text: &str| Line::Decision {
        mark,
        kind: DecKind::Arm,
        path: vec![],
        text: text.into(),
        line: 2,
    };
    assert_eq!(c.lines, [dec(Mark::Removed, "a"), dec(Mark::Added, "b")]);
    // the old text still found on the new side
    let c = rs(
        "fn f() {\n    if a {}\n    if c {\n        if a {}\n    }\n}\n",
        "fn f() {\n    if b {}\n    if c {\n        if a {}\n    }\n}\n",
    );
    assert_eq!(c.lines, [dec(Mark::Removed, "a"), dec(Mark::Added, "b")]);
}

#[test]
fn arm_and_loop_are_never_paired() {
    let c = rs(
        "fn f() {\n    if x {}\n}\n",
        "fn f() {\n    while x2 {}\n}\n",
    );
    assert_eq!(
        c.lines,
        [
            Line::Decision {
                mark: Mark::Removed,
                kind: DecKind::Arm,
                path: vec![],
                text: "x".into(),
                line: 2,
            },
            Line::Decision {
                mark: Mark::Added,
                kind: DecKind::Loop,
                path: vec![],
                text: "while x2".into(),
                line: 2,
            },
        ]
    );
}

const NESTED: &str =
    "if a {\n    if b {\n        if c {\n            return;\n        }\n    }\n}\n";

/// `f` with `NESTED` as its body, wrapped in `if limit > 0` when `wrapped`.
fn nested(wrapped: bool) -> String {
    let (open, close, pad) = if wrapped {
        ("    if limit > 0 {\n", "    }\n", "        ")
    } else {
        ("", "", "    ")
    };
    let body = NESTED.replace('\n', &format!("\n{pad}"));
    let body = format!("{pad}{}\n", body.trim_end());
    format!("fn f(limit: u8) {{\n{open}{body}{close}}}\n")
}

fn wrap(outside: bool) -> Line {
    Line::Wrapped {
        at: vec![],
        inside: vec![Seg::Arm("limit > 0".into())],
        outside,
        decisions: 3,
        exits: 1,
    }
}

#[test]
fn a_two_line_wrap_is_one_line() {
    let c = rs(&nested(false), &nested(true));
    assert_eq!(
        c.lines,
        [
            Line::Decision {
                mark: Mark::Added,
                kind: DecKind::Arm,
                path: vec![],
                text: "limit > 0".into(),
                line: 2,
            },
            wrap(false),
        ]
    );
}

#[test]
fn an_unwrap_is_one_line() {
    let c = rs(&nested(true), &nested(false));
    assert_eq!(
        c.lines,
        [
            Line::Decision {
                mark: Mark::Removed,
                kind: DecKind::Arm,
                path: vec![],
                text: "limit > 0".into(),
                line: 2,
            },
            wrap(true),
        ]
    );
}

#[test]
fn a_decision_moved_to_another_arm_is_one_line_under_the_common_parent() {
    let c = rs(
        "fn f() {\n    if p {\n        if x {\n            if a {}\n        }\n        if y {}\n    }\n}\n",
        "fn f() {\n    if p {\n        if x {}\n        if y {\n            if a {}\n        }\n    }\n}\n",
    );
    assert_eq!(
        c.lines,
        [Line::Wrapped {
            at: vec![Seg::Arm("p".into())],
            inside: vec![Seg::Arm("y".into())],
            outside: false,
            decisions: 1,
            exits: 0,
        }]
    );
}

fn arm(mark: Mark, path: &[&str], text: &str, line: usize) -> Line {
    Line::Decision {
        mark,
        kind: DecKind::Arm,
        path: path.iter().map(|p| Seg::Arm((*p).into())).collect(),
        text: text.into(),
        line,
    }
}

#[test]
fn a_wrapper_is_never_paired_with_a_removed_sibling() {
    let old = nested(false).replacen("{\n", "{\n    if z {}\n", 1);
    let c = rs(&old, &nested(true));
    assert_eq!(
        c.lines,
        [
            arm(Mark::Removed, &[], "z", 2),
            arm(Mark::Added, &[], "limit > 0", 2),
            wrap(false),
        ]
    );
}

#[test]
fn a_decision_added_inside_a_wrap_is_listed_apart() {
    let new = nested(true).replacen("limit > 0 {\n", "limit > 0 {\n        if d {}\n", 1);
    let c = rs(&nested(false), &new);
    assert_eq!(
        c.lines,
        [
            arm(Mark::Added, &[], "limit > 0", 2),
            arm(Mark::Added, &["limit > 0"], "d", 3),
            wrap(false),
        ]
    );
}

#[test]
fn a_wrapped_decision_whose_text_changed_stays_listed() {
    let c = rs(
        "fn f() {\n    if a {}\n    if b {}\n}\n",
        "fn f() {\n    if w {\n        if a {}\n        if b2 {}\n    }\n}\n",
    );
    assert_eq!(
        c.lines,
        [
            arm(Mark::Added, &[], "w", 2),
            arm(Mark::Removed, &[], "b", 3),
            arm(Mark::Added, &["w"], "b2", 4),
            Line::Wrapped {
                at: vec![],
                inside: vec![Seg::Arm("w".into())],
                outside: false,
                decisions: 1,
                exits: 0,
            },
        ]
    );
}

#[test]
fn pairing_needs_one_and_one_under_one_parent() {
    let c = rs(
        "fn f() {\n    if a {}\n    if b {}\n}\n",
        "fn f() {\n    if c {}\n}\n",
    );
    assert_eq!(
        c.lines,
        [
            arm(Mark::Removed, &[], "a", 2),
            arm(Mark::Added, &[], "c", 2),
            arm(Mark::Removed, &[], "b", 3),
        ]
    );
    let c = rs(
        "fn f() {\n    if p {\n        if a {}\n    }\n    if q {}\n}\n",
        "fn f() {\n    if p {}\n    if q {\n        if b {}\n    }\n}\n",
    );
    assert_eq!(
        c.lines,
        [
            arm(Mark::Removed, &["p"], "a", 3),
            arm(Mark::Added, &["q"], "b", 4),
        ]
    );
}

const A_GET: &str = "pub struct A;\nimpl A {\n    pub fn get(&self) {}\n}\n";
const B_GET: &str = "pub struct B;\nimpl B {\n    pub fn get(&self) {}\n}\n";

fn callers(extra: &str) -> String {
    format!(
        "pub fn f1(x: &T) {{\n    x.get();\n}}\npub fn f2(x: &T) {{\n    x.get();\n}}\npub fn f3(x: &T) {{\n    x.get();\n{extra}}}\n"
    )
}

#[test]
fn a_new_namesake_groups_the_functions_it_only_joins() {
    let c = callers("");
    let d = diff_of(
        &[("a.rs", A_GET), ("c.rs", &c)],
        &[("a.rs", A_GET), ("b.rs", B_GET), ("c.rs", &c)],
    );
    let [get] = &d.added[..] else {
        panic!("{:?}", d.added)
    };
    assert_eq!((get.path.as_str(), get.qual.as_str()), ("b.rs", "B::get"));
    assert!(d.changed.is_empty(), "{:?}", d.changed);
    let [n] = &d.namesakes[..] else {
        panic!("{:?}", d.namesakes)
    };
    assert_eq!((&n.name, n.calls), (get, 3));
    let names: Vec<_> = n.functions.iter().map(|k| k.qual.as_str()).collect();
    assert_eq!(names, ["f1", "f2", "f3"]);
}

#[test]
fn a_function_with_another_change_stays_listed() {
    let (c, c2) = (callers(""), callers("    if cond() {}\n"));
    let d = diff_of(
        &[("a.rs", A_GET), ("c.rs", &c)],
        &[("a.rs", A_GET), ("b.rs", B_GET), ("c.rs", &c2)],
    );
    let [f3] = &d.changed[..] else {
        panic!("{:?}", d.changed)
    };
    assert_eq!(f3.key.qual, "f3");
    assert!(f3.lines.iter().any(|l| matches!(l, Line::Decision { .. })));
    assert!(f3.lines.iter().any(|l| matches!(l, Line::Target { .. })));
    let [n] = &d.namesakes[..] else {
        panic!("{:?}", d.namesakes)
    };
    assert_eq!((n.calls, n.functions.len()), (2, 2));
}

#[test]
fn git_unsets_only_the_repository_local_variables() {
    let c = super::git::command(std::path::Path::new("."), &["status"]);
    let removed: Vec<String> = c
        .get_envs()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    for k in [
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
    ] {
        assert!(removed.iter().any(|r| r == k), "{k} kept: {removed:?}");
    }
    for k in [
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_AUTHOR_DATE",
    ] {
        assert!(!removed.iter().any(|r| r == k), "{k} removed");
    }
}

#[test]
fn an_edit_beside_a_call_with_a_new_target_is_still_listed() {
    let old = "fn k(x: u8) -> u8 {\n    let y = x * 2;\n    helper(y)\n}\n";
    let new = old.replace("x * 2", "x * 7");
    let c = change(
        &[("a.rs", old)],
        &[
            ("a.rs", &new),
            ("b.rs", "pub fn helper(y: u8) -> u8 {\n    y\n}\n"),
        ],
        "a.rs",
        "k",
    );
    assert!(
        matches!(
            c.lines[..],
            [Line::Target { .. }, Line::OutsideCode { start: 1, end: 4 }]
        ),
        "{:?}",
        c.lines
    );
    // a new target alone is no code change
    let c = change(
        &[("a.rs", old)],
        &[
            ("a.rs", old),
            ("b.rs", "pub fn helper(y: u8) -> u8 {\n    y\n}\n"),
        ],
        "a.rs",
        "k",
    );
    assert!(
        matches!(c.lines[..], [Line::Target { .. }]),
        "{:?}",
        c.lines
    );
}

fn paired(kind: DecKind, path: &[&str], old: &str, new: &str, line: usize) -> Line {
    Line::Paired {
        kind,
        path: path.iter().map(|p| Seg::Arm((*p).into())).collect(),
        old: old.into(),
        new: new.into(),
        line,
    }
}

#[test]
fn an_edited_condition_with_children_is_one_paired_line() {
    let old = "fn f(p: u8, q: bool) {\n    if p == 0 {\n        if q {\n            g();\n        }\n        return;\n    } else {\n        return;\n    }\n}\n";
    let c = rs(old, &old.replace("p == 0", "p != 0"));
    assert_eq!(c.lines, [paired(DecKind::Arm, &[], "p == 0", "p != 0", 2)]);
}

#[test]
fn an_edited_loop_header_with_a_nested_decision_is_one_paired_line() {
    let old = "fn f(i: u8, n: u8, x: bool) {\n    while i < n {\n        if x {\n            break;\n        }\n    }\n}\n";
    let c = rs(old, &old.replace("i < n", "i <= n"));
    assert_eq!(
        c.lines,
        [paired(DecKind::Loop, &[], "while i < n", "while i <= n", 2)]
    );
}

#[test]
fn nested_edited_conditions_are_two_paired_lines() {
    let old = "fn f(p: u8, q: u8) {\n    if p == 0 {\n        if q == 1 {\n            return;\n        }\n    }\n}\n";
    let new = old.replace("p == 0", "p != 0").replace("q == 1", "q != 1");
    assert_eq!(
        rs(old, &new).lines,
        [
            paired(DecKind::Arm, &[], "p == 0", "p != 0", 2),
            paired(DecKind::Arm, &["p != 0"], "q == 1", "q != 1", 3),
        ]
    );
}

#[test]
fn a_wrap_of_exits_beside_a_removed_condition_stays_a_wrap() {
    let c = rs(
        "fn f(limit: u8) {\n    if z {}\n    return;\n}\n",
        "fn f(limit: u8) {\n    if limit > 0 {\n        return;\n    }\n}\n",
    );
    assert_eq!(
        c.lines,
        [
            arm(Mark::Removed, &[], "z", 2),
            arm(Mark::Added, &[], "limit > 0", 2),
            Line::Wrapped {
                at: vec![],
                inside: vec![Seg::Arm("limit > 0".into())],
                outside: false,
                decisions: 0,
                exits: 1,
            },
        ]
    );
}
