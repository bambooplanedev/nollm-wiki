mod common;

use common::{commit, git, state};

use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

/// A temp dir holding `repo/` (a git repository on `branch` with `files`,
/// not committed) and room for `vault/`.
fn repo_on(branch: &str, files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let repo = d.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", branch]);
    common::write_files(&repo, files);
    (d, repo)
}

fn repo(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    repo_on("main", files)
}

fn refresh(repo: &Path, vault: &Path) -> plaz::Written {
    let lock = plaz::write::lock(vault).unwrap();
    plaz::changes::refresh(repo, vault, &lock).unwrap()
}

/// Refreshes into `<repo>/../vault`; the two pages.
fn pages(repo: &Path) -> (String, String) {
    let vault = repo.parent().unwrap().join("vault");
    refresh(repo, &vault);
    (
        common::map_page(&vault, "map/changes/last-commit"),
        common::map_page(&vault, "map/changes/this-branch"),
    )
}

const PLACE_1: &str =
    "pub fn place(qty: u8, limit: u8) {\n    if qty > 1 {\n        g();\n    }\n}\nfn g() {}\n";
const PLACE_2: &str = "pub fn place(qty: u8, limit: u8) {\n    if qty > 1 {\n        g();\n    }\n    if qty > limit {\n        g();\n    }\n}\nfn g() {}\n";

#[test]
fn last_commit_lists_the_change_and_names_both_commits() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    let parent = commit(&repo, "one");
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    let head = commit(&repo, "two");
    let (last, _) = pages(&repo);
    assert!(
        last.contains(&format!("## Changes since {parent} (parent) → {head}\n")),
        "{last}"
    );
    insta::assert_snapshot!("last_commit", last);
}

#[test]
fn this_branch_compares_with_the_merge_base_and_includes_lower_branches() {
    let (_d, repo) = repo(&[("src/a.rs", "pub fn f(x: u8) {}\npub fn h(x: u8) {}\n")]);
    let base = commit(&repo, "base");
    git(&repo, &["checkout", "-q", "-b", "feat-a"]);
    common::write_files(
        &repo,
        &[(
            "src/a.rs",
            "pub fn f(x: u8) {\n    if x > 1 { return; }\n}\npub fn h(x: u8) {}\n",
        )],
    );
    commit(&repo, "a");
    git(&repo, &["checkout", "-q", "-b", "feat-b"]);
    common::write_files(
        &repo,
        &[(
            "src/a.rs",
            "pub fn f(x: u8) {\n    if x > 1 { return; }\n}\npub fn h(x: u8) {\n    if x > 2 { return; }\n}\n",
        )],
    );
    let head = commit(&repo, "b");
    let (last, branch) = pages(&repo);
    assert_eq!(
        state(&branch),
        format!("## Changes since {base} (merge-base with main) → {head}")
    );
    for f in ["### `src/a.rs` — `f`", "### `src/a.rs` — `h`"] {
        assert!(branch.contains(f), "{f} not in {branch}");
    }
    assert!(!last.contains("— `f`"), "{last}");
}

#[test]
fn the_new_side_is_head_not_the_working_tree() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    git(&repo, &["checkout", "-q", "-b", "feat"]);
    common::write_files(&repo, &[("src/b.rs", "pub fn k() {}\n")]);
    commit(&repo, "two");
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    let (last, branch) = pages(&repo);
    for page in [&last, &branch] {
        assert!(!page.contains("qty > limit"), "{page}");
        assert!(page.contains("### `src/b.rs` — `k`"), "{page}");
    }
}

