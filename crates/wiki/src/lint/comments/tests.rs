//! Tests for `lint::comments`.
use super::*;

#[test]
fn work_reference_matches_ids() {
    for (line, want) in [
        ("// Task 6: wire the reader", "Task 6"),
        ("# see TASK-17", "TASK-17"),
        ("// task-12", "task-12"),
        ("// Task #6", "Task #6"),
        ("// Task#6", "Task#6"),
        ("// per Plan 4", "Plan 4"),
        ("// Plan-9", "Plan-9"),
        ("* Milestone #2", "Milestone #2"),
        ("// Sprint 12 leftovers", "Sprint 12"),
    ] {
        assert_eq!(work_reference(line), Some(want), "{line}");
    }
}

#[test]
fn work_reference_ignores_other_text() {
    for line in [
        "// Parse the header.",
        "// task6",
        "// Milestone2",
        "// Step 1: parse the header",
        "// Stage 2 build",
        "// phase 2",
        "// Phase-3",
        "// Tasks 3",
        "// TASK_17",
        "// Task  6",
        "// subtask 3",
        "// multitask 3 workers",
        "// Task: none",
        "// plan B",
        "// P99 latency",
        "// H264 frames",
        "// F8",
    ] {
        assert_eq!(work_reference(line), None, "{line}");
    }
}

#[test]
fn added_lines_reads_hunks() {
    let diff = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -3,0 +4,2 @@ fn x
+one
+two
@@ -7 +9 @@
-old
+new
@@ -20,2 +22,0 @@
-gone
-gone
diff --git a/b.rs b/b.rs
--- a/b.rs
+++ b/b.rs
@@ -1,0 +1 @@
+x
diff --git a/dead.rs b/dead.rs
--- a/dead.rs
+++ /dev/null
@@ -1,2 +0,0 @@
-a
-b
diff --git a/old.rs b/new.rs
similarity index 90%
rename from old.rs
rename to new.rs
--- a/old.rs
+++ b/new.rs
@@ -2 +2 @@
-a
+b
";
    let got = added_lines(diff);
    assert_eq!(got["a.rs"], vec![4, 5, 9]);
    assert_eq!(got["b.rs"], vec![1]);
    assert_eq!(got["new.rs"], vec![2]);
    assert_eq!(got.len(), 3);
}

fn lines(f: &[Finding]) -> Vec<(usize, &str)> {
    f.iter().map(|f| (f.line, f.reference.as_str())).collect()
}

#[test]
fn check_file_flags_added_comment() {
    let src = "fn foo() {}\n// Task 6: wire it\nfn bar() {}\n";
    let f = check_file("a.rs", src, &[2]);
    assert_eq!(lines(&f), [(2, "Task 6")]);
    assert_eq!(f[0].path, "a.rs");
    assert_eq!(check_file("a.rs", src, &[1, 3]), Vec::new());
}

#[test]
fn check_file_skips_code() {
    let src = "fn foo() {\n    let task_6 = \"Task 6\";\n}\n";
    assert_eq!(check_file("a.rs", src, &[2]), Vec::new());
}

#[test]
fn check_file_reads_trailing_cpp_comment() {
    let src = "int foo() {\n    int x = 1; // Task 2\n    return x;\n}\n";
    assert_eq!(lines(&check_file("a.cpp", src, &[2])), [(2, "Task 2")]);
}

#[test]
fn check_file_reads_one_line_of_a_block() {
    let src = "/*\n * Plan 3 of the rollout\n */\nint foo() { return 0; }\n";
    assert_eq!(lines(&check_file("a.cpp", src, &[2])), [(2, "Plan 3")]);
    assert_eq!(check_file("a.cpp", src, &[1, 3]), Vec::new());
}

#[test]
fn check_file_ignores_unknown_extension() {
    assert_eq!(check_file("a.unknownext", "// Task 6\n", &[1]), Vec::new());
}

#[test]
fn added_lines_survives_content_that_looks_like_a_header() {
    let diff = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,0 +2 @@
+++ not a header
@@ -9,0 +11 @@
+tail
";
    assert_eq!(added_lines(diff)["a.rs"], vec![2, 11]);
}

#[test]
fn added_lines_omits_files_with_only_deletions() {
    let diff = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -3,2 +2,0 @@
-x
-y
";
    assert_eq!(added_lines(diff), BTreeMap::new());
}

#[test]
fn added_lines_skips_a_quoted_path_without_losing_its_hunks() {
    let diff = "\
diff --git a/q\"x.rs b/q\"x.rs
--- \"a/q\\\"x.rs\"
+++ \"b/q\\\"x.rs\"
@@ -0,0 +1 @@
+++ b/y.rs
@@ -5,0 +7 @@
+z
diff --git a/c.rs b/c.rs
--- a/c.rs
+++ b/c.rs
@@ -0,0 +1 @@
+x
";
    let got = added_lines(diff);
    assert_eq!(got.keys().collect::<Vec<_>>(), ["c.rs"]);
    assert_eq!(got["c.rs"], vec![1]);
}

#[test]
fn check_file_orders_findings_on_one_line_by_column() {
    let src = "/* Task 2 */ let y = 1; // Task 3\n";
    let f = check_file("a.rs", src, &[1]);
    assert_eq!(lines(&f), [(1, "Task 2"), (1, "Task 3")]);
}
