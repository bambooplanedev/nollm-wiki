//! What changed in the logic between two builds of a tree.

pub mod diff;
pub mod facts;
mod git;
mod page;

use crate::resolve::{resolve, Resolved};
use crate::write::{io, Kind, Links, Lock, Written};
use crate::{names, source, Error};
use facts::{FnFacts, FnKey};
use page::Which;
use std::collections::BTreeMap;
use std::path::Path;

/// The tree of `sha` in `source`, built.
fn built(source: &Path, sha: &str) -> Result<Resolved, Error> {
    let dir = git::tree(source, sha)?;
    let project = source::load(dir.path()).map_err(io(dir.path()))?;
    Ok(resolve(project))
}

/// Builds HEAD's tree and its bases (each distinct SHA once, old sides
/// first, each old build reduced to facts and dropped before the next) and
/// writes both change pages (`Kind::Changes`) of `vault`, whose writer
/// `lock` the caller holds.
pub fn refresh(source: &Path, vault: &Path, lock: &Lock) -> Result<Written, Error> {
    lock.assert_vault(vault);
    let bases = git::bases(source);
    let which = [Which::LastCommit, Which::ThisBranch];
    let olds: Vec<Option<&str>> = which
        .iter()
        .map(|w| bases.as_ref().ok().and_then(|b| page::base(b, *w)))
        .collect();
    let mut old: BTreeMap<&str, BTreeMap<FnKey, FnFacts>> = BTreeMap::new();
    for sha in olds.iter().flatten() {
        if !old.contains_key(sha) {
            old.insert(sha, facts::facts(&built(source, sha)?));
        }
    }
    let mut bodies = vec![String::new(); 2];
    if let (Ok(b), false) = (&bases, old.is_empty()) {
        let r = built(source, &b.head)?;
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
        for (body, sha) in bodies.iter_mut().zip(&olds) {
            if let Some(sha) = sha {
                *body = page::body(&diff::diff(&old[sha], &new), &old[sha], &head);
            }
        }
    }
    let pages: Vec<_> = (which.iter().zip(&bodies))
        .map(|(w, body)| page::page(*w, &page::state_line(&bases, *w), body))
        .collect();
    crate::write::write(vault, &pages, Kind::Changes)
}

#[cfg(test)]
mod tests;
