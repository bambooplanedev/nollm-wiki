//! What changed in the logic between two builds of a tree.

pub mod diff;
pub mod facts;
mod git;
pub mod hook;
mod page;

use crate::resolve::{resolve, Resolved};
use crate::write::{io, Kind, Links, Lock, Written};
use crate::{names, source, Error};
use facts::{FnFacts, FnKey};
use page::Which;
use std::collections::BTreeMap;
use std::path::Path;

type Facts = BTreeMap<FnKey, FnFacts>;

/// Per file of the map, a hash of its code outside charted functions and
/// test code.
type Outside = BTreeMap<String, u64>;

/// The tree of `sha` in `source`, built, with its `Outside`; `None`, with
/// a warning, when it cannot be read.
fn built(source: &Path, sha: &str) -> Option<(Resolved, Outside)> {
    let read = || -> Result<(Resolved, Outside), Error> {
        let dir = git::tree(source, sha)?;
        let project = source::load(dir.path()).map_err(io(dir.path()))?;
        let r = resolve(project);
        let outside = outside(&r, dir.path());
        Ok((r, outside))
    };
    read()
        .map_err(|e| eprintln!("warning: commit {sha} not read: {e}"))
        .ok()
}

/// The hash of `text` with every non-whitespace character of the lines
/// outside `fns` (1-based inclusive line ranges): blind to spacing, so an
/// added function and the blank line before it change nothing.
fn remainder(text: &str, fns: &[(usize, usize)]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    for (i, line) in text.lines().enumerate() {
        if !fns.iter().any(|&(a, b)| (a..=b).contains(&(i + 1))) {
            line.chars()
                .filter(|c| !c.is_whitespace())
                .for_each(|c| c.hash(&mut h));
        }
    }
    h.finish()
}

/// `Outside` of `r`, its files read from `dir`.
fn outside(r: &Resolved, dir: &Path) -> Outside {
    (r.project().files.iter())
        .map(|(path, file)| {
            let text = std::fs::read(dir.join(path)).unwrap_or_default();
            // test functions have no flow but are functions all the same
            let fns: Vec<(usize, usize)> = (file.code.items.iter().enumerate())
                .filter(|(i, it)| it.test || file.flows.contains_key(i))
                .map(|(_, it)| (it.start_line, it.end_line))
                .collect();
            (
                path.clone(),
                remainder(&String::from_utf8_lossy(&text), &fns),
            )
        })
        .collect()
}

/// The files, sorted, whose code or comments outside functions differs between `old`
/// and `new`; a file on one side only compares with an empty one.
fn outside_changed(old: &Outside, new: &Outside) -> Vec<String> {
    let empty = remainder("", &[]);
    let keys: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    keys.into_iter()
        .filter(|k| old.get(*k).unwrap_or(&empty) != new.get(*k).unwrap_or(&empty))
        .cloned()
        .collect()
}

/// The one line of a page whose commit `sha` could not be read.
fn unread(sha: &str) -> String {
    format!(
        "Could not read commit `{}`: nothing to compare.",
        page::sha7(sha)
    )
}

/// Builds HEAD's tree and its bases (each distinct SHA once, old sides
/// first, each old build reduced to facts and dropped before the next) and
/// writes both change pages (`Kind::Changes`) of `vault`, whose writer
/// `lock` the caller holds. A page whose commit cannot be read says so in
/// one line.
pub fn refresh(source: &Path, vault: &Path, lock: &Lock) -> Result<Written, Error> {
    lock.assert_vault(vault);
    let bases = git::bases(source);
    let which = [Which::LastCommit, Which::ThisBranch];
    let olds: Vec<Option<&str>> = which
        .iter()
        .map(|w| bases.as_ref().ok().and_then(|b| page::base(b, *w)))
        .collect();
    let mut old: BTreeMap<&str, Option<(Facts, Outside)>> = BTreeMap::new();
    for sha in olds.iter().flatten() {
        if !old.contains_key(sha) {
            old.insert(sha, built(source, sha).map(|(r, o)| (facts::facts(&r), o)));
        }
    }
    // (state line, body) of each page.
    let mut texts: Vec<(String, String)> = which
        .iter()
        .zip(&olds)
        .map(|(w, sha)| match sha {
            Some(sha) if old[sha].is_none() => (unread(sha), String::new()),
            _ => (page::state_line(&bases, *w), String::new()),
        })
        .collect();
    let readable = |sha: Option<&str>| sha.is_some_and(|s| old[s].is_some());
    if let (Ok(b), true) = (&bases, olds.iter().copied().any(readable)) {
        let Some((r, now)) = built(source, &b.head) else {
            for (t, sha) in texts.iter_mut().zip(&olds) {
                if readable(*sha) {
                    t.0 = unread(&b.head);
                }
            }
            return write_pages(vault, &which, &texts);
        };
        let names = names::names(&r);
        let new = facts::facts(&r);
        let ids = (facts::keys(&r).into_iter())
            .filter(|(id, _)| names.linked(id))
            .map(|(id, k)| (k, id))
            .collect();
        let links = Links::load(vault);
        let head = page::Head {
            r: &r,
            names: &names,
            links: &links,
            facts: &new,
            ids,
        };
        for (t, sha) in texts.iter_mut().zip(&olds) {
            if let Some(Some((o, was))) = sha.map(|s| &old[s]) {
                let outside = outside_changed(was, &now);
                t.1 = page::body(&diff::diff(o, &new), o, &outside, &head);
            }
        }
    }
    write_pages(vault, &which, &texts)
}

fn write_pages(
    vault: &Path,
    which: &[Which],
    texts: &[(String, String)],
) -> Result<Written, Error> {
    let pages: Vec<_> = (which.iter().zip(texts))
        .map(|(w, (state, body))| page::page(*w, state, body))
        .collect();
    crate::write::write(vault, &pages, Kind::Changes)
}

#[cfg(test)]
mod tests;
