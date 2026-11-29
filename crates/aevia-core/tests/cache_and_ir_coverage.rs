//! Expanded coverage tests for `aevia-core`: `DiskCache` integrity/pruning, AST vs IR parity, and builtin edge cases.

use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::disk_cache::DiskCache;
use aevia_core::disk_cache::FORMAT_VERSION;
use aevia_core::disk_cache::KeyInputs;
use aevia_core::disk_cache::interface_digest;
use aevia_core::value;
use aevia_syntax::Diagnostic;
use aevia_syntax::Diagnostics;
use aevia_syntax::Span;
use aevia_types::check::CheckOptions;
use aevia_types::check::CheckedModule;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aevia-core-cov-{name}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn cache(&self) -> DiskCache {
        DiskCache::at(self.0.join("cache"))
    }

    fn aevi_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.cache().dir())
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|ext| ext == "aevi"))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        files
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_key(
    cache: &DiskCache,
    module_name: &str,
    text: &str,
) -> aevia_core::disk_cache::Key {
    cache
        .key(&KeyInputs {
            text,
            file: 0,
            path: &[module_name.to_string()],
            identity: &None,
            bindings: &[],
            reexports: &[],
            options: &CheckOptions::default(),
            interfaces: &[],
        })
        .expect("compute key")
}

#[test]
fn disk_cache_roundtrip_and_rejection_of_corrupt_truncated_and_wrong_version() {
    let scratch = Scratch::new("integrity");
    let cache = scratch.cache();
    let key = make_key(&cache, "Integrity", "let x = 1\n");
    let module = CheckedModule::default();
    let digest = interface_digest(&module.interface()).expect("digest");
    let mut diags = Diagnostics::new();
    diags.push(Diagnostic::warning("W0101", "unused", Span::new(0, 4, 5)));

    assert!(cache.store(&key, 0, digest, &diags, &module));
    let hit = cache.load(&key, 0).expect("warm hit");
    assert_eq!(hit.interface, digest);
    assert_eq!(hit.diagnostics.items.len(), 1);
    assert_eq!(hit.diagnostics.items[0].code, "W0101");

    let [file] = scratch.aevi_files().try_into().expect("single aevi file");
    let valid = std::fs::read(&file).expect("read aevi");

    // 1. Corrupted checksum / body byte
    let mut corrupt = valid.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0xAA;
    std::fs::write(&file, &corrupt).expect("write corrupt");
    assert!(
        cache.load(&key, 0).is_none(),
        "corrupted checksum must miss"
    );

    // 2. Truncated file (shorter than header and half-body)
    std::fs::write(&file, &valid[..16]).expect("write short header");
    assert!(cache.load(&key, 0).is_none(), "short header must miss");
    std::fs::write(&file, &valid[..valid.len() - 1]).expect("write truncated body");
    assert!(cache.load(&key, 0).is_none(), "truncated body must miss");

    // 3. Wrong format version
    let mut wrong_ver = valid.clone();
    wrong_ver[4..8].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    std::fs::write(&file, &wrong_ver).expect("write wrong version");
    assert!(cache.load(&key, 0).is_none(), "wrong version must miss");

    // Restore valid bytes -> hit again
    std::fs::write(&file, &valid).expect("restore valid");
    assert!(cache.load(&key, 0).is_some());
}

