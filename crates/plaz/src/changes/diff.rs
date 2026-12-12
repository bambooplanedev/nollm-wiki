//! Old and new functions compared.

use super::facts::{Call, DecKind, Decision, Exit, FnFacts, FnKey, Seg, Tgt};
use std::collections::{BTreeMap, BTreeSet};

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
    /// `line` is the new side's, the old side's for a removed decision;
    /// a removed decision's path names edited conditions by their new text.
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
    pub comment_or_spacing_only: bool,
}

/// The lines of one paired function, old targets mapped through `map` to
/// new keys (keys not in it stay). Order: signature, decisions and edited
/// conditions by (path, line), wrapped groups, exits by line, calls by line,
/// then the outside-code line; a removed item's line is the old side's.
pub fn compare(old: &FnFacts, new: &FnFacts, map: &BTreeMap<FnKey, FnKey>) -> FnChange {
    let mut lines = vec![];
    if old.signature != new.signature {
        lines.push(Line::Signature {
            old: old.signature.clone(),
            new: new.signature.clone(),
        });
    }
    // The old side read through its edited conditions, so what stayed
    // under one keys equal and is no change.
    let (od, oe) = rekeyed(old, &edits(old, new));
    let (mut decs, mut exits, wraps) = folded(&od, &oe, new);
    // An edited condition: the only removed and the only added decision
    // under one parent, of one kind, neither text found on the other side.
    // The head of a wrapped group (its `inside[0]` at `at`) stays a line.
    let heads: BTreeSet<(&[Seg], &str)> = wraps
        .keys()
        .filter_map(|(at, inside, _)| Some((&at[..], seg_text(inside.first()?)?)))
        .collect();
    let mut under: BTreeMap<&[Seg], [Vec<&Decision>; 2]> = BTreeMap::new();
    for (m, d) in &decs {
        if !heads.contains(&(&d.path[..], &d.text[..])) {
            under.entry(&d.path).or_default()[usize::from(*m == Mark::Added)].push(d);
        }
    }
    let paired: Vec<(&Decision, &Decision)> = under
        .into_values()
        .filter_map(|[r, a]| match (&r[..], &a[..]) {
            ([r], [a])
                if r.kind == a.kind
                    && !new.decisions.iter().any(|d| d.text == r.text)
                    && !old.decisions.iter().any(|d| d.text == a.text) =>
            {
                Some((*r, *a))
            }
            _ => None,
        })
        .collect();
    decs.retain(|(_, d)| {
        !paired
            .iter()
            .any(|(r, a)| std::ptr::eq(*r, *d) || std::ptr::eq(*a, *d))
    });
    let mut ds: Vec<(&[Seg], usize, Line)> = decs
        .into_iter()
        .map(|(mark, d)| {
            let l = Line::Decision {
                mark,
                kind: d.kind,
                path: d.path.clone(),
                text: d.text.clone(),
                line: d.line,
            };
            (&d.path[..], d.line, l)
        })
        .collect();
    ds.extend(paired.into_iter().map(|(r, a)| {
        let l = Line::Paired {
            kind: a.kind,
            path: a.path.clone(),
            old: r.text.clone(),
            new: a.text.clone(),
            line: a.line,
        };
        (&a.path[..], a.line, l)
    }));
    ds.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    lines.extend(ds.into_iter().map(|(_, _, l)| l));
    lines.extend(
        wraps
            .into_iter()
            .map(|((at, inside, outside), [d, e])| Line::Wrapped {
                at,
                inside,
                outside,
                decisions: d,
                exits: e,
            }),
    );
    exits.sort_by_key(|(_, e)| e.line);
    lines.extend(exits.into_iter().map(|(mark, e)| Line::Exit {
        mark,
        path: e.path.clone(),
        text: e.text.clone(),
        line: e.line,
    }));
    lines.extend(calls(old, new, map));
    // Target lines come from other files: they explain no edit in here.
    let (rest, differs) = match &lines[..] {
        [Line::Signature { .. }, rest @ ..] => (rest, old.hash.body != new.hash.body),
        all => (all, old.hash.tokens != new.hash.tokens),
    };
    let outside = differs && rest.iter().all(|l| matches!(l, Line::Target { .. }));
    if outside {
        lines.push(Line::OutsideCode {
            start: new.start,
            end: new.end,
        });
    }
    FnChange {
        key: new.key.clone(),
        comment_or_spacing_only: lines.is_empty() && old.hash.text != new.hash.text,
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

/// The kind, text and path a decision compares on.
fn dec_key(d: &Decision) -> (DecKind, String, Vec<Seg>) {
    (d.kind, d.text.clone(), d.path.clone())
}

/// The marked decisions and exits of `od`, `oe` (the old side) and `new`,
/// re-keyed items folded into wrapped groups.
type Folded<'a> = (Vec<(Mark, &'a Decision)>, Vec<(Mark, &'a Exit)>, Wraps);

fn folded<'a>(od: &'a [Decision], oe: &'a [Exit], new: &'a FnFacts) -> Folded<'a> {
    let mut decs = marked(od, &new.decisions, dec_key);
    let mut exits = marked(oe, &new.exits, |e| (e.kind, e.text.clone(), e.path.clone()));
    let mut wraps = Wraps::new();
    fold(
        &mut decs,
        |d| (d.kind, d.text.clone()),
        |d| &d.path,
        &mut wraps,
        0,
    );
    fold(
        &mut exits,
        |e| (e.kind, e.text.clone()),
        |e| &e.path,
        &mut wraps,
        1,
    );
    (decs, exits, wraps)
}

