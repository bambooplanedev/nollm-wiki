//! Svelte single-file components: the `<script>` blocks of a `.svelte` file,
//! handed to the existing JS/TS extraction with every other byte blanked.
//!
//! A component is markup, `<style>`, and up to two `<script>` blocks (the
//! instance script and the module script — `<script context="module">` in
//! Svelte 4, `<script module>` in Svelte 5). Only the scripts carry imports
//! and exported declarations, and those are ordinary JS or TS, so rather than
//! a Svelte grammar this module produces a *view* of the file that the JS or
//! TS grammar can parse directly.
//!
//! The view blanks instead of slicing: every byte outside a script block
//! becomes a space and every line break is kept, so a byte offset or a line
//! number in the view is the same offset or line in the component. Nothing
//! downstream has to map positions back, and two script blocks need no
//! stitching — they already sit at their own offsets in one parseable text.
//!
//! The scanner is deliberately small. It understands just enough of the
//! template to find the top-level script blocks reliably: tags and their
//! attributes (quoted, unquoted, and `{...}` values), HTML comments,
//! `{...}` mustache expressions (`{#if}`, `{expr}`, `{@html ...}`), and the
//! raw-text bodies of `<style>` and `<svelte:head>`. Template expressions are
//! skipped, never parsed.

/// The script-only view of a Svelte component, and the extension whose
/// language spec should parse it: `"ts"` when any script block declares
/// TypeScript (`lang="ts"`), otherwise `"js"`.
///
/// One language for the whole view because both blocks share one parse.
/// Svelte requires the instance and module scripts to agree in practice, and
/// the TS grammar accepts the JS a mismatched block would hold anyway.
///
/// A component with no script block yields a view of pure whitespace, which
/// parses to an empty program: a valid entity with no symbols or imports.
pub(crate) fn script_view(text: &str) -> (&'static str, String) {
    let src = text.as_bytes();
    let mut out: Vec<u8> = src
        .iter()
        .map(|&b| if b == b'\n' || b == b'\r' { b } else { b' ' })
        .collect();
    let mut ts = false;
    let mut i = 0;
    while i < src.len() {
        if src[i..].starts_with(b"<!--") {
            i = find(src, i + 4, b"-->").map_or(src.len(), |j| j + 3);
        } else if src[i] == b'{' {
            i = skip_mustache(src, i);
        } else if src[i] == b'<' && src.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            let tag = scan_tag(src, i);
            i = tag.end;
            if tag.self_closing {
                continue;
            }
            if tag.name.eq_ignore_ascii_case(b"script") {
                ts |= tag.is_ts;
                let close = find_ci(src, i, b"</script").unwrap_or(src.len());
                out[i..close].copy_from_slice(&src[i..close]);
                // The closing tag's `<` becomes a `;`, at the same offset.
                // Blocks are otherwise joined only by whitespace, and ASI does
                // not insert a semicolon before `(` or `[`: a module block
                // ending `let a = 1` followed by an instance block opening
                // `(init)()` would parse as the call `1(init)()`. A stray
                // empty statement after a complete one is harmless.
                if close < src.len() {
                    out[close] = b';';
                }
                i = past_gt(src, close);
            } else if tag.name.eq_ignore_ascii_case(b"style")
                || tag.name.eq_ignore_ascii_case(b"svelte:head")
            {
                // `<style>` is raw CSS, which a `{` in a rule would otherwise
                // send into `skip_mustache`. `<svelte:head>` routinely holds
                // a page-level `<script>` (analytics, JSON-LD) that is HTML
                // for the document head, not the component's code.
                let closer: &[u8] = if tag.name.eq_ignore_ascii_case(b"style") {
                    b"</style"
                } else {
                    b"</svelte:head"
                };
                let close = find_ci(src, i, closer).unwrap_or(src.len());
                i = past_gt(src, close);
            }
        } else {
            i += 1;
        }
    }
    // Every byte of `out` is either ASCII blanking or copied verbatim from a
    // script body, and a script body is delimited by ASCII (`>` before, `<`
    // after), so no multi-byte character is ever split.
    let view = String::from_utf8(out).expect("script view splits no UTF-8 sequence");
    (if ts { "ts" } else { "js" }, view)
}

/// An opening tag as far as the scanner needs it.
struct Tag<'a> {
    name: &'a [u8],
    /// Offset just past the tag's closing `>` (or the end of the file).
    end: usize,
    self_closing: bool,
    /// `lang="ts"` / `lang="typescript"`, or a TypeScript MIME `type`.
    is_ts: bool,
}