#[test]
fn pages_say_why_there_is_nothing_to_compare() {
    let d = tempfile::tempdir().unwrap();
    let plain = d.path().join("repo");
    common::write_files(&plain, &[("a.rs", "fn f() {}\n")]);
    let (last, branch) = pages(&plain);
    assert_eq!(state(&last), "Not a git repository: nothing to compare.");
    assert_eq!(state(&branch), "Not a git repository: nothing to compare.");
    assert!(
        last.starts_with(
            "---\ntitle: \"Last commit\"\ntags: [\"plaz\"]\nkind: changes\n---\n# Last commit\n"
        ),
        "{last}"
    );
    assert!(branch.contains("\n# This branch\n"), "{branch}");

    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    let (last, branch) = pages(&repo);
    assert_eq!(state(&last), "No commit yet: nothing to compare.");
    assert_eq!(state(&branch), "No commit yet: nothing to compare.");

    let root = commit(&repo, "one");
    let (last, branch) = pages(&repo);
    assert_eq!(
        state(&last),
        format!("Root commit {root}: nothing to compare.")
    );
    assert_eq!(
        state(&branch),
        "On the default branch main: nothing to compare."
    );

    git(&repo, &["checkout", "-q", "-b", "feat"]);
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    let head = commit(&repo, "two");
    git(&repo, &["checkout", "-q", "--detach", "feat"]);
    let (last, branch) = pages(&repo);
    assert_eq!(
        state(&last),
        format!("## Changes since {root} (parent) → {head} (detached)")
    );
    assert_eq!(
        state(&branch),
        format!("## Changes since {root} (merge-base with main) → {head} (detached)")
    );

    let (_t, trunk) = repo_on("trunk", &[("src/a.rs", PLACE_1)]);
    commit(&trunk, "one");
    let (_, branch) = pages(&trunk);
    assert_eq!(
        state(&branch),
        "No default branch (no remote HEAD, main or master): nothing to compare."
    );
}

#[test]
fn a_new_branch_at_the_default_commit_has_no_logic_changes() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    git(&repo, &["checkout", "-q", "-b", "feat"]);
    let (_, branch) = pages(&repo);
    assert!(
        branch.contains("No changes in function logic.\n"),
        "{branch}"
    );
    assert!(!branch.contains("outside functions"), "{branch}");
    assert!(!branch.contains("On the default branch"), "{branch}");
}

#[test]
fn a_test_only_edit_names_no_file() {
    let rs = "pub fn f(x: u8) -> u8 {\n    x\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        assert_eq!(super::f(1), 1);\n    }\n}\n";
    let it = "#[test]\nfn t2() {\n    assert_eq!(1, 1);\n}\n";
    let py = "def test_g():\n    assert 1 == 1\n";
    let (_d, repo) = repo(&[
        ("src/a.rs", rs),
        ("tests/x.rs", it),
        ("tests/test_b.py", py),
    ]);
    commit(&repo, "one");
    common::write_files(
        &repo,
        &[
            ("src/a.rs", &rs.replace("f(1), 1", "f(2), 2")),
            ("tests/x.rs", &it.replace("1, 1", "2, 2")),
            ("tests/test_b.py", &py.replace("1 == 1", "2 == 2")),
        ],
    );
    commit(&repo, "tests");
    let (last, _) = pages(&repo);
    assert!(!last.contains("outside functions"), "{last}");
}

#[test]
fn code_outside_functions_names_its_files() {
    let a = format!("pub const N: u8 = 1;\n\n{PLACE_1}");
    let (_d, repo) = repo(&[
        ("src/a.rs", &a),
        ("src/b.py", "X = 1\n\ndef k():\n    return X\n"),
    ]);
    commit(&repo, "one");
    common::write_files(
        &repo,
        &[
            ("src/a.rs", &a.replace("N: u8 = 1", "N: u8 = 2")),
            ("src/b.py", "X = 2\n\ndef k():\n    return X\n"),
        ],
    );
    commit(&repo, "consts");
    let (last, _) = pages(&repo);
    assert!(
        last.contains(
            "\nNo changes in function logic.\nCode or comments outside functions changed in: `src/a.rs`, `src/b.py`.\n"
        ),
        "{last}"
    );

    // functions edited, added and spaced apart: no such line
    let added = format!(
        "{}\n\npub fn more(x: u8) {{\n    if x > 3 {{}}\n}}\n",
        a.replace("N: u8 = 1", "N: u8 = 2")
            .replace(PLACE_1, PLACE_2)
    );
    common::write_files(&repo, &[("src/a.rs", &added)]);
    commit(&repo, "functions");
    let (last, _) = pages(&repo);
    assert!(last.contains("1 function changed · 1 added\n"), "{last}");
    assert!(!last.contains("outside functions"), "{last}");

    // a count line comes first
    common::write_files(
        &repo,
        &[(
            "src/a.rs",
            &added
                .replace("N: u8 = 2", "N: u8 = 3")
                .replace("x > 3", "x > 4"),
        )],
    );
    commit(&repo, "both");
    let (last, _) = pages(&repo);
    assert!(
        last.contains(
            "\n1 function changed\nCode or comments outside functions changed in: `src/a.rs`.\n"
        ),
        "{last}"
    );
}

