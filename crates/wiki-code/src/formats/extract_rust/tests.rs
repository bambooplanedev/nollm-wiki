//! Tests for `extract_rust`: qualification, test-module stripping, summaries, placement and docs.
use crate::formats::code::testutil::{assert_has, assert_lacks, item_lines};

#[test]
fn a_const_only_module_without_docs_prefers_an_impl_header_to_the_const() {
    let src =
        "pub const LIMIT: u32 = 5;\nstruct Foo;\nimpl Display for Foo {\n    fn fmt(&self) {}\n}\n";
    let e = crate::extract("cache.rs", src);
    assert_eq!(
        e.summary.as_deref(),
        Some("impl Display for Foo"),
        "FreeValue must rank below Header: {:?}",
        e.symbols
    );
}

#[test]
fn a_trait_impl_with_an_associated_const_summarizes_as_its_impl_header() {
    // An associated const and type inside a trait impl do not displace the impl
    // header as the summary.
    let src = "impl Iterator for Counter {\n    type Item = u32;\n    const FOO: u8 = 1;\n    fn next(&mut self) -> Option<u32> { None }\n}\n";
    let e = crate::extract("c.rs", src);
    assert_eq!(
        e.summary.as_deref(),
        Some("impl Iterator for Counter"),
        "symbols: {:?}",
        e.symbols
    );
}

#[test]
fn rust_restricted_visibility_is_not_an_export() {
    let src = "pub fn public_one() {}\npub(crate) fn crate_only() {}\npub(super) fn super_only() {}\npub(crate) struct CrateType;\nstruct Holder;\nimpl Holder {\n    pub fn kept(&self) {}\n    pub(crate) fn impl_crate_only(&self) {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "pub fn public_one()");
    assert_has(&e.symbols, "pub fn Holder::kept(&self)");
    for leaked in ["crate_only", "super_only", "CrateType", "impl_crate_only"] {
        // each name is not exported outside the crate
        assert_lacks(&e.symbols, leaked);
    }
}

#[test]
fn rust_trait_visibility_gated() {
    let src = "pub trait Public {\n    fn m(&self);\n}\ntrait Private {\n    fn n(&self);\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "pub trait Public");
    // private trait leaked as export
    assert_lacks(&e.symbols, "Private");
}

#[test]
fn rust_module_level_const_static_and_type_alias() {
    let src = "pub const CACHE_VERSION: u32 = 1;\npub static NAME: &str = \"x\";\npub type Pack = Vec<u8>;\nconst PRIVATE: u8 = 3;\n";
    let e = crate::extract("t.rs", src);
    // A const's contract is its type AND its value; the value is the half a
    // reader cannot guess from the name.
    assert_has(&e.symbols, "pub const CACHE_VERSION: u32 = 1");
    assert_has(&e.symbols, "pub static NAME: &str = \"x\"");
    // An alias without its target would be useless, and `type_item` has no
    // `value:` field, so nothing is cut.
    assert_has(&e.symbols, "pub type Pack = Vec<u8>");
    assert_lacks(&e.symbols, "PRIVATE");
}

#[test]
fn inherent_impl_methods_are_qualified_with_their_type() {
    let src = "pub struct Wiki;\nimpl Wiki {\n    pub fn search(&self, q: &str) -> Vec<Hit> { todo!() }\n    fn helper(&self) {}\n}\npub fn free_function() {}\n";
    let e = crate::extract("query.rs", src);
    assert_has(
        &e.symbols,
        "pub fn Wiki::search(&self, q: &str) -> Vec<Hit>",
    );
    // a top-level function must stay unqualified
    assert_has(&e.symbols, "pub fn free_function()");
    assert_lacks(&e.symbols, "helper");
}

#[test]
fn generic_inherent_impl_strips_type_arguments() {
    let src = "impl<T: Clone> Holder<T> {\n    pub fn get(&self) -> T { todo!() }\n}\n";
    let e = crate::extract("t.rs", src);
    // `Holder::get` is valid Rust and sorts beside the type's other
    // methods; `Holder<T>::get` would be neither.
    assert_has(&e.symbols, "pub fn Holder::get(&self) -> T");
}

