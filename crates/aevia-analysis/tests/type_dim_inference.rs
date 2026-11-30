//! Coverage for type and dimension inference via `aevia_analysis::Analysis`.

use aevia_analysis::Analysis;
use aevia_analysis::Document;
use aevia_analysis::Severity;

fn analyze(source: &str) -> (Document, Vec<aevia_analysis::Diagnostic>) {
    let doc = Document::new("infer.aev", 1, source);
    let analysis = Analysis::new(&doc);
    let diags = analysis.diagnostics();
    (doc, diags)
}

fn offset_of(
    source: &str,
    needle: &str,
) -> u32 {
    let idx = source
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not found in {source:?}"));
    u32::try_from(idx).expect("offset")
}

#[test]
fn dimension_algebra_infers_compound_powers_and_roots() {
    let source = "\
let speed = 10.0 m / 2.0 s
let volume = (2.0 m) ^ 3
let side = sqrt(9.0 m^2)
let angle_sin = sin(30.0 deg)
";
    let (doc, diags) = analyze(source);
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "unexpected errors: {diags:#?}"
    );
    let analysis = Analysis::new(&doc);

    let speed_hover = analysis
        .hover(offset_of(source, "speed"))
        .expect("hover on speed");
    assert!(
        speed_hover.contents.contains("L") && speed_hover.contents.contains("T"),
        "expected L/T in hover: {}",
        speed_hover.contents
    );

    let vol_hover = analysis
        .hover(offset_of(source, "volume"))
        .expect("hover on volume");
    assert!(
        vol_hover.contents.contains("L^3"),
        "expected L^3 in hover: {}",
        vol_hover.contents
    );

    let side_hover = analysis
        .hover(offset_of(source, "side"))
        .expect("hover on side");
    assert!(
        side_hover.contents.contains("[L]"),
        "expected [L] in hover: {}",
        side_hover.contents
    );
}

#[test]
fn dimension_mismatches_and_non_dimensionless_transcendentals_report_errors() {
    for bad in [
        "let x = 1.0 m + 1.0 s\n",
        "let x = 1.0 m + 1.0\n",
        "let x = sin(1.0 m)\n",
        "let x = exp(2.0 s)\n",
        "fn f(d: Float[L]): Float[T] = d\n",
    ] {
        let (_, diags) = analyze(bad);
        assert!(
            diags.iter().any(|d| d.severity == Severity::Error),
            "expected error for `{bad}`, got {diags:#?}"
        );
    }
}

#[test]
fn polymorphic_functions_and_records_infer_cleanly() {
    let source = "\
fn id(x) = x
let a = id(42)
let b = id(\"hello\")
let pair = { first = 1, second = 2.0 m }
let dist = pair.second
";
    let (doc, diags) = analyze(source);
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "unexpected errors: {diags:#?}"
    );
    let analysis = Analysis::new(&doc);

    let id_hover = analysis
        .hover(offset_of(source, "id("))
        .expect("hover on id");
    assert!(
        id_hover.contents.contains("->"),
        "expected function arrow in hover: {}",
        id_hover.contents
    );

    let dist_hover = analysis
        .hover(offset_of(source, "dist"))
        .expect("hover on dist");
    assert!(
        dist_hover.contents.contains("[L]"),
        "expected [L] on record field projection: {}",
        dist_hover.contents
    );
}

#[test]
fn type_errors_in_branches_and_lambdas_are_diagnosed() {
    let (_, branch_diags) = analyze("let x = if true then 1 else \"no\"\n");
    assert!(
        branch_diags.iter().any(|d| d.severity == Severity::Error),
        "{branch_diags:#?}"
    );

    let (_, call_diags) = analyze("fn inc(n: Int): Int = n + 1\nlet y = inc(1.5)\n");
    assert!(
        call_diags.iter().any(|d| d.severity == Severity::Error),
        "{call_diags:#?}"
    );
}