#[test]
fn a_spacing_only_commit_is_counted_as_comment_or_spacing_only() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    common::write_files(
        &repo,
        &[("src/a.rs", &PLACE_1.replace("qty > 1", "qty  >  1"))],
    );
    commit(&repo, "fmt");
    let (last, _) = pages(&repo);
    assert!(last.contains("1 comment or spacing only"), "{last}");
    assert!(!last.contains("comment-only"), "{last}");
}

#[test]
fn a_tape_variable_does_not_break_the_old_side() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    commit(&repo, "two");
    let vault = repo.parent().unwrap().join("vault");
    std::env::set_var("TAPE", "/nonexistent/tape");
    refresh(&repo, &vault);
    std::env::remove_var("TAPE");
    let last = common::map_page(&vault, "map/changes/last-commit");
    assert!(last.contains("qty > limit"), "{last}");
}

#[test]
fn the_same_git_state_gives_the_same_bytes() {
    let (d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    commit(&repo, "two");
    let vault = d.path().join("vault");
    assert_eq!(refresh(&repo, &vault).written, 2);
    assert_eq!(refresh(&repo, &vault).unchanged, 2);
}

#[test]
fn a_plain_build_leaves_change_pages_and_the_same_index() {
    let (d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    let (vault, fresh) = (d.path().join("vault"), d.path().join("fresh"));
    refresh(&repo, &vault);
    plaz::build(&repo, &vault).unwrap();
    plaz::build(&repo, &fresh).unwrap();
    assert!(vault.join("map/changes/last-commit.md").is_file());
    assert!(vault.join("map/changes/this-branch.md").is_file());
    assert_eq!(
        common::map_page(&vault, "map/index"),
        common::map_page(&fresh, "map/index")
    );
}

/// A body of more than `MIN_RENAME_BODY` characters.
const LONG: &str = "{\n    if a > 1 { return a + 100000; }\n    if a > 2 { return a + 200000; }\n    if a > 3 { return a + 300000; }\n    if a > 4 { return a + 400000; }\n    if a > 5 { return a + 500000; }\n    if a > 6 { return a + 600000; }\n    if a > 7 { return a + 700000; }\n    if a > 8 { return a + 800000; }\n    if a > 9 { return a + 900000; }\n    if a > 10 { return a + 1000000; }\n    a\n}\n";

#[test]
fn moves_renames_removals_and_namesakes_are_listed() {
    let store = "pub struct Store;\nimpl Store {\n    pub fn get(&self, _k: u8) {}\n}\npub struct Cache;\nimpl Cache {\n    pub fn get(&self, _k: u8) {}\n}\n";
    let user = "pub fn run() {\n    let t = make();\n    t.get(1);\n}\nfn make() -> crate::b::Store { todo!() }\n";
    let walk = format!("pub fn walk(a: u32) -> u32 {LONG}").replacen("100000", "1", 1);
    let twin =
        |name: &str| format!("pub fn {name}(a: u32) -> u32 {LONG}").replacen("100000", "2", 1);
    let (_d, repo) = repo(&[
        ("src/lib.rs", "mod a;\nmod b;\nmod c;\nmod u;\n"),
        (
            "src/a.rs",
            &format!(
                "{walk}pub fn old(a: u32) -> u32 {LONG}{}pub fn gone() {{}}\n",
                twin("same")
            ),
        ),
        ("src/b.rs", store),
        ("src/c.rs", ""),
        ("src/u.rs", user),
    ]);
    commit(&repo, "one");
    common::write_files(
        &repo,
        &[
            (
                "src/a.rs",
                &format!("pub fn new(a: u32, b: u32) -> u32 {LONG}{}", twin("twin")),
            ),
            (
                "src/b.rs",
                &format!("{store}pub struct Other;\nimpl Other {{\n    pub fn get(&self, _k: u8) {{}}\n}}\n"),
            ),
            ("src/c.rs", &walk),
        ],
    );
    commit(&repo, "two");
    let (last, _) = pages(&repo);
    for want in [
        "- moved from `src/a.rs` to `src/c.rs`: 1 function\n",
        "- renamed: `old` → `new` in `src/a.rs`\n",
        "- renamed: `same` → `twin` in `src/a.rs`\n",
        "### `src/a.rs` — `gone`\n- − function\n",
        "### `src/b.rs` — `Other::get`\n- + function\n",
        "- signature: `pub fn old(a: u32) -> u32` → `pub fn new(a: u32, b: u32) -> u32`\n",
        "> [!info]- new namesake `Other::get`: 1 call in 1 function now reads one of\n> - [[map/src/u_rs#run|run]]\n",
    ] {
        assert!(last.contains(want), "{want:?} not in {last}");
    }
    // A rename alone is the rename line: the signature differs only by the name.
    assert!(!last.contains("— `twin`"), "{last}");
    assert_eq!(
        last.lines().nth(7).unwrap(),
        "1 function changed · 1 added · 1 removed · 1 moved · 2 renamed · 1 function whose one-of lists gained `Other::get`"
    );
}

#[test]
#[ignore = "needs npx and the network: run by hand"]
fn the_change_pages_parse_with_mermaid_cli() {
    // A removed decision and call, an edited condition, an added call.
    let (d, repo) = repo(&[("src/a.rs", PLACE_2)]);
    commit(&repo, "one");
    common::write_files(
        &repo,
        &[(
            "src/a.rs",
            "pub fn place(qty: u8, limit: u8) {\n    if qty >= 1 {\n        g();\n        g();\n    }\n}\nfn g() {}\n",
        )],
    );
    commit(&repo, "two");
    let vault = d.path().join("vault");
    refresh(&repo, &vault);
    for page in ["last-commit", "this-branch"] {
        let md = vault.join(format!("map/changes/{page}.md"));
        let out = d.path().join(format!("{page}.out.md"));
        let run = Command::new("npx")
            .args(["-y", "@mermaid-js/mermaid-cli@12.2.0", "-q", "-i"])
            .arg(&md)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{page}: {run:?}");
    }
    let last = std::fs::read_to_string(d.path().join("last-commit.out.md")).unwrap();
    assert!(last.contains("![diagram]"), "{last}");
    assert!(common::map_page(&vault, "map/changes/last-commit").contains(":::removed"));
}

#[test]
fn list_lines_show_paths_and_old_targets_gone_from_head() {
    let (_d, repo) = repo(&[(
        "src/a.rs",
        "pub fn f(x: u8) {\n    match x {\n        0 => if x > 1 { g(); },\n        _ => {}\n    }\n}\npub fn g() {}\n",
    )]);
    commit(&repo, "one");
    common::write_files(
        &repo,
        &[(
            "src/a.rs",
            "pub fn f(x: u8) {\n    match x {\n        0 => if x >= 1 { g(); },\n        _ => {}\n    }\n}\n",
        )],
    );
    commit(&repo, "two");
    let (last, _) = pages(&repo);
    for want in [
        "- ~ decision: in `match x` › `0` › `x > 1` → `x >= 1`\n",
        "- ~ call: `g()`: `g` → outside the project\n",
        "- − function\n",
    ] {
        assert!(last.contains(want), "{want:?} not in {last}");
    }
}

#[test]
fn a_shallow_clone_says_the_base_is_not_fetched() {
    let (d, origin) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&origin, "one");
    git(&origin, &["checkout", "-q", "-b", "feat"]);
    common::write_files(&origin, &[("src/a.rs", PLACE_2)]);
    commit(&origin, "two");
    common::write_files(&origin, &[("src/b.rs", "pub fn k() {}\n")]);
    let head = commit(&origin, "three");
    git(&origin, &["checkout", "-q", "main"]);
    let url = format!("file://{}", origin.display());
    git(
        d.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            "--no-single-branch",
            "--branch",
            "feat",
            &url,
            "clone",
        ],
    );
    let (last, branch) = pages(&d.path().join("clone"));
    assert_eq!(
        state(&last),
        format!("Shallow clone: the parent of `{head}` is not fetched: nothing to compare.")
    );
    assert_eq!(
        state(&branch),
        "Shallow clone: the merge-base with main is not fetched: nothing to compare."
    );
}