#[test]
fn function_local_trait_impls_and_traits_are_not_exports() {
    let src = "pub fn outer() {\n    pub struct Local;\n    impl Local {\n        pub fn hidden(&self) {}\n    }\n    pub fn nested() {}\n    pub struct Inner { pub x: u8 }\n    pub enum E { A }\n    impl Display for Local {\n        fn fmt(&self) {}\n    }\n    pub trait Hidden {\n        fn h(&self);\n    }\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.symbols, vec!["pub fn outer()".to_string()]);
}

#[test]
fn generic_trait_impl_keeps_its_type_arguments() {
    let src = "impl<T: Clone> Display for Wrapper<T> {\n    fn fmt(&self) {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "impl<T: Clone> Display for Wrapper<T>");
    assert!(
        e.symbols
            .iter()
            .any(|s| s == "fn <Wrapper<T> as Display>::fmt(&self)"),
        "a trait impl keeps the full type, unlike an inherent impl: {:?}",
        e.symbols
    );
}

#[test]
fn items_in_an_inline_module_stay_unqualified() {
    let src = "pub mod inner {\n    pub fn in_mod() {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "pub fn in_mod()");
}

#[test]
fn rust_test_module_stripped_with_marker() {
    let src = "//! Docs.\npub fn real() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn checks_real() {\n        real();\n    }\n}\n";
    let e = crate::extract("src/thing.rs", src);
    assert!(
        !e.body.contains("checks_real"),
        "test fn text must be gone: {}",
        e.body
    );
    assert!(!e.body.contains("#[cfg(test)]"), "body: {}", e.body);
    // Removed span = the attribute line through the closing brace: 9 lines.
    assert!(
        e.body.contains("// [tests omitted: mod tests, 9 lines]"),
        "body: {}",
        e.body
    );
    assert!(e.body.contains("pub fn real()"), "body: {}", e.body);
}

#[test]
fn rust_without_test_module_round_trips_byte_identical() {
    let src = "//! Docs.\nuse std::fmt;\npub fn only() {}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.body, src);
}

#[test]
fn rust_two_test_modules_get_two_markers_in_source_order() {
    let src = "pub fn a() {}\n\n#[cfg(test)]\nmod early_tests {\n    #[cfg(test)]\n    mod inner {\n        #[test]\n        fn t1() {}\n    }\n}\n\npub mod mid {\n    #[cfg(test)]\n    mod mid_tests {\n        #[test]\n        fn t2() {}\n    }\n}\n\npub fn b() {}\n\n#[cfg(test)]\nmod late_tests {\n    #[test]\n    fn t3() {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(
        e.body,
        "pub fn a() {}\n\n// [tests omitted: mod early_tests, 8 lines]\n\npub mod mid {\n    // [tests omitted: mod mid_tests, 5 lines]\n}\n\npub fn b() {}\n\n// [tests omitted: mod late_tests, 5 lines]\n"
    );
}

#[test]
fn rust_entirely_test_module_body_is_just_the_marker() {
    let src = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.body.trim(), "// [tests omitted: mod tests, 5 lines]");
}

#[test]
fn code_after_a_test_module_on_the_same_line_is_not_commented_out() {
    let src = "pub fn before() {}\n#[cfg(test)]\nmod tests { #[test] fn t() {} } pub fn after() -> u8 { 1 }\n";
    let e = crate::extract("t.rs", src);
    let marker_line = e
        .body
        .lines()
        .find(|l| l.contains("[tests omitted"))
        .unwrap_or_else(|| panic!("no marker in body: {}", e.body));
    assert!(
        !marker_line.contains("pub fn after"),
        "code following the module was swallowed by the marker comment: {marker_line}"
    );
    // The body assertion above only catches the symptom; the stake is
    // that a same-line export doesn't silently vanish from the page's
    // exports once the newline separates it from the marker comment.
    // export following the test module on the same line was lost
    assert_has(&e.symbols, "pub fn after() -> u8");
}

#[test]
fn cfg_test_matches_modulo_whitespace_but_other_cfgs_do_not() {
    // Interior whitespace in the attribute still counts as cfg(test).
    let ws = "#[cfg( test )]\nmod tests {}\npub fn x() {}\n";
    let e = crate::extract("a.rs", ws);
    assert!(
        e.body.contains("// [tests omitted: mod tests, 2 lines]"),
        "body: {}",
        e.body
    );

    // A different cfg is NOT a test module.
    let feature = "#[cfg(feature = \"extra\")]\nmod extra {}\npub fn x() {}\n";
    let e2 = crate::extract("b.rs", feature);
    assert_eq!(e2.body, feature);
}

