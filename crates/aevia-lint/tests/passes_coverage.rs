//! Expanded coverage tests for `aevia-lint` passes, level overrides, formatters, and autofix idempotency.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use aevia_core::driver;
use aevia_core::manifest::LintLevel;
use aevia_core::manifest::LintSetting;
use aevia_lint::CliOverride;
use aevia_lint::Driver;
use aevia_lint::FixEngine;
use aevia_lint::Level;
use aevia_lint::LintConfig;
use aevia_lint::LintReport;
use aevia_lint::LintStore;
use aevia_lint::OutputFormat;
use aevia_lint::format::render_many;
use aevia_lint::render;
use aevia_lint::render_json;
use aevia_lint::render_sarif;
use aevia_syntax::Severity;
use aevia_syntax::Style;

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aevia-lint-cov-{prefix}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn write(
        &self,
        name: &str,
        content: &str,
    ) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, content).expect("write temp file");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn lint_with_extra(source: &str) -> (aevia_core::driver::Program, LintReport) {
    lint_with_config(
        source,
        LintConfig {
            run_extra_lints: true,
            ..LintConfig::default()
        },
    )
}

fn lint_with_config(
    source: &str,
    config: LintConfig,
) -> (aevia_core::driver::Program, LintReport) {
    let store = LintStore::with_builtins();
    let program = driver::load_with_source(Path::new("passes_cov.aev"), source);
    let roots: Option<Vec<_>> = program.entry().map(|m| vec![m.file]);
    let report = Driver::run_program(&program, &store, &config, roots.as_deref());
    (program, report)
}

fn codes(report: &LintReport) -> Vec<&str> {
    report
        .diagnostics
        .items
        .iter()
        .map(|d| d.code.as_str())
        .collect()
}

#[test]
fn redundant_if_and_constant_condition_passes() {
    let source = r#"
@warn(constant-condition)
fn f(b: Bool, x: Int): Bool =
    let a = if b then true else false
    let c = if b then false else true
    let d = if true then x else 0
    let e = if false then 1 else 1
    let _ = d
    let _ = e
    a && c
"#;
    let (_, report) = lint_with_extra(source);
    let found = codes(&report);
    let w0709_count = found.iter().filter(|&&c| c == "W0709").count();
    let w0711_count = found.iter().filter(|&&c| c == "W0711").count();
    assert!(w0709_count >= 3, "expected >=3 W0709, got {found:?}");
    assert_eq!(w0711_count, 2, "expected 2 W0711, got {found:?}");
}

#[test]
fn self_comparison_pass_covers_all_comparison_ops() {
    let source = r#"
fn cmp_all(x: Int): Bool =
    let a = x == x
    let b = x != x
    let c = x < x
    let d = x <= x
    let e = x > x
    let f = x >= x
    a && b && c && d && e && f
"#;
    let (_, report) = lint_with_extra(source);
    let w0708_count = codes(&report).into_iter().filter(|&c| c == "W0708").count();
    assert_eq!(w0708_count, 6, "expected 6 W0708, got {:?}", codes(&report));
    let ne_diag = report
        .diagnostics
        .items
        .iter()
        .find(|d| d.code == "W0708" && d.message.contains("`!=`"))
        .expect("expected != self-comparison");
    assert!(
        ne_diag.helps.iter().any(|h| h.contains("is_nan")),
        "expected is_nan help on != self-comparison: {:?}",
        ne_diag.helps
    );
}

#[test]
fn redundant_annotation_pass_flags_literal_and_nested_annotations() {
    let source = r#"
@warn(redundant-annotation)
fn ann(): Bool =
    let a = (true : Bool)
    let s = ("hello" : String)
    let u = (() : ())
    let _ = s
    let _ = u
    a
"#;
    let (_, report) = lint_with_extra(source);
    let w0704_count = codes(&report).into_iter().filter(|&c| c == "W0704").count();
    assert_eq!(w0704_count, 3, "expected 3 W0704, got {:?}", codes(&report));
}