#[test]
fn a_commit_that_cannot_be_read_is_one_line_and_the_other_page_builds() {
    // Commit "two"'s only copy of `src/b.rs` is a loose blob: deleting it
    // makes `git archive` of "two" fail, and nothing else.
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    git(&repo, &["checkout", "-q", "-b", "feat"]);
    common::write_files(&repo, &[("src/b.rs", "pub fn k() { if 1 > 2 {} }\n")]);
    let two = commit(&repo, "two");
    let blob = git(&repo, &["rev-parse", "HEAD:src/b.rs"]);
    common::write_files(&repo, &[("src/b.rs", "pub fn k() {}\n")]);
    commit(&repo, "three");
    std::fs::remove_file(repo.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
    let (last, branch) = pages(&repo);
    assert_eq!(
        state(&last),
        format!("Could not read commit `{two}`: nothing to compare.")
    );
    assert!(
        branch.contains("### `src/b.rs` — `k`\n- + function\n"),
        "{branch}"
    );
}

/// `plaz args` in `dir`, with no user or system git config.
fn plaz_in(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_plaz"))
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
}

/// A repository with one commit and `plaz setup` run in it (`args` added).
fn set_up(args: &[&str]) -> (TempDir, PathBuf) {
    let (d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    let mut all = vec!["setup", "--scope", "local"];
    all.extend(args);
    let o = plaz_in(&repo, &all);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    (d, repo)
}

#[test]
fn a_commit_with_the_hook_returns_at_once_and_silently() {
    let (_d, repo) = set_up(&[]);
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    git(&repo, &["add", "-A"]);
    let start = std::time::Instant::now();
    let with = common::git_command(&repo, &["commit", "-m", "two"])
        .output()
        .unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
    assert!(with.status.success());
    let head = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
    let page = common::wait_for_hook(&repo, &head);
    assert!(page.contains("qty > limit"), "{page}");

    // the same commit without the hook prints the same
    std::fs::remove_file(repo.join(".git/hooks/reference-transaction")).unwrap();
    git(&repo, &["reset", "-q", "--soft", "HEAD^"]);
    let without = common::git_command(&repo, &["commit", "-m", "two"])
        .output()
        .unwrap();
    assert_eq!((with.stdout, with.stderr), (without.stdout, without.stderr));
}

#[test]
fn a_user_hook_ending_in_exit_0_still_refreshes_the_pages() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    let file = repo.join(".git/hooks/reference-transaction");
    std::fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert_eq!(
        plaz_in(&repo, &["setup", "--scope", "local"]).status.code(),
        Some(0)
    );
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    let head = commit(&repo, "two");
    common::wait_for_hook(&repo, &head);
}

#[test]
fn amend_rebase_reset_and_checkout_refresh_the_pages() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    let root = commit(&repo, "one");
    git(&repo, &["checkout", "-q", "-b", "feat"]);
    common::write_files(&repo, &[("src/b.rs", "pub fn k() {}\n")]);
    commit(&repo, "feat");
    git(&repo, &["checkout", "-q", "main"]);
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    commit(&repo, "two");
    assert_eq!(
        plaz_in(&repo, &["setup", "--scope", "local"]).status.code(),
        Some(0)
    );
    let short = |r: &str| git(&repo, &["rev-parse", "--short=7", r]);

    git(&repo, &["commit", "-q", "--amend", "-m", "two, amended"]);
    common::wait_for_hook(&repo, &short("HEAD"));
    git(&repo, &["checkout", "-q", "feat"]);
    common::wait_for_hook(&repo, &short("HEAD"));
    git(&repo, &["rebase", "-q", "main"]);
    let page = common::wait_for_hook(&repo, &short("HEAD"));
    assert!(state(&page).starts_with(&format!("## Changes since {}", short("main"))));
    git(&repo, &["reset", "-q", "--hard", &root]);
    common::wait_for_hook(&repo, &root);
}