#[test]
fn symbols_and_imports_come_from_the_test_stripped_source() {
    let src = "use std::fmt;\npub struct Fixture;\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n    use tempfile::tempdir;\n\n    impl Default for Fixture {\n        fn default() -> Self { Fixture }\n    }\n\n    #[test]\n    fn t() {\n        let _ = tempdir();\n    }\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.imports, vec!["std::fmt"]);
    // real export lost
    assert_has(&e.symbols, "pub struct Fixture");
    // The fixture also plants an `impl Default for Fixture` inside the
    // `#[cfg(test)]` module — exactly the widening the module-level
    // guard exists to prevent. It must not survive stripping.
    // impl inside the stripped test module leaked as an export
    assert_lacks(&e.symbols, "Default");
}

#[test]
fn a_trait_impl_header_leads_its_own_methods() {
    let src = "pub struct TextExtractor;\nimpl Extractor for TextExtractor {\n    fn extensions(&self) -> &[&str] { &[] }\n    fn extract(&self, p: &str) -> Entity { todo!() }\n}\n";
    let e = crate::extract("text.rs", src);
    assert_eq!(
        e.symbols,
        vec![
            "impl Extractor for TextExtractor".to_string(),
            "fn <TextExtractor as Extractor>::extensions(&self) -> &[&str]".to_string(),
            "fn <TextExtractor as Extractor>::extract(&self, p: &str) -> Entity".to_string(),
            "pub struct TextExtractor".to_string(),
        ],
        "the header must lead its methods: {:?}",
        e.symbols
    );
}

#[test]
fn two_traits_with_the_same_method_name_stay_distinct() {
    let src = "pub struct Foo;\nimpl Display for Foo {\n    fn fmt(&self) -> Result { todo!() }\n}\nimpl Debug for Foo {\n    fn fmt(&self) -> Result { todo!() }\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "fn <Foo as Display>::fmt(&self) -> Result");
    assert!(
        e.symbols
            .iter()
            .any(|s| s == "fn <Foo as Debug>::fmt(&self) -> Result"),
        "dedup collapsed two distinct methods: {:?}",
        e.symbols
    );
}

#[test]
fn same_trait_on_different_generic_arguments_stays_distinct() {
    let src = "impl Encode for Vec<u8> {\n    fn go(&self) -> u8 { 0 }\n}\nimpl Encode for Vec<u16> {\n    fn go(&self) -> u8 { 1 }\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "fn <Vec<u8> as Encode>::go(&self) -> u8");
    assert_has(&e.symbols, "fn <Vec<u16> as Encode>::go(&self) -> u8");
}

#[test]
fn exotic_impl_targets_render_as_valid_paths() {
    let src = "impl Trait for &Foo {\n    fn m(&self) {}\n}\nimpl Trait for (A, B) {\n    fn m(&self) {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "fn <&Foo as Trait>::m(&self)");
    assert_has(&e.symbols, "fn <(A, B) as Trait>::m(&self)");
}

#[test]
fn associated_type_and_const_in_a_trait_impl_are_exported() {
    let src = "impl Iterator for Counter {\n    type Item = u32;\n    const FOO: u8 = 1;\n    fn next(&mut self) -> Option<u32> { None }\n}\n";
    let e = crate::extract("t.rs", src);
    assert_has(&e.symbols, "type <Counter as Iterator>::Item = u32");
    assert_has(&e.symbols, "const <Counter as Iterator>::FOO: u8 = 1");
}

#[test]
fn public_trait_declaration_lists_required_and_default_methods() {
    let src = "pub trait Extractor {\n    fn extensions(&self) -> &[&str];\n    fn helper(&self) -> u8 { 7 }\n}\ntrait Private {\n    fn n(&self);\n}\n";
    let e = crate::extract("mod.rs", src);
    assert_has(&e.symbols, "fn Extractor::extensions(&self) -> &[&str]");
    assert_has(&e.symbols, "fn Extractor::helper(&self) -> u8");
    // Gated on the *trait's* visibility: a method inside a trait cannot
    // carry a modifier, but a private trait's methods are not exports.
    assert_lacks(&e.symbols, "Private");
}

