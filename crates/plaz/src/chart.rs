//! The decision flowchart of one function and its coverage line.

use crate::model::{Arm, Comment, ExitKind, Flow, MapCall, NotDrawn, Step, Target};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use wiki_code::model::CallVia;

/// `s` as the text of a double-quoted Mermaid label: every char that could
/// end the label, the node or the fence becomes an entity code, a line break
/// `<br/>`.
pub fn mermaid_label(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '#' => out.push_str("#35;"),
            '"' => out.push_str("#quot;"),
            '<' => out.push_str("#lt;"),
            '>' => out.push_str("#gt;"),
            '&' => out.push_str("#amp;"),
            '|' => out.push_str("#124;"),
            '{' => out.push_str("#123;"),
            '}' => out.push_str("#125;"),
            '`' => out.push_str("#96;"),
            '\\' => out.push_str("#92;"),
            ':' => out.push_str("#58;"),
            '$' => out.push_str("#36;"),
            '\n' => out.push_str("<br/>"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Open ends of a path: a node and the label of the edge that leaves it.
type Ends = Vec<(usize, Option<&'static str>)>;

/// A loop around the step being drawn.
struct Scope {
    label: Option<String>,
    /// Where a `continue` goes; `None` when the loop's `post` or a test
    /// after the body is drawn only after the body, which collects them.
    again: Option<usize>,
    /// The ends its `break`s leave open.
    breaks: Ends,
    continues: Ends,
}

/// What a change chart marks, by what the walk meets: decisions and exits by
/// (line, text), calls by bytes. A line can hold two equal texts: both are marked.
#[derive(Default)]
pub(crate) struct Marks {
    /// Decisions and exits added: "+ ".
    pub added: BTreeSet<(usize, String)>,
    /// Decisions whose text was edited: "~ ".
    pub changed: BTreeSet<(usize, String)>,
    pub calls_added: BTreeSet<(usize, usize)>,
    /// Calls whose target changed: "~ ".
    pub calls_changed: BTreeSet<(usize, usize)>,
    /// The texts of the decisions, exits and calls removed: "− " nodes, in
    /// list order.
    pub removed: Vec<String>,
}

/// What a chart line draws.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// A node, the decisions above it (the diamonds of the arms and the
    /// loop headers it runs under), and whether it is marked.
    Node {
        id: usize,
        chain: Vec<usize>,
        marked: bool,
    },
    /// The mark class of a node.
    Class(usize),
    /// An edge between two nodes or a node and a subgraph.
    Edge(usize, usize),
    /// A subgraph opens; `Close` ends the innermost.
    Open(usize),
    Close,
}

struct Chart<'a> {
    path: &'a str,
    lines: Vec<(Item, String)>,
    next: usize,
    /// Node lines drawn (subgraph lines not counted) and the diamonds among them.
    nodes: usize,
    decisions: usize,
    /// The loops around the step being drawn, innermost last.
    loops: Vec<Scope>,
    /// The breakable branches around the step being drawn, innermost last:
    /// the number of loops around the branch, and the ends its `break`s
    /// leave open.
    branches: Vec<(usize, Ends)>,
    /// `closed` of each arm list asked already, by its address: shared
    /// with the scratch charts, so each list is drawn once to tell.
    closed: &'a RefCell<BTreeMap<*const Arm, bool>>,
    /// The node of each call drawn and the subgraph of each nested flow,
    /// by their bytes: the ends of the dotted edges between them.
    placed: BTreeMap<(usize, usize), usize>,
    /// The calls drawn as no node (`undrawn`).
    undrawn: &'a BTreeMap<(usize, usize), NotDrawn>,
    /// The node drawn last, when it holds a run of calls a next call of
    /// its form on the straight path joins.
    run: Option<Run>,
    /// The steps drawn with no node of their own, by their address: an
    /// unseen branch whose arms run on the path, a `finally` a path falls
    /// into.
    in_line: BTreeSet<*const Step>,
    /// The arms whose body falls off its end into the next arm's, by
    /// their address.
    fell: BTreeSet<*const Arm>,
    marks: &'a Marks,
    /// The decisions around the step being drawn.
    above: Vec<usize>,
    /// The mark classes drawn.
    used: BTreeSet<&'static str>,
}

/// A node holding consecutive calls of one form that links nowhere.
struct Run {
    id: usize,
    /// Its line in `Chart::lines`.
    line: usize,
    shape: (&'static str, &'static str),
    texts: Vec<String>,
}

/// The most calls one node holds.
const RUN: usize = 8;

/// The line of node `id` of `shape` labelled `text`.
fn node_line(id: usize, (open, close): (&str, &str), text: &str) -> String {
    format!("    n{id}{open}\"{}\"{close}", mermaid_label(text))
}

impl<'a> Chart<'a> {
    fn new(
        path: &'a str,
        closed: &'a RefCell<BTreeMap<*const Arm, bool>>,
        undrawn: &'a BTreeMap<(usize, usize), NotDrawn>,
        marks: &'a Marks,
    ) -> Self {
        Chart {
            path,
            lines: Vec::new(),
            next: 0,
            nodes: 0,
            decisions: 0,
            loops: Vec::new(),
            branches: Vec::new(),
            closed,
            placed: BTreeMap::new(),
            undrawn,
            run: None,
            in_line: BTreeSet::new(),
            fell: BTreeSet::new(),
            marks,
            above: Vec::new(),
            used: BTreeSet::new(),
        }
    }

    fn id(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }

    /// A node of `shape` (its opening and closing delimiters) labelled
    /// `text`, with an edge from each of `from`.
    fn node(&mut self, shape: (&str, &str), text: &str, from: &[(usize, Option<&str>)]) -> usize {
        self.marked(shape, text, None, from)
    }

    /// `node`, its text after the sign of `mark` and its class `mark`.
    fn marked(
        &mut self,
        shape: (&str, &str),
        text: &str,
        mark: Option<&'static str>,
        from: &[(usize, Option<&str>)],
    ) -> usize {
        let id = self.id();
        self.nodes += 1;
        self.decisions += usize::from(shape == ("{", "}"));
        let sign = match mark {
            Some("added") => "+ ",
            Some(_) => "~ ",
            None => "",
        };
        let item = Item::Node {
            id,
            chain: self.above.clone(),
            marked: mark.is_some(),
        };
        self.lines
            .push((item, node_line(id, shape, &format!("{sign}{text}"))));
        if let Some(m) = mark {
            self.used.insert(m);
            self.lines
                .push((Item::Class(id), format!("    class n{id} {m}")));
        }
        self.edges_to(from, id);
        id
    }

    /// The mark of the decision or exit `text` at `line`.
    fn mark(&self, line: usize, text: &str) -> Option<&'static str> {
        let key = (line, text.to_string());
        if self.marks.added.contains(&key) {
            Some("added")
        } else {
            self.marks.changed.contains(&key).then_some("changed")
        }
    }

    /// A decision node: its mark, and above the steps drawn until `self.above`
    /// is cut back.
    fn decision(&mut self, shape: (&str, &str), text: &str, line: usize, from: &Ends) -> usize {
        let d = self.marked(shape, text, self.mark(line, text), from);
        self.above.push(d);
        d
    }

    fn edges_to(&mut self, from: &[(usize, Option<&str>)], to: usize) {
        self.run = None;
        for (f, label) in from {
            let line = match label {
                Some(l) => format!("    n{f} -->|{l}| n{to}"),
                None => format!("    n{f} --> n{to}"),
            };
            self.lines.push((Item::Edge(*f, to), line));
        }
    }

    /// `c` as a note hanging off node `at` (`note_text`).
    fn note(&mut self, c: Option<&Comment>, at: usize) {
        let Some(text) = c.and_then(|c| note_text(c, self.path)) else {
            return;
        };
        let id = self.node(("[/", "\\]"), &text, &[]);
        self.lines
            .push((Item::Edge(at, id), format!("    n{at} -.- n{id}")));
    }

    /// The start node, the steps, and one `end` node joining every path
    /// that runs off the end.
    fn flow(&mut self, name: &str, steps: &[Step]) {
        let start = self.node(("([", "])"), name, &[]);
        let loops = std::mem::take(&mut self.loops);
        let branches = std::mem::take(&mut self.branches);
        let (_, ends) = self.steps(steps, vec![(start, None)]);
        if !ends.is_empty() {
            self.node(("([", "])"), "end", &ends);
        }
        self.loops = loops;
        self.branches = branches;
    }

    /// `steps` as a chart of their own, beside the path; returns the
    /// subgraph's id.
    fn beside(&mut self, name: &str, steps: &[Step]) -> usize {
        let id = self.id();
        let open = format!("    subgraph n{id} [\"{}\"]", mermaid_label(name));
        self.lines.push((Item::Open(id), open));
        self.flow(name, steps);
        self.lines.push((Item::Close, "    end".to_string()));
        id
    }

    /// A dotted edge labelled `label` between two nodes or subgraphs
    /// placed, by their bytes.
    fn dotted(&mut self, from: &Range<usize>, label: &str, to: &Range<usize>) {
        let at = |r: &Range<usize>| self.placed.get(&(r.start, r.end)).copied();
        if let (Some(f), Some(t)) = (at(from), at(to)) {
            let line = format!("    n{f} -.->|{label}| n{t}");
            self.lines.push((Item::Edge(f, t), line));
        }
    }

    /// The index in `loops` of the loop labelled `label`, or the innermost.
    fn target(&self, label: Option<&String>) -> Option<usize> {
        match label {
            Some(l) => self
                .loops
                .iter()
                .rposition(|lp| lp.label.as_ref() == Some(l)),
            None => self.loops.len().checked_sub(1),
        }
    }

    /// Draws `steps` after `ends`; returns the ends left open and the
    /// first node of the first step that is on the path: a nested flow's
    /// subgraph is beside it, not on it, as is a `finally` no path falls
    /// into.
    fn steps(&mut self, steps: &[Step], mut ends: Ends) -> (Option<usize>, Ends) {
        // The first step is a node of its own: what comes before may be
        // reached by edges that skip it (a loop's way back).
        self.run = None;
        let mut entry = None;
        for (i, s) in steps.iter().enumerate() {
            let nested = |s: &Step| matches!(s, Step::Nested { .. });
            let beside = nested(s) || (matches!(s, Step::Finally { .. }) && ends.is_empty());
            let first = self.next;
            let next = !steps[i + 1..].iter().all(nested);
            // `exit(1);` is a call and the exit that follows it: the call
            // is no part of a run.
            if let (Step::Call(c), Some(Step::Exit { text, .. })) = (s, steps.get(i + 1)) {
                if *text == c.whole {
                    self.run = None;
                }
            }
            ends = self.step(s, ends, next);
            if entry.is_none() && !beside && self.next > first {
                entry = Some(first);
            }
        }
        (entry, ends)
    }

    /// `next`: a step of the same list follows `s`.
    fn step(&mut self, s: &Step, ends: Ends, next: bool) -> Ends {
        match s {
            Step::Call(c) if self.undrawn.contains_key(&(c.bytes.start, c.bytes.end)) => ends,
            Step::Call(c) => {
                let shape = match &c.target {
                    _ if c.local.is_some() => ("(", ")"),
                    Target::Resolved(_) => ("[", "]"),
                    Target::OneOf { .. } => ("[[", "]]:::oneof"),
                    Target::Outside => ("[/", "/]"),
                    Target::Hidden => (">", "]:::hidden"),
                };
                // Calls that link nowhere and are not an end of a dotted
                // edge or an exit join the run of their form before them
                // on the straight path, one per line.
                let key = (c.bytes.start, c.bytes.end);
                let mark = if self.marks.calls_added.contains(&key) {
                    Some("added")
                } else {
                    self.marks.calls_changed.contains(&key).then_some("changed")
                };
                let folds = matches!(c.target, Target::Outside | Target::Hidden)
                    && mark.is_none()
                    && c.local.is_none()
                    && c.takes.is_empty()
                    && !(c.ends && c.target != Target::Hidden);
                if let Some(r) = self.run.as_mut().filter(|r| {
                    folds && r.shape == shape && r.texts.len() < RUN && ends == [(r.id, None)]
                }) {
                    r.texts.push(c.text.clone());
                    let line = node_line(r.id, shape, &r.texts.join("\n"));
                    let (id, at) = (r.id, r.line);
                    self.lines[at].1 = line;
                    self.placed.insert(key, id);
                    return ends;
                }
                let line = self.lines.len();
                let id = self.marked(shape, &c.text, mark, &ends);
                self.placed.insert(key, id);
                if folds {
                    self.run = Some(Run {
                        id,
                        line,
                        shape,
                        texts: vec![c.text.clone()],
                    });
                }
                // A call that never returns is drawn as an exit after it;
                // one not resolved yet (hidden) ends nothing: resolution
                // clears `ends` for hidden calls, but charts of unresolved
                // flows (the flow unit tests) carry the walker's raw mark.
                if c.ends && c.target != Target::Hidden {
                    self.node(("([", "])"), &c.text, &[(id, None)]);
                    return Vec::new();
                }
                vec![(id, None)]
            }
            Step::Exit { text, kind, line } => {
                let mark = self.mark(*line, text);
                match kind {
                    ExitKind::Return => {
                        self.marked(("([", "])"), text, mark, &ends);
                    }
                    // Outside any loop it is drawn, and ends there.
                    ExitKind::Break(label) => {
                        let id = self.marked(("[", "]"), text, mark, &ends);
                        let depth = self.loops.len();
                        match self.branches.last_mut() {
                            // An unlabelled `break` with no loop inside
                            // the branch leaves the branch.
                            Some((d, out)) if label.is_none() && *d == depth => {
                                out.push((id, None));
                            }
                            _ => {
                                if let Some(i) = self.target(label.as_ref()) {
                                    self.loops[i].breaks.push((id, None));
                                }
                            }
                        }
                    }
                    ExitKind::Continue(label) => {
                        let id = self.marked(("[", "]"), text, mark, &ends);
                        if let Some(i) = self.target(label.as_ref()) {
                            match self.loops[i].again {
                                Some(to) => self.edges_to(&[(id, None)], to),
                                None => self.loops[i].continues.push((id, None)),
                            }
                        }
                    }
                }
                Vec::new()
            }
            Step::Loop { .. } => self.looped(s, ends, next),
            Step::Branch {
                arms, unseen: true, ..
            } if !(next && self.closed(arms)) => {
                self.in_line.insert(s);
                let ends = arms.iter().fold(ends, |e, a| self.steps(&a.body, e).1);
                // A branch not drawn still ends a run.
                self.run = None;
                ends
            }
            Step::Branch { .. } => self.branched(s, ends),
            Step::Nested { name, flow, at, .. } => {
                let id = self.beside(name, &flow.steps);
                self.placed.insert((at.start, at.end), id);
                ends
            }
            // The exit that passed through it goes on from its end, undrawn.
            Step::Finally { line, body } if ends.is_empty() => {
                self.beside(&format!("finally L{line}"), body);
                ends
            }
            Step::Finally { body, .. } => {
                self.in_line.insert(s);
                self.steps(body, ends).1
            }
        }
    }

    /// A loop: the header, the body, the `post`, and the ways out.
    fn looped(&mut self, s: &Step, ends: Ends, next: bool) -> Ends {
        let Step::Loop {
            header,
            line,
            comment,
            pre,
            body,
            label,
            endless,
            hidden_exit,
            orelse,
            test_after,
            once,
            post,
            ..
        } = s
        else {
            return ends;
        };
        let shape = if *endless { ("[", "]") } else { ("{", "}") };
        let scope = |again| Scope {
            label: label.clone(),
            again,
            breaks: Vec::new(),
            continues: Vec::new(),
        };
        let depth = self.above.len();
        let (d, breaks) = if *test_after {
            // The body runs first; its fall-off and every
            // `continue` go on to `post`, then the header.
            self.loops.push(scope(None));
            let first = self.lines.len();
            let (entry, back) = self.steps(body, ends);
            let lp = self.loops.pop().unwrap_or_else(|| scope(None));
            let (_, back) = self.steps(post, [back, lp.continues].concat());
            let (test, at) = self.steps(pre, back);
            let d = self.decision(shape, header, *line, &at);
            // The body and `post` were drawn before the header above them.
            for (item, _) in &mut self.lines[first..] {
                if let Item::Node { id, chain, .. } = item {
                    if *id != d {
                        chain.push(d);
                    }
                }
            }
            self.note(comment.as_ref(), d);
            // Each pass starts at the body's first node, else what runs
            // before the test.
            let again = entry.or(test).unwrap_or(d);
            if !once {
                self.edges_to(&[(d, Some("loop"))], again);
            }
            (d, lp.breaks)
        } else {
            // A header run before every iteration is where each
            // iteration starts.
            let (entry, at) = self.steps(pre, ends);
            let d = self.decision(shape, header, *line, &at);
            let again = entry.unwrap_or(d);
            self.note(comment.as_ref(), d);
            self.loops.push(scope((post.is_empty()).then_some(again)));
            let (_, back) = self.steps(body, vec![(d, Some("loop"))]);
            let lp = self.loops.pop().unwrap_or_else(|| scope(None));
            let (_, back) = self.steps(post, [back, lp.continues].concat());
            self.edges_to(&back, again);
            (d, lp.breaks)
        };
        let mut out = breaks;
        if !*endless {
            // A `break` skips the `else`.
            out.extend(self.steps(orelse, vec![(d, Some("done"))]).1);
        } else if !orelse.is_empty() {
            self.beside("else, never run", orelse);
        }
        self.above.truncate(depth);
        if *endless && out.is_empty() && (next || *hidden_exit) {
            // A way out the flow cannot see: code right after
            // the loop would be dead without one, and a macro
            // with a `break` token may hold one.
            out.push((d, Some("exit not drawn")));
        }
        out
    }

    /// Can no arm of `arms` fall off its end? Drawn on a scratch chart
    /// with no loop around: a `break` or `continue` leaves too.
    fn closed(&self, arms: &[Arm]) -> bool {
        if let Some(&known) = self.closed.borrow().get(&arms.as_ptr()) {
            return known;
        }
        let mut scratch = Chart::new(self.path, self.closed, self.undrawn, self.marks);
        scratch.next = 1;
        let closed = (arms.iter()).all(|a| scratch.steps(&a.body, vec![(0, None)]).1.is_empty());
        self.closed.borrow_mut().insert(arms.as_ptr(), closed);
        closed
    }

    /// Records `a` as falling into the next arm when its `ends` are open
    /// and a `next` arm follows.
    fn falls(&mut self, a: &Arm, ends: &Ends, next: bool) {
        if next && !ends.is_empty() {
            self.fell.insert(a);
        }
    }

    /// A branch: a diamond per arm, the open ends of every arm joined.
    fn branched(&mut self, s: &Step, ends: Ends) -> Ends {
        let Step::Branch {
            head,
            line,
            arms,
            exhaustive,
            breakable,
            unseen,
            ..
        } = s
        else {
            return ends;
        };
        let mut no = ends;
        let depth = self.above.len();
        if let Some(h) = head {
            no = vec![(self.decision(("[", "]"), h, *line, &no), None)];
        }
        if *breakable {
            self.branches.push((self.loops.len(), Vec::new()));
        }
        let mut out = Vec::new();
        // The open ends of a falling arm, to join the next body.
        let mut fell = Vec::new();
        for (i, a) in arms.iter().enumerate() {
            let (_, at) = self.steps(&a.pre, no);
            no = if let Some(cond) = &a.cond {
                let d = self.decision(("{", "}"), cond, a.line, &at);
                self.note(a.comment.as_ref(), d);
                let from = [vec![(d, Some("yes"))], fell].concat();
                let (_, ends) = self.steps(&a.body, from);
                let ends = self.steps(&a.after, ends).1;
                fell = Vec::new();
                if a.falls {
                    self.falls(a, &ends, i + 1 < arms.len());
                    fell = ends;
                } else {
                    out.extend(ends);
                }
                vec![(d, Some("no"))]
            } else {
                // No diamond: the note hangs off the body's
                // first node, or the diamond that leads here.
                let from = [at.clone(), std::mem::take(&mut fell)].concat();
                let (entry, ends) = self.steps(&a.body, from);
                let ends = self.steps(&a.after, ends).1;
                if a.falls {
                    self.falls(a, &ends, i + 1 < arms.len());
                    fell = ends;
                } else {
                    out.extend(ends);
                }
                if let Some(to) = entry.or_else(|| at.first().map(|e| e.0)) {
                    self.note(a.comment.as_ref(), to);
                }
                Vec::new()
            };
        }
        self.above.truncate(depth);
        out.extend(fell);
        if !*exhaustive {
            let way = |(d, l)| (d, if *unseen { Some("exit not drawn") } else { l });
            out.extend(no.into_iter().map(way));
        }
        if *breakable {
            out.extend(self.branches.pop().map(|b| b.1).unwrap_or_default());
        }
        out
    }
}

