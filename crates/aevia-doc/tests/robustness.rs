//! Doc generation must survive damaged sources.

use aevia_doc::module_doc;
use aevia_doc::render_module;
use aevia_doc::render_module_with_options;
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
        .step_by(5)
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter(|s| s.len() < 4000)
        .take(15)
        .collect()
}

fn document(source: &str) {
    if let Ok(doc) = module_doc(source, "robust.aev", "Robust") {
        let _ = render_module(&doc);
        let _ = render_module_with_options(&doc, true, true);
        let _ = doc.undocumented_count();
        let json = serde_json::to_string(&doc).expect("doc serialises");
        assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok());
    }
}

#[test]
fn docs_survive_truncation_and_line_deletion() {
    for source in samples() {
        document(&source);
        let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
        for &cut in boundaries.iter().step_by((boundaries.len() / 30).max(1)) {
            document(&source[..cut]);
        }
        let lines: Vec<&str> = source.lines().collect();
        for skip in 0..lines.len().min(30) {
            let mutant: Vec<&str> = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, l)| *l)
                .collect();
            document(&mutant.join("\n"));
        }
    }
}

#[test]
fn docs_survive_degenerate_inputs() {
    for source in [
        "",
        "\n",
        "## only a doc",
        "## doc\n",
        "module",
        "module M\n## d\nlet",
        "\"😀",
        "😀",
        "/*",
    ] {
        document(source);
    }
}
