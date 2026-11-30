# Contributing to Aevia

[简体中文](CONTRIBUTING.zh-CN.md)

## Build and run a language test

Place matching `aevia/` and `rssn/` checkouts side by side. Aevia resolves RSSN by path. For Aevia v0.1.0, use RSSN v0.3.0. Use Rust 1.100 or newer, Python 3.11 or newer, and Bazelisk for the Bazel version in `.bazelversion`. From the Aevia root, build the CLI and language server, then run the same source on the AST and IR interpreters.

```console
bazel build //:toolchain
bazel run //:aevia -- --backend ast test tests/domain_complex.aev
bazel run //:aevia -- --backend ir test tests/domain_complex.aev
```

## Choose the checks for your change

| Change | Sources and tests | Relevant CI checks |
|---|---|---|
| Language semantics or diagnostics | `aevia-syntax`, `aevia-types`, `aevia-ir`, and `aevia-core` under `crates/`. Put executable language cases in `tests/*.aev`. | `bazel test //:rust_all_features_test //:contracts_test` |
| CLI or editor behavior | `crates/aevia-cli`, `crates/aevia-lsp`, `editors/`. Command tests live in `crates/aevia-cli/tests/`. | `bazel test //:rust_all_features_test //:editor_protocol_test` |
| RSSN bridge or standard library | `crates/aevia-rssn`, `crates/aevia-std`, `tools/aevia-stdlib-gen` | `bazel test //:contracts_test //:rssn_api_audit_test` |
| User documentation or examples | `spec/`, `platform/manuals/`, `examples/` | `bazel test //:doc_snippets_test //:contracts_test` |
| Registry, playground or packaging | Separate Rust workspace under `platform/` | `bazel test //:platform_test //:platform_scripts_test`. The database integration tests use PostgreSQL. |

For a language change, include a small program showing the expected value or diagnostic and run it on both interpreters. Update the English and Chinese specifications when the language contract changes. The Bazel guide includes generators and database setup. [Architecture](ARCHITECTURE.md) · [Bazel guide](BAZEL.md) · [Platform guide](platform/README.md)

Run `bazel test //:fmt_test //:clippy_test` for the language workspace and `bazel test //:platform_clippy_test` for platform Rust changes.

## Submit the change

Describe the user-visible behavior and list the commands you ran. If the change relies on an RSSN patch, link it from the pull request and identify the RSSN revision used for testing. For confidential reports, use the [security policy](SECURITY.md).

To submit a signed commit with a Developer Certificate of Origin (DCO) sign-off, review the certificate and configure your Git identity and signing key. Stage your change and run `git commit -s -S`. Lowercase `-s` adds your `Signed-off-by` trailer. Uppercase `-S` signs the commit with your configured key. Check both with `git log -1 --show-signature --format=full`. [DCO 1.1](https://developercertificate.org/) · [Git commit options](https://git-scm.com/docs/git-commit)
