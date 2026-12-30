//! `.c` is indexed like `.h` (the C++ spec); `.mjs`/`.cjs` like `.js`.
use std::fs;

mod common;

fn names(items: &serde_json::Value, id: &str) -> Vec<String> {
    items[id]
        .as_array()
        .unwrap_or_else(|| panic!("no items for {id}: {items:#}"))
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_string())
        .collect()
}

fn items(out: &std::path::Path) -> serde_json::Value {
    let text = fs::read_to_string(out.join("items.json")).unwrap();
    serde_json::from_str(text.trim_start_matches('\0')).unwrap()
}

#[test]
fn c_files_get_callers_and_include_edges_with_their_headers() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/util.h", "int add(int a, int b);\n"),
        (
            "src/util.c",
            "#include \"util.h\"\nint add(int a, int b) {\n  return a + b;\n}\n",
        ),
        (
            "src/main.c",
            "#include \"util.h\"\nint main(void) {\n  return add(1, 2);\n}\n",
        ),
    ]);
    let out = w.callers("util_c", "add", None, None).unwrap();
    assert!(
        out.contains("src/main.c\n  2-4  fn  main  calls add at 3"),
        "{out}"
    );
    let (_d, _, out) = common::compiled(&[
        ("src/util.h", "int add(int a, int b);\n"),
        (
            "src/main.c",
            "#include \"util.h\"\nint main(void) {\n  return add(1, 2);\n}\n",
        ),
    ]);
    let idx = common::index(&out);
    let main = idx["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "src/main.c")
        .unwrap();
    assert!(
        main["neighbors_out"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n == "util"),
        "{main:#}"
    );
}

#[test]
fn mjs_and_cjs_are_indexed_like_js_and_imports_resolve() {
    let (_d, _, out) = common::compiled(&[
        ("src/lib.js", "export function helper() {}\n"),
        (
            "src/app.mjs",
            "import { helper } from './lib.js';\nexport function run() { helper(); }\n",
        ),
        (
            "src/old.cjs",
            "function legacy() {}\nmodule.exports = { legacy };\n",
        ),
    ]);
    let it = items(&out);
    assert!(names(&it, "app").contains(&"run".to_string()), "{it:#}");
    assert!(names(&it, "old").contains(&"legacy".to_string()), "{it:#}");
    let idx = common::index(&out);
    let app = idx["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "src/app.mjs")
        .unwrap();
    assert!(
        app["neighbors_out"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n == "lib"),
        "{app:#}"
    );
}

/// Known limit: C++ keywords used as C identifiers. Measured: the functions
/// around them survive, and `new`/`class` even surface as symbols themselves.
#[test]
fn c_with_cpp_keyword_identifiers_known_limit() {
    let (_d, _, out) = common::compiled(&[(
        "k.c",
        "int before(void) { return 0; }\nint new = 1;\nstruct class { int x; };\nint takes_this(int this) { return this; }\nint after(void) { return 1; }\n",
    )]);
    assert_eq!(
        names(&items(&out), "k"),
        ["before", "new", "class", "x", "takes_this", "after"]
    );
}

#[test]
fn a_c_function_returning_a_deep_or_function_pointer_is_a_symbol_with_callers() {
    let (_d, w) = common::compiled_wiki(&[(
        "src/rows.c",
        "static char **split_rows(int n) {\n  return 0;\n}\nstatic void (*choose_hook(int n))(void) {\n  return 0;\n}\nint main(void) {\n  choose_hook(2);\n  return split_rows(1) != 0;\n}\n",
    )]);
    let out = w.callers("rows", "split_rows", None, None).unwrap();
    assert!(
        out.contains("src/rows.c\n  7-10  fn  main  calls split_rows at 9"),
        "{out}"
    );
    let out = w.callers("rows", "choose_hook", None, None).unwrap();
    assert!(
        out.contains("src/rows.c\n  7-10  fn  main  calls choose_hook at 8"),
        "{out}"
    );
}

/// C files are `code:cpp` pages, so `code:c` (or `code:h`) means that kind;
/// a language no page has is an error naming the kinds the index holds,
/// never a `no indexed definition of` line for every name.
#[test]
fn code_c_is_the_cpp_kind_and_an_absent_language_names_the_kinds() {
    let (_d, w) = common::compiled_wiki(&[
        ("src/tool.c", "int paint_mix(int a) {\n  return a;\n}\n"),
        ("src/store.rs", "pub struct Store;\n"),
    ]);
    for k in ["code:c", "code:h", "code:cpp"] {
        let f = w.kind_arg(k).unwrap();
        let t = wiki::serve::search_text(&w, "paint_mix", Some(&f), None, Some(10));
        assert!(t.contains("\n  src/tool.c:1-3  paint_mix  "), "{k}: {t}");
    }
    assert_eq!(
        w.kind_arg("code:java").unwrap_err(),
        "no pages of kind code:java; this index has code:cpp, code:rust"
    );
    assert!(w
        .kind_arg("bogus")
        .unwrap_err()
        .starts_with("unknown kind \"bogus\""));
    assert!(w.kind_arg("code").is_ok() && w.kind_arg("docs").is_ok());
}
