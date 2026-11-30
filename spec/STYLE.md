# Authoring and translation guide

[简体中文](STYLE.zh-CN.md)

Edit the Chinese source under `spec/` and the matching English chapter under `spec/en/`. Both editions share section numbers, API names, diagnostic codes and examples. State each rule in its defining chapter, put design rationale in chapter 12 and use section numbers for cross-references.

## Examples and generated files

The CLI checks plain `aevia` blocks and runs blocks with top-level tests. Use `aevia,run` for an executable program and a tag such as `aevia,compile_fail,E0401` for an expected diagnostic. Use `aevia,illustrative` for grammar fragments, excerpts and declarations with omissions. The standard-library generator also reads the signature tables in chapter 8. Rust integration tests read the complete modules in chapter 11.

After editing, regenerate the root Markdown and HTML editions with the Pandoc version pinned in CI and run the documentation checks.

```sh
python3 tools/bundle_spec.py
bazel test //:contracts_test //:doc_snippets_test
```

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
