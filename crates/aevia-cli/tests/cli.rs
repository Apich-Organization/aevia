//! The command line, one test per command of §9.9 that this tool provides.
//!
//! Each test drives the real binary in a scratch directory, because what is
//! being tested is the command — its exit code, the files it writes and the
//! files it refuses to write.

use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Output;

/// A scratch directory that removes itself.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!("aevia-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch directory");
        Self(path)
    }

    fn write(
        &self,
        name: &str,
        source: &str,
    ) -> PathBuf {
        let path = self.0.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent");
        }
        std::fs::write(&path, source).expect("write file");
        path
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn aevia(
    dir: &Path,
    args: &[&str],
) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aevia"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("runs aevia")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n")
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

#[test]
fn minimum_stack_runs_a_program_and_smaller_sizes_fail_at_option_parsing() {
    let scratch = Scratch::new("minimum-stack");
    scratch.write("plain.aev", "fn main(): IO Unit = println(\"hi\")\n");
    let rejected = aevia(scratch.path(), &["--max-stack", "8", "run", "plain.aev"]);
    assert_eq!(code(&rejected), 2);
    assert!(stderr(&rejected).contains("at least 9 MiB"));
    let output = aevia(scratch.path(), &["--max-stack", "9", "run", "plain.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stdout(&output), "hi\n");
}

#[test]
fn rssn_backend_selectors_are_available_from_the_cli() {
    let scratch = Scratch::new("rssn-backend");
    for name in ["interpreter", "cpu", "cpu-parallel"] {
        let output = aevia(scratch.path(), &["devices", "--rssn-backend", name]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(stdout(&output).contains(&format!("RSSN backend: {name}\n")));
    }
    let output = aevia(scratch.path(), &["--rssn-backend=auto", "devices"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let devices = stdout(&output);
    assert!(devices.contains("RSSN choices: auto, interpreter"));
    if devices
        .lines()
        .any(|line| line.contains("RSSN choices:") && line.contains("cranelift"))
    {
        let output = aevia(scratch.path(), &["--rssn-backend=jit", "devices"]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert!(stdout(&output).contains("RSSN backend: cranelift\n"));
    }
    let denied = aevia(
        scratch.path(),
        &["--caps=", "--rssn-backend=gpu", "devices"],
    );
    assert_eq!(code(&denied), 2);
    assert!(stderr(&denied).contains("requires the `gpu` capability"));
    let invalid = aevia(scratch.path(), &["devices", "--rssn-backend=bogus"]);
    assert_eq!(code(&invalid), 2);
    assert!(stderr(&invalid).contains("backend `bogus` is unavailable"));
}

#[test]
fn run_workers_use_the_checked_import_revision() {
    let scratch = Scratch::new("worker-source-revision");
    let original = "fn value(_i: Int): Int = 1\n";
    let replacement = "fn value(_i: Int): Int = 2\n";
    let helper = scratch.write("Helper.aev", original);
    scratch.write(
        "main.aev",
        r#"import Helper as H

fn main(): IO Unit = do
    _ <- write_file("Helper.aev", "fn value(_i: Int): Int = 2\n")
    let values = par_tabulate(64, H.value)
    println("{sum(values)}")
"#,
    );
    for jobs in ["1", "2"] {
        std::fs::write(&helper, original).expect("restore original import");
        let output = aevia(
            scratch.path(),
            &["--release", "--jobs", jobs, "run", "--no-cache", "main.aev"],
        );
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_eq!(stdout(&output), "64\n", "jobs={jobs}");
        assert_eq!(std::fs::read_to_string(&helper).unwrap(), replacement);
    }
}

#[test]
fn init_writes_a_package_that_runs() {
    let scratch = Scratch::new("init");
    let output = aevia(scratch.path(), &["init", "demo"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let package = scratch.path().join("demo");
    for file in ["aevia.toml", "aevia.lock", "src/main.aev"] {
        assert!(package.join(file).is_file(), "{file} was not created");
    }
    let manifest = std::fs::read_to_string(package.join("aevia.toml")).expect("reads");
    assert!(manifest.contains("name = \"demo\""), "{manifest}");
    assert!(manifest.contains("entry = \"src/main.aev\""), "{manifest}");

    // The generated program runs, and `run` with no file uses the entry.
    let output = aevia(&package, &["run"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("hello from demo"),
        "{}",
        stdout(&output)
    );
    let output = aevia(&package, &["check"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

#[test]
fn init_refuses_to_overwrite_a_directory() {
    let scratch = Scratch::new("init-exists");
    let existing = scratch.path().join("demo");
    std::fs::create_dir_all(&existing).expect("create");
    std::fs::write(existing.join("keep.txt"), "do not lose this").expect("write");
    let output = aevia(scratch.path(), &["init", "demo"]);
    assert_ne!(code(&output), 0);
    assert!(
        stderr(&output).contains("already exists"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        std::fs::read_to_string(existing.join("keep.txt")).expect("reads"),
        "do not lose this"
    );
    assert!(!existing.join("aevia.toml").exists());
}

#[test]
fn add_and_update_resolve_path_dependencies() {
    let scratch = Scratch::new("add");
    assert_eq!(code(&aevia(scratch.path(), &["init", "dep"])), 0);
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    scratch.write("dep/src/Convert.aev", "fn mm(x: Int): Int = x * 1000\n");
    let output = aevia(&demo, &["add", "../dep"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("added `Dep`"),
        "{}",
        stdout(&output)
    );

    let manifest = std::fs::read_to_string(demo.join("aevia.toml")).expect("reads");
    assert!(
        manifest.contains("Dep = { path = \"../dep\" }"),
        "{manifest}"
    );
    let lock = std::fs::read_to_string(demo.join("aevia.lock")).expect("reads");
    assert!(lock.contains("import = \"Dep\""), "{lock}");
    assert!(lock.contains("source = \"path+../dep\""), "{lock}");
    assert!(lock.contains("hash = \"fnv1a64:"), "{lock}");

    // Re-resolving an unchanged tree writes the same bytes.
    let first = std::fs::read_to_string(demo.join("aevia.lock")).expect("reads");
    let output = aevia(&demo, &["update"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("up to date"),
        "{}",
        stdout(&output)
    );
    assert_eq!(
        std::fs::read_to_string(demo.join("aevia.lock")).expect("reads"),
        first
    );

    // And the dependency is importable under its name.
    scratch.write(
        "demo/src/main.aev",
        "import Dep.Convert as C\n\nfn main(): IO Unit = println(\"{C.mm(2)}\")\n",
    );
    let output = aevia(&demo, &["run"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stdout(&output), "2000\n");
}

#[test]
fn add_from_a_nested_directory_records_a_portable_dependency() {
    let scratch = Scratch::new("add-from-subdirectory");
    for name in ["demo", "dep"] {
        assert_eq!(code(&aevia(scratch.path(), &["init", name])), 0);
    }
    scratch.write("dep/src/Convert.aev", "fn mm(x: Int): Int = x * 1000\n");
    scratch.write(
        "demo/src/main.aev",
        "import Dep.Convert as C\nfn main(): IO Unit = println(\"{C.mm(2)}\")\n",
    );
    let demo = scratch.path().join("demo");
    let nested = demo.join("src/work");
    std::fs::create_dir_all(&nested).unwrap();
    let added = aevia(&nested, &["add", "../../../dep"]);
    assert_eq!(code(&added), 0, "{}", stderr(&added));
    let repeated = aevia(&nested, &["add", "./../../../dep"]);
    assert_eq!(code(&repeated), 0, "{}", stderr(&repeated));
    let manifest = std::fs::read_to_string(demo.join("aevia.toml")).unwrap();
    assert!(
        manifest.contains("Dep = { path = \"../dep\" }"),
        "{manifest}"
    );
    // The recorded path must not depend on the temporary caller directory.
    std::fs::remove_dir(&nested).unwrap();
    let run = aevia(&demo, &["--locked", "run"]);
    assert_eq!(code(&run), 0, "{}", stderr(&run));
    assert_eq!(stdout(&run), "2000\n");
}

#[test]
fn add_uses_the_requested_alias_for_a_path_dependency() {
    let scratch = Scratch::new("add-path-alias");
    assert_eq!(code(&aevia(scratch.path(), &["init", "dep"])), 0);
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    scratch.write("dep/src/Convert.aev", "fn mm(x: Int): Int = x * 1000\n");
    scratch.write(
        "demo/src/main.aev",
        "import Renamed.Convert as C\n\nfn main(): IO Unit = println(\"{C.mm(2)}\")\n",
    );
    let demo = scratch.path().join("demo");
    let added = aevia(&demo, &["add", "../dep", "--as", "Renamed"]);
    assert_eq!(code(&added), 0, "{}", stderr(&added));
    let manifest = std::fs::read_to_string(demo.join("aevia.toml")).expect("manifest");
    assert!(
        manifest.contains("Renamed = { path = \"../dep\" }"),
        "{manifest}"
    );
    let lock = std::fs::read_to_string(demo.join("aevia.lock")).expect("lock");
    assert!(lock.contains("import = \"Renamed\""), "{lock}");
    let run = aevia(&demo, &["--locked", "run"]);
    assert_eq!(code(&run), 0, "{}", stderr(&run));
    assert_eq!(stdout(&run), "2000\n");
}

#[test]
fn add_rejects_extra_packages_before_mutating_the_manifest() {
    let scratch = Scratch::new("add-extra-package");
    assert_eq!(code(&aevia(scratch.path(), &["init", "one"])), 0);
    assert_eq!(code(&aevia(scratch.path(), &["init", "two"])), 0);
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    let manifest = demo.join("aevia.toml");
    let lock = demo.join("aevia.lock");
    let manifest_before = std::fs::read(&manifest).expect("manifest");
    let lock_before = std::fs::read(&lock).expect("lock");
    let added = aevia(&demo, &["add", "../one", "../two"]);
    assert_eq!(code(&added), 2);
    assert!(stderr(&added).contains("unexpected argument `../two`"));
    assert_eq!(std::fs::read(&manifest).expect("manifest"), manifest_before);
    assert_eq!(std::fs::read(&lock).expect("lock"), lock_before);
}

#[test]
fn add_refuses_something_that_is_not_a_package() {
    let scratch = Scratch::new("add-bad");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    std::fs::create_dir_all(scratch.path().join("plain")).expect("create");
    let output = aevia(&demo, &["add", "../plain"]);
    assert_ne!(code(&output), 0);
    assert!(
        stderr(&output).contains("is not a package"),
        "{}",
        stderr(&output)
    );
    // Nothing was written to the manifest.
    let manifest = std::fs::read_to_string(demo.join("aevia.toml")).expect("reads");
    assert!(!manifest.contains("path ="), "{manifest}");

    // A bare `--version` flag is not an option; ranges go in `owner/name@REQ`.
    let output = aevia(&demo, &["add", "--version", "0.1"]);
    assert_ne!(code(&output), 0);
    assert!(
        stderr(&output).contains("is not an option of `aevia add`"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn fmt_formats_and_check_reports_without_writing() {
    let scratch = Scratch::new("fmt");
    let file = scratch.write("a.aev", "let  x=1+2*3\n");
    let output = aevia(scratch.path(), &["fmt", "--check", "a.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("would reformat a.aev"),
        "{}",
        stdout(&output)
    );
    assert_eq!(
        std::fs::read_to_string(&file).expect("reads"),
        "let  x=1+2*3\n",
        "--check must not write"
    );

    let output = aevia(scratch.path(), &["fmt", "a.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(
        std::fs::read_to_string(&file).expect("reads"),
        "let x = 1 + 2 * 3\n"
    );

    let output = aevia(scratch.path(), &["fmt", "--check", "a.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

#[test]
fn fmt_leaves_a_file_it_cannot_read_alone() {
    // A syntax error is not something to reformat around: the file must come
    // back byte-identical and the message must say where.
    let scratch = Scratch::new("fmt-bad");
    let source = "fn f( = 1\n";
    let file = scratch.write("bad.aev", source);
    let output = aevia(scratch.path(), &["fmt", "bad.aev"]);
    assert_ne!(code(&output), 0);
    assert!(stderr(&output).contains("line 1"), "{}", stderr(&output));
    assert_eq!(std::fs::read_to_string(&file).expect("reads"), source);
}

#[test]
fn fmt_formats_a_whole_directory() {
    let scratch = Scratch::new("fmt-dir");
    scratch.write("src/a.aev", "let  a=1\n");
    scratch.write("src/nested/b.aev", "fn  f():Int=2\n");
    let output = aevia(scratch.path(), &["fmt", "src"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(
        std::fs::read_to_string(scratch.path().join("src/a.aev")).expect("reads"),
        "let a = 1\n"
    );
    assert_eq!(
        std::fs::read_to_string(scratch.path().join("src/nested/b.aev")).expect("reads"),
        "fn f(): Int = 2\n"
    );
}

#[test]
fn doc_writes_one_page_per_module_and_an_index() {
    let scratch = Scratch::new("doc");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    scratch.write(
        "demo/src/geometry.aev",
        "## A circle's area.\nfn circle(r: Real[L]): Real[L^2] = r^2\n\nfn plain(): Int = 1\n",
    );
    let output = aevia(&demo, &["doc"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let page = std::fs::read_to_string(demo.join("docs/geometry.md")).expect("reads");
    assert!(page.contains("fn circle(r: Real[L]): Real[L^2]"), "{page}");
    assert!(page.contains("A circle's area."), "{page}");
    assert!(page.contains("## `fn plain`"), "{page}");
    // The undocumented declaration is listed and no prose was invented for it.
    let tail = page.split("## `fn plain`").nth(1).expect("listed");
    assert!(!tail.contains("A circle"), "{tail}");
    let html = std::fs::read_to_string(demo.join("docs/index.html")).expect("HTML index");
    assert!(html.contains("fn circle(r: Real[L])") && html.contains("href=\"#chapter-"));
    let index = std::fs::read_to_string(demo.join("docs/index.md")).expect("reads");
    assert!(index.contains("geometry.md"), "{index}");
    assert!(index.contains("main.md"), "{index}");

    // `--out` puts the pages elsewhere.
    let output = aevia(&demo, &["doc", "--out", "api"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(demo.join("api/index.md").is_file());

    // The index and the run report undocumented declarations instead of
    // hiding them. The generated `main` is documented; `plain` is not.
    let index = std::fs::read_to_string(demo.join("docs/index.md")).expect("reads");
    assert!(index.contains("Undocumented"), "{index}");
    assert!(index.contains("without a `##` doc comment"), "{index}");
    assert!(
        stdout(&output).contains("without a `##` doc comment"),
        "{}",
        stdout(&output)
    );

    // `--open` shows the docs; with no terminal to show them to it prints the
    // path rather than launching a viewer nobody asked for.
    let output = aevia(&demo, &["doc", "--open", "--out", "api"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("index.md"), "{}", stdout(&output));
}

#[test]
fn bench_times_bench_functions_and_reports_failures() {
    let scratch = Scratch::new("bench");
    let file = scratch.write(
        "bench.aev",
        "let zero = 0\n\nfn add(n: Int, acc: Int): Int = if n == 0 then acc else add(n - 1, acc + n)\n\n\
         @bench\nfn loop(): Int = add(20, 0)\n\n\
         @bench\nfn with_arg(x: Int): Int = x\n\n\
         @bench\nfn broken(): Real = 1.0 / zero\n",
    );
    let output = aevia(scratch.path(), &["bench", "bench.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let table = stdout(&output);
    assert!(table.contains("benchmark"), "{table}");
    assert!(table.contains("iterations"), "{table}");
    // §9.12: report the median and a confidence interval, not only an average.
    assert!(table.contains("median"), "{table}");
    assert!(table.contains("mean"), "{table}");
    assert!(table.contains("95% CI"), "{table}");
    assert!(table.contains("±"), "{table}");
    assert!(table.contains("loop"), "{table}");
    // A benchmark that cannot run is failed, not timed at zero.
    assert!(table.contains("FAILED"), "{table}");
    assert!(
        table.contains("takes 1 parameter"),
        "the arity failure is reported: {table}"
    );
    assert!(
        table.contains("division by zero"),
        "the runtime failure is reported: {table}"
    );
    let loop_line = table
        .lines()
        .find(|line| line.starts_with("loop"))
        .expect("the loop row");
    assert!(!loop_line.contains("FAILED"), "{loop_line}");
    assert_eq!(
        loop_line.split_whitespace().nth(1),
        Some("100"),
        "{loop_line}"
    );
    // The table says what path was measured and states the comparison
    // protocol; the baseline gate is `--compare-baseline` (tested below).
    assert!(table.contains("Interp::eval"), "{table}");
    assert!(table.contains("allocation"), "{table}");
    assert!(table.contains("protocol:"), "{table}");
    assert!(table.contains("median of N iterations"), "{table}");
    // Debug timings are not comparable with release ones, and the command says
    // which build it is. (`cfg!(debug_assertions)` is true for this test.)
    assert!(
        stderr(&output).contains("debug build"),
        "{}",
        stderr(&output)
    );

    // `--filter` narrows the run, and a run with no failures exits 0.
    let output = aevia(scratch.path(), &["bench", "--filter", "loop", "bench.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(!stdout(&output).contains("FAILED"), "{}", stdout(&output));

    // Iterations are the user's: a single-call benchmark that takes a second
    // cannot be timed a hundred times.
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--filter",
            "loop",
            "--iterations",
            "7",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let filtered = stdout(&output);
    let loop_line = filtered
        .lines()
        .find(|line| line.starts_with("loop"))
        .unwrap_or_else(|| panic!("the loop row: {filtered}"));
    assert_eq!(
        loop_line.split_whitespace().nth(1),
        Some("7"),
        "{loop_line}"
    );

    // A count of zero is a mistake, not a request for the default.
    let output = aevia(scratch.path(), &["bench", "--iterations", "0", "bench.aev"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("at least 1"),
        "{}",
        stderr(&output)
    );
    let _ = file;
}

#[test]
fn bench_says_so_when_there_is_nothing_to_measure() {
    // A command that runs nothing must not report success.
    let scratch = Scratch::new("bench-empty");
    scratch.write("plain.aev", "fn main(): IO Unit = println(\"hi\")\n");
    let output = aevia(scratch.path(), &["bench", "plain.aev"]);
    assert_ne!(code(&output), 0);
    assert!(
        stderr(&output).contains("no `@bench` functions"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn clean_removes_the_build_directory_and_says_when_there_is_none() {
    // §9.9/§9.11: `clean` removes the `.aevia/` build directory, where
    // `check` and `run` keep their caches. A package that has never been
    // checked has nothing to clean — and `clean` says so rather than
    // reporting a removal that did not happen.
    let scratch = Scratch::new("clean");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    let output = aevia(&demo, &["clean"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("nothing to clean"),
        "{}",
        stdout(&output)
    );

    scratch.write("demo/.aevia/target/obj.aev", "let x = 1\n");
    scratch.write("demo/.aevia/interfaces/Geometry.aevi", "interface\n");
    let output = aevia(&demo, &["clean"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("removed"), "{}", stdout(&output));
    assert!(stdout(&output).contains("2 files"), "{}", stdout(&output));
    assert!(!demo.join(".aevia").exists(), ".aevia/ was not removed");

    // Outside a package there is no directory it could mean.
    let output = aevia(scratch.path(), &["clean"]);
    assert_ne!(code(&output), 0);
    assert!(
        stderr(&output).contains("aevia.toml"),
        "{}",
        stderr(&output)
    );
}

#[cfg(unix)]
#[test]
fn clean_keeps_the_contents_of_a_linked_cache_directory() {
    let scratch = Scratch::new("clean-symlink");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    let outside = scratch.path().join("outside");
    let retained = scratch.write("outside/data.txt", "keep this\n");
    scratch.write("outside/registry/index", "cached registry data\n");
    std::os::unix::fs::symlink(&outside, demo.join(".aevia")).unwrap();

    let output = aevia(&demo, &["clean"]);
    assert_ne!(code(&output), 0);
    assert!(stderr(&output).contains("must be a cache directory"));
    assert_eq!(std::fs::read_to_string(retained).unwrap(), "keep this\n");
}

#[test]
fn lsp_serves_the_protocol_over_stdio() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_aevia"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns");
    let mut stdin = child.stdin.take().expect("stdin");
    for message in [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}"#,
        r#"{"jsonrpc":"2.0","method":"exit"}"#,
    ] {
        let frame = format!("Content-Length: {}\r\n\r\n{message}", message.len());
        stdin.write_all(frame.as_bytes()).expect("writes");
    }
    drop(stdin);
    let output = child.wait_with_output().expect("waits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"capabilities\""), "{stdout}");
    assert!(stdout.contains("aevia-lsp"), "{stdout}");

    // Only the standard-I/O transport exists, and saying so beats hanging.
    let output = aevia(Path::new("."), &["lsp", "--tcp"]);
    assert_eq!(code(&output), 2);
    assert!(stderr(&output).contains("--stdio"), "{}", stderr(&output));
}

#[test]
fn rssn_audit_reports_typed_callback_aliases() {
    let scratch = Scratch::new("rssn-callback-audit");
    let output = aevia(scratch.path(), &["rssn", "--audit"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("typed callback aliases:"), "{text}");
    let rows = aevia_rssn::bindings::catalog(aevia_rssn::registry());
    let alias = rows
        .iter()
        .find(|row| row.op.name == "num_brent")
        .and_then(|row| row.typed_callback_name.as_deref())
        .expect("typed Brent callback alias");
    assert!(
        text.contains(&format!("typed callback alias: {alias}")),
        "{text}"
    );
}

#[test]
fn rssn_describe_reports_operator_docs_and_callable_binding() {
    let scratch = Scratch::new("rssn-describe");
    let output = aevia(
        scratch.path(),
        &[
            "rssn",
            "--describe",
            "numerical_vector.num_signal_autocovariance",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    for expected in [
        "numerical_vector.num_signal_autocovariance",
        "biased sample autocovariances",
        "crate::kernels::signal::autocovariance",
        "Kernel signatures (declared)",
        "Rssn.num_signal_autocovariance (typed)",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in {text}");
    }
    let unknown = aevia(scratch.path(), &["rssn", "--describe", "no_such_operator"]);
    assert_eq!(code(&unknown), 1);
    assert!(stderr(&unknown).contains("unknown operator `no_such_operator`"));
    let missing = aevia(scratch.path(), &["rssn", "--describe"]);
    assert_eq!(code(&missing), 2);
}

#[test]
fn rssn_manifest_json_matches_the_linked_kernel() {
    let scratch = Scratch::new("rssn-manifest-json");
    let output = aevia(scratch.path(), &["rssn", "--manifest-json"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let exported: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one plain JSON document");
    let linked = aevia_rssn::kernel::kernel().manifest();
    let expected: serde_json::Value =
        serde_json::from_str(&linked.to_json()).expect("canonical RSSN manifest");
    assert!(
        exported == expected,
        "the CLI must export the linked manifest"
    );

    let mixed = aevia(scratch.path(), &["rssn", "--manifest-json", "--audit"]);
    assert_eq!(code(&mixed), 2);
    assert!(mixed.stdout.is_empty());
    assert!(stderr(&mixed).contains("--manifest-json must be used alone"));
}

#[test]
fn rssn_emit_writes_the_generated_module_into_out() {
    let scratch = Scratch::new("rssn-emit");
    let output = aevia(scratch.path(), &["rssn", "--emit", "--out", "gen"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let generated = scratch.path().join("gen");
    assert!(generated.is_dir(), "`--out` was not created");
    let files: Vec<String> = std::fs::read_dir(&generated)
        .expect("reads")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    assert!(files.iter().any(|name| name == "Rssn.aev"), "{files:?}");
    let text = std::fs::read_to_string(generated.join("Rssn.aev")).expect("reads");
    assert!(!text.is_empty());

    // The old `--emit DIR` spelling still works, because a directory after
    // `--emit` can only have meant the destination.
    let output = aevia(scratch.path(), &["rssn", "--emit", "legacy"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(scratch.path().join("legacy/Rssn.aev").is_file());

    // `--emit` with no destination is refused rather than guessed.
    let output = aevia(scratch.path(), &["rssn", "--emit"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("destination"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn locked_refuses_an_out_of_date_lock_instead_of_rewriting_it() {
    let scratch = Scratch::new("locked");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");

    // A lock that already matches is accepted.
    let output = aevia(&demo, &["check", "--locked"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));

    // A stale lock is an error, and nothing is written by a read-only command.
    std::fs::write(demo.join("aevia.lock"), "# stale\nversion = 1\n").expect("writes");
    let output = aevia(&demo, &["check", "--locked"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("out of date"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        std::fs::read_to_string(demo.join("aevia.lock")).expect("reads"),
        "# stale\nversion = 1\n",
        "--locked must not rewrite the lock"
    );

    // `update --locked` refuses to write and says how to proceed.
    let output = aevia(&demo, &["update", "--locked"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("refuses to rewrite"),
        "{}",
        stderr(&output)
    );
    // Without `--locked` the lock is rewritten, and then `--locked` passes.
    assert_eq!(code(&aevia(&demo, &["update"])), 0);
    assert_eq!(code(&aevia(&demo, &["check", "--locked"])), 0);

    // Outside a package, `--locked` has no lock to check and says so.
    let output = aevia(scratch.path(), &["check", "--locked"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("aevia.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn release_and_jobs_flags_are_accepted() {
    let scratch = Scratch::new("flags");
    scratch.write("a.aev", "let x = 1\n");
    let output = aevia(scratch.path(), &["check", "--release", "a.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        !stderr(&output).contains("no effect"),
        "{}",
        stderr(&output)
    );

    // `--jobs` sizes the parallel-evaluation worker pool (§9.7): no note.
    let output = aevia(scratch.path(), &["check", "--jobs", "4", "a.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        !stderr(&output).contains("no effect"),
        "{}",
        stderr(&output)
    );

    let output = aevia(scratch.path(), &["check", "--jobs", "0", "a.aev"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("at least 1"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_filter_selects_by_name_and_refuses_an_empty_selection() {
    let scratch = Scratch::new("test-filter");
    scratch.write(
        "suite.aev",
        "test \"alpha works\" = true\n\ntest \"beta fails\" = false\n",
    );
    // No filter: both run, the failure is reported.
    let output = aevia(scratch.path(), &["test", "suite.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(stdout(&output).contains("alpha works ... ok"));
    assert!(stdout(&output).contains("beta fails ... FAILED"));

    // `--filter` narrows the run to the matching test names.
    let output = aevia(scratch.path(), &["test", "--filter", "alpha", "suite.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("alpha works ... ok"));
    assert!(
        !stdout(&output).contains("beta fails"),
        "{}",
        stdout(&output)
    );

    // A filter that matches nothing must not report success.
    let output = aevia(scratch.path(), &["test", "--filter", "nope", "suite.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("matched no test"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn source_tests_release_their_native_objects_after_success_and_failure() {
    let scratch = Scratch::new("test-native-object-scope");
    scratch.write("suite.aev", r#"
let frame = unwrap_or(Rssn.dynamic("num_grid_frame_new", [to_value(1.0 m), to_value(1.0 s), to_value(1.0 K)]), to_value(0))

fn object_count(): Int =
    match Rssn.dynamic("num_native_usage", []) with
    | Ok(data) ->
        match from_value<{ objects: Int, bytes: Int }>(data) with
        | Ok(info) -> info.objects
        | Err(_) -> -1
    | Err(_) -> -1

fn allocate_grid(): Bool =
    match Rssn.dynamic("num_grid_legacy_fdm_new", [frame, to_value([2])]) with
    | Ok(_) -> true
    | Err(_) -> false

test "uses the file-scope frame" =
    let before = object_count()
    let allocated = allocate_grid()
    before == 1 && allocated && object_count() == 2

test "failure discards its objects" =
    let allocated = allocate_grid()
    allocated && object_count() == 0

test "the next test can reuse the original frame" =
    object_count() == 1 && allocate_grid()
"#);
    let output = aevia(scratch.path(), &["test", "suite.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let out = stdout(&output);
    assert!(
        out.contains("test uses the file-scope frame ... ok"),
        "{out}"
    );
    assert!(
        out.contains("test failure discards its objects ... FAILED (returned false)"),
        "{out}"
    );
    assert!(
        out.contains("test the next test can reuse the original frame ... ok"),
        "{out}"
    );
    assert!(out.contains("2 passed, 1 failed"), "{out}");
}

#[test]
fn check_all_checks_modules_the_entry_does_not_import() {
    let scratch = Scratch::new("check-all");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    scratch.write("demo/src/orphan.aev", "let broken = 1 m + 1\n");
    // The entry does not import the orphan, so plain `check` passes.
    let output = aevia(&demo, &["check"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    // `--all` checks every module of the package.
    let output = aevia(&demo, &["check", "--all"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(stderr(&output).contains("E0401"), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("orphan.aev"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn check_all_reports_identical_errors_in_each_source_file() {
    let scratch = Scratch::new("check-all-identical-errors");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    // These errors share a code, message, and byte range, but belong to
    // separate modules. Their source locations must survive deduplication.
    scratch.write(
        "demo/src/First.aev",
        "module First\n\nfn value(): Int = 1 m + 1\n",
    );
    scratch.write(
        "demo/src/Other.aev",
        "module Other\n\nfn value(): Int = 1 m + 1\n",
    );

    let output = aevia(&demo, &["--color", "never", "check", "--all"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let errors = stderr(&output);
    assert_eq!(errors.matches("error[E0401]").count(), 2, "{errors}");
    let first = errors.find("First.aev:3:").expect("First source location");
    let other = errors.find("Other.aev:3:").expect("Other source location");
    assert!(first < other, "{errors}");
    let status = stdout(&output);
    assert_eq!(status.matches(": ok").count(), 1, "{status}");
    assert!(status.contains("main.aev: ok"), "{status}");
    assert!(
        status.contains("checked 3 entries: 3 modules, 3 checks"),
        "{status}"
    );
}

#[test]
fn check_all_loads_the_package_in_one_pass() {
    // A chain package: main imports H0, H0 imports H1, …, so a per-entry
    // implementation would parse and check the tail once per earlier entry
    // (quadratic). The one-pass loader checks every module exactly once.
    let scratch = Scratch::new("check-all-pass");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    const HELPERS: usize = 6;
    for index in 0..HELPERS {
        let body = if index + 1 < HELPERS {
            format!(
                "module H{index}\n\nimport H{}\n\nfn value(): Int = H{}.value() + 1\n",
                index + 1,
                index + 1
            )
        } else {
            format!("module H{index}\n\nfn value(): Int = 1\n")
        };
        scratch.write(&format!("demo/src/H{index}.aev"), &body);
    }
    scratch.write(
        "demo/src/main.aev",
        "module Main\n\nimport H0\n\nfn main(): IO Unit = do\n    println(\"{H0.value()}\")\n",
    );
    let files = HELPERS + 1;
    let output = aevia(&demo, &["check", "--all"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains(&format!(
            "checked {files} entries: {files} modules, {files} checks"
        )),
        "single-pass stats missing: {text}"
    );
    assert_eq!(
        text.matches(": ok").count(),
        files,
        "one ok line per entry: {text}"
    );
    // The chain still reports a real error with --all.
    scratch.write(
        "demo/src/H5.aev",
        "module H5\n\nfn value(): Int = 1 m + 1\n",
    );
    let output = aevia(&demo, &["check", "--all"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(stderr(&output).contains("E0401"), "{}", stderr(&output));
    assert!(stderr(&output).contains("H5.aev"), "{}", stderr(&output));
}

#[test]
fn check_accepts_several_files() {
    // A shell that expands `examples/*.aev` hands the command several paths.
    let scratch = Scratch::new("check-files");
    scratch.write("one.aev", "let a = 1\n");
    scratch.write("two.aev", "let b = 2 m\n");
    let output = aevia(scratch.path(), &["check", "one.aev", "two.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("one.aev: ok"),
        "{}",
        stdout(&output)
    );
    assert!(
        stdout(&output).contains("two.aev: ok"),
        "{}",
        stdout(&output)
    );

    // One bad file fails the run and is named; the good one is still checked.
    scratch.write("bad.aev", "let c = 1 m + 1\n");
    let output = aevia(scratch.path(), &["check", "one.aev", "bad.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("one.aev: ok"),
        "{}",
        stdout(&output)
    );
    assert!(stderr(&output).contains("bad.aev"), "{}", stderr(&output));
}

#[test]
fn lint_emits_one_uncolored_structured_report_for_multiple_files() {
    let scratch = Scratch::new("lint-multiple-files");
    scratch.write("First.aev", "fn value(): Int = 1 m + 1\n");
    scratch.write("Clean.aev", "fn value(): Int = 1\n");
    scratch.write("Other.aev", "\n\nfn value(): Int = 1 m + 1\n");

    for format in ["json", "sarif"] {
        let output = aevia(
            scratch.path(),
            &[
                "--color",
                "always",
                "lint",
                "--no-cache",
                "--format",
                format,
                "Other.aev",
                "Clean.aev",
                "First.aev",
            ],
        );
        assert_eq!(code(&output), 1, "{}", stderr(&output));
        assert!(output.stderr.is_empty(), "{}", stderr(&output));
        let report: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("one plain JSON document");
        let (files, lines): (Vec<_>, Vec<_>) = if format == "json" {
            assert_eq!(report["version"], 1);
            assert_eq!(report["has_errors"], true);
            report["diagnostics"]
                .as_array()
                .expect("diagnostics")
                .iter()
                .map(|item| {
                    assert_eq!(item["code"], "E0401");
                    (
                        item["file"].as_str().unwrap(),
                        item["start_line"].as_u64().unwrap(),
                    )
                })
                .unzip()
        } else {
            assert_eq!(report["version"], "2.1.0");
            assert_eq!(report["runs"].as_array().expect("runs").len(), 1);
            report["runs"][0]["results"]
                .as_array()
                .expect("results")
                .iter()
                .map(|item| {
                    assert_eq!(item["ruleId"], "E0401");
                    let location = &item["locations"][0]["physicalLocation"];
                    (
                        location["artifactLocation"]["uri"].as_str().unwrap(),
                        location["region"]["startLine"].as_u64().unwrap(),
                    )
                })
                .unzip()
        };
        assert_eq!(files.len(), 2);
        assert!(files[0].ends_with("Other.aev"), "{files:?}");
        assert!(files[1].ends_with("First.aev"), "{files:?}");
        assert_eq!(lines, vec![3, 1]);
    }
}

#[test]
fn check_expands_a_pattern_the_shell_did_not() {
    // PowerShell passes `*.aev` to a native executable verbatim, so the tool
    // expands the final component itself; a POSIX shell expands it first and
    // both end up checking the same files.
    let scratch = Scratch::new("check-glob");
    scratch.write("a.aev", "let a = 1\n");
    scratch.write("b.aev", "let b = 2 m\n");
    scratch.write("notes.txt", "not aevia\n");
    let output = aevia(scratch.path(), &["check", "*.aev"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("a.aev: ok"), "{}", stdout(&output));
    assert!(stdout(&output).contains("b.aev: ok"), "{}", stdout(&output));
    assert!(
        !stdout(&output).contains("notes.txt"),
        "{}",
        stdout(&output)
    );

    // A pattern that matches nothing is kept and reported, not silently empty.
    let output = aevia(scratch.path(), &["check", "*.missing"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(stderr(&output).contains("*.missing"), "{}", stderr(&output));
}

#[test]
fn the_help_lists_the_commands_that_exist() {
    let scratch = Scratch::new("help");
    let output = aevia(scratch.path(), &["--help"]);
    assert_eq!(code(&output), 0);
    let text = stdout(&output);
    for command in [
        "run", "check", "test", "repl", "fmt", "doc", "bench", "init", "add", "update", "clean",
        "lsp", "rssn",
    ] {
        assert!(
            text.contains(command),
            "`{command}` is missing from the help"
        );
    }
    for option in [
        "--locked",
        "--release",
        "--jobs",
        "--out",
        "--doc",
        "--save-baseline",
        "--compare-baseline",
        "--threshold",
        "--example",
    ] {
        assert!(text.contains(option), "`{option}` is missing from the help");
    }
    // The doctest and bench protocols are documented where the user looks.
    assert!(text.contains("compile_fail"), "{text}");
    assert!(text.contains("median of N"), "{text}");
    assert!(text.contains("aevia publish"), "{text}");
    assert!(
        text.contains("registry packages are resolved")
            || text.contains("Registry packages are resolved"),
        "{text}"
    );
}

#[test]
fn a_package_import_works_from_a_subdirectory() {
    let scratch = Scratch::new("subdir");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    scratch.write("demo/src/Helper.aev", "fn value(): Int = 41\n");
    scratch.write(
        "demo/src/main.aev",
        "import Helper\n\nfn main(): IO Unit = println(\"{Helper.value() + 1}\")\n",
    );
    std::fs::create_dir_all(demo.join("src/nested")).expect("create");
    let output = aevia(&demo.join("src/nested"), &["run"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stdout(&output), "42\n");
}

#[test]
fn run_passes_arguments_only_after_a_separator() {
    // §9.9: `aevia run [file] [-- args…]`. The `args` builtin answers the
    // host-set vector (rank-1 `Tensor<1, String>`).
    let scratch = Scratch::new("run-args");
    scratch.write(
        "echo.aev",
        "fn main(): IO Unit = do\n    let sep = \",\"\n    println(\"{join(sep, args())}\")\n",
    );
    let output = aevia(scratch.path(), &["run", "echo.aev", "--", "a", "b"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stdout(&output), "a,b\n", "{}", stderr(&output));

    // `--` with nothing after it is an empty argument vector, not an error.
    let output = aevia(scratch.path(), &["run", "echo.aev", "--"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stdout(&output), "\n");

    // An extra positional without `--` is still refused: it could be a typo
    // for the file, and the runtime cannot know which the user meant.
    let output = aevia(scratch.path(), &["run", "echo.aev", "extra"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("unexpected argument"),
        "{}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("after `--`"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn run_example_finds_the_packages_examples_directory() {
    let scratch = Scratch::new("run-example");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    std::fs::create_dir_all(demo.join("examples")).expect("examples");
    std::fs::write(
        demo.join("examples/greet.aev"),
        "fn main(): IO Unit = println(\"hello from an example\")\n",
    )
    .expect("write example");
    std::fs::write(
        demo.join("examples/other.aev"),
        "fn main(): IO Unit = println(\"other\")\n",
    )
    .expect("write example");
    let output = aevia(&demo, &["run", "--example", "greet"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stdout(&output), "hello from an example\n");

    // A path-qualified name is refused rather than treated as a subdirectory.
    let output = aevia(&demo, &["run", "--example", "sub/greet"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("no path separators"),
        "{}",
        stderr(&output)
    );

    // A missing example lists what does exist.
    let output = aevia(&demo, &["run", "--example", "nope"]);
    assert_eq!(code(&output), 2);
    let error = stderr(&output);
    assert!(error.contains("there is no example `nope`"), "{error}");
    assert!(
        error.contains("greet") && error.contains("other"),
        "{error}"
    );

    // `--example` and a file are different programs.
    let output = aevia(&demo, &["run", "--example", "greet", "src/main.aev"]);
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("different programs"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unknown_check_option_is_reported() {
    let scratch = Scratch::new("check-option");
    let output = aevia(scratch.path(), &["check", "--nonsense"]);
    assert_ne!(code(&output), 0);
    assert!(
        stderr(&output).contains("unknown option"),
        "{}",
        stderr(&output)
    );
}

// --- §7.5.5 / §9.12 doctests ----------------------------------------------

#[test]
fn doctests_resolve_the_authors_package_and_can_explicitly_import_it() {
    let scratch = Scratch::new("doc-package-imports");
    scratch.write(
        "aevia.toml",
        "[package]\nname = \"docs\"\nversion = \"0.1.0\"\nentry = \"src/Author.aev\"\n",
    );
    scratch.write("src/Helper.aev", "module Helper\nfn answer(): Int = 42\n");
    let author = scratch.write("src/Author.aev", "module Author\nimport Helper\n## ```aevia\n## import Author\n## let x: Int = Author.value() + Helper.answer()\n## ```\nfn value(): Int = 7\n");
    let mut before: Vec<_> = std::fs::read_dir(author.parent().unwrap())
        .unwrap()
        .map(|p| p.unwrap().path())
        .collect();
    let output = aevia(
        std::env::temp_dir().as_path(),
        &["test", "--doc", author.to_str().unwrap()],
    );
    assert_eq!(code(&output), 0, "{} {}", stdout(&output), stderr(&output));
    assert!(stdout(&output).contains("1 passed, 0 failed"));
    let mut after: Vec<_> = std::fs::read_dir(author.parent().unwrap())
        .unwrap()
        .map(|p| p.unwrap().path())
        .collect();
    before.sort();
    after.sort();
    assert_eq!(before, after, "snippets must not create physical sources");
}

#[test]
fn dependency_failures_cannot_satisfy_a_compile_fail_doctest() {
    let scratch = Scratch::new("doc-dependency-failure");
    scratch.write("Broken.aev", "module Broken\nlet bad = unknown_name\n");
    let source = scratch.write("Author.aev", "import Broken\n## ```aevia\n## compile_fail E0301\n## let bad = another_unknown\n## ```\nfn documented(): Int = 1\n");
    let output = aevia(scratch.path(), &["test", "--doc", source.to_str().unwrap()]);
    assert_eq!(code(&output), 1);
    assert!(
        stdout(&output).contains("dependency or inherited import failed"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn doctest_lock_checks_use_the_documented_package_not_the_callers_directory() {
    let scratch = Scratch::new("doc-package-lock");
    scratch.write("aevia.toml", "[package]\nname = \"docs\"\nversion = \"0.1.0\"\nentry = \"src/Author.aev\"\n[dependencies]\nHelper = { path = \"dep\" }\n");
    scratch.write(
        "dep/aevia.toml",
        "[package]\nname = \"helper\"\nversion = \"0.1.0\"\nentry = \"src/Helper.aev\"\n",
    );
    scratch.write("dep/src/Helper.aev", "module Helper\nlet value = 1\n");
    let author = scratch.write(
        "src/Author.aev",
        "## ```aevia\n## let value = 1\n## ```\nfn value(): Int = 1\n",
    );
    assert_eq!(code(&aevia(scratch.path(), &["update"])), 0);
    let output = aevia(
        std::env::temp_dir().as_path(),
        &["--locked", "test", "--doc", author.to_str().unwrap()],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    scratch.write("dep/src/Changed.aev", "let changed = 2\n");
    let output = aevia(
        std::env::temp_dir().as_path(),
        &["--locked", "test", "--doc", author.to_str().unwrap()],
    );
    assert_eq!(code(&output), 1);
    assert!(stderr(&output).contains("out of date"));
}

/// The absolute path of a doctest fixture in this crate.
fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("doctests")
        .join(name)
        .display()
        .to_string()
}

#[test]
fn doctests_compile_the_documented_examples() {
    let scratch = Scratch::new("doctest-good");
    let output = aevia(scratch.path(), &["test", "--doc", &fixture("good.aev")]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("doctest "), "{text}");
    assert!(text.contains("5 passed, 0 failed"), "{text}");
    // The isolation limit is stated, not silent.
    assert!(text.contains("compiles as its own module"), "{text}");
}

#[test]
fn doctest_failures_report_every_kind() {
    let scratch = Scratch::new("doctest-bad");
    let output = aevia(scratch.path(), &["test", "--doc", &fixture("bad.aev")]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("1 passed, 3 failed"), "{text}");
    // A block with no marker that does not compile is a failure.
    assert!(text.contains("did not compile"), "{text}");
    // A mismatched expected code names both sides.
    assert!(text.contains("expected `E0302`"), "{text}");
    assert!(text.contains("E0401"), "{text}");
    // A `compile_fail` block that compiles is a failure too.
    assert!(text.contains("but the snippet compiled"), "{text}");
}

#[test]
fn doctests_run_over_a_directory_and_a_filter() {
    let scratch = Scratch::new("doctest-dir");
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("doctests")
        .display()
        .to_string();
    let output = aevia(scratch.path(), &["test", "--doc", &directory]);
    assert_eq!(code(&output), 1, "a failing fixture fails the run");
    assert!(
        stdout(&output).contains("6 passed, 3 failed"),
        "{}",
        stdout(&output)
    );

    // `--filter` selects by file path: only the good fixture runs.
    let output = aevia(
        scratch.path(),
        &["test", "--doc", "--filter", "good", &directory],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("5 passed, 0 failed"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn doctest_mode_says_so_when_there_is_nothing_to_check() {
    // A mode that checks no documentation must not report success.
    let scratch = Scratch::new("doctest-none");
    scratch.write("plain.aev", "fn f(): Int = 1\n");
    let output = aevia(scratch.path(), &["test", "--doc", "plain.aev"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("no fenced `aevia` code blocks"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn compile_fail_builtin_compiles_the_snippet_in_isolation() {
    // §8.13 / §7.5.4 contract: `compile_fail : String -> Bool`. The snippet has
    // no imports and no ambient declarations (prelude only); the result is
    // true iff there is at least one error.
    let scratch = Scratch::new("compile-fail");
    let output = aevia(scratch.path(), &["test", &fixture("contract.aev")]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("4 passed, 0 failed"),
        "{}",
        stdout(&output)
    );
}

// --- §9.12 benchmark baselines --------------------------------------------

/// A baseline document with one workload called `loop`.
fn synthetic_baseline(
    median_ns: u64,
    profile: &str,
    workload: &str,
) -> String {
    format!(
        "{{\n  \"format\": 1,\n  \"tool\": \"aevia bench\",\n  \"version\": \"test\",\n  \
         \"profile\": \"{profile}\",\n  \"iterations\": 2,\n  \"warmup\": 1,\n  \
         \"benchmarks\": {{ \"{workload}\": {{ \"median_ns\": {median_ns}, \
         \"mean_ns\": {median_ns}, \"ci_ns\": 0 }} }}\n}}\n"
    )
}

fn bench_profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

#[test]
fn benchmark_baselines_require_matching_runtime_optimization() {
    let scratch = Scratch::new("bench-release-setting");
    scratch.write(
        "bench.aev",
        "@bench\nfn sample(): Int = if true then 42 else 0\n",
    );
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--release",
            "--iterations",
            "1",
            "--warmup",
            "0",
            "--save-baseline",
            "baseline.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let saved: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(scratch.path().join("baseline.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["optimized_ir"], true);
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "1",
            "--warmup",
            "0",
            "--compare-baseline",
            "baseline.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("IR optimization settings"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn bench_baselines_gate_regressions() {
    let scratch = Scratch::new("bench-baseline");
    scratch.write(
        "bench.aev",
        "fn add(n: Int, acc: Int): Int = if n == 0 then acc else add(n - 1, acc + n)\n\n\
         @bench\nfn loop(): Int = add(20, 0)\n",
    );
    let baseline = scratch.path().join("baseline.json");

    // Save: the file records the protocol and metadata, not only timings.
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "2",
            "--warmup",
            "1",
            "--save-baseline",
            "baseline.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("wrote baseline"),
        "{}",
        stdout(&output)
    );
    let saved = std::fs::read_to_string(&baseline).expect("baseline file");
    for needle in [
        "\"format\": 1",
        "\"profile\"",
        "\"iterations\": 2",
        "\"warmup\": 1",
        "\"loop\"",
        "\"median_ns\"",
    ] {
        assert!(saved.contains(needle), "`{needle}` missing from {saved}");
    }

    // Compare with an enormous threshold: this checks the saved file is
    // readable and compared, not that a debug build is stable (1000× headroom
    // absorbs the interpreter's run-to-run jitter).
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "2",
            "--warmup",
            "1",
            "--compare-baseline",
            "baseline.json",
            "--threshold",
            "1000",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("1 benchmark(s) compared"), "{text}");
    assert!(text.contains("loop:"), "{text}");
    assert!(text.contains("0 regression(s)"), "{text}");

    // A synthetic baseline of 1 ns makes the current run a regression.
    std::fs::write(&baseline, synthetic_baseline(1, bench_profile(), "loop")).expect("writes");
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "2",
            "--warmup",
            "1",
            "--compare-baseline",
            "baseline.json",
            "--threshold",
            "0.05",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stdout(&output).contains("REGRESSION"),
        "{}",
        stdout(&output)
    );

    // A baseline ten seconds slow cannot have been regressed past.
    std::fs::write(
        &baseline,
        synthetic_baseline(10_000_000_000, bench_profile(), "loop"),
    )
    .expect("writes");
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "2",
            "--warmup",
            "1",
            "--compare-baseline",
            "baseline.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains(" ok"), "{text}");

    // A baseline from another build profile is not comparable.
    let other = if bench_profile() == "debug" {
        "release"
    } else {
        "debug"
    };
    std::fs::write(&baseline, synthetic_baseline(1, other, "loop")).expect("writes");
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "2",
            "--warmup",
            "1",
            "--compare-baseline",
            "baseline.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("not comparable"),
        "{}",
        stderr(&output)
    );

    // Workloads on one side only are reported, not counted as regressions.
    std::fs::write(
        &baseline,
        synthetic_baseline(10_000_000_000, bench_profile(), "old_loop"),
    )
    .expect("writes");
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--iterations",
            "2",
            "--warmup",
            "1",
            "--compare-baseline",
            "baseline.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("no baseline entry (new benchmark)"), "{text}");
    assert!(text.contains("in the baseline but not measured"), "{text}");

    // Usage errors are refusals, not silently ignored options.
    let output = aevia(
        scratch.path(),
        &[
            "bench",
            "--compare-baseline",
            "baseline.json",
            "--save-baseline",
            "other.json",
            "bench.aev",
        ],
    );
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("different runs"),
        "{}",
        stderr(&output)
    );
    let output = aevia(
        scratch.path(),
        &["bench", "--threshold", "nope", "bench.aev"],
    );
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("not a ratio"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn add_validates_the_entire_proposed_graph_before_changing_package_files() {
    let scratch = Scratch::new("add-transaction-graph");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    scratch.write("broken/aevia.toml", "[package]\nname = \"broken\"\nversion = \"0.1.0\"\n[dependencies]\nMissing = { path = \"../missing\" }\n");
    let manifest = std::fs::read(demo.join("aevia.toml")).unwrap();
    let lock = std::fs::read(demo.join("aevia.lock")).unwrap();
    let output = aevia(&demo, &["add", "../broken"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(stderr(&output).contains("E0607"), "{}", stderr(&output));
    assert_eq!(std::fs::read(demo.join("aevia.toml")).unwrap(), manifest);
    assert_eq!(std::fs::read(demo.join("aevia.lock")).unwrap(), lock);
    assert!(!stdout(&output).contains("added"));
}

#[test]
fn add_restores_the_original_manifest_if_installing_the_lock_fails() {
    let scratch = Scratch::new("add-transaction-io");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    assert_eq!(code(&aevia(scratch.path(), &["init", "dep"])), 0);
    let demo = scratch.path().join("demo");
    let manifest_path = demo.join("aevia.toml");
    let manifest = std::fs::read(&manifest_path).unwrap();
    std::fs::remove_file(demo.join("aevia.lock")).unwrap();
    std::fs::create_dir(demo.join("aevia.lock")).unwrap();
    scratch.write(
        "demo/aevia.lock/keep",
        "lock destination is an existing directory",
    );
    let output = aevia(&demo, &["add", "../dep"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("cannot install"),
        "{}",
        stderr(&output)
    );
    assert_eq!(std::fs::read(manifest_path).unwrap(), manifest);
    assert!(demo.join("aevia.lock/keep").is_file());
    assert!(std::fs::read_dir(&demo).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".aevia-add-")
    }));
}

#[test]
fn locked_detects_dependency_manifest_changes_even_when_sources_are_unchanged() {
    let scratch = Scratch::new("locked-manifest");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    assert_eq!(code(&aevia(scratch.path(), &["init", "dep"])), 0);
    let demo = scratch.path().join("demo");
    assert_eq!(code(&aevia(&demo, &["add", "../dep"])), 0);
    let lock = std::fs::read(demo.join("aevia.lock")).unwrap();
    let dependency_manifest = scratch.path().join("dep/aevia.toml");
    let text = std::fs::read_to_string(&dependency_manifest).unwrap();
    std::fs::write(
        dependency_manifest,
        text.replace("src/main.aev", "src/api.aev"),
    )
    .unwrap();
    let output = aevia(&demo, &["--locked", "check"]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("out of date"),
        "{}",
        stderr(&output)
    );
    assert_eq!(std::fs::read(demo.join("aevia.lock")).unwrap(), lock);
}

#[test]
fn caps_sandboxes_a_program_from_the_command_line() {
    // §9.14: `--caps` is the capability set a program starts with.
    let scratch = Scratch::new("caps");
    std::fs::write(scratch.path().join("data.txt"), "secret").expect("write");
    std::fs::write(
        scratch.path().join("main.aev"),
        "fn main(): IO Unit = do\n    r <- read_file(\"data.txt\")\n    println(\"{r}\")\n",
    )
    .expect("write");
    let open = aevia(scratch.path(), &["run", "main.aev"]);
    assert_eq!(code(&open), 0, "{}", stderr(&open));
    assert!(
        stdout(&open).contains("Ok(\"secret\")"),
        "{}",
        stdout(&open)
    );
    let sandboxed = aevia(scratch.path(), &["--caps", "", "run", "main.aev"]);
    assert_eq!(code(&sandboxed), 0, "{}", stderr(&sandboxed));
    assert!(
        stdout(&sandboxed).contains("E0902"),
        "{}",
        stdout(&sandboxed)
    );
    let bad = aevia(scratch.path(), &["--caps", "disk", "run", "main.aev"]);
    assert_ne!(code(&bad), 0);
    assert!(stderr(&bad).contains("`disk`"), "{}", stderr(&bad));
}

#[test]
fn diagnostics_name_paths_without_the_verbatim_prefix() {
    let scratch = Scratch::new("paths");
    std::fs::write(scratch.path().join("bad.aev"), "let x = 1 m + 1 s\n").expect("write");
    let output = aevia(scratch.path(), &["check", "bad.aev"]);
    let text = stderr(&output);
    assert!(!text.contains(r"\?\"), "{text}");
    assert!(text.contains("--> bad.aev:1:"), "{text}");
}

#[test]
fn check_replays_an_unchanged_program_and_misses_on_any_change() {
    // §9.11.2: the cross-process cache keys a whole program by every input
    // its load observed.
    let scratch = Scratch::new("check-cache");
    scratch.write("main.aev", "import Helper\nlet y = Helper.twice(2.0 m)\n");
    scratch.write(
        "Helper.aev",
        "module Helper\nfn twice(x: Float[L]): Float[L] = 2 * x\n",
    );
    let first = aevia(scratch.path(), &["check", "main.aev"]);
    assert_eq!(code(&first), 0, "{}", stderr(&first));
    assert!(scratch.path().join(".aevia").join("cache").is_dir());
    let second = aevia(scratch.path(), &["check", "main.aev"]);
    assert_eq!(code(&second), 0);
    assert_eq!(stdout(&second), stdout(&first), "a hit replays the output");
    // An edit to an imported module is a miss, and its error is reported.
    scratch.write(
        "Helper.aev",
        "module Helper\nfn twice(x: Float[L]): Float[T] = 2 * x\n",
    );
    let third = aevia(scratch.path(), &["check", "main.aev"]);
    assert_eq!(code(&third), 1);
    assert!(stderr(&third).contains("E0401"), "{}", stderr(&third));
    // The failure replays too, and `--no-cache` bypasses the record.
    let fourth = aevia(scratch.path(), &["check", "main.aev"]);
    assert_eq!(code(&fourth), 1);
    assert_eq!(stderr(&fourth), stderr(&third));
    let fifth = aevia(scratch.path(), &["check", "--no-cache", "main.aev"]);
    assert_eq!(code(&fifth), 1);
}

#[test]
fn damped_oscillator_exports_the_samples_checked_against_the_analytic_solution() {
    let scratch = Scratch::new("damped-oscillator");
    scratch.write(
        "spring.aev",
        include_str!("../../../examples/sim_io_visualization.aev"),
    );

    for command in ["test", "run"] {
        let output = aevia(scratch.path(), &[command, "spring.aev"]);
        assert!(
            output.status.success(),
            "{}{}",
            stdout(&output),
            stderr(&output)
        );
    }
    let csv = std::fs::read_to_string(scratch.path().join("damped_oscillator.csv")).unwrap();
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("time_s,observed_m,predicted_m,residual_m")
    );
    let values: Vec<f64> = lines
        .flat_map(|line| line.split(',').map(|cell| cell.parse::<f64>().unwrap()))
        .collect();
    let bytes = std::fs::read(scratch.path().join("damped_oscillator.npy")).unwrap();
    let (shape, array) = aevia_std::npy::decode(&bytes).unwrap();
    assert_eq!(shape, [8, 4]);
    assert_eq!(values, array);
    for (i, row) in values.as_chunks::<4>().0.iter().enumerate() {
        let [time, observed, predicted, residual] = row;
        assert_eq!(*time, 0.5 * i as f64);
        assert!((predicted - (1.0 + time) * (-time).exp()).abs() < 1e-6);
        assert_eq!(*residual, observed - predicted);
    }
    let svg = std::fs::read_to_string(scratch.path().join("damped_oscillator.svg")).unwrap();
    assert!(svg.contains("<svg") && svg.contains("Sensor") && svg.contains("ODE"));
    let html = std::fs::read_to_string(scratch.path().join("damped_residuals.html")).unwrap();
    assert!(html.contains("<svg") && html.contains("Observed minus predicted"));
    let gif = std::fs::read(scratch.path().join("damped_evolution.gif")).unwrap();
    assert!(gif.starts_with(b"GIF89a"));
}

#[test]
fn point_cloud_survey_reads_measured_coordinates_and_reports_a_control() {
    let scratch = Scratch::new("ring-survey");
    scratch.write(
        "survey.aev",
        include_str!("../../../examples/point_cloud_persistence.aev"),
    );
    let csv = include_str!("../../../examples/data/ring_survey.csv");
    scratch.write("observations.csv", csv);
    let run = |path: &str| aevia(scratch.path(), &["run", "survey.aev", "--", path]);
    let output = run("observations.csv");
    assert!(output.status.success(), "{}", stderr(&output));
    let report = stdout(&output);
    assert!(report.contains("Loops at 1.2 m: perimeter = 1, with center = 0"));

    // Moving every sample by at most delta moves each pairwise distance by
    // at most 2*delta. Compare the survey to unit-octagon chord lengths.
    let max_shift = csv
        .lines()
        .skip(1)
        .enumerate()
        .fold(0.0_f64, |worst, (i, row)| {
            let (x, y) = row.split_once(',').unwrap();
            let angle = i as f64 * std::f64::consts::FRAC_PI_4;
            let dx = x.parse::<f64>().unwrap() * 0.001 - angle.cos();
            let dy = y.parse::<f64>().unwrap() * 0.001 - angle.sin();
            worst.max(dx.hypot(dy))
        });
    assert!(max_shift < 0.008);
    for (line, expected_death) in report
        .lines()
        .take(2)
        .zip([(2.0 + 2.0_f64.sqrt()).sqrt(), 1.0])
    {
        let (_, interval) = line.split_once('[').unwrap();
        let (birth, death) = interval.trim_end_matches(" m)").split_once(" m, ").unwrap();
        let birth = birth.parse::<f64>().unwrap();
        let death = death.parse::<f64>().unwrap();
        assert!((birth - (2.0 - 2.0_f64.sqrt()).sqrt()).abs() <= 2.0 * max_shift);
        assert!((death - expected_death).abs() <= 2.0 * max_shift);
    }

    scratch.write("malformed.csv", "x_mm,y_mm\n1,2\nmissing,4\n");
    let bad = run("malformed.csv");
    assert!(!bad.status.success());
    assert!(stderr(&bad).contains("Expected numeric x_mm and y_mm columns in malformed.csv"));
}

#[cfg(unix)]
#[test]
fn project_commands_report_incomplete_source_discovery() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = Scratch::new("incomplete-source-discovery");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    scratch.write("demo/src/Unavailable/Hidden.aev", "let broken = !!!\n");
    let hidden = demo.join("src/Unavailable");
    let original = std::fs::metadata(&hidden).unwrap().permissions();
    std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&hidden).is_ok() {
        // A privileged test user can enumerate mode-000 directories.
        std::fs::set_permissions(&hidden, original).unwrap();
        return;
    }
    let results = [
        aevia(&demo, &["check", "--all"]),
        aevia(&demo, &["lint", "--all"]),
        aevia(&demo, &["doc", "--out", "report"]),
        aevia(&demo, &["fmt", "--check", "src"]),
    ];
    std::fs::set_permissions(&hidden, original).unwrap();
    for output in results {
        assert_eq!(code(&output), 1);
        let message = stderr(&output);
        assert!(
            message.contains("E0607") && message.contains("Unavailable"),
            "{message}"
        );
    }
    assert!(!demo.join("report/index.md").exists());
}

#[test]
fn doc_and_fmt_report_a_malformed_package_manifest() {
    let scratch = Scratch::new("malformed-project-input");
    scratch.write("aevia.toml", "[package]\nname = [invalid\n");
    for args in [&["doc"][..], &["fmt", "--check"][..]] {
        let output = aevia(scratch.path(), args);
        assert_eq!(code(&output), 1);
        let message = stderr(&output);
        assert!(message.contains("E0605"), "{message}");
    }
}

#[test]
fn cli_commands_accept_relative_one_level_package_entry_path() {
    let scratch = Scratch::new("relative-one-level-entry");
    assert_eq!(code(&aevia(scratch.path(), &["init", "demo"])), 0);
    let demo = scratch.path().join("demo");
    for args in [
        &["check", "--no-cache", "src/main.aev"][..],
        &["lint", "src/main.aev"][..],
    ] {
        let output = aevia(&demo, args);
        assert_eq!(
            code(&output),
            0,
            "`aevia {}` failed: {}",
            args.join(" "),
            stderr(&output)
        );
    }
    let nested = aevia(&demo.join("src"), &["check", "--no-cache", "main.aev"]);
    assert_eq!(code(&nested), 0, "{}", stderr(&nested));
}

#[test]
fn main_returning_err_prints_to_stderr_and_exits_nonzero() {
    let scratch = Scratch::new("main-err-exit");
    let explicit = scratch.write(
        "explicit.aev",
        r#"fn main(): IO (Result<Unit, String>) = do
    println("before")
    pure(Err("failed hard"))
"#,
    );
    let out = aevia(scratch.path(), &["run", &explicit.to_string_lossy()]);
    assert_eq!(
        code(&out),
        1,
        "stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    assert_eq!(stdout(&out), "before\n");
    assert!(
        stderr(&out).contains("failed hard"),
        "stderr={}",
        stderr(&out)
    );

    let propagated = scratch.write(
        "propagated.aev",
        r#"fn read_it(p: String): Result<String, String> = Err("cannot read {p}")

fn main(): IO (Result<Unit, String>) = do
    let s = read_it("data.txt")?
    println("got {s}")
    pure(Ok(()))
"#,
    );
    let out = aevia(scratch.path(), &["run", &propagated.to_string_lossy()]);
    assert_eq!(
        code(&out),
        1,
        "stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).contains("cannot read data.txt"),
        "stderr={}",
        stderr(&out)
    );

    let ok = scratch.write(
        "ok.aev",
        r#"fn main(): IO (Result<Unit, String>) = pure(Ok(()))
"#,
    );
    let out = aevia(scratch.path(), &["run", &ok.to_string_lossy()]);
    assert_eq!(code(&out), 0, "stderr={}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

#[test]
fn run_reports_diagnostics_sorted_by_source_span() {
    let scratch = Scratch::new("run-sorted-diagnostics");
    let entry = scratch.write(
        "main.aev",
        "fn helper(unused: Int): Int = 1 m + 1\nfn main(): IO Unit = println(\"{helper(1)}\")\n",
    );
    let check_out = aevia(
        scratch.path(),
        &[
            "--color",
            "never",
            "check",
            "--no-cache",
            &entry.to_string_lossy(),
        ],
    );
    let run_out = aevia(
        scratch.path(),
        &["--color", "never", "run", &entry.to_string_lossy()],
    );
    assert_eq!(code(&check_out), 1);
    assert_eq!(code(&run_out), 1);
    let run_err = stderr(&run_out);
    let check_err = stderr(&check_out);
    let w_pos = run_err.find("W0101").expect("unused param warning");
    let e_pos = run_err.find("E0401").expect("dimension error");
    assert!(w_pos < e_pos, "expected W0101 before E0401:\n{run_err}");
    assert_eq!(run_err, check_err);
}

#[test]
fn non_io_main_is_rejected_by_check_and_run_without_e0702() {
    let scratch = Scratch::new("non-io-main");
    let int_main = scratch.write("int_main.aev", "fn main(): Int = 1\n");
    let check_int = aevia(
        scratch.path(),
        &["--color", "never", "check", &int_main.to_string_lossy()],
    );
    assert_eq!(code(&check_int), 1, "stdout={}", stdout(&check_int));
    assert!(
        stderr(&check_int).contains("E0302"),
        "{}",
        stderr(&check_int)
    );
    assert!(
        stderr(&check_int).contains("IO Unit"),
        "{}",
        stderr(&check_int)
    );

    let run_int = aevia(
        scratch.path(),
        &["--color", "never", "run", &int_main.to_string_lossy()],
    );
    assert_eq!(code(&run_int), 1);
    assert!(stderr(&run_int).contains("E0302"), "{}", stderr(&run_int));

    let res_main = scratch.write(
        "result_main.aev",
        "fn main(): Result<Unit, String> = Ok(())\n",
    );
    let check_res = aevia(
        scratch.path(),
        &["--color", "never", "check", &res_main.to_string_lossy()],
    );
    assert_eq!(code(&check_res), 1);
    assert!(
        stderr(&check_res).contains("E0302"),
        "{}",
        stderr(&check_res)
    );
    assert!(
        !stderr(&check_res).contains("E0702"),
        "{}",
        stderr(&check_res)
    );

    let run_res = aevia(
        scratch.path(),
        &["--color", "never", "run", &res_main.to_string_lossy()],
    );
    assert_eq!(code(&run_res), 1);
    assert!(stderr(&run_res).contains("E0302"), "{}", stderr(&run_res));
    assert!(!stderr(&run_res).contains("E0702"), "{}", stderr(&run_res));

    let arg_main = scratch.write(
        "arg_main.aev",
        "fn main(x: Int): IO Unit = println(\"{x}\")\n",
    );
    let check_arg = aevia(
        scratch.path(),
        &["--color", "never", "check", &arg_main.to_string_lossy()],
    );
    assert_eq!(code(&check_arg), 1);
    assert!(
        stderr(&check_arg).contains("E0315"),
        "{}",
        stderr(&check_arg)
    );
}
