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

/// The tree of `sha` in `source`, built; `None`, with a warning, when it
/// cannot be read.
fn built(source: &Path, sha: &str) -> Option<Resolved> {
    let read = || -> Result<Resolved, Error> {
        let dir = git::tree(source, sha)?;
        let project = source::load(dir.path()).map_err(io(dir.path()))?;
        Ok(resolve(project))
    };
    read()
        .map_err(|e| eprintln!("warning: commit {sha} not read: {e}"))
        .ok()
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
    let mut old: BTreeMap<&str, Option<BTreeMap<FnKey, FnFacts>>> = BTreeMap::new();
    for sha in olds.iter().flatten() {
        if !old.contains_key(sha) {
            old.insert(sha, built(source, sha).map(|r| facts::facts(&r)));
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
        let Some(r) = built(source, &b.head) else {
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
            if let Some(Some(o)) = sha.map(|s| &old[s]) {
                t.1 = page::body(&diff::diff(o, &new), o, &head);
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
