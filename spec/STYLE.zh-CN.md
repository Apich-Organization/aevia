# 编写与翻译指南

[English](STYLE.md)

本指南面向编辑语言规范的贡献者与代理，不包含在打包教程中。

## 目录结构

| 路径 | 用途 |
|---|---|
| `spec/NN-name.md`、`spec/appendix-*.md`、`spec/README.md` | **中文**原文（权威来源） |
| `spec/en/<同名文件>` | 对应章节的**英文**版本 |
| `tools/bundle_spec.py` | 构建 `Aevia-Language-Specification.{zh,en}.{md,html}` |
| `platform/crates/aevia-registry-server/src/spec.rs` | 在 `/spec` 路由提供双语版本 |

英文版章节保留相同文件名、节号（双语均使用 `§4.2`）和代码块。锚点由节号派生，因此跨章节引用在两种语言中均可通用。若某章节缺少 `spec/en/<name>`，系统会显示中文版并附带提示，而不会静默丢弃。

## 机器读取文件——修改须谨慎

测试会直接解析以下文件，改写时必须保持结构并通过验证：

| 文件 | 读取方 | 约束 |
|---|---|---|
| `08-stdlib.md` | `aevia-std/tests/spec_signatures.rs`、`aevia-stdlib-model/src/spec.rs`、`aevia-core/tests/stdlib_coverage.rs` | §8.1–§8.16 中的签名表（`name` 与 `signature` 列） |
| `11-examples.md` | `aevia-std/tests/spec_programs.rs` | `aevia` 代码块中的完整程序（会断言提取数量） |

编辑后使用 Bazel 验证：

```sh
bazel test //:rust_tests \
  --test_arg=--test --test_arg=spec_signatures \
  --test_arg=--test --test_arg=spec_programs
```

切勿翻译表格中的标识符、签名或代码，仅翻译说明性文字。

## 对照实现审查章节

1. 运行所有 `aevia` 示例（`aevia check`、`aevia run`）；修复文本或提交缺陷，除非标记为 `compile_fail`，否则不得保留工具链拒绝的示例。
2. 对照实现 crate（见 `ARCHITECTURE.zh-CN.md`）核实每条规范性声明；未完全实现的声明应移至 *Status*（简注 `implemented` / `partial` / `planned`）或移除。诊断代码必须存在于附录 B 中。
3. 补全遗漏：补充已实现但未写入规范的规则，或测试已覆盖的边界情况。

## 精简原则

目标是在不丢失任何规则的前提下精简约**三分之一**篇幅：

- 每条规则仅在归属章节陈述一次，其余位置使用 `§N.M` 链接。
- 将*原因说明*移至第 12 章；规范性章节仅陈述*规则本身*（每条原则最多一句动机说明）。
- 优先使用表格或类型规则替代长段文字；删除重复示例。
- 不使用“修订 N 新增”或“参见审计”等旁白；状态说明保持单行。
- 仅在表达实际规范要求时使用 RFC 2119 关键词（必须 / 不得 / 应该 / 可以）。

## 翻译规则

- 意译优先于逐句直译。英文使用直接、现在时的表达，避免照搬中文长句。
- 标识符、代码、错误码、节号和锚点必须与中文原文完全一致。
- 标题保留 `NN —` 前缀，英文标题采用句首字母大写（sentence case）。
- 严格遵循下方术语表；新增术语须在同一提交中补充到表内。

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