/// The text of the comment `c` in the file at `path`: whole up to 6 lines,
/// else where it is; `None` when blank.
pub(crate) fn note_text(c: &Comment, path: &str) -> Option<String> {
    let lines = c.end_line - c.start_line + 1;
    let text = if lines > 6 {
        format!(
            "comment: {lines} lines at {path}:{}-{}",
            c.start_line, c.end_line
        )
    } else {
        c.text.clone()
    };
    (!text.trim().is_empty()).then_some(text)
}

/// The calls of `flow` drawn as no node of their own, by their bytes: a
/// chain step or a wrapper outside the project (or a call of a hidden
/// target whose receiver is such a chain step), never one that takes a
/// nested flow or calls one.
pub(crate) fn undrawn(flow: &Flow) -> BTreeMap<(usize, usize), NotDrawn> {
    let mut all = Vec::new();
    flow.each_call(&mut |_, c| all.push(c));
    // The calls that start where `c` does and are longer or shorter.
    let starting = |c: &MapCall, longer: bool| -> Vec<&MapCall> {
        (all.iter().copied())
            .filter(|b| b.bytes.start == c.bytes.start && b.bytes != c.bytes)
            .filter(|b| (b.bytes.end > c.bytes.end) == longer)
            .collect()
    };
    let mut out = BTreeMap::new();
    for c in &all {
        if !c.takes.is_empty() || c.local.is_some() || c.ends {
            continue;
        }
        let (outside, hidden) = (c.target == Target::Outside, c.target == Target::Hidden);
        let kind = if c.wrapper && (outside || hidden) {
            NotDrawn::Wrapper
        } else if !starting(c, true).is_empty()
            && (outside
                || hidden
                    && matches!(c.site.via, CallVia::Member(None))
                    && starting(c, false)
                        .iter()
                        .any(|r| r.target == Target::Outside))
        {
            NotDrawn::ChainStep
        } else {
            continue;
        };
        out.insert((c.bytes.start, c.bytes.end), kind);
    }
    out
}