#[test]
fn qualification_introduces_no_duplicate_symbols() {
    let src = "pub struct Wiki;\nimpl Wiki {\n    pub fn go(&self) {}\n}\nimpl Display for Wiki {\n    fn fmt(&self) {}\n}\npub fn go() {}\n";
    let e = crate::extract("t.rs", src);
    // Asserting the exact list, not `dedup().len()`: extraction already
    // deduplicates, so a self-comparison would pass no matter what. An
    // inherent method is matched by the top-level `function_item` pattern
    // and qualified by the ancestor walk — never by a second pattern,
    // which would emit it twice and let `dedup` hide the bug.
    assert_eq!(
        e.symbols,
        vec![
            "impl Display for Wiki".to_string(),
            "fn <Wiki as Display>::fmt(&self)".to_string(),
            "pub struct Wiki".to_string(),
            "pub fn Wiki::go(&self)".to_string(),
            "pub fn go()".to_string(),
        ]
    );
}

#[test]
fn summary_fallback_prefers_a_free_item_over_a_qualified_method() {
    let src = "pub struct TextExtractor;\nimpl Extractor for TextExtractor {\n    fn extensions(&self) -> &[&str] { &[] }\n}\n";
    let e = crate::extract("text.rs", src);
    assert_eq!(e.summary.as_deref(), Some("pub struct TextExtractor"));
}

#[test]
fn a_module_doc_sentence_wrapped_across_lines_summarizes_whole() {
    let src = "//! Rust extraction: bare-`pub` gating, owner qualification through\n//! impl scopes. Second sentence.\n//!\n//! Next paragraph.\n\npub fn f() {}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(
        e.summary.as_deref(),
        Some("Rust extraction: bare-`pub` gating, owner qualification through impl scopes.")
    );
}

#[test]
fn summary_fallback_uses_the_impl_header_when_no_free_item_exists() {
    let src = "impl Extractor for Foo {\n    fn extensions(&self) -> &[&str] { &[] }\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.summary.as_deref(), Some("impl Extractor for Foo"));
}

#[test]
fn summary_fallback_falls_through_to_the_first_symbol() {
    let src = "impl Wiki {\n    pub fn go(&self) {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.summary.as_deref(), Some("pub fn Wiki::go(&self)"));
}

#[test]
fn summary_fallback_uses_a_generic_trait_impl_header() {
    // `impl<T: Clone> Display for Wrapper<T>` starts with `impl<`, not
    // `impl `, so a string sniff on the rendered signature misses it and
    // falls through to the qualified method — exactly the regression
    // this fallback exists to prevent.
    let src = "impl<T: Clone> Display for Wrapper<T> {\n    fn fmt(&self) {}\n}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(
        e.summary.as_deref(),
        Some("impl<T: Clone> Display for Wrapper<T>")
    );
}

#[test]
fn summary_fallback_uses_an_unsafe_impl_header() {
    // `unsafe impl Send for Foo` starts with neither `impl ` nor `impl<`.
    // An empty impl body yields only the header symbol.
    let src = "unsafe impl Send for Foo {}\n";
    let e = crate::extract("t.rs", src);
    assert_eq!(e.symbols, vec!["unsafe impl Send for Foo".to_string()]);
    assert_eq!(e.summary.as_deref(), Some("unsafe impl Send for Foo"));
}

#[test]
fn items_include_private_fns_and_methods_with_doc_and_attribute_lines() {
    let src = "/// Adds one.\n#[inline]\npub fn add(x: u8) -> u8 {\n    x + 1\n}\n\nfn helper() {}\n\npub struct S;\nimpl S {\n    /// Builds it.\n    fn new() -> S {\n        S\n    }\n}\n";
    let e = crate::extract("m.rs", src);
    assert_eq!(
        item_lines(&e.items),
        vec![
            "1-5 fn add pub",
            "7-7 fn helper priv",
            "9-9 type S pub",
            "11-14 method S::new priv",
        ]
    );
    let add = &e.items[0];
    assert_eq!(add.signature, "pub fn add(x: u8) -> u8");
    assert_eq!(add.doc.as_deref(), Some("Adds one."));
    assert_eq!(e.items[3].signature, "fn new() -> S");
    assert_eq!(e.items[3].doc.as_deref(), Some("Builds it."));
    // exports untouched: still public-only
    assert_has(&e.symbols, "pub fn add(x: u8) -> u8");
    assert_lacks(&e.symbols, "helper");
    assert_lacks(&e.symbols, "new");
}

