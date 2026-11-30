//! The lint driver must survive damaged programs, and produce well-formed
//! machine output for them.

use aevia_core::driver;
use aevia_lint::Driver;
use aevia_lint::LintConfig;
use aevia_lint::LintStore;
use aevia_lint::render_json;
use std::path::Path;
use std::path::PathBuf;

fn collect(
    dir: &Path,
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "aev") {
            out.push(path);
        }
    }
}

fn samples() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mut files = Vec::new();
    for directory in ["examples", "tests"] {
        collect(&root.join(directory), &mut files);
    }
    files.sort();
    files
        .iter()
        .step_by(9)
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter(|s| s.len() < 2500)
        .take(6)
        .collect()
}

fn lint(source: &str) {
    let store = LintStore::with_builtins();
    let program = driver::load_with_source(Path::new("robust.aev"), source);
    let roots: Option<Vec<aevia_syntax::FileId>> = program.entry().map(|m| vec![m.file]);
    let report = Driver::run_program(&program, &store, &LintConfig::default(), roots.as_deref());
    let json = render_json(&report, &program.sources, &store);
    assert!(
        serde_json::from_str::<serde_json::Value>(&json).is_ok(),
        "lint JSON is not valid JSON for {source:?}"
    );
}

#[test]
fn lint_survives_truncation_and_line_deletion() {
    for source in samples() {
        let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
        let step = (boundaries.len() / 8).max(1);
        for &cut in boundaries.iter().step_by(step) {
            lint(&source[..cut]);
        }
        let lines: Vec<&str> = source.lines().collect();
        for skip in (0..lines.len()).step_by((lines.len() / 8).max(1)) {
            let mutant: Vec<&str> = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, l)| *l)
                .collect();
            lint(&mutant.join("\n"));
        }
    }
}

#[test]
fn lint_survives_degenerate_inputs() {
    for source in [
        "",
        "\n",
        "\u{feff}",
        "let",
        "@allow(",
        "@forbid(unused-variable",
        "import",
        "\"😀",
        "😀",
    ] {
        lint(source);
    }
}
