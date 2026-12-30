//! `wiki-code`: the code layer shared by the wiki compiler and its sibling tools: the item model, the source tree walk, tree-sitter code extraction, the candidate index calls resolve against, and import resolution.
//!
//! What a second consumer may rely on (the contract):
//!
//! - [`extract`], [`handles`], [`is_cpp_fragment`], [`CodeFile`],
//!   [`CodeUnit`] and [`pair_declarations`]: one file's items, and the C/C++
//!   pairing across files;
//! - [`analyze()`] with [`Analyzed`], [`Source`], [`Def`] and [`Call`]: the same
//!   items with the trees they came from, each item's node, the calls under a
//!   node with their literal text, and comment text. `analyze` is `None` for
//!   a file with no grammar or one the parser fails on. Items' `call_sites`
//!   come from the last source only, by line: a C/C++ file with
//!   preprocessor-split braces has two sources and can list a function once
//!   per tree, the first-tree item with empty `call_sites`. Give
//!   [`Source::calls_at`] only nodes of that same source;
//! - [`import_lines`]: where a file's import statements stand;
//! - [`model`]: the item types;
//! - [`walk`]: the source tree walk ([`walk::walk`], [`walk::Walked`],
//!   [`walk::SourceFile`], [`walk::SKIPPED_DIRS`], [`walk::pruned_dir`];
//!   `walk::skipped` and `walk::walk_memory` are wiki-only);
//! - [`index`]: the candidate index a call site resolves against
//!   ([`index::Index`], [`index::Scope`], [`index::Family`], [`index::FnRef`],
//!   [`index::sees`], [`index::owner_key`]);
//! - [`imports`]: import resolution ([`imports::Imports`]);
//! - [`links`]: the links between code: the decision flow of each function
//!   and call resolution, for Rust, Python, C and C++; `plaz` renders it.
//!   Rely on [`links::source::load`] and [`links::source::project`],
//!   [`links::resolve::resolve`] with [`links::resolve::Resolved`] and its
//!   `project`, `definitions`, `edges` and `place`, with
//!   [`links::resolve::Edge`] and [`links::resolve::EdgeKind`], and
//!   [`links::flow::charted`];
//! - [`tree_sitter`], re-exported at the version the grammars are pinned to.
//!
//! [`support`] is not part of the contract: it holds text helpers the wiki
//! compiler shares with this crate and may change with the compiler. Nor is
//! [`links::model`]: it is the chart model `plaz` draws from and may change with
//! `plaz`.

pub mod analyze;
pub mod imports;
pub mod index;
pub mod links;
pub mod model;
pub mod support;
pub mod walk;

/// The folder inside a project that the tools write into.
pub const OUT_DIR: &str = ".nollm-wiki";

mod formats {
    pub(crate) mod code;
    pub(crate) mod extract_cpp;
    pub(crate) mod extract_jsx;
    pub(crate) mod extract_python;
    pub(crate) mod extract_rust;
    pub(crate) mod extract_shell;
    pub(crate) mod extract_simple;
    pub(crate) mod extract_svelte;
    pub(crate) mod extract_vue;
}
mod summary;

pub use analyze::{analyze, import_lines, Analyzed, Call, Def, Source};
pub use formats::code::{
    extract, handles, is_cpp, is_cpp_fragment, CodeFile, CodeUnit, MEMBERS_PER_FILE,
};
pub use formats::extract_cpp::{declarator, pair_declarations};
pub use tree_sitter;
