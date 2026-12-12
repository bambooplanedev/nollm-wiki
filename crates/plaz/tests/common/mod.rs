#![allow(dead_code, reason = "each test file uses a different subset")]

use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Writes `files` under `dir`, creating directories.
pub fn write_files(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let f = dir.join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
}

/// Writes `files` under `<tmp>/src-root`, builds into `<tmp>/vault` and
/// returns the vault.
pub fn built(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let (src, vault) = (d.path().join("src-root"), d.path().join("vault"));
    write_files(&src, files);
    plaz::build(&src, &vault).unwrap();
    (d, vault)
}

/// The page `id` (like `"map/src/a_rs"`) of `vault`.
pub fn map_page(vault: &Path, id: &str) -> String {
    let path = vault.join(format!("{id}.md"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The `- ` lines under `**{label}**` inside `## {anchor}`, without the `- `.
pub fn fn_section(page: &str, anchor: &str, label: &str) -> Vec<String> {
    let heading = format!("## {anchor}");
    let label = format!("**{label}**");
    let section = page
        .lines()
        .skip_while(|l| *l != heading)
        .skip(1)
        .take_while(|l| !l.starts_with("## "));
    section
        .skip_while(|l| *l != label)
        .skip(1)
        .take_while(|l| l.starts_with("- "))
        .map(|l| l[2..].to_string())
        .collect()
}

/// The whole `## {anchor}` section, heading included, up to the next `## `.
pub fn fn_block(page: &str, anchor: &str) -> String {
    let heading = format!("## {anchor}");
    let mut lines = page.lines().skip_while(|l| *l != heading);
    let first = lines
        .next()
        .unwrap_or_else(|| panic!("no {heading} in\n{page}"));
    let rest: Vec<&str> = lines.take_while(|l| !l.starts_with("## ")).collect();
    format!("{first}\n{}\n", rest.join("\n"))
}

/// The headings (`## …`) of a page, in order.
pub fn headings(page: &str) -> Vec<&str> {
    page.lines().filter_map(|l| l.strip_prefix("## ")).collect()
}

/// The lines of the index page `id` under `## {heading}`, up to the next
/// `## `, blank lines left out.
pub fn index_section(vault: &Path, id: &str, heading: &str) -> Vec<String> {
    let page = map_page(vault, id);
    let h = format!("## {heading}");
    let lines = page.lines().skip_while(|l| *l != h).skip(1);
    let lines = lines.take_while(|l| !l.starts_with("## "));
    lines
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// The labelled dotted edges (`-.->|…|`) of the charts in `block`, each as
/// `from -label-> to`: a node by its label, a subgraph by `[its title]`.
pub fn dotted_edges(block: &str) -> Vec<String> {
    let mut names = std::collections::BTreeMap::new();
    for l in block.lines().map(str::trim) {
        if let Some(rest) = l.strip_prefix("subgraph ") {
            let (id, title) = rest.split_once(' ').unwrap();
            let title = title.trim_matches(|c| matches!(c, '[' | ']' | '"'));
            names.insert(id.to_string(), format!("[{title}]"));
        } else if l.starts_with('n') && !l.contains(" -") {
            let id: String = l.chars().take_while(|c| c.is_alphanumeric()).collect();
            let label = l.split('"').nth(1).unwrap_or("").to_string();
            names.insert(id, label);
        }
    }
    block
        .lines()
        .map(str::trim)
        .filter_map(|l| {
            let (from, rest) = l.split_once(" -.->|")?;
            let (label, to) = rest.split_once("| ")?;
            Some(format!("{} -{label}-> {}", names[from], names[to]))
        })
        .collect()
}

/// The labels of the nodes of the charts in `block`, in order.
pub fn node_labels(block: &str) -> Vec<String> {
    block
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('n') && !l.contains(" -"))
        .map(|l| l.split('"').nth(1).unwrap_or("").to_string())
        .collect()
}

/// The items under `**Outline**` inside `## {anchor}`, indent kept.
pub fn outline(page: &str, anchor: &str) -> Vec<String> {
    fn_block(page, anchor)
        .lines()
        .skip_while(|l| *l != "**Outline**")
        .skip(1)
        .take_while(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// `git args` in `dir` with no user or system config, a fixed identity and
/// fixed dates, so the same steps give the same SHAs.
pub fn git_command(dir: &Path, args: &[&str]) -> std::process::Command {
    let mut c = std::process::Command::new("git");
    c.args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z");
    c
}

/// `git_command` run: its stdout trimmed; panics when git fails.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir, args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// Commits every file of `dir`; the new HEAD's first 7 hex digits.
pub fn commit(dir: &Path, msg: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", msg]);
    git(dir, &["rev-parse", "--short=7", "HEAD"])
}

/// The line under a page's title.
pub fn state(page: &str) -> &str {
    page.lines()
        .skip_while(|l| !l.starts_with("# "))
        .nth(1)
        .unwrap()
}

/// Waits up to 60 s for the background hook runs of the repository at
/// `repo`: its last-commit page names `head` and no plaz run holds the
/// queue or writer lock. The page.
pub fn wait_for_hook(repo: &Path, head: &str) -> String {
    let vault = repo.join(".nollm-wiki");
    let free = |name: &str| match std::fs::File::open(vault.join(name)) {
        Ok(f) => f.try_lock().is_ok(),
        Err(_) => true,
    };
    let start = std::time::Instant::now();
    loop {
        let page =
            std::fs::read_to_string(vault.join("map/changes/last-commit.md")).unwrap_or_default();
        let named = page.contains("\n# ") && state(&page).contains(head);
        if named && free(".plaz-queue.lock") && free(".plaz-writer.lock") {
            return page;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(60),
            "the page never named {head}:\n{page}"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