/// `flow` drawn as `chart` draws it with `marks`, before the dotted edges;
/// the removed group last.
fn draw<'a>(
    name: &str,
    path: &'a str,
    flow: &Flow,
    closed: &'a RefCell<BTreeMap<*const Arm, bool>>,
    undrawn: &'a BTreeMap<(usize, usize), NotDrawn>,
    marks: &'a Marks,
) -> Chart<'a> {
    let mut c = Chart::new(path, closed, undrawn, marks);
    c.flow(name, &flow.steps);
    if !marks.removed.is_empty() {
        let id = c.id();
        let open = "    subgraph removed [\"removed\"]".to_string();
        c.lines.push((Item::Open(id), open));
        for text in &marks.removed {
            let id = c.id();
            c.nodes += 1;
            let line = format!(
                "    n{id}[\"{}\"]:::removed",
                mermaid_label(&format!("− {text}"))
            );
            let item = Item::Node {
                id,
                chain: Vec::new(),
                marked: true,
            };
            c.lines.push((item, line));
        }
        c.lines.push((Item::Close, "    end".to_string()));
        c.used.insert("removed");
    }
    c
}

impl Chart<'_> {
    /// A nested flow is drawn beside the path: dotted edges tie it to the
    /// calls that take it and to those that call it by name.
    fn tie(&mut self, flow: &Flow) {
        // None from a call inside the subgraph: a nested function calling or
        // passing itself.
        flow.each_call(&mut |_, call| {
            let inside =
                |at: &Range<usize>| at.start <= call.bytes.start && call.bytes.end <= at.end;
            for at in call.takes.iter().filter(|at| !inside(at)) {
                self.dotted(at, "passed to", &call.bytes);
            }
            if let Some(l) = call.local.as_ref().filter(|l| !inside(&l.at)) {
                self.dotted(&call.bytes, "calls", &l.at);
            }
        });
    }

    /// The Mermaid text of `lines` (this chart's or its region's) and the
    /// class definitions it uses.
    fn body(&self, lines: &[(Item, String)]) -> String {
        let mut body = String::from("flowchart TD\n");
        for (_, l) in lines {
            body.push_str(l);
            body.push('\n');
        }
        body.push_str(
            "    classDef oneof stroke-dasharray: 5 5\n    classDef hidden stroke-dasharray: 2 2\n",
        );
        // Measured in Obsidian: each declaration is applied (docs/open-questions.md).
        for (class, def) in [
            ("added", "stroke-width:3px"),
            ("changed", "stroke-width:3px,stroke-dasharray: 6 3"),
            ("removed", "stroke-dasharray: 2 2,color:#666"),
        ] {
            if self.used.contains(class) {
                body.push_str(&format!("    classDef {class} {def}\n"));
            }
        }
        body
    }
}

