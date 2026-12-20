//! The constants that decide the order of `search` results and of the symbol
//! lines under a hit. Tuning the ranker is a change to this file.
//!
//! ```text
//! Pass 1 (candidates and statistics), pass 2 (score):
//!   N = pages passing the kind filter; len(p) = words of page content; avglen = mean len
//!   df(t) = pages where t scores in a field (prefix/stem tiers included), occurs in the
//!           body as a substring, or names the page's file
//!   idf(t) = ln(1 + (N - df + 0.5) / (df + 0.5))
//!   tf(t,p) = non-overlapping substring count of t in the lowercased content
//!   body(t,p) = tf·(K1+1) / (tf + K1·(1 - B + B·len/avglen))
//!   fields(t,p) = Σ W_f · tier_f(t) over title (W_NAME), alias, summary, heading; tier is 1.0
//!                 for an exact or prefix hit, STEM_TIER for a stem hit
//!               + W_SYMBOL if t is a whole item name, else W_SYMBOL_WORD for a word of
//!                 one (× STEM_TIER on a stem hit)
//!               + W_SYMBOL_DOC·tier for the doc's first sentence; only if it misses,
//!                 W_SYMBOL_DOC_REST·tier for the rest of the doc
//!               + W_TITLE if the query's word set equals the page title's
//!               + W_SYMBOL if the query's word set equals one item's name words
//!               + W_IN_ONE_NAME if there are 2+ query words, all inside one longer
//!                 item name (the two bonuses above only when t missed the title)
//!   score(p) = Σ_t idf(t)·(fields(t,p) + W_BODY·body(t,p))
//!              + W_FILE·Σ_{t names p's file} idf(n_t)/√n_t,  n_t = pages t names by file
//!   Each date in the query is one more token t, hitting only the memory notes
//!   updated that day: fields = W_TITLE, no body, no file term.
//!   Matching is OR: any token (or date) hitting makes a candidate, and there is no
//!   coordination factor for the share of tokens matched.
//!   order: score desc, then (notes-only scope) `updated` newest first, then pagerank
//!          desc, then id asc; pagerank never enters the score.
//! Symbol lines: per token idf·(name + doc) with the IW_* weights, test items × TEST_ITEM_FACTOR,
//!   at most SYMBOLS_PER_PAGE per page, kept if ≥ MIN_REL_SYMBOL × the best line of the
//!   response, or the page's own best line.
//! ```

use super::Wiki;

