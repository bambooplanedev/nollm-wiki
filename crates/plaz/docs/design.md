# plaz — design

Approved 2026-11-13.

Status: function charts for Rust, Python and C/C++, call targets, index pages, `plaz build` and `plaz setup` exist (a preview, installed with nollm-wiki). "What changed in the logic" pages (`map/changes/`, refreshed by a git hook) exist too. State diagrams, the other languages and publishing are planned; each is marked as planned where it appears below.

## Why

Large projects written mostly by coding agents are too big to hold in one head, and the owner did not write the code. Bugs surface late, at manual checks, and that is where technical debt grows. The worst ones are not broken wiring but wrong logic: an action runs "because X", and X is wrong, incomplete, or only valid under other conditions, yet the action runs every time.

plaz shows what the code really does, so that:

- the owner reads each decision with its literal condition in a browser and sees "that is not what I meant";
- the owner, after an agent's commit, sees which conditions and transitions changed (see "What changed in the logic").

The map never judges whether a "because" is right. It shows it; the human judges. It shows changes; it does not enforce acknowledgement.

## A separate tool from `wiki`

`wiki` is for agents: its measure is whether an agent finds exact `path:start-end` context fast. plaz is for people: its measure is whether a person understands the logic correctly. Mixing them would let map changes move the measured agent behaviour of `wiki`, and one README would promise two products.

plaz depends on `wiki-code` only: a crate in this workspace, used by path, that holds the code model (file walking, parsing, the item model, call sites, the candidate index used to find call targets, comment text) and the link extraction (`links`: the model of the charts, decision flow and call resolution). plaz holds the charts, pages, names and index. The pages, search and MCP tools of `wiki` live in the `wiki` crate, which plaz does not use, and `wiki` knows nothing about the map. One set of tree-sitter grammar versions, pinned exactly in `wiki-code`, serves both. A compiled wiki is optional: the map is built from sources alone. When a compiled wiki vault is present, references to code become wikilinks to its code pages; without it they are plain `path:start-end`. Navigation between charts uses the map's own pages and never needs the wiki.

## What it shows

No end-to-end flows and no entry points: the map never claims which path a run takes through the functions. Every page starts with its title as a heading. Each function gets a section with:

1. **Level**, right under the signature, only for a function the index expands under a function no charted function calls: the depth at which it does (0 for that one), as `Level 2 in the index`, "index" linking to that index page.
2. **Locals**, under the signature and the level line: the names the body declares, parameters left out (they are in the signature), sorted by name, each with its type where the code writes one (`item: Entry`). Python `global` and `nonlocal` names go on an `Outside names:` line instead. No line when there are none. A nested function's or closure's names stay with its own sub-chart and are not listed.
3. **Called from**: the functions that call it, each linking to its chart, split into "certainly calls" and "may call (if this `get` is this one)".
4. **Outline**, a nested list above the chart: the text form of what the chart draws, with every decision, its literal condition and every call link. It says nothing the chart does not. The arms of an `if` chain are siblings, each after the first as `else if` (Python `elif` too; not `try`/`except`/`catch` arms or `#if`/`#elif` groups, which are plain) and one with no condition as `else`, so a chain reads apart from separate `if`s; `match` and `switch` arms are children of their head. A `case` whose body runs off its end into the next arm's ends with `falls through to` that arm. A `do … while` lists its body first (`loop, body first:`), a `do … while (0)` reads `run once:`, and the `else` of an endless loop reads `else, never run`, as in the chart. A call that never returns has the child `ends the function`. It is the readable form when the chart is large and the accessible form of the chart.
5. **Decision flowchart** (UML activity, Mermaid) of the body: every `if` / `else if` / `switch` / `match` arm is a diamond holding the literal condition code and the whole comment attached to it; actions and calls in order. It is drawn only when it has at most 20 nodes (`MAX_NODES`) and 50,000 characters; otherwise one line `chart not drawn: N decisions, M nodes; read the outline` stands in its place. The threshold is measured (open-questions.md, "Chart threshold"). Nodes carry no click links: no click form opens a note in Obsidian (measured); the links are in the outline and the Calls list. The chart's accessible title is the function's name.
6. **Calls**: the callees as a plain wikilink list (guaranteed navigation in Obsidian and Quartz).

