# 错误处理与 `@relax_result`

科学计算流水线常遇到可预期的失败：格式错误的输入、奇异矩阵或缺失的键。Aevia 使用 `Result<T, E>` 表示可恢复的错误、使用 `Option<T>` 表示值的缺失，并要求调用方显式处理它们，而不是静默吞掉错误。

## 使用 `?` 传播错误

`?` 运算符会解包 `Ok(v)` 或 `Some(v)`，并在遇到 `Err(e)` 或 `None` 时从当前函数提前返回。保持整条流水线使用一致的错误类型，或在边界处将底层错误映射为领域错误。

```aevia,run
fn parse_positive(text: String): Result<Float[Length], String> =
    match parse_float(text) with
    | Err(_) -> Err("expected a number, got: {text}")
    | Ok(v) ->
        if v > 0.0 then Ok(v * 1.0 m)
        else Err("length must be positive")

fn compute_speed(dist_text: String, time_text: String): Result<Float[Length/Time], String> =
    let d = parse_positive(dist_text)?
    let t = match parse_float(time_text) with
        | Err(_) -> Err("invalid time")?
        | Ok(v) -> if v > 0.0 then v * 1.0 s else Err("time must be positive")?
    Ok(d / t)

test "valid inputs produce speed" =
    compute_speed("10.0", "2.0") == Ok(5.0 m/s)

test "zero time short-circuits with Err" =
    compute_speed("10.0", "0.0") == Err("time must be positive")

fn main(): IO Unit = do
    println(compute_speed("100.0", "12.5"))
    println(compute_speed("-5.0", "2.0"))
```

## 在 `Option` 与 `Result` 之间转换

当查询合法地可能没有结果时使用 `Option<T>`；当调用方需要诊断原因时，用 `match` 将其转换为 `Result<T, E>`。避免使用 `-1.0` 或 `0.0` 这类哨兵数字表示缺失测量值，因为下游的带单位算术会把它们当作真实物理量继续计算。

```aevia,run
fn find_reading(readings: Tensor<1, Float[Length]>, index: Int): Option<Float[Length]> =
    if index >= 0 && index < shape(readings)[0] then Some(readings[index])
    else None

fn require_reading(readings: Tensor<1, Float[Length]>, index: Int): Result<Float[Length], String> =
    match find_reading(readings, index) with
    | Some(v) -> Ok(v)
    | None -> Err("missing reading at index {index}")

test "in-bounds reading returns Some" =
    find_reading([1.5 m, 2.5 m], 1) == Some(2.5 m)

test "out-of-bounds reading returns Err" =
    require_reading([1.5 m, 2.5 m], 5) == Err("missing reading at index 5")

fn main(): IO Unit = do
    let samples = [1.5 m, 2.5 m, 3.5 m]
    println(require_reading(samples, 2))
    println(require_reading(samples, 9))
```

## `@relax_result` 与命令行 `--relax-result`

Aevia 提供两种不同的放宽机制，各自针对不同的场景：

| 机制 | 作用域 | 放宽内容 |
|---|---|---|
| `@relax_result` 属性 | 单个声明 | 将 `Result`/`Option` 严格检查（`W0204` 丢弃 `Result`、`W0205` 隐式解包/`?`、`W0206` 非穷尽 `Result`/`Option` 匹配）放宽为警告而非硬错误 |
| `--relax-result` 命令行标志 | 整次 `run`、`check` 或 `test` 调用 | `-A W0202` 的别名，仅静默丢弃 `IO` 动作结果产生的警告（`W0202`） |

> **常见陷阱：** 在命令行传入 `--relax-result` **不会** 关闭 `Result`/`Option` 检查。在快速原型阶段，若某个辅助函数需要临时放宽 `Result` 或 `Option` 处理，应在该声明上标注 `@relax_result`，并在发布前移除。

## 向命令行调用者报告失败

入口动作可以返回 `Result<Unit, String>`。将以下内容保存为 `reading.aev`。

```aevia,run
fn main(): IO (Result<Unit, String>) = do
    let elapsed = 2.0 s
    if elapsed > 0.0 s then pure(Ok(())) else pure(Err("invalid reading"))
```

执行 `aevia run reading.aev`，成功时没有输出。将时长改为 `0.0 s` 并再次运行，标准错误流中的诊断包含 `invalid reading`。紧接着在 POSIX shell 中执行 `echo $?`，或在 PowerShell 中查看 `$LASTEXITCODE`，结果均为 1。只打印消息无法向调用脚本传递这一失败信号。

## 下一步

继续阅读[符号与数值工作流](24-symbolic-and-numeric-workflows.md)，或回顾[先验证输入，再分配计算资源](19-validate-external-input.md)了解边界解析模式。
