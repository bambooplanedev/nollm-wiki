//! The changed region of a chart too big to draw whole.

use super::Item;
use std::collections::{BTreeMap, BTreeSet};

/// The region of `lines` around its marks (spec "Chart for large
/// functions"): the marked nodes, the decisions above each, and their
/// direct neighbours are kept; each connected part of the rest becomes one
/// `…` node, drawn where its first node was. An edge into a part goes to its
/// `…`; one inside a part, or to a subgraph that holds no kept node, goes.
/// The removed group is marked, so kept whole.
pub(super) fn region(lines: &[(Item, String)]) -> Vec<(Item, String)> {
    let mut nodes = Vec::new();
    let mut core = BTreeSet::new();
    for (item, _) in lines {
        if let Item::Node { id, chain, marked } = item {
            nodes.push(*id);
            if *marked {
                core.insert(*id);
                core.extend(chain);
            }
        }
    }
    let all: BTreeSet<usize> = nodes.iter().copied().collect();
    // Edges between nodes, both ways.
    let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (item, _) in lines {
        if let Item::Edge(f, t) = item {
            if all.contains(f) && all.contains(t) {
                next.entry(*f).or_default().push(*t);
                next.entry(*t).or_default().push(*f);
            }
        }
    }
    let mut keep = core.clone();
    for n in &core {
        keep.extend(next.get(n).into_iter().flatten());
    }
    // Each node of the rest, by the first node of its part.
    let mut part = BTreeMap::new();
    for &n in &nodes {
        if keep.contains(&n) || part.contains_key(&n) {
            continue;
        }
        let mut todo = vec![n];
        part.insert(n, n);
        while let Some(x) = todo.pop() {
            for &y in next.get(&x).into_iter().flatten() {
                if !keep.contains(&y) && !part.contains_key(&y) {
                    part.insert(y, n);
                    todo.push(y);
                }
            }
        }
    }
    // The subgraphs holding a kept node, by their `Open` line.
    let (mut open, mut held) = (Vec::new(), BTreeSet::new());
    for (i, (item, _)) in lines.iter().enumerate() {
        match item {
            Item::Open(_) => open.push(i),
            Item::Close => {
                open.pop();
            }
            Item::Node { id, .. } if keep.contains(id) => held.extend(open.iter().copied()),
            Item::Node { .. } | Item::Class(_) | Item::Edge(..) => {}
        }
    }
    let subgraphs: BTreeSet<usize> = (held.iter())
        .filter_map(|&i| match lines[i].0 {
            Item::Open(id) => Some(id),
            Item::Node { .. } | Item::Class(_) | Item::Edge(..) | Item::Close => None,
        })
        .collect();
    // Where an edge end is drawn.
    let at = |n: usize| match part.get(&n) {
        Some(&p) => Some(p),
        None => (keep.contains(&n) || subgraphs.contains(&n)).then_some(n),
    };
    let (mut out, mut seen, mut open) = (Vec::new(), BTreeSet::new(), Vec::new());
    for (i, (item, line)) in lines.iter().enumerate() {
        match item {
            Item::Node { id, .. } if keep.contains(id) => out.push((item.clone(), line.clone())),
            Item::Node { id, .. } if part[id] == *id => {
                let dots = Item::Node {
                    id: *id,
                    chain: Vec::new(),
                    marked: false,
                };
                out.push((dots, format!("    n{id}[\"…\"]")));
            }
            Item::Class(id) if keep.contains(id) => out.push((item.clone(), line.clone())),
            Item::Open(_) => {
                open.push(held.contains(&i));
                if held.contains(&i) {
                    out.push((item.clone(), line.clone()));
                }
            }
            Item::Close => {
                if open.pop() == Some(true) {
                    out.push((item.clone(), line.clone()));
                }
            }
            Item::Edge(f, t) => {
                let (Some(a), Some(b)) = (at(*f), at(*t)) else {
                    continue;
                };
                if a == b && part.contains_key(f) {
                    continue;
                }
                let arrow = &line[format!("    n{f} ").len()..line.len() - format!(" n{t}").len()];
                let line = format!("    n{a} {arrow} n{b}");
                if seen.insert(line.clone()) {
                    out.push((Item::Edge(a, b), line));
                }
            }
            Item::Node { .. } | Item::Class(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: usize, marked: bool) -> (Item, String) {
        let item = Item::Node {
            id,
            chain: Vec::new(),
            marked,
        };
        (item, format!("    n{id}[\"{id}\"]"))
    }

    fn edge(f: usize, arrow: &str, t: usize) -> (Item, String) {
        (Item::Edge(f, t), format!("    n{f} {arrow} n{t}"))
    }

    #[test]
    fn a_subgraph_with_no_kept_node_goes_and_the_edges_to_it() {
        let lines = vec![
            node(0, false),
            edge(0, "-->", 1),
            node(1, true),
            edge(1, "-->", 2),
            node(2, false),
            edge(2, "-->|no|", 3),
            node(3, false),
            edge(3, "-->", 4),
            node(4, false),
            (Item::Open(5), "    subgraph n5 [\"c\"]".to_string()),
            node(6, false),
            edge(6, "-->", 7),
            node(7, false),
            (Item::Close, "    end".to_string()),
            edge(1, "-.->|calls|", 5),
            edge(4, "-.->|passed to|", 5),
        ];
        let out: Vec<String> = region(&lines).into_iter().map(|l| l.1).collect();
        assert_eq!(
            out,
            [
                "    n0[\"0\"]",
                "    n0 --> n1",
                "    n1[\"1\"]",
                "    n1 --> n2",
                "    n2[\"2\"]",
                "    n2 -->|no| n3",
                "    n3[\"…\"]",
                "    n6[\"…\"]",
            ]
        );
    }

    #[test]
    fn a_subgraph_holding_a_kept_node_stays_with_the_edges_to_it() {
        let lines = vec![
            node(0, false),
            (Item::Open(1), "    subgraph n1 [\"c\"]".to_string()),
            node(2, true),
            (Item::Close, "    end".to_string()),
            edge(0, "-.->|calls|", 1),
        ];
        // `n0` reaches the kept subgraph by a dotted edge only: it is no neighbour.
        let mut want = lines.clone();
        want[0].1 = "    n0[\"…\"]".to_string();
        assert_eq!(region(&lines), want);
    }
}
