//! Property-style robustness tests over mutated corpus programs: the lexer,
//! parser and formatter must never panic on damaged input, and whenever a
//! mutant is formattable the result must be a fixed point.

use aevia_fmt::format_source;
use aevia_syntax::lex;
use aevia_syntax::parse_module;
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
        .step_by(7)
        .take(12)
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter(|s| s.len() < 6000)
        .collect()
}

fn exercise(source: &str) {
    if let Ok(lexed) = lex(0, source) {
        let _ = parse_module(0, source, &lexed);
    }
    if let Ok(once) = format_source(source) {
        let twice = format_source(&once)
            .unwrap_or_else(|e| panic!("formatted output failed to reformat: {e}\n{once}"));
        assert_eq!(once, twice, "not idempotent for mutant:\n{source}");
    }
}

#[test]
fn truncated_programs_never_panic() {
    for source in samples() {
        let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
        let step = (boundaries.len() / 60).max(1);
        for &cut in boundaries.iter().step_by(step) {
            exercise(&source[..cut]);
        }
    }
}

#[test]
fn line_deleted_programs_never_panic() {
    for source in samples() {
        let lines: Vec<&str> = source.lines().collect();
        for skip in 0..lines.len().min(40) {
            let mutant: Vec<&str> = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, l)| *l)
                .collect();
            exercise(&mutant.join("\n"));
        }
    }
}

#[test]
fn byte_noise_never_panics() {
    let noise = [
        "(", ")", "\"", "{", "}", "[", "]", "/*", "*/", "#", "\t", "é", "'", "\\", "`", "${",
    ];
    for source in samples().into_iter().take(4) {
        let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
        let step = (boundaries.len() / 25).max(1);
        for &at in boundaries.iter().step_by(step) {
            for n in noise {
                let mut mutant = String::with_capacity(source.len() + 4);
                mutant.push_str(&source[..at]);
                mutant.push_str(n);
                mutant.push_str(&source[at..]);
                exercise(&mutant);
            }
        }
    }
}

#[test]
fn degenerate_inputs_never_panic() {
    for source in [
        "", "\n", "\r\n", "\u{feff}", "   ", "\t\n\t", "\"", "/*", "#", "let", "let =", "fn(", "\0",
    ] {
        exercise(source);
    }
}
