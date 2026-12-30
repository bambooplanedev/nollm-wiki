//! `kind: "tests"` and `kind: "code"` without test pages: the split, its
//! scores, the pointer line and the names-only answer.

use assert_cmd::Command;
use wiki::model::KindFilter;
use wiki::query::{Hit, Wiki};

mod common;

/// Code pages only, so a search with no kind ranks the same pages a `code`
/// search did before the split. "ledger" is in one source page and three
/// test pages: statistics over source pages alone would give it another idf.
const FILES: &[(&str, &str)] = &[
    (
        "src/ledger.rs",
        "/// Posts a ledger balance.\npub fn post_balance() {}\n",
    ),
    ("src/other.rs", "pub fn unrelated() {}\n"),
    (
        "tests/ledger_flow.rs",
        "fn ledger_balance_round_trip() { post_balance(); }\nfn only_in_tests() {}\n",
    ),
    ("tests/ledger_more.rs", "fn ledger_balance_twice() {}\n"),
    ("src/ledger_test.rs", "fn ledger_balance_case() {}\n"),
];

fn fixture() -> (tempfile::TempDir, Wiki) {
    common::compiled_wiki(FILES)
}

fn is_test(h: &Hit) -> bool {
    wiki::model::is_test_path(&h.path)
}

fn paths(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|h| h.path.as_str()).collect()
}

#[test]
fn code_leaves_out_test_pages_and_tests_keeps_only_them() {
    let (_d, w) = fixture();
    let q = "ledger balance";
    let code = w.search(q, Some(&KindFilter::Code), 10);
    assert!(
        paths(&code).contains(&"src/ledger.rs"),
        "{:?}",
        paths(&code)
    );
    assert!(!code.iter().any(is_test), "{:?}", paths(&code));
    let tests = w.search(q, Some(&KindFilter::Tests), 10);
    assert_eq!(tests.len(), 3, "{:?}", paths(&tests));
    assert!(tests.iter().all(is_test), "{:?}", paths(&tests));
    let all = w.search(q, None, 10);
    assert_eq!(all.len(), 4, "{:?}", paths(&all));
    // `code:<lang>` follows `code`.
    let rust = w.search(q, KindFilter::parse("code:rust").as_ref(), 10);
    assert_eq!(paths(&rust), ["src/ledger.rs"]);
    // The names-only lift follows the split.
    let names = w.search("ledger_balance_twice", Some(&KindFilter::Code), 10);
    assert!(!names.iter().any(is_test), "{:?}", paths(&names));
}

#[test]
fn the_split_keeps_every_score() {
    let (_d, w) = fixture();
    for q in ["ledger balance", "ledger", "post balance round trip"] {
        let all = w.search(q, None, 10);
        let score = |id: &str| all.iter().find(|h| h.id == id).map(|h| h.score);
        for kind in [KindFilter::Code, KindFilter::Tests] {
            for h in w.search(q, Some(&kind), 10) {
                assert_eq!(Some(h.score), score(&h.id), "{q:?} {kind:?} {}", h.path);
            }
        }
    }
}

#[test]
fn tests_is_a_kind_argument() {
    assert_eq!(KindFilter::parse("tests"), Some(KindFilter::Tests));
    assert!(KindFilter::EXPECTED.contains("tests"));
}

#[test]
fn code_says_when_a_test_page_would_come_first() {
    let (_d, w) = fixture();
    // Only when a test page would have been the first page.
    let mut seen = (false, false);
    for q in [
        "ledger balance",
        "post balance",
        "unrelated",
        "ledger",
        "round trip",
    ] {
        for limit in 1..=5 {
            let unsplit = w.search(q, None, limit);
            let (hits, cut) = w.search_answer(q, Some(&KindFilter::Code), None, Some(limit));
            assert_eq!(
                cut,
                unsplit.first().is_some_and(is_test),
                "{q:?} limit {limit}"
            );
            assert!(!hits.iter().any(is_test));
            if !cut && unsplit.iter().any(is_test) {
                seen.0 = true;
            }
            seen.1 |= cut;
        }
    }
    assert_eq!(seen, (true, true), "both cases occur");
    // Only `code` says it.
    for kind in [None, Some(KindFilter::Tests)] {
        let (_, cut) = w.search_answer("ledger balance", kind.as_ref(), None, Some(5));
        assert!(!cut, "{kind:?}");
    }
}