#[test]
fn two_leads_on_one_line_keep_the_doc_above() {
    let src = "/// Packed.\n#[derive(Debug)] #[repr(C)]\npub struct P;\n";
    let e = crate::extract("m.rs", src);
    assert_eq!(item_lines(&e.items), vec!["1-3 type P pub"]);
    assert_eq!(e.items[0].doc.as_deref(), Some("Packed."));
}

#[test]
fn items_after_a_mid_file_test_module_keep_their_original_lines() {
    let src = "pub fn a() {}\n#[cfg(test)]\nmod tests {\n    pub fn helper() {}\n    #[test]\n    fn t() {}\n}\npub fn b() {}\n";
    let e = crate::extract("m.rs", src);
    // `helper` is bare `pub`, but its module is stripped from `## Exports`,
    // so it must not read as public either.
    assert_eq!(
        item_lines(&e.items),
        vec![
            "1-1 fn a pub",
            "2-7 module tests priv",
            "4-4 fn helper priv",
            "5-6 fn t priv",
            "8-8 fn b pub",
        ]
    );
    assert_lacks(&e.symbols, "helper");
    assert!(e.body.contains("[tests omitted: mod tests"));
    assert_lacks(&e.symbols, "fn t");
}

#[test]
fn a_doc_comment_parted_by_a_blank_line_or_plain_comment_is_not_attached() {
    let src =
        "/// Lost.\n\nfn a() {}\n/// Also lost.\n// plain\nfn b() {}\n//// Not doc.\nfn c() {}\n";
    let e = crate::extract("m.rs", src);
    assert_eq!(
        item_lines(&e.items),
        vec!["3-3 fn a priv", "6-6 fn b priv", "8-8 fn c priv"]
    );
    assert!(e.items.iter().all(|i| i.doc.is_none()));
}

#[test]
fn item_doc_is_the_first_sentence_joined_across_lines_and_capped() {
    let src = format!(
            "/// Splits the input into\n/// words. Then more.\nfn split() {{}}\n/// {}\nfn long() {{}}\n",
            "word ".repeat(60)
        );
    let e = crate::extract("m.rs", &src);
    assert_eq!(
        e.items[0].doc.as_deref(),
        Some("Splits the input into words.")
    );
    let long = e.items[1].doc.as_deref().unwrap();
    assert_eq!(long.chars().count(), 120);
    assert!(long.ends_with('…'));
}

#[test]
fn a_type_alias_is_a_type_item_like_in_every_other_language() {
    let src = "pub type Id = u64;\ntype Local = u8;\npub const N: u8 = 1;\n";
    let e = crate::extract("m.rs", src);
    assert_eq!(
        item_lines(&e.items),
        vec!["1-1 type Id pub", "2-2 type Local priv", "3-3 value N pub"]
    );
}

#[test]
fn the_existing_gate_decides_public_for_restricted_and_trait_impl_items() {
    let src = "pub(crate) fn c() {}\nstruct T;\nimpl Display for T {\n    fn fmt(&self) {}\n}\n";
    let e = crate::extract("m.rs", src);
    assert_eq!(
        item_lines(&e.items),
        vec![
            "1-1 fn c priv",
            "2-2 type T priv",
            "4-4 method <T as Display>::fmt pub",
        ]
    );
}

/// `owner::name  start-end  signature` of every nested value; each private.
fn nested_values(path: &str, src: &str) -> Vec<String> {
    crate::extract(path, src)
        .items
        .iter()
        .filter(|i| i.nested && i.kind == crate::model::CodeItemKind::Value)
        .map(|i| {
            assert!(!i.public, "{} is public", i.name);
            format!(
                "{}  {}-{}  {}",
                i.qualified_name(),
                i.start_line,
                i.end_line,
                i.signature
            )
        })
        .collect()
}

/// A variant is a nested value owned by its enum, public or not, as a C/C++
/// enumerator is; a local enum's are not, and the exports stay as they were.
#[test]
fn enum_variants_are_nested_values_owned_by_their_enum() {
    let src = "pub enum Shade {\n    Pale,\n    /// The dark one.\n    Dark = 3,\n    Rgb(u8, u8),\n    Named { v: u8 },\n}\nenum Tone { Low }\nfn f() {\n    enum Local { Gone }\n}\n";
    assert_eq!(
        nested_values("shade.rs", src),
        [
            "Shade::Pale  2-2  Pale",
            "Shade::Dark  3-4  Dark = 3",
            "Shade::Rgb  5-5  Rgb(u8, u8)",
            "Shade::Named  6-6  Named { v: u8 }",
            "Tone::Low  8-8  Low",
        ]
    );
    let e = crate::extract("shade.rs", src);
    assert_eq!(
        e.symbols,
        [
            "pub enum Shade",
            "Shade::Dark = 3",
            "Shade::Named { v: u8 }",
            "Shade::Pale",
            "Shade::Rgb(u8, u8)"
        ]
    );
    let dark = e.items.iter().find(|i| i.name == "Dark").unwrap();
    assert_eq!(dark.doc.as_deref(), Some("The dark one."));
}