impl Wiki {
    // Field weights for search scoring. Values from the 2026-09-02
    // search-scoring design; tuning is a constants-only change.
    // `W_HEADING` is deliberately below `W_SUMMARY`: at 1.5 an incidental
    // heading word on a large page outranked the page named for the query.
    pub(super) const W_NAME: f64 = 3.0;
    // Added per token when the query is the page's whole title: a title
    // query finds its page although symbol words of other pages share the
    // title's words (`summary_suffix` against the page `Summary`).
    pub(super) const W_TITLE: f64 = 3.0;
    // Added for a token that is the page's file name or a path suffix of it
    // (`names_file`), times `idf` of the N pages it names and over `sqrt(N)`: a
    // name on many pages (`mod.rs`) must not crowd out the answer to the query's
    // other words, and `df` would sink a header many files include. Measured
    // 2026-11-01 on 3 local projects, 866 queries naming a unique file: first
    // in 778 (19 before), top 5 in all (126 before), the other answer's top 10
    // unchanged. 120 naming a shared name: that answer's top 5 106 of 108 (base
    // 108); a sort key cut it to 26, plain `df` idf at 12.0 to 81.
    pub(super) const W_FILE: f64 = Self::W_NAME + Self::W_TITLE;
    pub(super) const W_ALIAS: f64 = 2.0;
    // Page fields from code items (`symbol_fields`), private and method
    // items included, test and module items never. A whole item name
    // scores `W_SYMBOL`, a word of one `W_SYMBOL_WORD`; `W_SYMBOL` sits
    // above the word weight plus the doc weight and below `W_NAME` (checked at compile time
    // at the end of this file), so a page naming the query beats a page whose names merely
    // contain it, and a page titled by the query beats both. Tuned on the
    // symbol eval's `tune` split (2026-10-23): `W_SYMBOL_DOC` 0.5 → 0.75
    // moved a doc query to file@1; 1.0 cost a title query. `W_SYMBOL` 3.0 →
    // 2.8 restored the `W_NAME` rule and moved no eval rank.
    pub(super) const W_SYMBOL: f64 = 2.8;
    pub(super) const W_SYMBOL_WORD: f64 = 2.0;
    // Per word, when all the query's words sit inside one longer item name.
    pub(super) const W_IN_ONE_NAME: f64 = 1.0;
    pub(super) const W_SYMBOL_DOC: f64 = 0.75;
    // A token the first sentence misses but the rest of the doc has.
    pub(super) const W_SYMBOL_DOC_REST: f64 = Self::W_SYMBOL_DOC / 2.0;
    pub(super) const W_SUMMARY: f64 = 1.5;
    pub(super) const W_HEADING: f64 = 1.0;
    pub(super) const W_BODY: f64 = 1.0;
    // BM25 term-frequency saturation (`K1`) and length-normalisation
    // strength (`B`). Textbook values, untuned: nineteen eval cases cannot
    // tell `B = 0.5` from `0.75`.
    pub(super) const K1: f64 = 1.2;
    pub(super) const B: f64 = 0.75;

    /// The share of a field's weight a stem-only hit earns: below an exact
    /// or prefix hit, so `sorted` still prefers the page that says `sorted`
    /// over one that says `sorting`. 0.3 measured 2026-10-31 against 0.5:
    /// same symbol and retrieval evals, hint precision 12/18 vs 11/18.
    pub(crate) const STEM_TIER: f64 = 0.3;

    // Item scores for the symbol lines under a hit: per query token,
    // `idf · (whole name or name word) + idf · doc`, test items scaled down;
    // a query made of exactly the name's words scores every token as whole.
    // A whole-name match outranks any word match, even one whose item also
    // matches by doc (checked at compile time below): at 2.5, graph.rs
    // `resolve_link`'s word plus its doc put it above the method `resolve`.
    pub(super) const IW_WHOLE: f64 = 3.5;
    pub(super) const IW_NAME_WORD: f64 = 2.0;
    pub(super) const IW_DOC: f64 = 1.0;
    pub(super) const IW_DOC_REST: f64 = Self::IW_DOC / 2.0;
    pub(super) const TEST_ITEM_FACTOR: f64 = 0.5;
    /// Symbol lines per page at most.
    pub(super) const SYMBOLS_PER_PAGE: usize = 3;

    /// A line is shown only if it scores at least this share of the best line
    /// in the whole response, or is (tied for) its page's best.
    pub(super) const MIN_REL_SYMBOL: f64 = 0.3;
}

// A whole-name match must outrank any word match, on the page and on the
// line, even when the word's side also matches by doc; a title match must
// outrank a whole-name match; words inside a longer name rank below both.
const _: () = assert!(
    Wiki::STEM_TIER > 0.0
        && Wiki::STEM_TIER < 1.0
        && Wiki::W_IN_ONE_NAME < Wiki::W_SYMBOL
        && Wiki::W_SYMBOL < Wiki::W_NAME
        && Wiki::W_SYMBOL > Wiki::W_SYMBOL_WORD + Wiki::W_SYMBOL_DOC
        && Wiki::W_SYMBOL_WORD > Wiki::W_SYMBOL_DOC
        && Wiki::IW_NAME_WORD > Wiki::IW_DOC
        && Wiki::IW_WHOLE > Wiki::IW_NAME_WORD + Wiki::IW_DOC
);