#[test]
fn a_name_only_tests_define_is_not_missing_but_in_tests() {
    let (_d, w) = fixture();
    let code = Some(&KindFilter::Code);
    for q in ["only_in_tests", "ledger_flow"] {
        let missing = w.not_found(q, code, None);
        assert_eq!(missing, [q]);
        assert_eq!(w.in_other_kind(&missing, code, None), [q]);
        assert_eq!(w.not_found(q, None, None), Vec::<String>::new(), "{q}");
        assert_eq!(
            w.not_found(q, Some(&KindFilter::Tests), None),
            Vec::<String>::new()
        );
    }
    // A name nothing defines stays plain missing.
    let missing = w.not_found("no_such_name", code, None);
    assert_eq!(missing, ["no_such_name"]);
    assert_eq!(w.in_other_kind(&missing, code, None), Vec::<String>::new());
    // Only a `code` search points at tests.
    let named = ["only_in_tests".to_string()];
    assert_eq!(w.in_other_kind(&named, None, None), Vec::<String>::new());
}

fn text(w: &Wiki, q: &str, kind: Option<&KindFilter>) -> String {
    wiki::serve::search_text(w, q, kind, None, Some(10))
}

#[test]
fn the_missing_line_says_what_the_pages_below_are() {
    let (_d, w) = fixture();
    // Ranked pages follow: they match the name's words, not the name.
    let t = text(&w, "ledger_balance", None);
    assert!(
        t.starts_with("no indexed definition of ledger_balance; the pages below match its words\n"),
        "{t}"
    );
    let t = text(&w, "ledger_balance balance_ledger", None);
    assert!(
        t.starts_with(
            "no indexed definition of ledger_balance, balance_ledger; the pages below match their words\n"
        ),
        "{t}"
    );
    // Only another name's definition follows: no claim about it.
    let t = text(&w, "ledger_nowhere post_balance", None);
    assert!(
        t.starts_with("no indexed definition of ledger_nowhere\n"),
        "{t}"
    );
    assert!(t.contains("src/ledger.rs:1-2  post_balance"), "{t}");
    // Nothing follows.
    assert_eq!(text(&w, "zq_xv", None), "no indexed definition of zq_xv\n");
}

#[test]
fn the_answer_lines_name_the_tests_kind() {
    let (_d, w) = fixture();
    let code = Some(&KindFilter::Code);
    let pointer = "tests also match";
    // The test definition itself, and no ranked pages for the name.
    let t = text(&w, "only_in_tests", code);
    let head = "only_in_tests: indexed definition in test pages only; use kind \"tests\"\n";
    assert!(t.starts_with(head), "{t}");
    assert!(
        t.contains("\n  tests/ledger_flow.rs:2-2  only_in_tests"),
        "{t}"
    );
    assert!(!t.contains("src/") && !t.contains(pointer), "{t}");
    assert_eq!(t.lines().count(), 3, "{t}");
    // A test file's module name: its page line. The source page's links to
    // the test page are not its source.
    let t = text(&w, "ledger_flow", code);
    assert!(
        t.starts_with("ledger_flow: no indexed definition, only the name of a test file or folder; use kind \"tests\"\n"),
        "{t}"
    );
    assert!(t.contains("  tests/ledger_flow.rs  "), "{t}");
    assert!(!t.contains("src/"), "{t}");
    // The other names keep their answer, ranked by their own words.
    let t = text(&w, "ledger_balance only_in_tests", code);
    assert!(t.starts_with(head), "{t}");
    assert!(
        t.contains("no indexed definition of ledger_balance; the pages below match its words\n"),
        "{t}"
    );
    assert!(t.contains("  src/ledger.rs  "), "{t}");
    let t = text(&w, "post_balance only_in_tests", code);
    assert!(t.starts_with(head), "{t}");
    assert!(t.contains("src/ledger.rs:1-2  post_balance"), "{t}");
    assert!(!t.contains("no indexed definition of"), "{t}");
    assert_eq!(text(&w, "zq", code), "no matches\n");
}

