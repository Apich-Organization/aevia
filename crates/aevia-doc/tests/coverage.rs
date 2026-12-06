//! Integration coverage for `aevia-doc` module rendering, JSON/Markdown export, and doctest extraction.

use aevia_doc::OperatorDoc;
use aevia_doc::doctest::Expected;
use aevia_doc::doctest::extract;
use aevia_doc::doctest::extract_with_locations;
use aevia_doc::generate_stdlib_docs;
use aevia_doc::module_doc;
use aevia_doc::render_index;
use aevia_doc::render_module;
use aevia_doc::render_module_with_options;

const RICH_MODULE: &str = r#"## Mechanics primitives.
module Mechanics

import Math
open Units

## Length dimension.
dimension Length

## Meter unit.
unit m : Length = 1

## 2D vector type.
type Vec2 = { x: Float, y: Float }

## Norm typeclass.
class Norm a where
    norm: a -> Float

## Norm instance for Vec2.
instance Norm for Vec2 where
    norm(v: Vec2): Float = v.x

## Kinetic energy.
##
## ```aevia
## let e = 1.0
## ```
##
## ```aevia
## compile_fail E0401
## let bad = 1 m + 1 s
## ```
fn kinetic(m: Float, v: Float): Float = m * v * v / 2.0

@hidden
fn internal_helper(x: Float): Float = x

private let secret = 42
"#;

#[test]
fn rich_module_docs_cover_all_declaration_kinds_and_exports() {
    let doc = module_doc(RICH_MODULE, "src/Mechanics.aev", "Fallback").expect("parses");
    assert_eq!(doc.path, "Mechanics");
    assert_eq!(doc.page(), "Mechanics.md");
    assert_eq!(doc.doc.as_deref(), Some("Mechanics primitives."));

    let kinds: Vec<&str> = doc.decls.iter().map(|d| d.kind.as_str()).collect();
    assert!(kinds.contains(&"dimension"), "{kinds:?}");
    assert!(kinds.contains(&"unit"), "{kinds:?}");
    assert!(kinds.contains(&"type"), "{kinds:?}");
    assert!(kinds.contains(&"class"), "{kinds:?}");
    assert!(kinds.contains(&"instance"), "{kinds:?}");
    assert!(kinds.contains(&"fn"), "{kinds:?}");
    assert!(kinds.contains(&"let"), "{kinds:?}");

    let public_names: Vec<&str> = doc.public_decls().map(|d| d.name.as_str()).collect();
    assert!(public_names.contains(&"kinetic"));
    assert!(!public_names.contains(&"internal_helper"));
    assert!(!public_names.contains(&"secret"));

    let rendered_public = render_module(&doc);
    assert!(rendered_public.contains("Mechanics primitives."));
    assert!(!rendered_public.contains("internal_helper"));
    assert!(!rendered_public.contains("secret"));

    let rendered_all = render_module_with_options(&doc, true, true);
    assert!(rendered_all.contains("internal_helper"));
    assert!(rendered_all.contains("secret"));

    let json = serde_json::to_string(&doc).expect("json");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert_eq!(parsed["path"], "Mechanics");
}

#[test]
fn index_rendering_and_stdlib_bundle_handle_empty_and_populated_inputs() {
    let empty_index = render_index("pkg", &[]);
    assert!(empty_index.contains("pkg"));

    let doc = module_doc(RICH_MODULE, "src/Mechanics.aev", "Fallback").expect("parses");
    let index = render_index("physics", &[doc]);
    assert!(index.contains("Mechanics.md"));

    let op = OperatorDoc {
        name: "integrate".to_string(),
        rule_set: "calculus".to_string(),
        signatures: vec!["(Expr, Var) -> Expr".to_string()],
        stability: "Experimental".to_string(),
        doc: "Symbolic integration.".to_string(),
        examples: vec![("polynomial".to_string(), "integrate(x^2, x)".to_string())],
    };
    let bundle = generate_stdlib_docs([("Mechanics", RICH_MODULE)], vec![op]).expect("bundle");
    let md = bundle.to_markdown();
    assert!(md.contains("integrate"));
    assert!(md.contains("Symbolic integration."));

    // Undocumented module or public declaration is rejected by generate_stdlib_docs.
    let mod_err = generate_stdlib_docs([("Undoc", "module Undoc\nlet x = 1\n")], vec![])
        .expect_err("missing module doc");
    assert!(mod_err.contains("missing module description"), "{mod_err}");
    let decl_err =
        generate_stdlib_docs([("Undoc", "## Undoc.\nmodule Undoc\nlet x = 1\n")], vec![])
            .expect_err("missing decl doc");
    assert!(decl_err.contains("missing description"), "{decl_err}");
}

#[test]
fn doctest_extraction_tracks_expectations_imports_and_line_numbers() {
    let located = extract_with_locations(RICH_MODULE, "src/Mechanics.aev").expect("extracts");
    assert_eq!(located.len(), 2);

    assert_eq!(located[0].doctest.module, "Mechanics");
    assert_eq!(located[0].doctest.expected, Expected::Compiles);
    assert_eq!(located[0].doctest.snippet, "let e = 1.0");
    assert_eq!(
        located[0].doctest.imports,
        vec!["import Math", "open Units"]
    );
    assert_eq!(
        *located[0].snippet_lines.start(),
        *located[0].snippet_lines.end()
    );

    assert_eq!(
        located[1].doctest.expected,
        Expected::FailsWith("E0401".to_string())
    );
    assert_eq!(located[1].doctest.snippet, "let bad = 1 m + 1 s");

    let flat = extract(RICH_MODULE, "src/Mechanics.aev").expect("extracts");
    assert_eq!(flat.len(), 2);
}

#[test]
fn doctest_extraction_ignores_non_aevia_fences_and_rejects_unclosed_fences() {
    let ok_src = r#"## Example with rust fence.
##
## ```rust
## let x = 1;
## ```
##
## ~~~aevia
## # compile_fail
## let y = 1 + "a"
## ~~~
let x = 1
"#;
    let tests = extract(ok_src, "ok.aev").expect("extracts");
    assert_eq!(tests.len(), 1);
    assert_eq!(tests[0].expected, Expected::Fails);
    assert_eq!(tests[0].snippet, "let y = 1 + \"a\"");

    let unclosed = "## ```aevia\n## let x = 1\nlet x = 1\n";
    let err = extract(unclosed, "bad.aev").expect_err("unclosed fence");
    assert!(err.contains("line 1"), "{err}");
}

#[test]
fn type_declarations_render_variants_records_aliases_and_abstract_types() {
    let source = r#"module Shapes

## A shape.
type Shape =
    | Circle(Float[L])
    | Rect(Float[L], Float[L])
    | Point

## A point with fields.
type Point2 = { x: Float[L], y: Float[L] }

## Alias.
type Length = Float[L]
"#;
    let doc = module_doc(source, "src/Shapes.aev", "Shapes").expect("parses");
    let rendered = render_module(&doc);
    assert!(
        rendered.contains("type Shape = | Circle(Float[L]) | Rect(Float[L], Float[L]) | Point"),
        "{rendered}"
    );
    assert!(
        rendered.contains("type Point2 = { x: Float[L], y: Float[L] }"),
        "{rendered}"
    );
    assert!(rendered.contains("type Length = Float[L]"), "{rendered}");
}

