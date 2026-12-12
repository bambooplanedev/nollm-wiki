//! Old and new functions compared.

use super::facts::{Call, DecKind, FnFacts, FnKey, Seg, Tgt};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Added,
    Removed,
}

/// One listed change of a paired function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Signature {
        old: String,
        new: String,
    },
    /// `line` is the new side's, the old side's for a removed decision.
    Decision {
        mark: Mark,
        kind: DecKind,
        path: Vec<Seg>,
        text: String,
        line: usize,
    },
    /// An edited condition: one removed and one added under `path`.
    Paired {
        kind: DecKind,
        path: Vec<Seg>,
        old: String,
        new: String,
        line: usize,
    },
    /// Decisions and exits re-keyed from under `at` to under `at ++ inside`
    /// (or back out of it when `outside`).
    Wrapped {
        at: Vec<Seg>,
        inside: Vec<Seg>,
        outside: bool,
        decisions: usize,
        exits: usize,
    },
    Exit {
        mark: Mark,
        path: Vec<Seg>,
        text: String,
        line: usize,
    },
    /// `line` and `bytes` are the side the call is on.
    Call {
        mark: Mark,
        text: String,
        target: Tgt,
        line: usize,
        bytes: (usize, usize),
    },
    /// The same call text reaching another target; `line` and `bytes` are
    /// the new side's.
    Target {
        text: String,
        old: Tgt,
        new: Tgt,
        line: usize,
        bytes: (usize, usize),
    },
    /// The code changed where no line above shows it (new side's lines).
    OutsideCode {
        start: usize,
        end: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnChange {
    pub key: FnKey,
    pub lines: Vec<Line>,
    pub comment_only: bool,
}

/// The lines of one paired function, old targets mapped through `map` to
/// new keys (keys not in it stay). Order: signature, decisions by (path,
/// line), exits by line, calls by line, then the outside-code line; a
/// removed item's line is the old side's.
pub fn compare(old: &FnFacts, new: &FnFacts, map: &BTreeMap<FnKey, FnKey>) -> FnChange {
    let mut lines = vec![];
    if old.signature != new.signature {
        lines.push(Line::Signature {
            old: old.signature.clone(),
            new: new.signature.clone(),
        });
    }
    let dec = |d: &super::facts::Decision| (d.kind, d.text.clone(), d.path.clone());
    let mut decs = marked(&old.decisions, &new.decisions, dec);
    decs.sort_by(|(_, a), (_, b)| (&a.path, a.line).cmp(&(&b.path, b.line)));
    lines.extend(decs.into_iter().map(|(mark, d)| Line::Decision {
        mark,
        kind: d.kind,
        path: d.path.clone(),
        text: d.text.clone(),
        line: d.line,
    }));
    let mut exits = marked(&old.exits, &new.exits, |e| {
        (e.kind, e.text.clone(), e.path.clone())
    });
    exits.sort_by_key(|(_, e)| e.line);
    lines.extend(exits.into_iter().map(|(mark, e)| Line::Exit {
        mark,
        path: e.path.clone(),
        text: e.text.clone(),
        line: e.line,
    }));
    lines.extend(calls(old, new, map));
    let outside = match &lines[..] {
        [] => old.hash.tokens != new.hash.tokens,
        [Line::Signature { .. }] => old.hash.body != new.hash.body,
        _ => false,
    };
    if outside {
        lines.push(Line::OutsideCode {
            start: new.start,
            end: new.end,
        });
    }
    FnChange {
        key: new.key.clone(),
        comment_only: lines.is_empty() && old.hash.text != new.hash.text,
        lines,
    }
}

/// Calls compared as a multiset of (text as written, target); a removed and
/// an added call of the same text, paired in line order, are one target
/// line. By line.
fn calls(old: &FnFacts, new: &FnFacts, map: &BTreeMap<FnKey, FnKey>) -> Vec<Line> {
    let through = |k: &FnKey| map.get(k).unwrap_or(k).clone();
    let olds: Vec<Call> = old
        .calls
        .iter()
        .map(|c| Call {
            target: match &c.target {
                Tgt::Resolved(k) => Tgt::Resolved(through(k)),
                Tgt::OneOf(ks, outside) => {
                    let mut ks: Vec<FnKey> = ks.iter().map(through).collect();
                    ks.sort();
                    Tgt::OneOf(ks, *outside)
                }
                t @ (Tgt::Outside | Tgt::Hidden | Tgt::Local { .. }) => t.clone(),
            },
            ..c.clone()
        })
        .collect();
    let mut changed = marked(&olds, &new.calls, |c| (c.whole.clone(), c.target.clone()));
    changed.sort_by_key(|(_, c)| c.line);
    let (removed, mut added): (Vec<_>, Vec<_>) =
        changed.into_iter().partition(|(m, _)| *m == Mark::Removed);
    let call = |(mark, c): (Mark, &Call)| {
        let l = Line::Call {
            mark,
            text: c.text.clone(),
            target: c.target.clone(),
            line: c.line,
            bytes: c.bytes,
        };
        (c.line, l)
    };
    let mut out = vec![];
    for r in removed {
        match added.iter().position(|(_, a)| a.whole == r.1.whole) {
            Some(i) => {
                let a = added.remove(i).1;
                let t = Line::Target {
                    text: a.text.clone(),
                    old: r.1.target.clone(),
                    new: a.target.clone(),
                    line: a.line,
                    bytes: a.bytes,
                };
                out.push((a.line, t));
            }
            None => out.push(call(r)),
        }
    }
    out.extend(added.into_iter().map(call));
    out.sort_by_key(|(line, _)| *line);
    out.into_iter().map(|(_, l)| l).collect()
}

/// The items of `old` and `new` beyond the other side's count of their
/// key, marked removed or added, each side in its order.
fn marked<'a, T, K: Ord>(old: &'a [T], new: &'a [T], key: impl Fn(&T) -> K) -> Vec<(Mark, &'a T)> {
    let beyond = |a: &'a [T], b: &'a [T], mark: Mark| {
        let mut left: BTreeMap<K, usize> = BTreeMap::new();
        for x in b {
            *left.entry(key(x)).or_default() += 1;
        }
        a.iter()
            .filter(|x| match left.get_mut(&key(x)) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .map(|x| (mark, x))
            .collect::<Vec<_>>()
    };
    let mut out = beyond(old, new, Mark::Removed);
    out.extend(beyond(new, old, Mark::Added));
    out
}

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