/// The mirror of the line above: under `tests`, a name only code defines is
/// not missing; the answer says where code defines it.
#[test]
fn a_name_only_code_defines_is_not_missing_under_tests() {
    let (_d, w) = fixture();
    let tests = Some(&KindFilter::Tests);
    let missing = w.not_found("post_balance", tests, None);
    assert_eq!(missing, ["post_balance"]);
    assert_eq!(w.in_other_kind(&missing, tests, None), ["post_balance"]);
    let t = text(&w, "post_balance", tests);
    assert!(
        t.starts_with("post_balance: indexed definition in code pages only; use kind \"code\"\n"),
        "{t}"
    );
    assert!(t.contains("\n  src/ledger.rs:1-2  post_balance"), "{t}");
    assert!(!t.contains("no indexed definition of"), "{t}");
    // The test pages that mention it follow, as `tests` ranked them on main.
    let (pointer, ranked) = t
        .split_once("\nthe test pages below match its words\n")
        .expect(&t);
    // No test page is a hit there; the line naming the callers in tests may be.
    assert!(!pointer.contains("\n  tests/"), "{t}");
    assert!(ranked.contains("  tests/ledger_flow.rs  "), "{t}");
    assert!(!ranked.contains("src/"), "{t}");
    // Another name keeps its own answer.
    let t = text(&w, "post_balance only_in_tests", tests);
    assert!(
        t.starts_with("post_balance: indexed definition in code pages only"),
        "{t}"
    );
    assert!(t.contains("tests/ledger_flow.rs:2-2  only_in_tests"), "{t}");
    let t = text(&w, "post_balance zq_xv", tests);
    assert!(
        t.contains("no indexed definition of zq_xv; the pages below match their words\n"),
        "{t}"
    );
    let v = json(&w, "post_balance", tests);
    assert_eq!(v[0]["code_only"], serde_json::json!(["post_balance"]));
    assert_eq!(v[0]["path"], "src/ledger.rs");
    assert_eq!(v[1]["path"], "tests/ledger_flow.rs");
    // The first ranked test page is marked, as the line answer marks it.
    assert_eq!(v[1]["pages_match_words"], true);
    assert!(v[0].get("pages_match_words").is_none(), "{}", v[0]);
    assert!(v[0].get("tests_only").is_none(), "{}", v[0]);
}