/// The number of nodes `lines` draw.
fn nodes(lines: &[(Item, String)]) -> usize {
    lines
        .iter()
        .filter(|(i, _)| matches!(i, Item::Node { .. }))
        .count()
}

/// `body` fenced, named `name`: the accessible title runs to the end of its
/// line and is counted in no limit.
fn fenced(name: &str, body: &str) -> String {
    let title = name.replace(['\r', '\n'], " ");
    let body = body.replacen('\n', &format!("\n    accTitle: {title}\n"), 1);
    format!("```mermaid\n{body}```\n")
}

/// What the chart of `flow` draws that its steps do not say, by address:
/// the steps drawn with no node of their own (an unseen branch whose arms'
/// bodies run on the path, a `finally` a path falls into), and the arms
/// whose body falls off its end into the next arm's.
pub(crate) fn walk(flow: &Flow) -> (BTreeSet<*const Step>, BTreeSet<*const Arm>) {
    let (closed, undrawn) = (RefCell::new(BTreeMap::new()), undrawn(flow));
    let marks = Marks::default();
    let c = draw("", "", flow, &closed, &undrawn, &marks);
    (c.in_line, c.fell)
}

/// The most nodes a chart draws: measured in Obsidian (docs/open-questions.md).
pub(crate) const MAX_NODES: usize = 20;

