//! Vue single-file components: lift the `<script>` block(s) out of a `.vue`
//! file so the ordinary JS/TS extraction can run over them.
//!
//! An SFC is an HTML-shaped container, not a program, so neither grammar can
//! parse it as-is. Rather than slicing the script out (which would shift every
//! byte offset and line number downstream), everything that is NOT script
//! content — the `<template>`, `<style>`, custom blocks, comments, and the
//! `<script ...>`/`</script>` tags themselves — is blanked to spaces with its
//! newlines kept. The result is the same length and the same line count as
//! the file, and parses as a plain JS or TS module.
//!
//! The scanner is deliberately small: it walks top-level blocks only, reads
//! just enough of an opening tag to find `lang` and `>` (quoted attribute
//! values may contain `>`), and never descends into a `<template>`, so a
//! `<script>` written inside markup is never mistaken for the component's.

/// The extension whose `LangSpec` should parse the blanked text, and the text
/// itself. `"ts"` when any script block declares `lang="ts"` (or `"tsx"`),
/// otherwise `"js"`.
///
/// A file with no script block at all yields all-blank text, which parses to
/// an empty module: an empty but valid entity rather than no entity.
pub(crate) fn script_view(text: &str) -> (&'static str, String) {
    let bytes = text.as_bytes();
    let mut keep: Vec<(usize, usize)> = Vec::new();
    let mut ts = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            i = find(bytes, i + 4, b"-->").map_or(bytes.len(), |p| p + 3);
            continue;
        }
        let name_start = i + 1;
        let name_end = bytes[name_start..]
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || *b == b'-'))
            .map_or(bytes.len(), |p| name_start + p);
        if name_end == name_start || !bytes[name_start].is_ascii_alphabetic() {
            // A stray `</...>` or a bare `<`: nothing opens here.
            i += 1;
            continue;
        }
        let name = text[name_start..name_end].to_ascii_lowercase();
        let Some(tag) = open_tag(bytes, name_end) else {
            break; // unterminated opening tag: nothing after it is a block
        };
        if tag.self_closing {
            i = tag.end;
            continue;
        }
        let close = match name.as_str() {
            "template" => template_close(bytes, tag.end),
            // Neither a script nor a style can contain its own closing tag
            // (the HTML raw-text rule), so the first one ends the block.
            _ => find_ci(bytes, tag.end, format!("</{name}").as_bytes()),
        };
        let close = close.unwrap_or(bytes.len());
        if name == "script" {
            keep.push((tag.end, close));
            ts |= matches!(tag.lang.as_deref(), Some("ts" | "tsx"));
        }
        i = find(bytes, close, b">").map_or(bytes.len(), |p| p + 1);
    }

    let mut out = Vec::with_capacity(bytes.len());
    let mut ranges = keep.iter().peekable();
    for (pos, &b) in bytes.iter().enumerate() {
        while ranges.peek().is_some_and(|&&(_, end)| end <= pos) {
            ranges.next();
        }
        let kept = ranges.peek().is_some_and(|&&(start, _)| start <= pos);
        out.push(if kept || b == b'\n' || b == b'\r' {
            b
        } else {
            b' '
        });
    }
    // Every kept range starts after an ASCII `>` and ends at an ASCII `<`, and
    // everything else became ASCII, so this is valid UTF-8; the lossy fallback
    // only guards that reasoning.
    let blanked = String::from_utf8(out)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    (if ts { "ts" } else { "js" }, blanked)
}

/// What the scanner needs from an opening tag: where its content begins,
/// whether it has none (`<script src="x" />`), and its `lang` attribute.
struct OpenTag {
    end: usize,
    self_closing: bool,
    lang: Option<String>,
}