The person builds the path by moving up and down between charts. The map makes no claim it cannot back.

**Index pages** (owner decision, 2026-11-26) are the way in from the top. They re-list, top down, only the links the function sections already state as certain (a single link in **Calls**), and claim nothing of their own: cross-function edges are where a map lies, so no edge is added, guessed or followed through "one of". `map/index.md` lists the top directories, each with the count of functions its page lists, and carries the trees that start in the files at the top of the tree; each top directory has `map/index/<dir>.md`, holding the trees that start in its files. Trees stop indenting past level 9 (`INDENT_CAP`, measured in Obsidian); a deeper line starts with `↳N`, its level. A page has up to four sections, each grouped by file:

- **Not called by any charted function**: these functions, each with what it certainly calls nested under it, in the order of its Calls list.
- **Called only by calls that may be another function**: the functions whose only callers are "may call", the same way.
- **In a call cycle no function above reaches**: what is left. Each tree starts on a cycle: from the first function left, in the order below, up its first certain caller until one repeats; that one starts the tree.
- **Not called, calling nothing certain**: a flat list.

Files with a `main` function come first, then by path; in a file `main` comes first, then source order. A breadth-first walk over all the trees, in that order, places each function once: at the shallowest depth the first section's trees reach it, or else where a later section's walk first reaches it (the second section's trees together, then each cycle tree in turn); it is expanded there, and every other function that certainly calls it lists it on its own last line, "also calls" (recursion included). A tree follows calls into other directories; it sits on the page of the directory where its first function is. The page says that "not called" is only what the map sees: a function may still be called through a value, a trait or virtual call, a macro, an attribute, or from outside the project. No "entry point" wording, no sequence diagrams, no path claims beyond these links.

**State diagrams** (planned, not built), simple shape only: an enum-typed field assigned enum literals, with the guard from the enclosing branch and the method or arm as the event. Shown as a *candidate* state machine. Other shapes (computed targets, string-literal unions, typestate) get a "not covered" note. The owner states that the order state machine of a C++ trading system is implemented fully in this shape (not checked yet).

## Call targets: four forms, never a guess

The code is deterministic, so an undetermined target is written as what it is: "either … or …".

| Form | When | Shown as |
|---|---|---|
| **Resolved** | qualified path that resolves, `self`/`Self` receiver with no override in a subclass, or a receiver of known type, with one target | a link |
| **One of** | member call on a receiver of unknown type with project candidates, or `self` call with overrides | "one of: A, B, or outside the project", each a link |
| **Outside** | path or receiver type known to be external (std, dependency, an import that resolves to no project file) | "outside the project" |
| **Hidden** | call to a parameter, local, closure, function value, unknown `Q::` path, nested def | "target not visible", never "outside", never "one of" |

The node text is always the literal call (`ask(messages)`), on one line; past 80 characters its middle is cut to `…`, so its start and its end stay visible (the Calls list shows the same text). The form only decides the link. When unsure: Hidden.

A closure, nested function or lambda with control flow of its own is a sub-chart beside the path. Dotted edges tie it to the path, saying where it is used and nothing about when or how often it runs: `passed to`, from the sub-chart to the call that takes it as an argument (to the innermost call whose arguments hold it); `calls`, from a call of it by name to the sub-chart. A call by name counts only when that name is bound once in the whole function, nested flows included (no parameter, loop variable, second `let` or item of that name), by a Rust `let` (not a `let mut` with a declared type) or a C++ `auto` declaration (a declared type such as `std::function` may be assigned another function), and the call stands where the binding is in scope: after a Rust `let` or a C++ declaration, in the rest of its block; in the whole block of a Rust nested `fn`; from a Python nested `def` (undecorated, in no class) to the end of the function around it. Such a call is drawn as a local call (a rounded box), and a call naming it as an argument (`v.sort_by_key(fits)`, `filter(keep, rows)`) gets a `passed to` edge too. Its Calls line reads "the closure `fits` nested in this function" (`lambda`, `nested function`), and the coverage line counts it as `local`. It is no call target: Called from and the index pages do not list it. Any other call of a local stays Hidden.

A call adds a node of its own only when it says something the nodes around it do not (owner decision, 2026-11-26). A step of a method chain outside the project is not drawn when a longer call of the chart starts with its text: `a.b().c().d()` is one node, the outermost, whose text holds the steps (so is a "target not visible" step whose receiver is such a step). A step that links into the project, or reads "one of", stays a node of its own, as does one that takes a closure drawn in the chart. Rust's `Some(…)`, `Ok(…)` and `Err(…)` outside the project build a value and are not drawn; the calls in their arguments are. The Calls list keeps every call, and the coverage line counts what is not drawn (`chain step`, `Some/Ok/Err`). Calls that follow one another on one straight path (no decision, join, note or sub-chart between them) and all read "outside the project", or all "target not visible", are one node of that form with one call per line, in order, at most 8 lines a node. A call that links, reads "one of", is local, never returns or is an end of a dotted edge is a node of its own and ends the run. Each call keeps its line, so the coverage line counts nothing for these.

Each chart carries a coverage line: counts of resolved / one of / outside / hidden calls (and local ones, when there are), plus branches and code not drawn (Rust `?`, `unwrap_or`, Rust `assert!`-family macros and Python `assert` (counted as `assert`, no node), conditions inside closures or ternaries, C/C++ `#if` branches, `goto` and jumps hidden in macros, chain steps and wrappers not drawn).

## What changed in the logic

Two pages under `map/changes/`, written by the hook build (`plaz hook`, and `plaz setup` once) and linked from `map/index.md`: `last-commit.md` (HEAD against its first parent) and `this-branch.md` (HEAD against the merge-base of HEAD and the default branch: the remote's HEAD if set, else `main`, else `master`; in a stack of branches it includes the lower branches). The new side is always the HEAD commit, taken from `git archive`, never the working tree: uncommitted edits cannot leak into a page. There is no Uncommitted page and no way to compare against another base. A plain `plaz build` does not write or prune `map/changes/`, so `map/index.md` is the same whichever command ran last; one writer lock covers both. Git is the history; no map history is stored.

A page whose comparison does not exist is one line saying so: not a git repository; no commit; root commit; on the default branch; no merge-base; no default branch (`No default branch (no remote HEAD, main or master): nothing to compare.`); shallow clone (the parent or merge-base is not fetched); `Could not read commit `<sha7>`: nothing to compare.` A detached HEAD says "detached" in the header and compares the same. Each page names the commits it compares by their first 7 hex digits, never times, so its text depends only on git state.

Both trees are built in full: an untouched function's call target can change when another file changes, so no "changed files only" shortcut. A function is listed when its signature, a decision, an exit (`return`, `break`, `continue` and the other exits plaz draws) or a call differs, or a call's target form or resolved target changed (also in unchanged code). Code that changed outside decisions, calls and exits (a token hash that drops comments and keeps Python indentation differs, and nothing above shows it but a changed call target, which comes from another file) is one line, `code changed outside decisions and calls`, with its lines. Changes to comments or spacing only (the tokens are equal, the text differs, as after `cargo fmt`) appear only in the count line, as `comment or spacing only`. A false "changed" line is cheaper than a silent miss. A page with no function listed says `No changes in function logic.`; on every page, under the count line, `Code or comments outside functions changed in: `a.rs`, `b.py`.` names the map's files whose code or comments outside charted functions differs (consts, statics, macros, types, module-level Python, imports, comments there): each file's lines outside its charted functions and test code (test functions have no chart), whitespace dropped, hashed and compared, a file on one side only against an empty one.

- **Identity.** A function is its file path and qualified name; the parameter list breaks a tie only when that pair is not unique on a side, then position (`_2`). A changed parameter list is one `signature: old → new` line. A decision or exit is its kind, condition text and the path of ancestor decisions and arms, by condition or header text, never by line label. Calls are a multiset within the function, by text and target, without the ancestor path.
- **Moves and renames** are found before comparing. Moved: the same qualified name, unique among the removed and added functions. Renamed: a different name, a body hash unique on both sides, a minimum body size. Resolved call targets are compared through that map, so a move does not list its callers. Moves are one line per file pair, with a count.
- **Pairing.** An edited condition is one `~ old → new` line when both are the same kind, exactly one was removed and one added under the same parent, and neither text exists elsewhere on the other side; else `− old` next to `+ new`, in position order with its parent path. Edited conditions are found before wrapping, outer ones first, and the old side's paths are read through them, so what stayed under an edited condition is no change (it is not "now inside" the new text). A pair whose new condition still heads a wrap once read so is a wrap beside a removed condition: `−` and `+`, not paired.
- **Wrapping.** Decisions and exits whose text and path vanished but whose text reappears exactly once under a new parent are one line per new parent (`now inside `limit > 0`: 7 decisions`).
- **Namesakes.** Functions changed only because a new namesake joined a "one of" list are grouped under one line per new candidate, each function listed under it, folded, with no charts; they have their own count in the header and are not in "N functions changed".
- **Layout.** A header line with the counts, then per function (sorted by file path, then position) a list: signature, decisions, exits, then calls, each with its parent path, marked `+`, `−` or `~` in the text; colour or dash styling is extra. Under the list one chart of the new state, with the removed nodes in a dashed group, drawn when readable. A chart over the threshold shows only the changed region: the changed nodes, the chain of decisions above each, their direct neighbours, the rest as single `…` nodes; if even that is over the threshold, the list stands alone. Literal text only, through the same escaping as the map.
- **The hook.** One `reference-transaction` hook (git 2.28+) that acts on the `committed` state, so commit, amend, merge, rebase, reset, checkout and a fetch that moves the default branch are covered. It is one line, inserted into the hook file right after its `#!` line, never replacing the file: `( { [ "$1" = committed ] && [ -x <exe> ] && <exe> hook; } </dev/null >/dev/null 2>&1 & ) # plaz: map/changes`. It runs in the background with all streams closed, in a subshell so it is no child of the hook script (a `wait` in the user's script does not wait for it), so git never waits; the earlier forms of the line, which end in the same marker, are replaced where they stand; it prints nothing, never fails the git command and does nothing when the binary is missing. The hook runs on every committed ref transaction, with no ref filter; `plaz hook` checks the state and exits when both pages already name the current state. One build runs at a time: a trigger that arrives while another is queued exits, since the queued run reads the newest state. A run that finds the map gone once it has the writer lock (`plaz setup --remove` ran meanwhile) writes nothing. `plaz setup` installs it by default (`--no-hook` skips it) only when the source is the repository top; a subdirectory source gets the pages written at setup, but no hook. It prints the line to add instead of writing when `core.hooksPath` is set, the hooks folder resolves outside the git directory (a symlink into the work tree), the hook file is a symlink, is not UTF-8 or has a shebang other than sh, bash, dash, zsh or ksh. It also prints the line to add when the hook file is not executable (the user disabled it): plaz never re-enables it. `plaz setup --remove` gives back the exact bytes of the hook file. This is a git hook, not an agent hook: plaz still tells agents nothing.

## Output

Markdown pages with Mermaid, written by default into `<source>/.nollm-wiki/map/`, beside the pages of `wiki`, or into a vault given with `--vault`, with references to code as wikilinks to the wiki's code pages when that vault has them and as plain `path:start-end` otherwise. Obsidian opens them as a vault and is the main view; Quartz can build them into a browser site, but nothing in plaz is tuned to it. The pages are for people: `plaz setup` tells agents nothing about them. plaz emits Quartz-compatible content; it does not ship or run Quartz. One vault holds the map of one source tree: a build that finds no code file warns and leaves the vault as it is.

## Non-goals

- No model, no paraphrase of conditions, no guessing of intent, no flagging of "suspicious" logic.
- No end-to-end flows, entry points, or sequence diagrams: navigation between charts replaces them, and the index pages re-list certain links from the top down, claiming no path beyond them.
- No Uncommitted page and no comparison against another base: the change pages are HEAD against its parent and against the merge-base with the default branch.
- No stored map history.
- No project specs as a source: the map must work on any repo.
- No precise name resolution of our own (Sourcetrail and GitHub stack-graphs both died on per-language upkeep).
- No cross-language links.
- No changes to the behaviour of `wiki`, its search, hints or MCP tools.

## Anti-goal

A misleading map: a person reads it and comes away with an understanding that does not match what the project does. If the map cannot be sure, it says so in place; an honest "not visible" beats a confident wrong link.

## Decisions

Decided by the owner:
- Audience: the owner first, the agent second.
- Literal code and comments only, no model; doubt shown as "either … or …".
- Logic inside functions plus caller/callee navigation.
- Index pages from the top down (2026-11-26), re-listing certain links only; this revisits the earlier "no entry points" rule, whose reason stands.
- Lighter charts (2026-11-26): chain steps and `Some`/`Ok`/`Err` wrappers outside the project are not drawn, the Calls list and the coverage line still name them, and runs of calls that link nowhere share a node, a line each; this revisits the earlier "charts complete, no collapsing" rule.
- State diagrams in the simple shape; sequence diagrams deferred.
- Obsidian is the main view (owner decision, revised 2026-12-12; earlier: a browser view through Quartz). Quartz builds the pages but is not a target of rendering work. Agent access too (planned, see open-questions.md).
- Change pages refreshed by a git hook (2026-12-12): last commit and this branch, from git, no stored history, no command to compare against another base.
- A tool of its own, depending on the code layer of `wiki` (`wiki-code`) as a library; it began in a repository of its own and is now a crate of this workspace, depending on it by path.

Made during design (open to change):
- Comments shown whole up to a line cap, then a link to the lines; never cut to the first sentence.
- Charts complete in what they decide: every decision, exit and call that links or reads "one of" is a node; only calls that repeat what another node says are left out or put together (see "Call targets"), and the Calls list stays the complete view. No collapsing of large functions: every function has its outline, and its chart is drawn only when readable in Obsidian (20 nodes, 50,000 characters, measured); otherwise a notice points to the outline.
- Python nested defs and closures drawn as their own sub-charts.
- Mermaid output escaped (quotes, `{}`, `<>`, `|`, `\`, `:`, `$`) and validated with mermaid-cli in tests; chart node clicks measured in Obsidian: none opens a note, so charts carry no click links and the outline and the Calls list hold the links.
- Measurement gate before release, on projects not used to design this: zero wrong "resolved" links, every "one of" contains the true target or is "hidden", every diamond's text equals the source.

## Constraints

- Every language `wiki-code` supports (Rust, Python, C/C++, Go, JS/TS incl. Vue/Svelte scripts, bash) at full depth for flowcharts; shapes not handled yet get an explicit "not covered" note. Rust, Python and C/C++ are charted today (a preview); the others are planned.
- Research before extending; no tuning to one author's tree.
- Text in English.

## Open

See [open-questions.md](open-questions.md).
