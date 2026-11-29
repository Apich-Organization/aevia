//! Every query must survive damaged documents and arbitrary offsets
//! (including offsets inside multi-byte characters and past the end).

use aevia_analysis::Analysis;
use aevia_analysis::Document;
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

fn samples(
    stride: usize,
    count: usize,
) -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mut files = Vec::new();
    for directory in ["examples", "tests"] {
        collect(&root.join(directory), &mut files);
    }
    files.sort();
    files
        .iter()
        .step_by(stride)
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter(|s| s.len() < 2500)
        .take(count)
        .collect()
}

fn query_everything(source: &str) {
    let document = Document::new("robust.aev", 1, source);
    let analysis = Analysis::new(&document);
    let _ = analysis.diagnostics();
    let _ = analysis.symbols();
    let _ = analysis.semantic_tokens();
    let _ = analysis.formatting();
    let _ = analysis.code_lens("file:///robust.aev");
    let _ = analysis.code_actions(document.full_range());
    let len = u32::try_from(source.len()).unwrap_or(u32::MAX);
    let step = (len / 12).max(1);
    let mut offsets: Vec<u32> = (0..=len).step_by(step as usize).collect();
    offsets.push(len.saturating_add(1));
    offsets.push(u32::MAX);
    for offset in offsets {
        let _ = analysis.hover(offset);
        let _ = analysis.completion(offset);
        let _ = analysis.definition(offset);
        let _ = analysis.type_definition(offset);
        let _ = analysis.signature_help(offset);
        let _ = analysis.references(offset, true);
        let _ = analysis.document_highlights(offset);
        let _ = analysis.prepare_rename(offset);
        let _ = analysis.rename(offset, "renamed");
        let _ = analysis.rename(offset, "not a name");
    }
}

#[test]
fn queries_survive_truncated_documents() {
    for source in samples(11, 5) {
        let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
        let step = (boundaries.len() / 6).max(1);
        for &cut in boundaries.iter().step_by(step) {
            query_everything(&source[..cut]);
        }
    }
}

#[test]
fn queries_survive_line_deleted_documents() {
    for source in samples(13, 4) {
        let lines: Vec<&str> = source.lines().collect();
        for skip in (0..lines.len()).step_by((lines.len() / 6).max(1)) {
            let mutant: Vec<&str> = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, l)| *l)
                .collect();
            query_everything(&mutant.join("\n"));
        }
    }
}

#[test]
fn queries_survive_noise_and_degenerate_documents() {
    for source in [
        "", "\n", "\u{feff}", "let", "let x =", "fn f(", "\"😀", "/*", "x.", "import", "😀😀",
    ] {
        query_everything(source);
    }
    let noise = ["(", ")", "\"", "{", "}", "/*", "é", "😀", "${", "."];
    for source in samples(17, 2) {
        let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
        let step = (boundaries.len() / 5).max(1);
        for &at in boundaries.iter().step_by(step) {
            for n in noise {
                let mutant = format!("{}{n}{}", &source[..at], &source[at..]);
                query_everything(&mutant);
            }
        }
    }
}
