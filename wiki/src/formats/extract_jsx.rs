//! TSX and JSX: the TS and JS specs, unchanged except for a grammar that
//! accepts JSX in expressions.
//!
//! A React component's export surface is the same `export function` /
//! `export class` / `import` shape a plain `.ts`/`.js` module has, so the
//! queries, filters and signature pipeline are reused verbatim from
//! `extract_simple`. Only the parse differs:
//!
//! - `.tsx` needs tree-sitter-typescript's separate TSX language. The plain
//!   TypeScript grammar reads `<div>` as the start of an old-style type
//!   assertion (`<T>expr`), so a component returning JSX parses into ERROR
//!   nodes and the `export_statement` around it no longer matches.
//! - `.jsx` needs nothing new: tree-sitter-javascript parses JSX natively, so
//!   its spec is the JS spec itself. It still gets its own entry here so that
//!   the extension's routing reads in one place beside its sibling.
//!
//! `lang_name` is kept as `typescript` / `javascript` rather than `tsx` /
//! `jsx`: JSX is syntax inside those languages, not a language of its own, so
//! a `code:typescript` kind filter keeps finding a project's components.
use super::code::LangSpec;
use super::extract_simple::{js_spec, ts_spec};

/// The TS spec with the TSX grammar swapped in. The two grammars share node
/// kinds for everything the TS query names (`export_statement`,
/// `function_declaration`, `class_declaration` with a `type_identifier`
/// name, `import_statement`), so the query compiles against either.
pub(crate) fn tsx_spec() -> LangSpec {
    LangSpec {
        language: tree_sitter_typescript::LANGUAGE_TSX.into(),
        ..ts_spec()
    }
}

/// The JS spec as-is: its grammar already parses JSX.
pub(crate) fn jsx_spec() -> LangSpec {
    js_spec()
}

#[cfg(test)]
mod tests {
    use crate::formats::code::{module_stem, CodeExtractor};
    use crate::formats::Extractor;

    /// A component whose body is all JSX: an exported function, an exported
    /// class with a `render` returning JSX, an unexported helper, and imports.
    const COMPONENT: &str = r#"import React from "react";
import { useState } from "react";
import "./Button.css";

function Hint({ text }) {
  return <span className="hint">{text}</span>;
}

export function Button({ label, onClick }) {
  const [n, setN] = useState(0);
  return (
    <button onClick={() => { setN(n + 1); onClick(); }}>
      {label} <Hint text={`${n}`} />
    </button>
  );
}

export class Panel extends React.Component {
  render() {
    return <div className="panel">{this.props.children}</div>;
  }
}
"#;

    fn assert_component_extracted(path: &str, src: &str) {
        let e = CodeExtractor.extract(path, src);
        assert_eq!(
            e.defined,
            vec!["Button", "Panel"],
            "defined: {:?}",
            e.defined
        );
        assert!(
            e.symbols
                .iter()
                .any(|s| s.starts_with("export function Button(")),
            "symbols: {:?}",
            e.symbols
        );
        assert!(
            e.symbols
                .iter()
                .any(|s| s.starts_with("export class Panel")),
            "symbols: {:?}",
            e.symbols
        );
        assert!(
            !e.symbols.iter().any(|s| s.contains("Hint")),
            "an unexported component must stay out: {:?}",
            e.symbols
        );
        for want in ["react", "./Button.css"] {
            assert!(
                e.imports.iter().any(|i| i.contains(want)),
                "missing import {want}: {:?}",
                e.imports
            );
        }
    }

    #[test]
    fn tsx_component_with_jsx_returns_yields_exports_and_imports() {
        // Typed props and a generic, so the source is TSX and not JSX that
        // happens to be named `.tsx`.
        let src = COMPONENT
            .replace("({ label, onClick })", "({ label, onClick }: Props)")
            .replace("useState(0)", "useState<number>(0)")
            .replace(
                "function Hint",
                "type Props = { label: string; onClick: () => void };\n\nfunction Hint",
            );
        assert_component_extracted("src/components/Button.tsx", &src);
    }

    #[test]
    fn jsx_component_with_jsx_returns_yields_exports_and_imports() {
        assert_component_extracted("src/components/Button.jsx", COMPONENT);
    }

    #[test]
    fn the_plain_typescript_grammar_would_lose_the_component() {
        // Pins why `.tsx` needs its own grammar. Plain TypeScript reads the
        // JSX as broken type assertions; error recovery keeps the first
        // export but swallows `export class Panel` into the wreckage.
        let tsx = CodeExtractor.extract("Button.tsx", COMPONENT);
        assert_eq!(
            tsx.defined,
            vec!["Button", "Panel"],
            "tsx: {:?}",
            tsx.defined
        );
        let ts = CodeExtractor.extract("Button.ts", COMPONENT);
        assert!(
            !ts.defined.iter().any(|d| d == "Panel"),
            "the TS grammar now parses JSX; this test's premise is gone: {:?}",
            ts.defined
        );
    }

    #[test]
    fn export_default_component_is_captured() {
        let src = "export default function Page() {\n  return <main />;\n}\n";
        for path in ["app/page.tsx", "app/page.jsx"] {
            let e = CodeExtractor.extract(path, src);
            assert_eq!(e.defined, vec!["Page"], "{path}: {:?}", e.defined);
        }
    }

    #[test]
    fn index_tsx_and_index_jsx_are_named_after_their_directory() {
        assert_eq!(module_stem("src/components/Button/index.tsx"), "Button");
        assert_eq!(module_stem("src/widgets/index.jsx"), "widgets");
        // At the corpus root there is no directory to borrow from.
        assert_eq!(module_stem("index.tsx"), "index");

        let src = "export function Button() {\n  return <button />;\n}\n";
        let e = CodeExtractor.extract("src/components/Button/index.tsx", src);
        assert_eq!(e.name, "Button");
        let e = CodeExtractor.extract("src/widgets/index.jsx", src);
        assert_eq!(e.name, "Widgets");
    }
}