/// A private macro is a nested value: found by its name, no export, in no
/// outline. One inside a function stays out, as every local item does.
#[test]
fn a_private_macro_is_a_nested_value() {
    let src = "/// Checks one mix.\nmacro_rules! check_mix {\n    ($a:expr) => { $a };\n}\n#[macro_export]\nmacro_rules! shown {\n    () => { 1 };\n}\nfn f() {\n    macro_rules! local { () => { 1 }; }\n}\n";
    assert_eq!(
        nested_values("mix.rs", src),
        ["check_mix  1-4  macro_rules! check_mix"]
    );
    let e = crate::extract("mix.rs", src);
    assert_eq!(e.symbols, ["macro_rules! shown"]);
    assert_eq!(e.defined, ["shown"]);
    let doc = e.items.iter().find(|i| i.name == "check_mix").unwrap();
    assert_eq!(doc.doc.as_deref(), Some("Checks one mix."));
}

/// `bitflags!` hides its structs in a token tree: each is a type, and each
/// flag a nested value owned by it, as an enum's variants are.
#[test]
fn bitflags_structs_are_types_and_their_flags_nested_values() {
    let src = "bitflags::bitflags! {\n    /// What a brush can do.\n    #[derive(Clone, Copy)]\n    pub struct Brush: u8 {\n        /// Paints wide.\n        const WIDE = 1 << 0;\n        #[cfg(feature = \"x\")]\n        const FLAT = Self::WIDE.bits() | 2;\n    }\n\n    struct Inner: u32 { const A = 1; }\n}\nbitflags!(\n    impl Tone: u32 {\n        const LOW = 1;\n        const _ = !0;\n    }\n);\nfn f() {\n    bitflags! { struct Local: u8 { const GONE = 1; } }\n}\nother! { struct Not: u8 { const NO = 1; } }\n";
    let e = crate::extract("brush.rs", src);
    assert_eq!(
        item_lines(&e.items)
            .into_iter()
            .filter(|l| l.contains(" type "))
            .collect::<Vec<_>>(),
        ["2-9 type Brush pub", "11-11 type Inner priv"]
    );
    assert_eq!(
        nested_values("brush.rs", src),
        [
            "Brush::WIDE  5-6  const WIDE = 1 << 0",
            "Brush::FLAT  7-8  const FLAT = Self::WIDE.bits() | 2",
            "Inner::A  11-11  const A = 1",
            "Tone::LOW  15-15  const LOW = 1",
        ]
    );
    let brush = e.items.iter().find(|i| i.name == "Brush").unwrap();
    assert_eq!(brush.signature, "pub struct Brush: u8");
    assert_eq!(brush.doc.as_deref(), Some("What a brush can do."));
    let wide = e.items.iter().find(|i| i.name == "WIDE").unwrap();
    assert_eq!(wide.doc.as_deref(), Some("Paints wide."));
    assert_eq!(e.symbols, ["pub struct Brush: u8"]);
    assert_eq!(e.defined, ["Brush"]);
}

/// Flags have a cap of their own, as enum values do; the struct stays.
#[test]
fn a_file_past_the_flag_cap_indexes_none_of_its_flags() {
    let cap = crate::formats::code::MEMBERS_PER_FILE;
    let file = |n: usize| {
        let flags: Vec<String> = (0..n).map(|k| format!("const F{k} = {k};\n")).collect();
        format!(
            "bitflags! {{\n pub struct Brush: u64 {{\n{}}}\n}}\n",
            flags.concat()
        )
    };
    let at = crate::extract("brush.rs", &file(cap));
    assert_eq!((at.items.len(), at.members_unindexed), (cap + 1, 0));
    let past = crate::extract("brush.rs", &file(cap + 1));
    assert_eq!((past.items.len(), past.members_unindexed), (1, cap + 1));
}