#[test]
fn duplicate_import_pass_flags_repeated_module_import() {
    let dir = TempDir::new("dup-import");
    dir.write("Helper.aev", "module Helper\nfn val(): Int = 1\n");
    let main = dir.write(
        "Main.aev",
        "import Helper\nimport Helper\nfn main(): Int = val()\n",
    );
    let store = LintStore::with_builtins();
    let program = driver::load(&main);
    let roots: Option<Vec<_>> = program.entry().map(|m| vec![m.file]);
    let report = Driver::run_program(
        &program,
        &store,
        &LintConfig {
            run_extra_lints: true,
            ..LintConfig::default()
        },
        roots.as_deref(),
    );
    assert!(
        codes(&report).contains(&"W0710"),
        "expected W0710, got {:?}",
        codes(&report)
    );
}

#[test]
fn attribute_allow_warn_deny_forbid_overrides_and_cli_overrides() {
    let source = r#"
@allow(self-comparison)
fn allowed(x: Int): Bool = x == x

@warn(missing-doc-public)
fn warned(): Int = 1

@deny(self-comparison)
fn denied(x: Int): Bool = x == x

@forbid(self-comparison)
fn forbidden(x: Int): Bool = x == x
"#;
    let (_, report) = lint_with_extra(source);
    let w0708: Vec<_> = report
        .diagnostics
        .items
        .iter()
        .filter(|d| d.code == "W0708")
        .collect();
    // `allowed` is suppressed, `denied` and `forbidden` are errors.
    assert_eq!(w0708.len(), 2, "expected 2 W0708, got {w0708:?}");
    assert!(w0708.iter().all(|d| d.severity == Severity::Error));
    assert!(
        codes(&report).contains(&"W0703"),
        "expected @warn(missing-doc-public) to emit W0703"
    );
    assert!(report.has_errors());

    // CLI override promoting a specific lint to Deny
    let (_, cli_report) = lint_with_config(
        "fn f(x: Int): Bool = x == x\n",
        LintConfig {
            manifest_lints: BTreeMap::new(),
            cli_overrides: vec![CliOverride {
                level: Level::Deny,
                target: "self-comparison".to_string(),
            }],
            run_extra_lints: true,
        },
    );
    assert!(cli_report.has_errors());

    // Manifest override allowing `self-comparison`
    let mut manifest_lints = BTreeMap::new();
    manifest_lints.insert(
        "self-comparison".to_string(),
        LintSetting {
            level: LintLevel::Allow,
            reason: Some("intentional".to_string()),
        },
    );
    let (_, manifest_report) = lint_with_config(
        "fn f(x: Int): Bool = x == x\n",
        LintConfig {
            manifest_lints,
            cli_overrides: Vec::new(),
            run_extra_lints: true,
        },
    );
    assert!(
        !codes(&manifest_report).contains(&"W0708"),
        "manifest @allow should suppress W0708"
    );
}

#[test]
fn non_root_modules_have_lints_capped() {
    let source = "fn f(unused: Int): Bool = unused == unused\n";
    let store = LintStore::with_builtins();
    let program = driver::load_with_source(Path::new("dep.aev"), source);
    // Passing empty root_files treats the module as a dependency -> capped to Allow.
    let report = Driver::run_program(
        &program,
        &store,
        &LintConfig {
            run_extra_lints: true,
            ..LintConfig::default()
        },
        Some(&[]),
    );
    assert!(
        report.lint_diagnostics.is_empty(),
        "expected capped dependency lints to be empty, got {:?}",
        report.lint_diagnostics
    );
}