#[test]
fn the_hook_works_with_the_variables_git_sets() {
    let (_d, repo) = set_up(&["--no-hook"]);
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    let head = commit(&repo, "two");
    // from a differently spelled path to the same top
    let link = repo.parent().unwrap().join("link");
    std::os::unix::fs::symlink(&repo, &link).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_plaz"))
        .arg("hook")
        .current_dir(&link)
        .env("GIT_DIR", link.join(".git"))
        .env("GIT_INDEX_FILE", "/nonexistent/index")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert_eq!(
        (o.status.code(), o.stdout.len(), o.stderr.len()),
        (Some(0), 0, 0),
        "{o:?}"
    );
    let page = common::map_page(&repo.join(".nollm-wiki"), "map/changes/last-commit");
    assert!(state(&page).ends_with(&format!("→ {head}")), "{page}");
}

#[test]
fn a_queued_trigger_is_superseded() {
    let (_d, repo) = set_up(&["--no-hook"]);
    let before = common::map_page(&repo.join(".nollm-wiki"), "map/changes/last-commit");
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    commit(&repo, "two");
    let queue = std::fs::File::create(repo.join(".nollm-wiki/.plaz-queue.lock")).unwrap();
    queue.lock().unwrap();
    let o = plaz_in(&repo, &["hook"]);
    assert_eq!(
        (o.status.code(), o.stdout.len(), o.stderr.len()),
        (Some(0), 0, 0)
    );
    let after = common::map_page(&repo.join(".nollm-wiki"), "map/changes/last-commit");
    assert_eq!(before, after);
}