/// An edited condition: its parent path (new side), old text, new text.
type Edit = (Vec<Seg>, String, String);

/// The edited conditions of `old` against `new`: the only removed and the
/// only added decision under one parent, of one kind, neither text found
/// on the other side, found before any folding (an edited condition
/// changes the path of all it holds); deeper ones with the old side read
/// through those above. An edit whose new condition still heads a wrapped
/// group once read through is a wrap beside a removed condition: dropped.
fn edits(old: &FnFacts, new: &FnFacts) -> Vec<Edit> {
    let mut found: Vec<Edit> = vec![];
    loop {
        let (od, _) = rekeyed(old, &found);
        let mut under: BTreeMap<&[Seg], [Vec<&Decision>; 2]> = BTreeMap::new();
        for (m, d) in marked(&od, &new.decisions, dec_key) {
            under.entry(&d.path).or_default()[usize::from(m == Mark::Added)].push(d);
        }
        let more: Vec<Edit> = under
            .into_iter()
            .filter_map(|(p, [r, a])| match (&r[..], &a[..]) {
                ([r], [a])
                    if r.kind == a.kind
                        && !new.decisions.iter().any(|d| d.text == r.text)
                        && !old.decisions.iter().any(|d| d.text == a.text) =>
                {
                    Some((p.to_vec(), r.text.clone(), a.text.clone()))
                }
                _ => None,
            })
            .filter(|e| !found.contains(e))
            .collect();
        if more.is_empty() {
            break;
        }
        found.extend(more);
    }
    let (od, oe) = rekeyed(old, &found);
    let (_, _, wraps) = folded(&od, &oe, new);
    found.retain(|(p, _, n)| {
        !wraps
            .keys()
            .any(|(at, inside, _)| at == p && inside.first().and_then(seg_text) == Some(n))
    });
    found
}

/// The decisions and exits of `old`, their paths read through `edits`.
fn rekeyed(old: &FnFacts, edits: &[Edit]) -> (Vec<Decision>, Vec<Exit>) {
    let ds = (old.decisions.iter())
        .map(|d| Decision {
            path: through(&d.path, edits),
            ..d.clone()
        })
        .collect();
    let es = (old.exits.iter())
        .map(|e| Exit {
            path: through(&e.path, edits),
            ..e.clone()
        })
        .collect();
    (ds, es)
}

/// `path` with each segment naming an edited condition's old text, under
/// its parent (compared already read through), renamed to the new text.
fn through(path: &[Seg], edits: &[Edit]) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::with_capacity(path.len());
    for s in path {
        let new = seg_text(s).and_then(|t| edits.iter().find(|(p, o, _)| *p == out && o == t));
        out.push(match (new, s) {
            (Some((_, _, n)), Seg::Head(_)) => Seg::Head(n.clone()),
            (Some((_, _, n)), Seg::Arm(_)) => Seg::Arm(n.clone()),
            (Some((_, _, n)), Seg::Else(_)) => Seg::Else(n.clone()),
            (Some((_, _, n)), Seg::Loop(_)) => Seg::Loop(n.clone()),
            (Some((_, _, n)), Seg::LoopElse(_)) => Seg::LoopElse(n.clone()),
            _ => s.clone(),
        });
    }
    out
}

