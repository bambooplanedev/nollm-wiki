use super::diff::pair_by_identity;
use super::facts::{facts, params, FnFacts, FnKey, Seg};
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
        let d = fx.decisions.iter().map(|d| (d.text.clone(), d.path.clone()));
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
