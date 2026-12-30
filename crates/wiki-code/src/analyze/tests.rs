//! Tests for `analyze`.
use super::*;

fn def_text(a: &Analyzed, name: &str) -> String {
    let i = a.file.items.iter().position(|it| it.name == name).unwrap();
    let d = a.defs[i].as_ref().unwrap();
    a.sources[d.source].text()[d.start_byte..d.end_byte].to_string()
}

#[test]
fn every_function_item_points_at_its_own_node() {
    let a = analyze(
        "src/a.rs",
        "fn a() {} fn a2() { g(); }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n",
    )
    .unwrap();
    assert_eq!(def_text(&a, "a"), "fn a() {}");
    assert_eq!(def_text(&a, "a2"), "fn a2() { g(); }");
    assert_eq!(def_text(&a, "t"), "fn t() {}"); // items of a stripped test module still have nodes
    assert!(analyze("notes.txt", "x").is_none());
}

#[test]
fn defs_hold_in_every_family() {
    for (path, src, name, want) in [
            ("a.py", "def f(x):\n    return g(x)\n", "f", "def f(x):\n    return g(x)"),
            ("a.go", "package a\nfunc F(x int) int { return g(x) }\n", "F", "func F(x int) int { return g(x) }"),
            ("a.ts", "export function f(n: number) { return g(n) }\n", "f", "function f(n: number) { return g(n) }"),
            ("a.sh", "f() {\n  g \"$1\"\n}\nf x\n", "f", "f() {\n  g \"$1\"\n}"),
            ("a.cpp", "#if X\nint f(int a) { return g(a); }\n#else\nint h(int a) { return a; }\n#endif\n", "h", "int h(int a) { return a; }"),
            ("a.vue", "<template><div/></template>\n<script setup lang=\"ts\">\nfunction go(n: number) { emit(n) }\n</script>\n", "go", "function go(n: number) { emit(n) }"),
        ] {
            let a = analyze(path, src).unwrap();
            let i = a.file.items.iter().position(|it| it.name == name).unwrap();
            let d = a.defs[i].as_ref().unwrap();
            let s = &a.sources[d.source];
            assert!(s.is_function(s.node(d).unwrap()), "{path}");
            assert_eq!(def_text(&a, name), want, "{path}");
        }
}

#[test]
fn a_function_split_by_the_preprocessor_has_a_def_in_each_tree() {
    let src = "#ifdef A\nint f(int a) {\n#else\nint f(long a) {\n#endif\n  return g(a);\n}\n";
    let a = analyze("a.cpp", src).unwrap();
    assert_eq!(a.sources.len(), 2);
    assert_eq!(a.defs.len(), a.file.items.len());
    let trees: Vec<usize> = a.defs.iter().flatten().map(|d| d.source).collect();
    assert!(trees.contains(&0) && trees.contains(&1), "{trees:?}");
}

#[test]
fn shell_fallback_items_have_no_node() {
    let src = "FOO=1\nf() {\n echo\n}\nh() { ((( ; }\nBAZ=3\nf\n";
    let a = analyze("a.sh", src).unwrap();
    assert_eq!(a.defs.len(), a.file.items.len());
    let none: Vec<&str> = a
        .file
        .items
        .iter()
        .zip(&a.defs)
        .filter(|(_, d)| d.is_none())
        .map(|(it, _)| it.name.as_str())
        .collect();
    assert_eq!(none, ["h", "<top level>"]);
    let foo = a.file.items.iter().position(|it| it.name == "FOO").unwrap();
    assert!(a.defs[foo].is_some());
}

#[test]
fn calls_at_gives_literal_text_also_inside_macros() {
    let src = "use a::b as c;\nfn f(x: u8) { g(h(x)); c::k(); let s = format!(\"{}\", crate::port(\"X\", 1)); }\n";
    let a = analyze("src/a.rs", src).unwrap();
    let s = &a.sources[0];
    let mut texts = Vec::new();
    let mut stack = vec![s.tree().root_node()];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        stack.extend(n.named_children(&mut c));
        texts.extend(
            s.calls_at(n)
                .into_iter()
                .map(|c| s.text()[c.start_byte..c.end_byte].to_string()),
        );
    }
    texts.sort();
    assert_eq!(
        texts,
        ["c::k()", "crate::port(\"X\", 1)", "g(h(x))", "h(x)"]
    );
    // and they are the sites the item got
    let sites: Vec<_> = a.file.items[0]
        .call_sites
        .iter()
        .map(|c| (c.name.as_str(), c.args))
        .collect();
    assert_eq!(
        sites,
        [
            ("port", Some(2)),
            ("k", Some(0)),
            ("g", Some(1)),
            ("h", Some(1))
        ]
    );
}

#[test]
fn a_call_in_quoted_shell_code_points_at_its_own_text() {
    let src = "f() {\n  trap 'cleanup now' EXIT\n}\n";
    let a = analyze("a.sh", src).unwrap();
    let s = &a.sources[0];
    let mut texts = Vec::new();
    let mut stack = vec![s.tree().root_node()];
    while let Some(n) = stack.pop() {
        stack.extend(n.named_children(&mut n.walk()));
        for c in s.calls_at(n) {
            texts.push((c.site.name, s.text()[c.start_byte..c.end_byte].to_string()));
        }
    }
    texts.sort();
    assert_eq!(
        texts,
        [
            ("cleanup".to_string(), "cleanup now".to_string()),
            ("trap".to_string(), "trap 'cleanup now' EXIT".to_string()),
        ]
    );
}