#[test]
fn a_hook_waiting_for_the_writer_lock_writes_nothing_once_the_map_is_removed() {
    let (_d, repo) = set_up(&["--no-hook"]);
    let vault = repo.join(".nollm-wiki");
    common::write_files(&repo, &[("src/a.rs", PLACE_2)]);
    commit(&repo, "two");
    let lock = plaz::write::lock(&vault).unwrap();
    let mut hook = Command::new(env!("CARGO_BIN_EXE_plaz"))
        .arg("hook")
        .current_dir(&repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .spawn()
        .unwrap();
    // the hook passes its map check and queues behind our lock
    std::thread::sleep(std::time::Duration::from_millis(500));
    std::fs::remove_dir_all(vault.join("map")).unwrap();
    drop(lock);
    hook.wait().unwrap();
    assert!(!vault.join("map").exists());
}

#[test]
fn remove_deletes_the_lock_files() {
    let (_d, repo) = set_up(&[]);
    let vault = repo.join(".nollm-wiki");
    plaz_in(&repo, &["hook"]);
    assert!(vault.join(".plaz-writer.lock").exists());
    let o = plaz_in(&repo, &["setup", "--remove"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(!vault.join(".plaz-writer.lock").exists());
    assert!(!vault.join(".plaz-queue.lock").exists());
}

#[test]
fn the_hook_does_nothing_without_a_map() {
    let (_d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    let o = plaz_in(&repo, &["hook"]);
    assert_eq!(
        (o.status.code(), o.stdout.len(), o.stderr.len()),
        (Some(0), 0, 0)
    );
    assert!(!repo.join(".nollm-wiki").exists());
    // and outside any repository
    let o = plaz_in(repo.parent().unwrap(), &["hook"]);
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn a_user_hook_ending_in_wait_does_not_wait_for_plaz() {
    let (d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    let done = d.path().join("done");
    let slow = d.path().join("slow");
    std::fs::write(
        &slow,
        format!("#!/bin/sh\nsleep 3\ntouch '{}'\n", done.display()),
    )
    .unwrap();
    std::fs::set_permissions(&slow, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let file = repo.join(".git/hooks/reference-transaction");
    let line = plaz::changes::hook::hook_line(&slow);
    std::fs::write(&file, format!("#!/bin/sh\n{line}\nwait\n")).unwrap();
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let start = std::time::Instant::now();
    let o = common::git_command(&repo, &["commit", "--allow-empty", "-m", "two"])
        .output()
        .unwrap();
    let took = start.elapsed();
    assert!(o.status.success());
    // the slow run ends before the test does
    while !done.exists() {
        assert!(start.elapsed().as_secs() < 30, "the slow plaz never ran");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}

#[test]
fn a_slow_plaz_does_not_hold_a_piped_commit() {
    let (d, repo) = repo(&[("src/a.rs", PLACE_1)]);
    commit(&repo, "one");
    let done = d.path().join("done");
    let slow = d.path().join("slow");
    std::fs::write(
        &slow,
        format!("#!/bin/sh\nsleep 3\ntouch '{}'\n", done.display()),
    )
    .unwrap();
    std::fs::set_permissions(&slow, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let file = repo.join(".git/hooks/reference-transaction");
    let line = plaz::changes::hook::hook_line(&slow);
    std::fs::write(&file, format!("#!/bin/sh\n{line}\n")).unwrap();
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let start = std::time::Instant::now();
    // stdout and stderr are pipes: git waits until every writer closes them
    let o = common::git_command(&repo, &["commit", "--allow-empty", "-m", "two"])
        .output()
        .unwrap();
    let took = start.elapsed();
    assert!(o.status.success());
    // the slow run ends before the test does
    while !done.exists() {
        assert!(start.elapsed().as_secs() < 30, "the slow plaz never ran");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}
