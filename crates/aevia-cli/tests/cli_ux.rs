//! CLI UX tests: fuzzy command suggestions, TERM=dumb REPL, and shell completions.

use std::io::Write;
use std::process::Command;
use std::process::Output;
use std::process::Stdio;

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aevia"))
        .args(args)
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR")
        .output()
        .expect("run CLI")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn unknown_subcommand_suggests_closest_command_without_full_overview() {
    let output = cli(&["chck", "--color=never"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = text(&output.stderr);
    let stdout = text(&output.stdout);
    assert!(stderr.contains("unknown command `chck`"), "{stderr}");
    assert!(stderr.contains("Did you mean 'check'?"), "{stderr}");
    assert!(
        stderr.contains("Run 'aevia --help' for all commands."),
        "{stderr}"
    );
    assert!(!stdout.contains("Start here:"), "{stdout}");
    assert!(!stderr.contains("Start here:"), "{stderr}");
}

#[test]
fn unknown_subcommand_without_close_match_omits_suggestion() {
    let output = cli(&["xyzzyfoo", "--color=never"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("unknown command `xyzzyfoo`"), "{stderr}");
    assert!(!stderr.contains("Did you mean"), "{stderr}");
    assert!(
        stderr.contains("Run 'aevia --help' for all commands."),
        "{stderr}"
    );
}

#[test]
fn help_typo_suggests_closest_command() {
    let output = cli(&["help", "chck", "--color=never"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("unknown command `chck`"), "{stderr}");
    assert!(stderr.contains("Did you mean 'check'?"), "{stderr}");
    assert!(
        stderr.contains("Run 'aevia --help' for all commands."),
        "{stderr}"
    );
}

#[test]
fn term_dumb_repl_avoids_ansi_escape_sequences() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_aevia"))
        .args(["repl"])
        .env("TERM", "dumb")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn repl");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(stdin, "1 + 2").expect("write expr");
        writeln!(stdin, ":quit").expect("write quit");
    }
    let output = child.wait_with_output().expect("wait repl");
    assert!(output.status.success(), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(stdout.contains('3'), "{stdout}");
    assert!(
        !stdout.contains('\x1b'),
        "unexpected escape in stdout: {stdout}"
    );
    assert!(
        !stderr.contains('\x1b'),
        "unexpected escape in stderr: {stderr}"
    );
}

#[test]
fn shell_completions_include_forwarded_commands_and_flags() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let output = cli(&["completions", shell]);
        assert!(output.status.success(), "{shell}: {}", text(&output.stderr));
        let stdout = text(&output.stdout);
        for cmd in ["index", "key", "status", "lock"] {
            assert!(stdout.contains(cmd), "{shell} missing command {cmd}");
        }
        for flag in ["lang", "no-cache", "backend", "rssn-backend", "jobs"] {
            assert!(stdout.contains(flag), "{shell} missing flag {flag}");
        }
    }
}

#[test]
fn help_supports_help_and_index_commands() {
    for cmd in ["help", "index"] {
        let output = cli(&["help", cmd]);
        assert!(
            output.status.success(),
            "help {cmd} failed: {}",
            text(&output.stderr)
        );
    }
}