/// A name only test pages have may still be text in the code: the answer
/// counts the files that hold it, and tells a definition from a file name.
#[test]
fn a_name_only_tests_have_says_which_code_files_hold_it() {
    let (_d, w) = common::compiled_wiki(&[
        (
            "src/a.rs",
            "// Mirrors also_held.\npub fn first() -> &'static str {\n    \"paint_layers\"\n}\n",
        ),
        ("src/b.rs", "pub fn second() {} // paint_layers\n"),
        ("src/c.rs", "pub fn third() {} // paint_layers\n"),
        ("src/d.rs", "pub fn fourth() {} // paint_layers\n"),
        // Not the whole word.
        ("src/e.rs", "pub fn fifth() {} // paint_layers_old\n"),
        ("tests/paint_layers/mod.rs", "fn draws() {}\n"),
        (
            "tests/flow.rs",
            "fn only_checked() {}\nfn also_held() {}\nfn only_twice() {}\n",
        ),
    ]);
    let code = Some(&KindFilter::Code);
    let folder = "paint_layers: no indexed definition, only the name of a test file or folder; use kind \"tests\". 4 code files contain it: src/a.rs, src/b.rs, src/c.rs, … — grep for it\n";
    let held = "also_held: indexed definition in test pages only; use kind \"tests\". 1 code file contains it: src/a.rs — grep for it\n";
    let t = text(&w, "paint_layers", code);
    assert!(t.starts_with(folder), "{t}");
    assert!(t.contains("  tests/paint_layers/mod.rs  "), "{t}");
    // No ranked list of the code pages.
    assert!(!t.contains("  src/"), "{t}");
    let t = text(&w, "also_held", code);
    assert!(t.starts_with(held), "{t}");
    // Each name keeps its own facts; equal ones share a line.
    let q = "paint_layers only_checked also_held only_twice";
    let t = text(&w, q, code);
    let shared =
        "only_checked, only_twice: indexed definition in test pages only; use kind \"tests\"\n";
    assert!(t.starts_with(&format!("{folder}{shared}{held}")), "{t}");
    let v = json(&w, q, code);
    assert_eq!(v[0]["file_name_only"], serde_json::json!(["paint_layers"]));
    assert_eq!(
        v[0]["in_code_files"],
        serde_json::json!([
            {"name": "paint_layers", "count": 4, "paths": ["src/a.rs", "src/b.rs", "src/c.rs"]},
            {"name": "also_held", "count": 1, "paths": ["src/a.rs"]},
        ])
    );
    let v = json(&w, "only_checked", code);
    for k in ["file_name_only", "in_code_files"] {
        assert!(v[0].get(k).is_none(), "{k}: {}", v[0]);
    }
}

/// Without `kind`, and under `tests`, a word that is only a file's or
/// folder's name is no definition either: the answer says which code files
/// hold it instead of showing that page alone.
#[test]
fn a_file_name_found_without_kind_says_which_code_files_hold_it() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/a.rs", "pub fn first() {} // paint_layers\n"),
        ("src/b.rs", "pub fn second() {} // paint_layers\n"),
        ("src/mixer.rs", "pub fn blend() {} // mixer_notes, mixer\n"),
        ("tests/paint_layers/mod.rs", "fn draws() {}\n"),
        ("docs/mixer_notes.md", "# Notes\n\nHello.\n"),
        ("tests/unheld_flow.rs", "fn flows() {}\n"),
    ]);
    let tests = Some(&KindFilter::Tests);
    let held = "paint_layers: no indexed definition, only the name of a file or folder. 2 code files contain it: src/a.rs, src/b.rs — grep for it\n";
    for kind in [None, tests] {
        let t = text(&w, "paint_layers", kind);
        assert!(t.starts_with(held), "{t}");
        assert!(t.contains("  tests/paint_layers/mod.rs  "), "{t}");
        let v = json(&w, "paint_layers", kind);
        assert_eq!(
            v[0]["in_code_files"],
            serde_json::json!([{"name": "paint_layers", "count": 2, "paths": ["src/a.rs", "src/b.rs"]}])
        );
        // Nothing in the code holds it: nothing to say.
        let t = text(&w, "unheld_flow", kind);
        assert!(!t.contains("only the name of"), "{t}");
    }
    let t = text(&w, "mixer_notes", None);
    assert!(t.starts_with("mixer_notes: no indexed definition, only the name of a file or folder. 1 code file contains it: src/mixer.rs — grep for it\n"), "{t}");
    // A definition, a code file of that name, and words are answered as before.
    for q in ["draws", "mixer", "paint_layers first draws of it"] {
        let t = text(&w, q, None);
        assert!(!t.contains("only the name of a file"), "{q}: {t}");
    }
}

