# Authoring and translation guide

[简体中文](STYLE.zh-CN.md)

This guide is for people (and agents) editing the specification. It is not part of the bundled book.

## Layout

| Path | Role |
|---|---|
| `spec/NN-name.md`, `spec/appendix-*.md`, `spec/README.md` | **Chinese** source of truth |
| `spec/en/<same file name>` | **English** edition of the same chapter |
| `tools/bundle_spec.py` | Builds `Aevia-Language-Specification.{zh,en}.{md,html}` |
| `platform/crates/aevia-registry-server/src/spec.rs` | Serves both editions on `/spec` |

English chapters keep the same filename, section numbers (`§4.2` in both languages), and code blocks. Anchors derive from section numbers so cross-references work in both languages. Chapters without `spec/en/<name>` fall back to Chinese with a notice rather than being dropped.

## Machine-consumed files — change with care

Tests read these files; rewrites must preserve their structure and pass verification:

| File | Read by | Constraint |
|---|---|---|
| `08-stdlib.md` | `aevia-std/tests/spec_signatures.rs`, `aevia-stdlib-model/src/spec.rs`, `aevia-core/tests/stdlib_coverage.rs` | Signature tables in §8.1–§8.16 (`name` and `signature` columns) |
| `11-examples.md` | `aevia-std/tests/spec_programs.rs` | Complete programs in fenced `aevia` blocks (extraction count is asserted) |

After editing, verify with Bazel:

```sh
bazel test //:rust_tests \
  --test_arg=--test --test_arg=spec_signatures \
  --test_arg=--test --test_arg=spec_programs
```

Never translate identifiers, signatures, or code inside those tables; translate only prose.

## Reviewing a chapter against the implementation

1. Run every `aevia` example (`aevia check`, `aevia run`); fix the text or file a bug—never leave an example the toolchain rejects unless marked `compile_fail`.
2. Confirm every normative claim against its implementing crate (`ARCHITECTURE.md`). Move unimplemented claims to *Status* (`implemented` / `partial` / `planned`) or remove them. Diagnostic codes must exist in Appendix B.
3. Fill genuine gaps: implemented rules that are undocumented, or edge cases covered by tests.

## Condensing

Target roughly **one third shorter** without losing any rule:

- State each rule once where it belongs; link elsewhere via `§N.M`.
- Move *why* to Chapter 12; normative chapters state *what* (at most one sentence of motivation per principle).
- Prefer tables or typing rules over prose; drop redundant examples.
- Avoid "revision N added" asides or "see the audit" notes; keep status to a single line.
- Reserve RFC 2119 keywords (`MUST`, `MUST NOT`, `SHOULD`, `MAY`) for actual requirements.

## Translation rules

- Translate meaning, not sentence structure. Use direct, present-tense English; do not mirror Chinese run-on sentences.
- Keep identifiers, code, error codes, section numbers, and anchors identical to the Chinese text.
- Keep `NN —` in headings, using sentence case in English.
- Follow the glossary below and add new terms in the same commit.

## Glossary

| 中文 | English |
|---|---|
| 量纲 | dimension |
| 单位 | unit |
| 量纲代数 | dimension algebra |
| 量纲多态 | dimension polymorphism |
| 无量纲 | dimensionless |
| 基量纲 | base dimension |
| 仿射单位 / 仿射点 | affine unit / affine point |
| 精确 / 近似 | exact / approximate |
| 符号标量 | symbolic scalar |
| 相位（符号/数值） | phase (symbolic / numeric) |
| 类型类 | type class |
| 行多态 | row polymorphism |
| 代数数据类型 | algebraic data type |
| 模式匹配 | pattern matching |
| 穷尽性检查 | exhaustiveness checking |
| 尾调用 | tail call |
| 效果 | effect |
| 布局规则 | layout rule |
| 文档注释 | doc comment |
| 张量 / 秩 / 形状 | tensor / rank / shape |
| 广播 | broadcasting |
| 逐元素 | element-wise |
| 内核（rssn） | kernel |
| 算子 | operator |
| 注册表 | registry |
| 清单（Kernel Manifest） | manifest |
| 插件 | plugin |
| 动态逃逸 | dynamic escape (`Dyn`) |
| 规范性 / 资料性 | normative / informative |
| 必须 / 不得 / 应该 / 可以 | MUST / MUST NOT / SHOULD / MAY |
| 诊断 | diagnostic |
| 能力诊断 | capability diagnostic |
| 解释器 | interpreter |
| 求值（严格） | evaluation (strict) |
| 闭包 | closure |
| 记录 | record |
| 变体 | variant |
| 包 / 清单（aevia.toml） | package / manifest |
| 发布 / 撤回 | publish / yank |