#[test]
fn comment_text_strips_the_markers_of_each_language() {
    for (path, src, want) in [
        ("a.rs", "// Tag. Why.\nfn f() {}\n", "Tag. Why."),
        ("a.py", "# Tag. Why.\ndef f():\n    pass\n", "Tag. Why."),
        ("a.sh", "# Tag. Why.\nf() { :; }\n", "Tag. Why."),
        (
            "a.cpp",
            "/* Tag. Why. */\nint f() { return 0; }\n",
            "Tag. Why.",
        ),
    ] {
        let a = analyze(path, src).unwrap();
        let s = &a.sources[0];
        let root = s.tree().root_node();
        let mut c = root.walk();
        let n = root
            .named_children(&mut c)
            .find(|n| s.is_comment(*n))
            .unwrap();
        assert_eq!(s.comment_text(n), want, "{path}");
    }
}

/// One source per language: every line is an import but those with the word
/// "prose".
const IMPORTS: &[(&str, &str)] = &[
    (
        "a.rs",
        r#"use a::{ // (
    b::{C, D as E},
    f,
};
pub(crate) use g::*;
extern crate alloc as al;
#[cfg(unix)]
#[rustfmt::skip]
use x::y;
cfg_if! { if #[cfg(prose)] {
    use m::{
        n,
    };
} } // prose
macro_rules! prose { () => {
    use $crate::prose;
} } // prose
// use prose;
const PROSE: &str = "
use prose::p;
"; // prose
fn prose() {
    use local::Only;
} // prose
#[cfg(test)] mod prose {
    use super::*;
} // prose
"#,
    ),
    (
        "a.py",
        r#""""prose
import prose
""" # prose
from __future__ import annotations
import numpy as np, os
from typing import (
    Any,
    Optional as Opt,  # (
)
from . import *
from q import a, \
    b
def prose():
    import lazy  # why
"#,
    ),
    (
        "a.go",
        r#"package prose
import (
	al "a/b"
	_ `raw/x`
)
import . "one"
// import "prose"
"#,
    ),
    (
        "a.cpp",
        r#"#include <a.h>
#ifdef PROSE
#  include "x(1).h"
#else // prose
#include_next <y.h>
#endif // prose
import std;
using namespace foo;
using Bar::Baz;
namespace fs = std::filesystem;
using Prose = int;
#define PROSE 1
"#,
    ),
    (
        "a.ts",
        r#"import def, { a as b } from "x";
import type { T } from "t";
import {
  one as uno,
} from "many";
import "side";
import old = require("old");
const { r } = require("r").inner;
old = require("again");
wrap(require("w"));
import A = NS.B;
export { q } from "q";
export * from "all";
export { prose };
const prose = 1;
"#,
    ),
    (
        "a.sh",
        r#"source ./lib.sh
. "$D/x.sh"
builtin source y.sh
X=1 command . z.sh
# source prose
source_prose x
"#,
    ),
    (
        "a.vue",
        r#"<template><p>import prose from "p"</p></template>
<script lang="ts">// prose
import A from "./A.vue";
</script><!-- prose -->
<script setup lang="ts">// prose
import { b } from "b";
</script><!-- prose -->
"#,
    ),
];

#[test]
fn every_language_lists_its_import_statements_whole() {
    for (file, src) in IMPORTS {
        let lines: Vec<&str> = src.lines().collect();
        let got: Vec<&str> = import_lines(file, src)
            .unwrap()
            .into_iter()
            .flat_map(|(first, last)| &lines[first - 1..last])
            .copied()
            .collect();
        let want: Vec<&str> = lines
            .iter()
            .filter(|l| !l.to_lowercase().contains("prose"))
            .copied()
            .collect();
        assert_eq!(got, want, "{file}");
    }
    assert_eq!(import_lines("notes.md", "import x"), None);
}

/// A comment between an attribute and its `use` does not hide the attribute.
#[test]
fn an_import_starts_at_its_first_attribute() {
    let src = "// top\n#[cfg(unix)]\n// why\nuse x::y;\n// apart\nuse z::w;\n";
    assert_eq!(import_lines("a.rs", src), Some(vec![(2, 4), (6, 6)]));
}

/// Braces an `#if` splits give two trees; an include in both is listed once.
#[test]
fn a_file_with_two_trees_lists_an_import_once() {
    let src = "#include <a.h>\nint f(int a) {\n#ifdef X\n  if (a) {\n#else\n  if (!a) {\n#endif\n    return 1;\n  }\n  return 0;\n}\n#include \"b.h\"\n";
    assert_eq!(analyze("a.cpp", src).unwrap().sources.len(), 2);
    assert_eq!(import_lines("a.cpp", src), Some(vec![(1, 1), (12, 12)]));
}
