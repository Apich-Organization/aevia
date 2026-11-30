# 测试、文档测试与代码检查

Aevia 将单元测试、编译失败断言（`compile_fail`）、可执行文档示例（`##` 文档测试）以及可配置的 lint 检查直接集成在工具链中。

## 单元测试与 `compile_fail`

`test "name" = <Bool expr>` 声明随模块一起检查，并由 `aevia test` 执行。要验证非法的量纲运算或类型不匹配会被编译器拒绝，可以使用 `compile_fail("<source>")`：它会在隔离的仅含 Prelude 的环境中编译代码片段，并在至少产生一个编译错误时返回 `true`。

```aevia,run
fn momentum(mass: Float[Mass], velocity: Float[Length/Time]): Float[Mass * Length / Time] =
    mass * velocity

test "momentum computes expected quantity" =
    momentum(2.0 kg, 3.0 m/s) == 6.0 kg * m / s

test "adding length and time fails to compile" =
    compile_fail("let bad = 1.0 m + 2.0 s")

fn main(): IO Unit = do
    println(momentum(2.0 kg, 3.0 m/s))
```

## 可执行的 `##` 文档测试

文档注释（`##`）可以包含带围栏的 `aevia` 代码块。运行 `aevia test --doc` 会把每个代码块作为独立的合成模块进行编译和运行。若示例旨在演示预期的编译错误，可在代码块第一行标注 `compile_fail` 或 `compile_fail E0401`：

```aevia
## Computes kinetic energy from mass and speed.
##
## ```aevia
## let e = 0.5 * 2.0 kg * (3.0 m/s)^2
## ```
##
## Adding incompatible dimensions is rejected:
##
## ```aevia
## compile_fail E0401
## let bad = 1.0 m + 2.0 s
## ```
fn kinetic(mass: Float[Mass], speed: Float[Length/Time]): Float[Mass * Length^2 / Time^2] =
    0.5 * mass * speed^2
```

## 使用属性与 `aevia.toml` 控制 Lint

代码检查器（`aevia lint`）支持四个诊断级别：`@allow(...)`、`@warn(...)`、`@deny(...)` 和 `@forbid(...)`。你也可以在命令行传入 `-A`、`-W`、`-D`、`-F`，或在 `aevia.toml` 的 `[lints]` 表中进行项目级配置。

```aevia,run
@allow(W0201)
fn helper_with_unused_param(x: Int, _unused: Int): Int =
    x * 2

test "helper doubles first argument" =
    helper_with_unused_param(5, 99) == 10

fn main(): IO Unit = do
    println(helper_with_unused_param(21, 0))
```

> **常见陷阱：** 一旦外层作用域设置了 `@forbid(CODE)`，内层声明就不能再通过 `@allow(CODE)` 或 `@warn(CODE)` 降低该规则级别，否则编译器会报告 `E0211`。

## 下一步

继续阅读[包管理与发布](27-packages-and-publishing.md)，学习如何组织、签名并发布可复用的 Aevia 库。