/// Whether a chart of `nodes` nodes and `chars` characters is readable.
pub(crate) fn readable(nodes: usize, chars: usize) -> bool {
    nodes <= MAX_NODES && chars <= 50_000
}

/// The fenced `mermaid` block of `flow` (only a notice when it is not `readable`), named `name`, in the file at
/// `path`.
pub(crate) fn chart(name: &str, path: &str, flow: &Flow) -> String {
    let (closed, undrawn) = (RefCell::new(BTreeMap::new()), undrawn(flow));
    let marks = Marks::default();
    let mut c = draw(name, path, flow, &closed, &undrawn, &marks);
    c.tie(flow);
    let body = c.body(&c.lines);
    if !readable(c.nodes, body.chars().count()) {
        return format!(
            "chart not drawn: {} decisions, {} nodes; read the outline\n",
            c.decisions, c.nodes
        );
    }
    fenced(name, &body)
}

/// The fenced `mermaid` block of `flow` with `marks`: the whole chart when
/// it is `readable`, else its changed region (`region::region`) when that
/// is and a node outside the removed group is marked, else `None`.
pub(crate) fn change_chart(name: &str, path: &str, flow: &Flow, marks: &Marks) -> Option<String> {
    let (closed, undrawn) = (RefCell::new(BTreeMap::new()), undrawn(flow));
    let mut c = draw(name, path, flow, &closed, &undrawn, marks);
    c.tie(flow);
    let whole = c.body(&c.lines);
    if readable(c.nodes, whole.chars().count()) {
        return Some(fenced(name, &whole));
    }
    // Only the removed group marked: a region of "…" tells nothing.
    if !c.lines.iter().any(|(i, _)| matches!(i, Item::Class(_))) {
        return None;
    }
    let lines = region::region(&c.lines);
    let body = c.body(&lines);
    readable(nodes(&lines), body.chars().count()).then(|| fenced(name, &body))
}