#[test]
fn formatters_human_json_sarif_and_render_many() {
    assert_eq!(OutputFormat::parse("human"), Some(OutputFormat::Human));
    assert_eq!(OutputFormat::parse("json"), Some(OutputFormat::Json));
    assert_eq!(OutputFormat::parse("sarif"), Some(OutputFormat::Sarif));
    assert_eq!(OutputFormat::parse("xml"), None);

    let source = r#"
@warn(redundant-annotation)
fn f(b: Bool): Bool =
    let x = (true : Bool)
    let _ = x
    if b then true else false
"#;
    let (program, report) = lint_with_extra(source);
    let store = LintStore::with_builtins();

    let human = render(
        &report,
        &program.sources,
        &store,
        OutputFormat::Human,
        Style::Plain,
    );
    assert!(human.contains("W0704"));
    assert!(human.contains("W0709"));

    let json_str = render_json(&report, &program.sources, &store);
    let json: serde_json::Value = serde_json::from_str(&json_str).expect("valid json");
    assert_eq!(json["version"], 1);
    assert_eq!(json["has_errors"], false);
    let diags = json["diagnostics"].as_array().expect("diagnostics array");
    assert!(diags.iter().any(|d| d["code"] == "W0709"));
    assert!(
        diags
            .iter()
            .any(|d| !d["fixes"].as_array().expect("fixes array").is_empty()),
        "expected fixes in json output"
    );

    let sarif_str = render_sarif(&report, &program.sources, &store);
    let sarif: serde_json::Value = serde_json::from_str(&sarif_str).expect("valid sarif");
    assert_eq!(sarif["version"], "2.1.0");
    let results = sarif["runs"][0]["results"]
        .as_array()
        .expect("sarif results");
    assert!(results.iter().any(|r| r["ruleId"] == "W0709"));

    // render_many combines multiple reports into one envelope
    let combined_json = render_many(
        [(&report, &program.sources), (&report, &program.sources)],
        &store,
        OutputFormat::Json,
        Style::Plain,
    );
    let combined: serde_json::Value =
        serde_json::from_str(&combined_json).expect("valid combined json");
    assert_eq!(
        combined["diagnostics"].as_array().unwrap().len(),
        diags.len() * 2
    );
}

#[test]
fn autofix_is_idempotent_across_passes() {
    let dir = TempDir::new("autofix-idempotent");
    let file_path = dir.write(
        "fixable.aev",
        r#"@warn(redundant-annotation)
fn check(flag: Bool): Bool =
    let t = (true : Bool)
    let _ = t
    if flag then true else false
"#,
    );
    let store = LintStore::with_builtins();
    let config = LintConfig {
        run_extra_lints: true,
        ..LintConfig::default()
    };

    // Pass 1: should find and apply W0704 and W0709 fixes.
    let prog1 = driver::load(&file_path);
    let roots1: Option<Vec<_>> = prog1.entry().map(|m| vec![m.file]);
    let report1 = Driver::run_program(&prog1, &store, &config, roots1.as_deref());
    let summary1 =
        FixEngine::apply(&report1.lint_diagnostics, &prog1.sources).expect("apply pass 1");
    assert!(
        summary1.applied >= 2,
        "expected >=2 fixes applied, got {}",
        summary1.applied
    );

    let fixed_text = std::fs::read_to_string(&file_path).expect("read fixed file");
    assert!(!fixed_text.contains("(true : Bool)"));
    assert!(!fixed_text.contains("if flag then true else false"));

    // Pass 2: re-linting and re-applying must be a no-op (idempotent).
    let prog2 = driver::load(&file_path);
    let roots2: Option<Vec<_>> = prog2.entry().map(|m| vec![m.file]);
    let report2 = Driver::run_program(&prog2, &store, &config, roots2.as_deref());
    assert!(
        !codes(&report2).contains(&"W0704") && !codes(&report2).contains(&"W0709"),
        "expected W0704/W0709 to be resolved after fix, got {:?}",
        codes(&report2)
    );
    let summary2 =
        FixEngine::apply(&report2.lint_diagnostics, &prog2.sources).expect("apply pass 2");
    assert_eq!(summary2.applied, 0);
    assert!(summary2.files_modified.is_empty());
    let after_second = std::fs::read_to_string(&file_path).expect("read after pass 2");
    assert_eq!(fixed_text, after_second);
}