/// Scan the opening tag starting at `src[start] == b'<'`.
///
/// Attribute values are skipped with their quoting honoured, so a `>` inside
/// one does not end the tag — Svelte 5's `generics="T extends Map<K, V>"` on a
/// script tag is the case that matters. A `{...}` value or spread is skipped
/// as a mustache, so `onclick={() => a > b}` does not end it either.
fn scan_tag(src: &[u8], start: usize) -> Tag<'_> {
    let mut i = start + 1;
    while i < src.len() && is_name_byte(src[i]) {
        i += 1;
    }
    let name = &src[start + 1..i];
    let mut is_ts = false;
    loop {
        while i < src.len() && src[i].is_ascii_whitespace() {
            i += 1;
        }
        match src.get(i) {
            None => {
                return Tag {
                    name,
                    end: src.len(),
                    self_closing: false,
                    is_ts,
                };
            }
            Some(b'>') => {
                return Tag {
                    name,
                    end: i + 1,
                    self_closing: false,
                    is_ts,
                };
            }
            Some(b'/') if src.get(i + 1) == Some(&b'>') => {
                return Tag {
                    name,
                    end: i + 2,
                    self_closing: true,
                    is_ts,
                };
            }
            Some(b'{') => {
                i = skip_mustache(src, i);
                continue;
            }
            _ => {}
        }
        let attr_start = i;
        while i < src.len()
            && !matches!(src[i], b'=' | b'>' | b'/')
            && !src[i].is_ascii_whitespace()
        {
            i += 1;
        }
        if i == attr_start {
            // A lone `/` that is not `/>`: step over it.
            i += 1;
            continue;
        }
        let attr = &src[attr_start..i];
        while i < src.len() && src[i].is_ascii_whitespace() {
            i += 1;
        }
        if src.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < src.len() && src[i].is_ascii_whitespace() {
            i += 1;
        }
        let (value, next) = attr_value(src, i);
        i = next;
        let value = String::from_utf8_lossy(value).to_ascii_lowercase();
        if attr.eq_ignore_ascii_case(b"lang") {
            is_ts |= matches!(value.as_str(), "ts" | "typescript");
        } else if attr.eq_ignore_ascii_case(b"type") {
            is_ts |= matches!(value.as_str(), "text/typescript" | "application/typescript");
        }
    }
}

/// An attribute value starting at `i`, and the offset just past it. A quoted
/// value may itself contain `{...}` expressions, whose own quotes must not end
/// it (`title="{ok ? "yes" : "no"}"`).
fn attr_value(src: &[u8], i: usize) -> (&[u8], usize) {
    match src.get(i) {
        Some(&q @ (b'"' | b'\'')) => {
            let mut j = i + 1;
            while j < src.len() && src[j] != q {
                j = if src[j] == b'{' {
                    skip_mustache(src, j)
                } else {
                    j + 1
                };
            }
            (&src[i + 1..j.min(src.len())], (j + 1).min(src.len()))
        }
        Some(b'{') => {
            let end = skip_mustache(src, i);
            (&src[i..end], end)
        }
        _ => {
            let mut j = i;
            while j < src.len() && src[j] != b'>' && !src[j].is_ascii_whitespace() {
                j += 1;
            }
            (&src[i..j], j)
        }
    }
}

/// Offset just past the `{...}` expression opening at `src[start] == b'{'`.
///
/// Braces nest, and string literals are stepped over (with backslash escapes)
/// so a brace or quote inside one does not count. A template literal is
/// treated as one opaque string; a `${...}` holding a further backtick string
/// is not followed. An unterminated expression runs to the end of the file.
fn skip_mustache(src: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < src.len() {
        match src[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            q @ (b'"' | b'\'' | b'`') => {
                i += 1;
                while i < src.len() && src[i] != q {
                    i += if src[i] == b'\\' { 2 } else { 1 };
                }
            }
            _ => {}
        }
        i += 1;
    }
    src.len()
}

/// Tag-name bytes: letters, digits, and the `-` `:` `.` that custom elements,
/// `svelte:*` specials, and namespaced components (`Foo.Bar`) use.
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b':' | b'.' | b'_')
}

/// Offset just past the next `>` at or after `i` (or the end of the file).
fn past_gt(src: &[u8], i: usize) -> usize {
    find(src, i, b">").map_or(src.len(), |j| j + 1)
}

fn find(src: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    src.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| from + p)
}

/// `find`, ignoring ASCII case: HTML tag names are case-insensitive, so
/// `</SCRIPT>` closes a block exactly as `</script>` does.
fn find_ci(src: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    src.get(from..)?
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|p| from + p)
}

#[cfg(test)]
mod tests {
    use super::script_view;
    use crate::formats::code::CodeExtractor;
    use crate::formats::Extractor;
    use crate::model::SourceKind;

    fn lang(e: &crate::model::Entity) -> &str {
        match &e.kind {
            SourceKind::Code { lang } => lang,
            other => panic!("not a code entity: {other:?}"),
        }
    }

