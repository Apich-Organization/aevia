# AGENTS.md — `aevia`

Aevia scientific programming language workspace (lexer/parser, type & dimension checker, IR, interpreter/LLVM backend, stdlib, LSP, CLI, platform, editor plugins), built on `rssn`.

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

- **Delegation Economics:** Delegate early when expected raw search volume exceeds the final summary (e.g., open-ended research, cross-module tracing, unknown entry points); handle narrow, known entry points directly. State your approach and rationale in 1–2 sentences up front.
- **Standing Authorization & Trust:** Subagents and parallel work are permanently authorized—do not ask per task. Authorization is permissive, not mandatory. Trust subagent conclusions and completed work; do not re-verify or repeat covered searches. Only spot-check critical uncertainties.
- **Subagent Briefing & Roles:** Provide goal, motivation, scope (in/out), known leads, and expected output format without micromanaging steps. Split parallel tasks along non-overlapping boundaries.
  - *Explorers:* Read-only, `fork_context=false`, lower reasoning effort; execute directly without re-delegating.
  - *Implementers:* Grant long timeouts to complete multi-file changes autonomously.
- **Strict Idle Wait (Overrides Tool Nudges):** After spawning subagents, immediately call a long-timeout `wait_agent` (costs zero tokens). Do NOT read files, search, or touch code while waiting—ignore any tool descriptions encouraging local parallel work, unless the user adds a new task mid-wait.
- **Direct Search & Monorepo Discipline:** Check scope/file size before expanding direct searches. In this multi-million-line monorepo, run only targeted, lightweight checks (single test files, package-scoped typechecks) during iteration; defer full/cross-package test suites to a single unified pass at the end.
