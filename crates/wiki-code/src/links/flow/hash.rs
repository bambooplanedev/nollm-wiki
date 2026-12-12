//! Hashes of a function's code, to tell a code change from a comment or
//! spacing change and to find a renamed function by its body.

use crate::links::model::CodeHash;
use crate::tree_sitter::Node;
use crate::Source;
use std::hash::{DefaultHasher, Hash, Hasher};

/// `node`'s hashes. `DefaultHasher::new()` has fixed keys, so the same code
/// gives the same hash on every run of one binary; the hashes are compared
/// within one process only, never stored.
pub(super) fn code_hash(source: &Source, node: Node, python: bool) -> CodeHash {
    let base = node.start_position().column;
    let (tokens, _) = leaves(source, node, base, python);
    let (body, body_len) = node
        .child_by_field_name("body")
        .map_or((0, 0), |b| leaves(source, b, base, python));
    let mut h = DefaultHasher::new();
    source.text().get(node.byte_range()).hash(&mut h);
    CodeHash {
        tokens,
        text: h.finish(),
        body,
        body_len,
    }
}

/// The hash of `root`'s leaves outside comments (each comment skipped with
/// its subtree: a Rust doc comment has children) and their characters. In
/// Python a body's leading docstring is skipped too, and a leaf that starts
/// a line carries its column minus `base`: the indent is the block.
fn leaves(source: &Source, root: Node, base: usize, python: bool) -> (u64, usize) {
    let text = source.text();
    let mut h = DefaultHasher::new();
    let mut chars = 0;
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if source.is_comment(n) || (python && is_docstring(source, n)) {
            continue;
        }
        if n.child_count() == 0 {
            let leaf = text.get(n.byte_range()).unwrap_or("");
            leaf.hash(&mut h);
            chars += leaf.chars().count();
            let before = &text.as_bytes()[..n.start_byte()];
            if python
                && (before.iter().rev())
                    .take_while(|&&c| c != b'\n')
                    .all(u8::is_ascii_whitespace)
            {
                n.start_position().column.wrapping_sub(base).hash(&mut h);
            }
            continue;
        }
        let mut cursor = n.walk();
        let kids: Vec<Node> = n.children(&mut cursor).collect();
        stack.extend(kids.into_iter().rev());
    }
    (h.finish(), chars)
}

/// A string statement that comes first in a Python block, comments aside.
fn is_docstring(source: &Source, n: Node) -> bool {
    n.kind() == "expression_statement"
        && n.named_child_count() == 1
        && n.named_child(0).is_some_and(|s| s.kind() == "string")
        && n.parent().is_some_and(|block| {
            let mut cursor = block.walk();
            block.kind() == "block"
                && (block.named_children(&mut cursor))
                    .find(|c| !source.is_comment(*c))
                    .is_some_and(|first| first.id() == n.id())
        })
}

#[cfg(test)]
mod tests {
    use crate::links::flow::testutil;
    use crate::links::model::CodeHash;

    fn hash_of(path: &str, src: &str) -> CodeHash {
        testutil::file(path, src).flows[&0].hash
    }

    #[test]
    fn comments_and_spacing_change_text_not_tokens() {
        let a = hash_of("a.rs", "fn f(x: u8) {\n    if x > 1 { g(); }\n}\n");
        let b = hash_of(
            "a.rs",
            "fn f(x: u8) {\n    // note\n    if x > 1 {   g(); }\n}\n",
        );
        assert_eq!(a.tokens, b.tokens);
        assert_ne!(a.text, b.text);
    }

    #[test]
    fn a_rust_doc_comment_inside_the_body_changes_text_not_tokens() {
        let a = hash_of("a.rs", "fn f() {\n    g();\n}\n");
        let b = hash_of(
            "a.rs",
            "fn f() {\n    /// odd doc\n    g();\n    /** more */\n}\n",
        );
        assert_eq!(a.tokens, b.tokens);
        assert_ne!(a.text, b.text);
    }

    #[test]
    fn a_changed_string_or_operator_changes_tokens() {
        let a = hash_of("a.rs", "fn f(x: u8) { g(\"a b\", x > 1); }\n");
        let b = hash_of("a.rs", "fn f(x: u8) { g(\"a  b\", x > 1); }\n");
        let c = hash_of("a.rs", "fn f(x: u8) { g(\"a b\", x >= 1); }\n");
        assert_ne!(a.tokens, b.tokens);
        assert_ne!(a.tokens, c.tokens);
        let a = hash_of("a.cpp", "void f() { g(\"a b\"); }\n");
        let b = hash_of("a.cpp", "void f() { g(\"a  b\"); }\n");
        assert_ne!(a.tokens, b.tokens);
    }

    #[test]
    fn a_python_dedent_out_of_an_if_changes_tokens() {
        let a = hash_of("a.py", "def f(x):\n    if x:\n        g()\n        h()\n");
        let b = hash_of("a.py", "def f(x):\n    if x:\n        g()\n    h()\n");
        assert_ne!(a.tokens, b.tokens);
    }

    #[test]
    fn a_python_docstring_and_comment_change_text_not_tokens() {
        let a = hash_of("a.py", "def f(x):\n    g(x)\n");
        let b = hash_of(
            "a.py",
            "def f(x):\n    \"\"\"Doc.\"\"\"\n    # note\n    g(x)\n",
        );
        assert_eq!((a.tokens, a.body), (b.tokens, b.body));
        assert_ne!(a.text, b.text);
    }

    #[test]
    fn a_python_string_statement_after_code_counts() {
        let a = hash_of("a.py", "def f(x):\n    g(x)\n");
        let b = hash_of("a.py", "def f(x):\n    g(x)\n    \"later\"\n");
        assert_ne!(a.tokens, b.tokens);
    }

    #[test]
    fn a_python_method_moved_out_of_its_class_keeps_tokens() {
        let a = hash_of("a.py", "def f(x):\n    if x:\n        g()\n");
        let b = testutil::file(
            "a.py",
            "class C:\n    def f(x):\n        if x:\n            g()\n",
        );
        let i = b.code.items.iter().position(|it| it.name == "f").unwrap();
        assert_eq!(a.tokens, b.flows[&i].hash.tokens);
    }

    #[test]
    fn the_body_hash_ignores_the_name_and_signature() {
        let a = hash_of("a.rs", "fn f(x: u8) { g(x); }\n");
        let b = hash_of("a.rs", "pub fn renamed(y: u8) { g(x); }\n");
        assert_eq!((a.body, a.body_len), (b.body, b.body_len));
        assert_ne!(a.tokens, b.tokens);
    }

    #[test]
    fn a_cpp_block_comment_changes_text_not_tokens() {
        let a = hash_of("a.cpp", "int f(int x) { return x; }\n");
        let b = hash_of("a.cpp", "int f(int x) { /* c */ return x; }\n");
        assert_eq!(
            (a.tokens, a.body, a.body_len),
            (b.tokens, b.body, b.body_len)
        );
        assert_ne!(a.text, b.text);
    }
}