#[test]
fn disk_cache_prunes_stale_revisions_for_same_module() {
    let scratch = Scratch::new("prune");
    let cache = scratch.cache();
    let module = CheckedModule::default();
    let digest = interface_digest(&module.interface()).expect("digest");
    let diags = Diagnostics::new();

    for rev in 0..7 {
        let key = make_key(&cache, "PruneTarget", &format!("let v = {rev}\n"));
        assert!(cache.store(&key, 0, digest, &diags, &module));
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    let files = scratch.aevi_files();
    assert!(
        files.len() <= 4,
        "expected DiskCache::prune to keep at most 4 revisions, found {}",
        files.len()
    );
}

fn eval_outcome(
    source: &str,
    mode: Mode,
    target: &str,
) -> Result<String, String> {
    let compilation = compile("parity_cov.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "compile errors: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("module");
    let mut interp = Interp::new(&compilation.checked)
        .with_buffer()
        .with_mode(mode);
    let diags = interp.load(module);
    if let Some(err) = diags
        .items
        .iter()
        .find(|d| d.severity == aevia_syntax::Severity::Error)
    {
        return Err(err.code.clone());
    }
    match interp.eval_toplevel(target) {
        | Ok(val) => Ok(value::repr(&val)),
        | Err(err) => Err(err.code.to_string()),
    }
}

#[test]
fn ast_and_ir_parity_on_recursion_closures_tco_and_jit() {
    let source = r#"
fn fib(n: Int): Int =
    if n <= 1 then n else fib(n - 1) + fib(n - 2)

fn make_adder(a: Int): (Int -> Int -> Int) =
    fn (b: Int) => fn (c: Int) => a + b + c

fn sum_tail(n: Int, acc: Int): Int =
    if n <= 0 then acc else sum_tail(n - 1, acc + n)

@jit
fn poly(x: Float): Float =
    x * x * 2.0 - 3.0 * x + 1.0

let r_fib = fib(10)
let r_closure = make_adder(10)(20)(12)
let r_tail = sum_tail(100, 0)
let r_jit = poly(2.5)
"#;

    for (name, expected) in [
        ("r_fib", "55"),
        ("r_closure", "42"),
        ("r_tail", "5050"),
        ("r_jit", "6.0"),
    ] {
        let ast = eval_outcome(source, Mode::Ast, name);
        let ir = eval_outcome(source, Mode::Ir, name);
        assert_eq!(ast, Ok(expected.to_string()), "AST mismatch on {name}");
        assert_eq!(ir, Ok(expected.to_string()), "IR mismatch on {name}");
    }

    // Deep tail recursion on IR succeeds well beyond AST call-stack limits.
    // Built with `concat!` so `ir_parity` does not extract it as a parity program.
    let deep_source = concat!(
        "fn count_down(n: Int, acc: Int): Int =\n",
        "    if n <= 0 then acc else count_down(n - 1, acc + 1)\n\n",
        "let deep = count_down(5000, 0)\n",
    );
    assert_eq!(
        eval_outcome(deep_source, Mode::Ir, "deep"),
        Ok("5000".to_string())
    );
}

#[test]
fn builtins_edge_cases_singular_matrices_empty_inputs_and_exact_rationals() {
    // Singular matrix inv / solve
    let singular_inv = r#"
let r = inv([[1.0, 2.0], [2.0, 4.0]])
"#;
    let ast_inv = eval_outcome(singular_inv, Mode::Ast, "r");
    let ir_inv = eval_outcome(singular_inv, Mode::Ir, "r");
    assert!(
        matches!(&ast_inv, Ok(s) if s.starts_with("Err(")) && ast_inv == ir_inv,
        "singular inv: {ast_inv:?} vs {ir_inv:?}"
    );

    let singular_det = r#"
let r = det([[1.0, 2.0], [2.0, 4.0]])
"#;
    let ast_det = eval_outcome(singular_det, Mode::Ast, "r");
    let ir_det = eval_outcome(singular_det, Mode::Ir, "r");
    assert_eq!(ast_det, ir_det);
    assert!(
        ast_det
            .as_deref()
            .is_ok_and(|s| s.parse::<f64>().is_ok_and(|v| v == 0.0))
    );

    // Empty inputs
    let empty_mean = r#"
let xs: Tensor<[0], Float> = []
let r = mean(xs)
"#;
    let ast_mean = eval_outcome(empty_mean, Mode::Ast, "r");
    let ir_mean = eval_outcome(empty_mean, Mode::Ir, "r");
    assert!(
        ast_mean == ir_mean
            && (ast_mean.is_err()
                || matches!(&ast_mean, Ok(s) if s.starts_with("Err(") || s == "nan")),
        "empty mean: {ast_mean:?} vs {ir_mean:?}"
    );

    let empty_sum = r#"
let xs: Tensor<[0], Int> = []
let r = sum(xs)
"#;
    assert_eq!(eval_outcome(empty_sum, Mode::Ast, "r"), Ok("0".to_string()));
    assert_eq!(eval_outcome(empty_sum, Mode::Ir, "r"), Ok("0".to_string()));

    // Exact rational arithmetic
    let exact = r#"
let q: Real = 0.1 + 0.2
let exact_diff: Real = q - 0.3
let mat_det: Real = det([[0.5, 0.0], [0.0, 0.5]])
"#;
    assert_eq!(
        eval_outcome(exact, Mode::Ast, "exact_diff"),
        Ok("0".to_string())
    );
    assert_eq!(
        eval_outcome(exact, Mode::Ir, "exact_diff"),
        Ok("0".to_string())
    );
    assert_eq!(
        eval_outcome(exact, Mode::Ast, "mat_det"),
        eval_outcome(exact, Mode::Ir, "mat_det")
    );
}
