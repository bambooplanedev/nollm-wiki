//! Old and new functions compared.

use super::facts::{FnFacts, FnKey};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pairing {
    pub pairs: Vec<(FnKey, FnKey)>,
    pub removed: Vec<FnKey>,
    pub added: Vec<FnKey>,
}

/// Old and new functions paired by identity: (path, qual) when that pair is
/// unique on both sides, else (path, qual, params) when unique on both sides,
/// else the whole key. Unpaired functions are returned for Task 5.
pub fn pair_by_identity(old: &BTreeMap<FnKey, FnFacts>, new: &BTreeMap<FnKey, FnFacts>) -> Pairing {
    let mut p = Pairing::default();
    let by_name = group(old.keys(), new.keys(), |k| (k.path.clone(), k.qual.clone()));
    for (o, n) in by_name.into_values() {
        if let ([o], [n]) = (&o[..], &n[..]) {
            p.pairs.push(((*o).clone(), (*n).clone()));
            continue;
        }
        for (o, n) in group(o, n, |k| k.params.clone()).into_values() {
            if let ([o], [n]) = (&o[..], &n[..]) {
                p.pairs.push(((*o).clone(), (*n).clone()));
                continue;
            }
            for k in &o {
                if n.contains(k) {
                    p.pairs.push(((*k).clone(), (*k).clone()));
                } else {
                    p.removed.push((*k).clone());
                }
            }
            p.added
                .extend(n.into_iter().filter(|k| !o.contains(k)).cloned());
        }
    }
    p.pairs.sort();
    p.removed.sort();
    p.added.sort();
    p
}

/// The old and new keys grouped by `by`, each group in key order.
fn group<'a, G: Ord>(
    old: impl IntoIterator<Item = &'a FnKey>,
    new: impl IntoIterator<Item = &'a FnKey>,
    by: impl Fn(&FnKey) -> G,
) -> BTreeMap<G, (Vec<&'a FnKey>, Vec<&'a FnKey>)> {
    let mut out: BTreeMap<G, (Vec<&FnKey>, Vec<&FnKey>)> = BTreeMap::new();
    for k in old {
        out.entry(by(k)).or_default().0.push(k);
    }
    for k in new {
        out.entry(by(k)).or_default().1.push(k);
    }
    out
}
