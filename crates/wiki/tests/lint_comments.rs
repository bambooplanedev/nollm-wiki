//! `wiki lint --comments` against a throwaway git repository.

use assert_cmd::Command;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

/// Runs git with a fixed identity and no global or system config; returns its stdout.
fn git(dir: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}");
    String::from_utf8(o.stdout).unwrap()
}

fn commit(dir: &Path, msg: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", msg]);
}

fn repo() -> tempfile::TempDir {
    let d = tempdir().unwrap();
    git(d.path(), &["init", "-q"]);
    d
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn lint(dir: &Path, extra: &[&str]) -> String {
    let out = Command::cargo_bin("wiki")
        .unwrap()
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args(["lint", "--comments"])
        .args(extra)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    String::from_utf8(out).unwrap()
}

#[test]
fn reports_an_added_reference() {
    let d = repo();
    write(d.path(), "src/a.rs", "fn foo() {}\n");
    commit(d.path(), "one");
    write(d.path(), "src/a.rs", "fn foo() {}\n// Task 6: wire it\n");
    assert_eq!(
        lint(d.path(), &[]),
        "src/a.rs:2: comment names a work item (\"Task 6\"); say what the code does or why\n\
         1 comment names a work item\n"
    );
}

#[test]
fn ignores_old_references() {
    let d = repo();
    write(d.path(), "src/a.rs", "// Task 1\nfn foo() {}\n");
    commit(d.path(), "one");
    write(
        d.path(),
        "src/a.rs",
        "// Task 1\n// Reads bar.\nfn foo() {}\n",
    );
    assert_eq!(lint(d.path(), &[]), "0 comments name a work item\n");
}

#[test]
fn base_selects_the_range() {
    let d = repo();
    write(d.path(), "src/a.rs", "fn foo() {}\n");
    commit(d.path(), "one");
    let first = git(d.path(), &["rev-parse", "HEAD"]);
    write(d.path(), "src/a.rs", "fn foo() {}\n// Task 2\n");
    commit(d.path(), "two");
    assert_eq!(lint(d.path(), &[]), "0 comments name a work item\n");
    let out = lint(d.path(), &["--base", first.trim()]);
    assert!(out.starts_with("src/a.rs:2: "), "{out}");
    assert!(out.ends_with("1 comment names a work item\n"), "{out}");
}

#[test]
fn user_diff_prefix_settings_do_not_hide_findings() {
    let d = repo();
    git(d.path(), &["config", "diff.noprefix", "true"]);
    write(d.path(), "src/a.rs", "fn foo() {}\n");
    commit(d.path(), "one");
    write(d.path(), "src/a.rs", "fn foo() {}\n// Task 6\n");
    assert!(lint(d.path(), &[]).starts_with("src/a.rs:2: "));
}

#[test]
fn an_unknown_base_is_named() {
    let d = repo();
    write(d.path(), "src/a.rs", "fn foo() {}\n");
    commit(d.path(), "one");
    assert_eq!(
        lint(d.path(), &["--base", "no-such-rev"]),
        "unknown revision \"no-such-rev\": nothing to compare\n"
    );
}

#[test]
fn skips_vendored_paths() {
    let d = repo();
    write(d.path(), "vendor/x.rs", "fn foo() {}\n");
    commit(d.path(), "one");
    write(d.path(), "vendor/x.rs", "fn foo() {}\n// Task 1\n");
    assert_eq!(lint(d.path(), &[]), "0 comments name a work item\n");
}

#[test]
fn handles_a_path_with_a_space() {
    let d = repo();
    write(d.path(), "src/my file.rs", "fn foo() {}\n");
    commit(d.path(), "one");
    write(d.path(), "src/my file.rs", "fn foo() {}\n// Task 3\n");
    assert!(lint(d.path(), &[]).starts_with("src/my file.rs:2: "));
}

#[test]
fn a_deleted_file_is_not_an_error() {
    let d = repo();
    write(d.path(), "src/a.rs", "// Task 1\n");
    commit(d.path(), "one");
    fs::remove_file(d.path().join("src/a.rs")).unwrap();
    assert_eq!(lint(d.path(), &[]), "0 comments name a work item\n");
}

#[test]
fn outside_a_repository_it_says_so() {
    let d = tempdir().unwrap();
    let out = Command::cargo_bin("wiki")
        .unwrap()
        .current_dir(d.path())
        .env("GIT_CEILING_DIRECTORIES", d.path().parent().unwrap())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args(["lint", "--comments"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "not a git repository: nothing to compare\n"
    );
}

#[test]
fn base_needs_comments() {
    Command::cargo_bin("wiki")
        .unwrap()
        .args(["lint", "--base", "HEAD"])
        .assert()
        .failure();
}

#[test]
fn comments_conflicts_with_dir() {
    Command::cargo_bin("wiki")
        .unwrap()
        .args(["lint", "--comments", "--dir", "out"])
        .assert()
        .failure();
}

#[test]
fn a_textconv_filter_does_not_shift_line_numbers() {
    let d = repo();
    write(d.path(), ".gitattributes", "*.rs diff=shift\n");
    git(d.path(), &["config", "diff.shift.textconv", "sed 1d"]);
    write(d.path(), "src/a.rs", "fn foo() {}\nfn bar() {}\n");
    commit(d.path(), "one");
    write(
        d.path(),
        "src/a.rs",
        "fn foo() {}\nfn bar() {}\n// Task 1: wire it\n",
    );
    assert!(lint(d.path(), &[]).starts_with("src/a.rs:3: "));
}

#[cfg(unix)]
#[test]
fn a_symlink_is_not_read_through() {
    let d = repo();
    write(d.path(), "a.rs", "// Task 8: old\nfn foo() {}\n");
    std::os::unix::fs::symlink("a.rs", d.path().join("link.rs")).unwrap();
    commit(d.path(), "one");
    write(d.path(), "b.rs", "// Task 9: other\nfn foo() {}\n");
    commit(d.path(), "two");
    fs::remove_file(d.path().join("link.rs")).unwrap();
    std::os::unix::fs::symlink("b.rs", d.path().join("link.rs")).unwrap();
    assert_eq!(lint(d.path(), &[]), "0 comments name a work item\n");
}