    #[test]
    fn instance_script_functions_and_imports_are_extracted() {
        let src = "<script>\n  import Button from './Button.svelte';\n  import { onMount } from 'svelte';\n  export let title;\n  export function reset() {\n    title = '';\n  }\n  function local() {}\n</script>\n\n<h1>{title}</h1>\n<Button on:click={reset} />\n";
        let e = CodeExtractor.extract("src/Header.svelte", src);
        assert_eq!(script_view(src).0, "js");
        assert_eq!(lang(&e), "svelte");
        assert!(
            e.symbols.iter().any(|s| s == "export function reset()"),
            "symbols: {:?}",
            e.symbols
        );
        assert!(!e.symbols.iter().any(|s| s.contains("local")));
        assert!(
            e.imports.iter().any(|i| i.contains("./Button.svelte")),
            "imports: {:?}",
            e.imports
        );
        assert!(e.imports.iter().any(|i| i.contains("svelte")));
        // The page body is the whole component, not the script view.
        assert_eq!(e.body, src);
        assert_eq!(e.name, "Header");
    }

    #[test]
    fn lang_ts_selects_the_typescript_spec() {
        let src = "<script lang=\"ts\">\n  export class Store {}\n  export function make<T>(x: T): Store {\n    return new Store();\n  }\n</script>\n<p>hi</p>\n";
        let e = CodeExtractor.extract("Store.svelte", src);
        assert_eq!(script_view(src).0, "ts");
        assert_eq!(lang(&e), "svelte");
        assert!(
            e.symbols.iter().any(|s| s == "export class Store"),
            "symbols: {:?}",
            e.symbols
        );
        assert!(
            e.symbols
                .iter()
                .any(|s| s == "export function make<T>(x: T): Store"),
            "symbols: {:?}",
            e.symbols
        );
    }

    #[test]
    fn module_context_script_is_extracted_alongside_the_instance_script() {
        for opener in ["<script context=\"module\">", "<script module>"] {
            let src = format!(
                "{opener}\n  import {{ api }} from './api.js';\n  export function preload() {{ return api(); }}\n  let count = 0\n</script>\n<script>\n  (count)\n  export function bump() {{}}\n</script>\n<div>{{count}}</div>\n"
            );
            let e = CodeExtractor.extract("Page.svelte", &src);
            assert!(
                e.symbols.iter().any(|s| s == "export function preload()"),
                "{opener}: {:?}",
                e.symbols
            );
            assert!(
                e.symbols.iter().any(|s| s == "export function bump()"),
                "{opener}: {:?}",
                e.symbols
            );
            assert!(e.imports.iter().any(|i| i.contains("./api.js")));
        }
    }

    #[test]
    fn markup_and_style_produce_no_symbols() {
        // Script-looking text in markup, a comment, an expression, an
        // attribute, the stylesheet, and `<svelte:head>` must all stay blank.
        let src = "<!-- <script>export function commented() {}</script> -->\n<svelte:head>\n  <script>export function headScript() {}</script>\n</svelte:head>\n<p title=\"<script>\">{@html '<script>export function inExpr() {}</script>'}</p>\n{#if a > b}\n  <span>export function inText() {}</span>\n{/if}\n<style>\n  p { color: red; }\n</style>\n";
        let e = CodeExtractor.extract("Plain.svelte", src);
        assert!(e.symbols.is_empty(), "symbols: {:?}", e.symbols);
        assert!(e.imports.is_empty(), "imports: {:?}", e.imports);
        let (_, view) = script_view(src);
        assert!(view.trim().is_empty(), "view: {view:?}");
    }

    #[test]
    fn a_component_without_script_is_an_empty_but_valid_entity() {
        let src = "<h1>Hello {name}!</h1>\n";
        let e = CodeExtractor.extract("components/Hello.svelte", src);
        assert!(e.symbols.is_empty() && e.imports.is_empty() && e.defined.is_empty());
        assert_eq!(e.id, "hello");
        assert_eq!(e.body, src);
        assert_eq!(lang(&e), "svelte");
    }

    #[test]
    fn the_view_preserves_offsets_and_line_numbers() {
        let src = "<h1 class=\"é\">x</h1>\r\n<script generics=\"T extends Map<K, V>\" lang='TS'>\nlet a = 1;\n</SCRIPT>\n<p>after</p>";
        let (ext, view) = script_view(src);
        assert_eq!(ext, "ts");
        assert_eq!(view.len(), src.len());
        assert_eq!(view.lines().count(), src.lines().count());
        let at = src.find("let a").unwrap();
        assert_eq!(&view[at..at + 10], "let a = 1;");
        // Everything else is blank, bar the `;` standing in for `</SCRIPT>`.
        assert_eq!(view.replace("let a = 1;", "").trim(), ";");
    }
}
