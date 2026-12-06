//! Plan and task ids in comment lines a change added.

use crate::walk::pruned_dir;
use regex::Regex;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

/// The word `task`, `plan`, `sprint` or `milestone`, one separator (a space,
/// `-`, `#` or a space and `#`), then a number.
static WORK_REF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:task|plan|sprint|milestone)(?: #|[ #-])\d+\b").unwrap());

/// One work reference found in an added comment line.
#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub line: usize,
    /// Byte offset in the line; orders findings that share a line.
    column: usize,
    pub reference: String,
}

/// The first plan or task id in `line`: the word `Task`, `Plan`, `Sprint` or
/// `Milestone`, a separator and a number.
pub fn work_reference(line: &str) -> Option<&str> {
    WORK_REF.find(line).map(|m| m.as_str())
}

/// New-side path to 1-based added line numbers, from `git diff -U0` text.
/// A path git quotes (one with a quote, backslash or control character) is
/// not supported: its lines are skipped.
pub fn added_lines(diff: &str) -> BTreeMap<String, Vec<usize>> {
    let mut out = BTreeMap::new();
    let mut path: Option<String> = None;
    // Old and new lines the current hunk has yet to show. Inside a hunk a
    // content line such as `+++ x` is not a file header.
    let (mut old_left, mut new_left) = (0usize, 0usize);
    for l in diff.lines() {
        if old_left + new_left > 0 && !l.starts_with('\\') {
            if l.starts_with('-') {
                old_left = old_left.saturating_sub(1);
            } else if l.starts_with('+') {
                new_left = new_left.saturating_sub(1);
            }
        } else if let Some(p) = l.strip_prefix("+++ ") {
            // Git ends a path that holds a space with a tab.
            path = p
                .strip_prefix("b/")
                .map(|p| p.trim_end_matches('\t').to_string());
        } else if let Some(rest) = l.strip_prefix("@@ ") {
            let range = |sign: char| {
                let r = rest.split_whitespace().find_map(|t| t.strip_prefix(sign))?;
                let (start, count) = r.split_once(',').unwrap_or((r, "1"));
                Some((start.parse::<usize>().ok()?, count.parse::<usize>().ok()?))
            };
            let (Some((_, old)), Some((start, count))) = (range('-'), range('+')) else {
                continue;
            };
            (old_left, new_left) = (old, count);
            if let (Some(path), true) = (&path, count > 0) {
                out.entry(path.clone())
                    .or_insert_with(Vec::new)
                    .extend(start..start + count);
            }
        }
    }
    out
}

/// What `check_change` learned.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    /// Git is missing or `root` is not inside a repository.
    NotARepository,
    /// `base` names no commit.
    UnknownRevision,
    Found(Vec<Finding>),
}

/// Work references on comment lines added since `base`, in files under `root`.
pub fn check_change(root: &Path, base: &str) -> Change {
    if techlog::git(root, &["rev-parse", "--is-inside-work-tree"]).is_none() {
        return Change::NotARepository;
    }
    let commit = format!("{base}^{{commit}}");
    if techlog::git(root, &["rev-parse", "--verify", "--quiet", &commit]).is_none() {
        return Change::UnknownRevision;
    }
    let Some(diff) = techlog::git(
        root,
        &[
            "-c",
            "core.quotepath=off",
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--relative",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            "--",
            ".",
        ],
    ) else {
        return Change::NotARepository;
    };
    let mut findings = Vec::new();
    for (path, added) in added_lines(&diff) {
        let dirs = Path::new(&path).parent().into_iter().flat_map(Path::iter);
        if dirs.into_iter().any(|c| pruned_dir(&c.to_string_lossy())) {
            continue;
        }
        let full = root.join(&path);
        if std::fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&full) {
            findings.extend(check_file(&path, &text, &added));
        }
    }
    Change::Found(findings)
}

/// Work references on the `added` lines of `text` that lie inside comments.
/// `added` must be ascending, as `added_lines` returns it.
pub fn check_file(rel_path: &str, text: &str, added: &[usize]) -> Vec<Finding> {
    let Some(analyzed) = wiki_code::analyze(rel_path, text) else {
        return Vec::new();
    };
    // The last source has the file's lines (for Vue and Svelte, a script view
    // with the markup blanked in place, so line numbers match the file).
    let Some(source) = analyzed.sources.last() else {
        return Vec::new();
    };
    let src = source.text();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut findings = Vec::new();
    let mut stack = vec![source.tree().root_node()];
    while let Some(node) = stack.pop() {
        if !source.is_comment(node) {
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
            continue;
        }
        let (start, end) = (node.start_position().row, node.end_position().row);
        for row in start..=end {
            if added.binary_search(&(row + 1)).is_err() {
                continue;
            }
            let Some(&line_start) = starts.get(row) else {
                continue;
            };
            let line_end = src[line_start..]
                .find('\n')
                .map_or(src.len(), |n| line_start + n);
            let segment = src.get(line_start.max(node.start_byte())..line_end.min(node.end_byte()));
            if let Some(m) = segment.and_then(|s| WORK_REF.find(s)) {
                findings.push(Finding {
                    path: rel_path.to_string(),
                    line: row + 1,
                    column: line_start.max(node.start_byte()) - line_start + m.start(),
                    reference: m.as_str().to_string(),
                });
            }
        }
    }
    findings.sort_by_key(|f| (f.line, f.column));
    findings
}

#[cfg(test)]
mod tests;
