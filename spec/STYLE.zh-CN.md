# 编写与翻译指南

[English](STYLE.md)

在 `spec/` 编辑中文原文，在 `spec/en/` 编辑同名的英文章节。两种版本共用节号、API 名称、诊断代码和示例。将规则放在定义它的章节，设计动机放在第 12 章，其他位置通过节号引用。

## 示例与生成文件

普通 `aevia` 代码块由 CLI 检查。带有顶层 `test` 的块会运行测试。用 `aevia,run` 执行完整程序，用 `aevia,compile_fail,E0401` 等标记验证预期诊断。`aevia,illustrative` 适用于文法片段、节选和带省略号的声明。第 8 章的签名表还供标准库生成器读取，第 11 章的完整模块供 Rust 集成测试读取。

修改章节后，用 CI 固定的 Pandoc 版本重新生成仓库根目录的中英文 Markdown 和 HTML，然后运行文档检查。

```sh
python3 tools/bundle_spec.py
bazel test //:contracts_test //:doc_snippets_test
```

## 术语表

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