/// A name only a page outside `code` has as its file stem is not absent from
/// the code: the line counts the files that hold it.
#[test]
fn a_name_outside_the_kind_says_which_code_files_hold_it() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/a.rs", "pub fn paint_coat() {} // paint_layers\n"),
        ("src/b.rs", "pub fn second() {} // paint_layers\n"),
        ("src/c.rs", "pub fn third() {} // paint_layers\n"),
        ("src/d.rs", "pub fn fourth() {} // paint_layers\n"),
        // Not the whole word.
        ("src/e.rs", "pub fn fifth() {} // paint_layers_old\n"),
        ("docs/paint_layers.md", "# Layers\n\nHow paint goes on.\n"),
        ("docs/mix_notes.md", "# Notes\n\nHello.\n"),
    ]);
    let code = Some(&KindFilter::Code);
    let held = "paint_layers: no indexed definition in the kind searched; search without kind. 4 code files contain it: src/a.rs, src/b.rs, src/c.rs, … — grep for it\n";
    let t = text(&w, "paint_layers", code);
    assert!(
        t.starts_with(&format!("{held}the pages below match its words\n")),
        "{t}"
    );
    let shared = "mix_notes: no indexed definition in the kind searched; search without kind\n";
    let t = text(&w, "mix_notes paint_layers", code);
    assert!(
        t.starts_with(&format!(
            "{shared}{held}the pages below match their words\n"
        )),
        "{t}"
    );
    let v = json(&w, "mix_notes paint_layers", code);
    assert_eq!(
        v[0]["elsewhere"],
        serde_json::json!(["mix_notes", "paint_layers"])
    );
    assert_eq!(
        v[0]["in_code_files"],
        serde_json::json!([
            {"name": "paint_layers", "count": 4, "paths": ["src/a.rs", "src/b.rs", "src/c.rs"]},
        ])
    );
    // Only a code search looks in the code.
    let docs = KindFilter::parse("docs");
    let t = text(&w, "paint_coat", docs.as_ref());
    assert!(
        t.starts_with(
            "paint_coat: no indexed definition in the kind searched; search without kind\n"
        ),
        "{t}"
    );
    assert!(!t.contains("contain"), "{t}");
}

/// The other way round, and under one language, the line claims no more than
/// is so.
#[test]
fn a_file_name_is_no_definition_and_another_language_is_code_too() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/paint_layers.rs", "pub fn draw() {}\n"),
        ("src/mix.py", "def paint_mix():\n    pass\n"),
        ("tests/flow.rs", "fn paint_mix() {}\n"),
    ]);
    let t = text(&w, "paint_layers", Some(&KindFilter::Tests));
    assert!(
        t.starts_with("paint_layers: no indexed definition, only the name of a code file or folder; use kind \"code\"\n"),
        "{t}"
    );
    // Python code defines it, so it is not in the tests only.
    let t = text(&w, "paint_mix", KindFilter::parse("code:rust").as_ref());
    assert!(
        t.starts_with("paint_mix: no indexed definition in the kind searched; search without kind. 1 code file contains it: src/mix.py — grep for it\n"),
        "{t}"
    );
}

fn json(w: &Wiki, q: &str, kind: Option<&KindFilter>) -> Vec<serde_json::Value> {
    let text = wiki::serve::search_json_text(w, q, kind, None, Some(10));
    serde_json::from_str(&text).unwrap()
}