/// The decision text a path segment stands for, if any.
fn seg_text(s: &Seg) -> Option<&str> {
    match s {
        Seg::Head(t) | Seg::Arm(t) | Seg::Else(t) | Seg::Loop(t) | Seg::LoopElse(t) => Some(t),
        Seg::Nested(_) | Seg::Finally => None,
    }
}

/// Wrapped groups: (at, inside, outside) to [decisions, exits].
type Wraps = BTreeMap<(Vec<Seg>, Vec<Seg>, bool), [usize; 2]>;

/// Re-keyed items taken out of `items` and counted in `wraps[group][slot]`:
/// an item whose `key` (kind and text) is removed once and added once, so
/// only its path changed. Grouped by the common path prefix `A` of the old
/// path `P` and new path `P'`, and:
/// - wrapped, `P' = A ++ W ++ rest(P)`: by `W`, not outside;
/// - unwrapped, `P = A ++ W ++ rest(P')`: by `W`, outside;
/// - otherwise by `P'` after `A`, not outside.
fn fold<T, K: Ord>(
    items: &mut Vec<(Mark, &T)>,
    key: impl Fn(&T) -> K,
    path: impl Fn(&T) -> &Vec<Seg>,
    wraps: &mut Wraps,
    slot: usize,
) {
    let mut seen: BTreeMap<K, [Vec<&T>; 2]> = BTreeMap::new();
    for (m, x) in items.iter() {
        seen.entry(key(x)).or_default()[usize::from(*m == Mark::Added)].push(x);
    }
    let mut gone = BTreeSet::new();
    for (k, [r, a]) in seen {
        let ([gone_one], [came_one]) = (&r[..], &a[..]) else {
            continue;
        };
        let (p, q) = (path(gone_one), path(came_one));
        let n = p.iter().zip(q).take_while(|(x, y)| x == y).count();
        let (pr, qr) = (&p[n..], &q[n..]);
        let (w, outside) = if qr.len() > pr.len() && qr.ends_with(pr) {
            (&qr[..qr.len() - pr.len()], false)
        } else if pr.len() > qr.len() && pr.ends_with(qr) {
            (&pr[..pr.len() - qr.len()], true)
        } else {
            (qr, false)
        };
        wraps
            .entry((p[..n].to_vec(), w.to_vec(), outside))
            .or_default()[slot] += 1;
        gone.insert(k);
    }
    items.retain(|(_, x)| !gone.contains(&key(x)));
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

/// The smallest body (in `CodeHash::body_len` characters) a rename is
/// detected for: the measured simulation's default.
pub const MIN_RENAME_BODY: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// Paired functions with lines, by (path, new start line).
    pub changed: Vec<FnChange>,
    pub added: Vec<FnKey>,
    pub removed: Vec<FnKey>,
    /// (old path, new path, count), one per file pair.
    pub moved: Vec<(String, String, usize)>,
    pub renamed: Vec<(FnKey, FnKey)>,
    /// Added functions that paired callers only gained as a candidate.
    pub namesakes: Vec<Namesake>,
    pub comment_or_spacing_only: usize,
}

/// An added function and the paired functions whose only change is that
/// some of their calls now may reach it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Namesake {
    pub name: FnKey,
    /// Calls that gained `name`.
    pub calls: usize,
    /// Sorted.
    pub functions: Vec<FnKey>,
}