/// Parse the attributes of an opening tag from just past its name up to the
/// closing `>`. Quoted values are skipped whole, so `<script data-x="a>b">`
/// ends at the right `>`. `None` when the tag never closes.
fn open_tag(bytes: &[u8], mut i: usize) -> Option<OpenTag> {
    let mut lang = None;
    loop {
        while bytes.get(i)?.is_ascii_whitespace() {
            i += 1;
        }
        match bytes[i] {
            b'>' => {
                let self_closing = bytes[i - 1] == b'/';
                return Some(OpenTag {
                    end: i + 1,
                    self_closing,
                    lang,
                });
            }
            b'/' => {
                i += 1;
                continue;
            }
            _ => {}
        }
        let key_start = i;
        while bytes
            .get(i)
            .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'=' | b'>' | b'/'))
        {
            i += 1;
        }
        let key = &bytes[key_start..i];
        while bytes.get(i)?.is_ascii_whitespace() {
            i += 1;
        }
        if bytes[i] != b'=' {
            continue; // a bare attribute such as `setup`
        }
        i += 1;
        while bytes.get(i)?.is_ascii_whitespace() {
            i += 1;
        }
        let quote = bytes[i];
        let (value_start, value_end) = if quote == b'"' || quote == b'\'' {
            let end = i + 1 + bytes[i + 1..].iter().position(|b| *b == quote)?;
            let span = (i + 1, end);
            i = end + 1;
            span
        } else {
            let start = i;
            while bytes
                .get(i)
                .is_some_and(|b| !b.is_ascii_whitespace() && *b != b'>')
            {
                i += 1;
            }
            (start, i)
        };
        if key.eq_ignore_ascii_case(b"lang") {
            let value = String::from_utf8_lossy(&bytes[value_start..value_end]);
            lang = Some(value.trim().to_ascii_lowercase());
        }
    }
}

/// The start of the `</template` that closes a top-level `<template>` whose
/// content begins at `from`. Templates nest (`<template v-if>` inside the
/// root one), so this counts opens against closes rather than taking the
/// first close.
fn template_close(bytes: &[u8], from: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = from;
    loop {
        let open = find_tag_ci(bytes, i, b"<template");
        let close = find_tag_ci(bytes, i, b"</template")?;
        match open {
            Some(o) if o < close => {
                depth += 1;
                i = o + 1;
            }
            _ => {
                depth -= 1;
                if depth == 0 {
                    return Some(close);
                }
                i = close + 1;
            }
        }
    }
}

/// `find_ci` restricted to a whole tag name: `<template` must be followed by
/// whitespace, `>` or `/`, so `<templateFoo>` does not count.
fn find_tag_ci(bytes: &[u8], mut from: usize, needle: &[u8]) -> Option<usize> {
    loop {
        let at = find_ci(bytes, from, needle)?;
        let next = bytes.get(at + needle.len());
        if next.is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/')) {
            return Some(at);
        }
        from = at + 1;
    }
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| from + p)
}

/// Tag names are case-insensitive in HTML (`</SCRIPT>` closes a script).
fn find_ci(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|p| from + p)
}

#[cfg(test)]
mod tests {
    use super::script_view;
    use crate::formats::code::CodeExtractor;
    use crate::formats::Extractor;

    #[test]
    fn blanking_preserves_length_and_line_numbers() {
        let src = "<template>\n  <div>é</div>\n</template>\n<script>\nexport function f() {}\n</script>\n";
        let (ext, out) = script_view(src);
        assert_eq!(ext, "js");
        assert_eq!(out.len(), src.len());
        assert_eq!(out.lines().count(), src.lines().count());
        assert_eq!(out.lines().nth(4), Some("export function f() {}"));
        assert!(!out.contains("template") && !out.contains("script"));
    }