/// The flow's calls by form and its constructs not drawn, nested flows
/// included, counted through [`Flow::each_call`] as the Calls list is.
pub(crate) fn coverage(flow: &Flow) -> String {
    fn not_drawn(steps: &[Step], into: &mut BTreeMap<NotDrawn, usize>) {
        for s in steps {
            match s {
                Step::Nested { flow, .. } => {
                    for (k, n) in &flow.not_drawn {
                        *into.entry(*k).or_default() += n;
                    }
                    not_drawn(&flow.steps, into);
                }
                Step::Branch { arms, .. } => {
                    for a in arms {
                        not_drawn(&a.pre, into);
                        not_drawn(&a.body, into);
                        not_drawn(&a.after, into);
                    }
                }
                Step::Loop {
                    pre,
                    body,
                    post,
                    orelse,
                    ..
                } => {
                    not_drawn(pre, into);
                    not_drawn(body, into);
                    not_drawn(post, into);
                    not_drawn(orelse, into);
                }
                Step::Finally { body, .. } => not_drawn(body, into),
                Step::Call(_) | Step::Exit { .. } => {}
            }
        }
    }
    let mut n = [0; 6];
    flow.each_call(&mut |_, c| {
        n[0] += 1;
        n[match c.target {
            _ if c.local.is_some() => 5,
            Target::Resolved(_) => 1,
            Target::OneOf { .. } => 2,
            Target::Outside => 3,
            Target::Hidden => 4,
        }] += 1;
    });
    let mut kinds = flow.not_drawn.clone();
    not_drawn(&flow.steps, &mut kinds);
    for k in undrawn(flow).into_values() {
        *kinds.entry(k).or_default() += 1;
    }
    let kinds: Vec<String> = kinds
        .iter()
        .map(|(k, n)| format!("{n} {}", k.label()))
        .collect();
    // A call of a closure or nested function drawn in the chart.
    let local = if n[5] > 0 {
        format!(", {} local", n[5])
    } else {
        String::new()
    };
    let mut out = format!(
        "Coverage: {} calls: {} resolved, {} one of, {} outside, {} hidden{local}. Not drawn: {}.",
        n[0],
        n[1],
        n[2],
        n[3],
        n[4],
        if kinds.is_empty() {
            "none".to_string()
        } else {
            kinds.join(", ")
        }
    );
    if flow.syntax_errors {
        out.push_str(" Syntax errors: chart may be incomplete.");
    }
    out
}

mod region;

#[cfg(test)]
mod cpp_tests;
#[cfg(test)]
mod tests;
