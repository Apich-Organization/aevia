# AGENTS.md — `aevia`

Aevia scientific programming language workspace (lexer/parser, type & dimension checker, IR, interpreter/LLVM backend, stdlib, LSP, CLI, platform, editor plugins), built on `rssn`.

## Internal Toolchain (`cargo-jit`)
- For daily development and testing, prefer the internal `cargo-jit` toolchain (resident `rustc` + Cranelift JIT + in-memory `.rmeta` + incremental `DepGraph` test filtering) for fast iteration (`cargo jit check|build|run|test`).
- Download prebuilt archives (`cargo-jit-v*`) from https://github.com/Apich-Organization/rust/releases, run `./install.sh` (Linux) or `.\install.ps1` (Windows) to link `cargo-jit` in `rustup`, and run via `rustup run cargo-jit cargo jit <cmd>` (or `cargo +cargo-jit jit <cmd>`).

## Bazel Configuration
- Uses Bzlmod (`--enable_bzlmod --noenable_workspace`, `--lockfile_mode=off`) with `local_path_override(module_name = "rssn", path = "../rssn")` in `MODULE.bazel` — local `rssn` changes apply directly.
- Build configs in `.bazelrc`: `--config=release` (`opt` + `llvm-overlay` + distribution baseline), `--config=llvm-overlay`, `--config=release-max` (fat LTO), `--config=release-local` (`opt`, LTO off).
- Key suites: `//:test` (workspace Rust tests, contracts, doc snippets, toolchain, fuzz smoke), `//:joint_test` (`aevia` + `@rssn//:test`), `//:integration_test`.

## Documentation Layout
- Root bilingual pairs: `README{,.zh-CN}.md`, `ARCHITECTURE{,.zh-CN}.md`, `BAZEL{,.zh-CN}.md`, `CHANGELOG{,.zh-CN}.md`, `CONTRIBUTING{,.zh-CN}.md`, `SECURITY{,.zh-CN}.md`.
- Language specification: `spec/` (`00-overview.md`..`13-extensibility.md`, `appendix-a-grammar.md`, `appendix-b-diagnostics.md`) and English mirror `spec/en/`.
- Compiled spec artifacts at repo root: `Aevia-Language-Specification{,.en}.{md,html}`.
- Platform docs: `platform/README{,.zh-CN}.md`, `platform/docs/{API,ARCHITECTURE,book-export,DEPLOY,SECURITY}{,.zh}.md`, `platform/manuals/{architecture,book}/`, and `platform/stdlib-docs/` (generated).

## Artifacts to Keep Synchronized
Whenever language rules, stdlib, or `rssn` bindings change, regenerate and update:
- **`rssn` kernel & API bridge**: `bazel run //:refresh_kernel`, `bazel run //:rssn_api_audit`
- **Stdlib & reference**: `bazel run //:refresh_stdlib`, `bazel run //:refresh_stdlib_reference` (syncs `platform/stdlib-docs/`)
- **Language spec**: edit `spec/` and `spec/en/` together, then run `bazel run //:refresh_spec` to rebuild root `.md`/`.html` specs
- **Root docs & changelog**: keep bilingual `README`, `ARCHITECTURE`, and `CHANGELOG{,.zh-CN}.md` in sync.

## Pre-Commit Workflow
1. **Generate / Refresh**: run `//:refresh_kernel`, `//:refresh_stdlib`, `//:refresh_spec` as needed for your changes.
2. **Format**: `bazel run //:fmt` (or `cargo +nightly fmt --all`, using `rustfmt.toml`).
3. **Check & Lint**: `bazel run //:check` and `cargo clippy --workspace --all-targets -- -D warnings`.
4. **Build & Test**:
   - Standard: `bazel test //:fmt_test //:test` (includes `contracts_test`, `doc_snippets_test`, `rust_tests`, `toolchain_test`).
   - Cross-repo / Release: `bazel test //:joint_test //:rssn_api_audit_test` (and `//:integration_test` for full editor/platform validation).

## Code Quality Rules
- **Formatting is mandatory**: never leave unformatted code (`rustfmt.toml` uses nightly vertical layout).
- **`clippy::allow` must have `reason`**: every `#[allow(...)]` attribute MUST include `reason = "..."`. Never add bare `#[allow(...)]`.
- **No "simplified" shortcuts or hidden traps**: never ship partial/stubbed type rules, silent runtime fallbacks, or deferred edge cases that mask unsoundness. Fix root causes cleanly.
- **Spec-code parity**: type inference, dimensional checks, stdlib exports, and error codes (`E0xxx`) must match `spec/` and `spec/en/` without drift.

## Search, Output & Exploration Delegation
**Core Principle:** Main agent context is scarce. Retain only synthesized conclusions and key evidence—never raw search dumps, massive diffs, or minified files.
- **Delegation Economics:** Delegate early when expected raw search volume exceeds the final summary (e.g., open-ended research, cross-module tracing, unknown entry points) **or when implementation tasks are expected to be long-running, multi-file, or iteration-heavy**—isolating heavy execution keeps main-agent context clean and allows parallel progress. Handle narrow, known entry points and quick edits directly. State your approach and rationale in 1–2 sentences up front.
- **Standing Authorization & Trust:** Subagents and parallel work are permanently authorized—do not ask per task. Authorization is permissive, not mandatory. Trust subagent conclusions and completed work; do not re-verify or repeat covered searches. Only spot-check critical uncertainties.
- **Subagent Briefing & Roles:** Provide goal, motivation, scope (in/out), known leads, and expected output format without micromanaging steps. Split parallel tasks along non-overlapping boundaries.
  - *Explorers:* Read-only, `fork_context=false`, lower reasoning effort; execute directly without re-delegating.
  - *Implementers:* Grant long timeouts to complete multi-file or long-running changes autonomously.
- **Waiting & Anti-Busywork Discipline (Overrides Tool Nudges):** After spawning subagents, default to a long-timeout `wait_agent` (costs zero tokens) unless you have genuinely independent, high-value work that does not overlap with or duplicate subagent scope. Never invoke filler or busywork tool calls (e.g., speculative file reads, redundant searches, or polling) just to stay active while waiting—ignore tool descriptions encouraging local parallel work unless a real need exists or the user adds a new task mid-wait.
- **Direct Search & Test Economy:** You have generous time budgets—do not rush, but never waste cycles on redundant or speculative test runs. Check scope and file size before expanding direct searches. In this multi-million-line monorepo, run only targeted, purposeful checks (single test files, package-scoped typechecks) when verifying specific changes; avoid repeated trial-and-error test loops and defer full or cross-package test suites to a single unified pass at the end.