/// Old and new functions compared, moves and renames detected first: a
/// moved function keeps its qualified name, unique among the removed and
/// among the added; a renamed one has a body of `MIN_RENAME_BODY` or more
/// characters whose hash is unique among all old and all new functions.
/// Old call targets are compared through that map, so callers of a moved
/// function are not listed. A same-file "move" (an overload whose
/// parameters changed) is paired, not counted as moved.
pub fn diff(old: &BTreeMap<FnKey, FnFacts>, new: &BTreeMap<FnKey, FnFacts>) -> Diff {
    let p = pair_by_identity(old, new);
    let mut map: BTreeMap<FnKey, FnKey> = p.pairs.into_iter().collect();
    let (mut removed, mut added) = (p.removed, p.added);
    let mut moved: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut to = BTreeSet::new();
    for (o, n) in unique_by_qual(&removed, &added) {
        if o.path != n.path {
            *moved.entry((o.path.clone(), n.path.clone())).or_default() += 1;
        }
        to.insert(n.clone());
        map.insert(o, n);
    }
    removed.retain(|k| !map.contains_key(k));
    added.retain(|k| !to.contains(k));
    let bodies = |side: &BTreeMap<FnKey, FnFacts>| {
        let mut n: BTreeMap<u64, usize> = BTreeMap::new();
        for f in side.values() {
            *n.entry(f.hash.body).or_default() += 1;
        }
        n
    };
    let (ob, nb) = (bodies(old), bodies(new));
    let mut renamed = vec![];
    added.retain(|n| {
        let h = new[n].hash;
        if h.body_len < MIN_RENAME_BODY || nb[&h.body] != 1 || ob.get(&h.body) != Some(&1) {
            return true;
        }
        let Some(at) = removed.iter().position(|o| old[o].hash.body == h.body) else {
            return true;
        };
        let o = removed.remove(at);
        map.insert(o.clone(), n.clone());
        renamed.push((o, n.clone()));
        false
    });
    // A call may resolve to a declaration (a C/C++ prototype with no
    // definition in the project): those keys follow the move rule too.
    let (od, nd) = (declarations(old), declarations(new));
    let gone: Vec<FnKey> = od.difference(&nd).cloned().collect();
    let came: Vec<FnKey> = nd.difference(&od).cloned().collect();
    map.extend(unique_by_qual(&gone, &came));
    let mut d = Diff {
        added,
        removed,
        moved: moved.into_iter().map(|((o, n), c)| (o, n, c)).collect(),
        renamed,
        ..Diff::default()
    };
    for (o, n) in &map {
        let (Some(of), Some(nf)) = (old.get(o), new.get(n)) else {
            continue;
        };
        let c = compare(of, nf, &map);
        d.comment_or_spacing_only += usize::from(c.comment_or_spacing_only);
        if !c.lines.is_empty() {
            d.changed.push(c);
        }
    }
    let mut joined: BTreeMap<FnKey, (usize, Vec<FnKey>)> = BTreeMap::new();
    d.changed.retain(|c| {
        let Some(gained) = only_joins(c, &d.added) else {
            return true;
        };
        for k in gained {
            let e = joined.entry(k).or_default();
            e.0 += 1;
            if !e.1.contains(&c.key) {
                e.1.push(c.key.clone());
            }
        }
        false
    });
    d.namesakes = joined
        .into_iter()
        .map(|(name, (calls, mut functions))| {
            functions.sort();
            Namesake {
                name,
                calls,
                functions,
            }
        })
        .collect();
    d.changed
        .sort_by_key(|c| (c.key.path.clone(), new[&c.key].start));
    d
}

/// One entry per line of `c` (the added keys that call gained) when every
/// line is a one-of target that only gained added keys, else `None`.
fn only_joins(c: &FnChange, added: &[FnKey]) -> Option<Vec<FnKey>> {
    let mut out = vec![];
    for l in &c.lines {
        let Line::Target {
            old: Tgt::OneOf(was, was_outside),
            new: Tgt::OneOf(now, now_outside),
            ..
        } = l
        else {
            return None;
        };
        let gained: Vec<&FnKey> = now.iter().filter(|k| !was.contains(k)).collect();
        if was_outside != now_outside
            || gained.is_empty()
            || !was.iter().all(|k| now.contains(k))
            || !gained.iter().all(|k| added.contains(k))
        {
            return None;
        }
        out.extend(gained.into_iter().cloned());
    }
    (!out.is_empty()).then_some(out)
}

/// The pairs of `removed` and `added` sharing a qualified name that each
/// side holds once.
fn unique_by_qual(removed: &[FnKey], added: &[FnKey]) -> Vec<(FnKey, FnKey)> {
    group(removed, added, |k| k.qual.clone())
        .into_values()
        .filter_map(|(o, n)| match (&o[..], &n[..]) {
            ([o], [n]) => Some(((*o).clone(), (*n).clone())),
            _ => None,
        })
        .collect()
}

/// The keys of uncharted items (`nth == 0`) the calls of `side` resolve to.
fn declarations(side: &BTreeMap<FnKey, FnFacts>) -> BTreeSet<FnKey> {
    let targets = side
        .values()
        .flat_map(|f| &f.calls)
        .flat_map(|c| match &c.target {
            Tgt::Resolved(k) => std::slice::from_ref(k),
            Tgt::OneOf(ks, _) => ks.as_slice(),
            Tgt::Outside | Tgt::Hidden | Tgt::Local { .. } => &[],
        });
    targets.filter(|k| k.nth == 0).cloned().collect()
}