    #[test]
    fn script_exports_and_imports_are_extracted() {
        let src = "<template>\n  <button @click=\"go\">Go</button>\n</template>\n\n<script>\nimport { ref } from \"vue\";\nimport Child from './Child.vue';\nexport function useCounter(start) {\n  return ref(start);\n}\nexport class Store {}\nfunction hidden() {}\n</script>\n\n<style scoped>\n.a { color: red; }\n</style>\n";
        let e = CodeExtractor.extract("components/Counter.vue", src);
        assert!(
            e.symbols
                .iter()
                .any(|s| s == "export function useCounter(start)"),
            "symbols: {:?}",
            e.symbols
        );
        assert!(e.symbols.iter().any(|s| s == "export class Store"));
        assert!(!e.symbols.iter().any(|s| s.contains("hidden")));
        assert_eq!(e.defined, vec!["Store", "useCounter"]);
        assert!(
            e.imports.iter().any(|i| i.contains("vue")),
            "{:?}",
            e.imports
        );
        assert!(e.imports.iter().any(|i| i.contains("Child.vue")));
        // The page shows the component as written, not the blanked view.
        assert_eq!(e.body, src);
        match e.kind {
            crate::model::SourceKind::Code { lang } => assert_eq!(lang, "vue"),
            other => panic!("expected code kind, got {other:?}"),
        }
    }

    #[test]
    fn script_setup_lang_ts_uses_the_typescript_spec() {
        // A generic type parameter and a typed return only parse under TS.
        let src = "<script setup lang=\"ts\">\nimport type { Item } from './types';\nexport function pick<T>(xs: T[]): T {\n  return xs[0];\n}\n</script>\n<template><p>{{ x }}</p></template>\n";
        let (ext, _) = script_view(src);
        assert_eq!(ext, "ts");
        let e = CodeExtractor.extract("Pick.vue", src);
        assert!(
            e.symbols
                .iter()
                .any(|s| s == "export function pick<T>(xs: T[]): T"),
            "symbols: {:?}",
            e.symbols
        );
        assert!(e.imports.iter().any(|i| i.contains("./types")));
    }

    #[test]
    fn two_script_blocks_are_both_kept_and_either_lang_selects_ts() {
        let src = "<script lang='ts'>\nexport function a(): void {}\n</script>\n<script setup>\nimport X from \"./x\";\n</script>\n";
        let (ext, _) = script_view(src);
        assert_eq!(ext, "ts");
        let e = CodeExtractor.extract("Two.vue", src);
        assert_eq!(e.defined, vec!["a"]);
        assert!(e.imports.iter().any(|i| i.contains("./x")));
    }

    #[test]
    fn template_and_style_content_yield_nothing() {
        // Script-looking text inside markup — including a literal `<script>`
        // within the template, nested `<template>`s, and a `>` inside a
        // quoted attribute — must not be read as the component's script.
        let src = "<!-- <script>export function c() {}</script> -->\n<template>\n  <template v-if=\"a > b\">\n    <script>export function t() {}</script>\n  </template>\n  <pre>import x from \"y\"</pre>\n</template>\n<style>\n/* export function s() {} */\n</style>\n<i18n>{ \"import\": \"z\" }</i18n>\n";
        let e = CodeExtractor.extract("Markup.vue", src);
        assert!(e.symbols.is_empty(), "symbols: {:?}", e.symbols);
        assert!(e.imports.is_empty(), "imports: {:?}", e.imports);
        assert!(e.defined.is_empty());
    }

    #[test]
    fn a_component_without_script_is_an_empty_valid_entity() {
        let src = "<template>\n  <div>static</div>\n</template>\n";
        let e = CodeExtractor.extract("Static.vue", src);
        assert_eq!(e.id, "static");
        assert_eq!(e.name, "Static");
        assert!(e.symbols.is_empty() && e.imports.is_empty());
        assert_eq!(e.body, src);
    }

    #[test]
    fn attributes_with_gt_and_uppercase_close_tags_are_handled() {
        let src = "<script data-x=\"a>b\" lang=ts>\nexport function q(n: number) {}\n</SCRIPT>\n<script src=\"./ext.js\" />\n";
        let (ext, out) = script_view(src);
        assert_eq!(ext, "ts");
        assert!(!out.contains("a>b") && !out.contains("SCRIPT") && !out.contains("ext.js"));
        let e = CodeExtractor.extract("Q.vue", src);
        assert_eq!(e.defined, vec!["q"]);
    }
}