/// The JSON answer carries what the line answer says, on its first hit,
/// and lists the same pages in the same order.
#[test]
fn the_json_answer_carries_the_line_signals() {
    let (_d, w) = fixture();
    let code = Some(&KindFilter::Code);
    let first = |q: &str, kind| json(&w, q, kind).into_iter().next().unwrap();
    let names = |v: &serde_json::Value| v.as_array().unwrap().clone();
    let t = first("only_in_tests", code);
    assert_eq!(names(&t["tests_only"]), ["only_in_tests"]);
    assert_eq!(t["path"], "tests/ledger_flow.rs");
    let t = first("ledger_balance", None);
    assert_eq!(names(&t["no_symbol"]), ["ledger_balance"]);
    assert_eq!(first("ledger round trip", code)["tests_also_match"], true);
    // Nothing to say: no new field.
    let t = first("ledger balance", code);
    for k in ["no_symbol", "tests_only", "tests_also_match"] {
        assert!(t.get(k).is_none(), "{k}: {t}");
    }
    for (q, kind) in [
        ("only_in_tests", code),
        ("ledger_balance only_in_tests", code),
        ("ledger_balance", None),
        ("ledger round trip", code),
        ("post_balance", None),
    ] {
        let lines = text(&w, q, kind);
        let from_lines: Vec<&str> = lines
            .lines()
            .filter(|l| !l.starts_with(' ') && l.split("  ").count() > 2)
            .map(|l| l.split("  ").nth(1).unwrap())
            .collect();
        let from_json: Vec<String> = json(&w, q, kind)
            .iter()
            .map(|h| h["path"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(from_json, from_lines, "{q}");
    }
}

fn cli(out: &std::path::Path, args: &[&str]) -> String {
    let o = Command::cargo_bin("wiki")
        .unwrap()
        .arg("search")
        .args(args)
        .arg("--dir")
        .arg(out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn cli_search_splits_tests() {
    let (_d, _, out) = common::compiled(FILES);
    let pointer = "tests also match; use kind \"tests\"\n";
    let code = cli(&out, &["round trip", "--kind", "code"]);
    assert!(code.ends_with(pointer), "{code}");
    let code = cli(&out, &["ledger balance", "--kind", "code"]);
    assert!(
        !code.contains(pointer) && !code.contains("tests/"),
        "{code}"
    );
    let tests = cli(&out, &["ledger balance", "--kind", "tests"]);
    assert!(tests.contains("tests/ledger_flow.rs"), "{tests}");
    assert!(
        !tests.contains("src/ledger.rs") && !tests.contains(pointer),
        "{tests}"
    );
    let all = cli(&out, &["ledger balance"]);
    assert!(all.contains("tests/") && !all.contains(pointer), "{all}");
    let names = cli(&out, &["only_in_tests", "--kind", "code"]);
    assert!(
        names.starts_with(
            "only_in_tests: indexed definition in test pages only; use kind \"tests\"\n"
        ),
        "{names}"
    );
    assert!(!names.contains(pointer), "{names}");
    let names = cli(&out, &["only_in_tests", "--kind", "tests"]);
    assert!(
        names.contains("tests/ledger_flow.rs:2-2  only_in_tests"),
        "{names}"
    );
}

/// `page`, `callers` and the prompt hint see test pages as before.
#[test]
fn page_callers_and_hint_keep_test_pages() {
    let (_d, w) = fixture();
    let id = w.resolve("tests/ledger_flow.rs").unwrap();
    let page = w.page_text(&id, false, None).unwrap();
    assert!(page.contains("only_in_tests"), "{page}");
    let src = w.resolve("src/ledger.rs").unwrap();
    let callers = w.callers(&src, "post_balance", None, None).unwrap();
    assert!(callers.contains("ledger_balance_round_trip"), "{callers}");
    let hint = wiki::hint::hint_lines(&w, "fix the ledger balance round trip twice case");
    assert!(hint.contains("tests/ledger_"), "{hint}");
}

/// A header past the member cap: its members are no items, and a query for
/// one says so instead of "no indexed definition of".
#[test]
fn a_member_of_a_file_past_the_cap_is_not_called_missing() {
    let cap = wiki_code::MEMBERS_PER_FILE;
    let mut header = String::new();
    for r in 0..=cap / 10 {
        header += &format!("struct Block{r} {{\n");
        for b in 0..10 {
            header += &format!("  unsigned slot{r}_{b} : 1;\n");
        }
        header += "};\n";
    }
    let (_d, w) = common::compiled_wiki(&[
        ("src/blocks.h", header.as_str()),
        ("src/pane.h", "struct Pane {\n  int pane_width;\n};\n"),
    ]);
    let n = cap + 10;
    let t = text(&w, "slot3_4", None);
    assert!(
        t.starts_with(&format!(
            "slot3_4: members of src/blocks.h are not indexed ({n} there, more than {cap})\n"
        )),
        "{t}"
    );
    assert!(!t.contains("no indexed definition of"), "{t}");
    let v = json(&w, "slot3_4", None);
    assert_eq!(
        v[0]["unindexed"],
        serde_json::json!([{"name": "slot3_4", "path": "src/blocks.h"}])
    );
    // A name the file does not hold is still missing; other files index theirs.
    for q in ["slot_nowhere", "lot3_4", "slot3_"] {
        let t = text(&w, q, None);
        assert!(
            t.starts_with(&format!("no indexed definition of {q}")),
            "{t}"
        );
    }
    assert!(text(&w, "pane_width", None).contains("src/pane.h:2-2  Pane::pane_width"));
}

/// The missing-name line claims only what the index knows: no indexed
/// definition. When a page the answer shows holds the name as a whole word,
/// the line says where; a part of a word is no occurrence.
#[test]
fn the_missing_line_says_where_a_shown_page_holds_the_name() {
    let (_d, w) = common::compiled_wiki(&[
        (
            "src/paint.js",
            "// paint mix helpers\nconst Store = {};\nStore.paint_mix = function () {};\n",
        ),
        ("src/other.rs", "pub fn paint_mixer() {}\n"),
        (
            "docs/guide.md",
            "# Guide\n\nCall zqOnlyDoc from the paint shop.\n",
        ),
    ]);
    let t = text(&w, "paint_mix", None);
    assert!(
        t.starts_with(
            "no indexed definition of paint_mix (occurs in src/paint.js); the pages below match its words\n"
        ),
        "{t}"
    );
    assert_eq!(text(&w, "zq_xv", None), "no indexed definition of zq_xv\n");
    // Part of a longer word (`paint_mixer`) is no occurrence.
    let t = text(&w, "paint_mixe", None);
    assert!(t.contains("src/other.rs"), "{t}");
    assert!(!t.contains("occurs in"), "{t}");
    // A docs page holding the name is not pointed at: the line is about code.
    let t = text(&w, "zqOnlyDoc", None);
    assert!(t.contains("docs/guide.md"), "{t}");
    assert!(!t.contains("occurs in"), "{t}");
    let v = json(&w, "paint_mix", None);
    assert_eq!(
        v[0]["occurs_in"],
        serde_json::json!([{"name": "paint_mix", "path": "src/paint.js"}])
    );
    assert_eq!(v[0]["no_symbol"], serde_json::json!(["paint_mix"]));
}

/// A kind filter narrows what is searched, not what the index holds: a name
/// another language or kind defines is not called undefined.
#[test]
fn search_under_a_language_kind_does_not_deny_a_definition_in_another() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/paint.rs", "pub fn paint_mix() {}\n"),
        (
            "src/shade.py",
            "def shade():\n    pass\n# paint_mix is not here\n",
        ),
        (
            "docs/guide.md",
            "# Guide\n\nCall paint_mix to mix paints.\n",
        ),
    ]);
    let files = ". 2 code files contain it: src/paint.rs, src/shade.py — grep for it";
    for (k, files) in [("code:python", files), ("docs", "")] {
        let kind = KindFilter::parse(k);
        let t = text(&w, "paint_mix", kind.as_ref());
        assert!(
            t.starts_with(&format!(
                "paint_mix: no indexed definition in the kind searched; search without kind{files}\n"
            )),
            "{k}: {t}"
        );
        assert!(
            !t.contains("no indexed definition of paint_mix"),
            "{k}: {t}"
        );
        let first = json(&w, "paint_mix", kind.as_ref()).into_iter().next();
        let first = first.unwrap_or_else(|| panic!("{k}: no first hit"));
        assert!(first.get("no_symbol").is_none(), "{k}: {first}");
        assert_eq!(first["elsewhere"], serde_json::json!(["paint_mix"]), "{k}");
        // A name defined nowhere keeps the line.
        let t = text(&w, "zq_xv", kind.as_ref());
        assert!(t.starts_with("no indexed definition of zq_xv"), "{k}: {t}");
    }
}

/// Ranked pages shown for names the kind searched does not define are labelled
/// word matches, whether the names are defined elsewhere or nowhere.
#[test]
fn pages_for_names_outside_the_kind_are_labelled_word_matches() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/paint.rs", "pub fn paint_mix() {}\n"),
        (
            "src/shade.py",
            "def shade():\n    pass\n# paint_mix is not here\n\ndef mix_here():\n    pass\n",
        ),
        (
            "docs/guide.md",
            "# Guide\n\nCall paint_mix to mix paints.\n",
        ),
        ("docs/getting_started.md", "# Intro\n\nHello.\n"),
    ]);
    let py = KindFilter::parse("code:python");
    let docs = KindFilter::parse("docs");
    let t = text(&w, "paint_mix", py.as_ref());
    assert!(
        t.starts_with(
            "paint_mix: no indexed definition in the kind searched; search without kind. 2 code files contain it: src/paint.rs, src/shade.py — grep for it\nthe pages below match its words\n"
        ),
        "{t}"
    );
    assert!(t.contains("src/shade.py"), "{t}");
    let first = &json(&w, "paint_mix", py.as_ref())[0];
    assert_eq!(first["pages_match_words"], true, "{first}");
    // Defined nowhere beside it: both are words, no definition.
    let t = text(&w, "paint_mix zq_xv", docs.as_ref());
    assert!(
        t.contains("no indexed definition of zq_xv; the pages below match their words\n"),
        "{t}"
    );
    // A name defined here, one elsewhere, one nowhere.
    let q = "mix_here paint_mix zq_xv";
    let t = text(&w, q, py.as_ref());
    assert!(
        t.contains("paint_mix: no indexed definition in the kind searched"),
        "{t}"
    );
    assert!(t.contains("no indexed definition of zq_xv\n"), "{t}");
    assert!(t.contains("src/shade.py:5-6  mix_here"), "{t}");
    assert!(!t.contains("pages below match"), "{t}");
    let first = &json(&w, q, py.as_ref())[0];
    assert_eq!(first["elsewhere"], serde_json::json!(["paint_mix"]));
    assert_eq!(first["no_symbol"], serde_json::json!(["zq_xv"]));
    // A page's file stem is no definition: the line must not claim one.
    let t = text(&w, "getting_started", KindFilter::parse("code").as_ref());
    assert!(
        t.starts_with("getting_started: no indexed definition in the kind searched"),
        "{t}"
    );
    assert!(!t.contains("defined"), "{t}");
}

/// A docs file is named after a word the code holds and no index entry has:
/// under `tests` it gets the file line alone, no advice to drop the kind.
#[test]
fn a_docs_file_name_gets_one_line_under_tests() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/regs.h", "#define REG_7\nint read_reg(int n);\n"),
        ("docs/REG_7.md", "# Register 7\n\nHello.\n"),
        ("tests/flow.rs", "fn flows() {}\n"),
    ]);
    let t = text(&w, "REG_7", Some(&KindFilter::Tests));
    assert!(t.starts_with("REG_7: no indexed definition, only the name of a file or folder. 1 code file contains it: src/regs.h"), "{t}");
    assert_eq!(t.matches("no indexed definition").count(), 1, "{t}");
}
