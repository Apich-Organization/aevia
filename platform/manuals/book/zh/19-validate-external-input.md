# 先验证输入，再分配计算资源

实验的样本数来自文本。成功解析的整数仍可能太小而无法汇总，或太大而超过预算。在分配张量或运行求解器之前分别作出判断，让语法错误与模型策略各有明确出口。

## 先解析，再应用策略

~~~aevia,run
type SampleCount = | Count(Int) | NotAnInteger | OutsideRange

fn sample_count(text: String): SampleCount =
    match parse_int(text) with
    | Err(_) -> NotAnInteger
    | Ok(n) ->
        if n >= 2 && n <= 10000 then Count(n)
        else OutsideRange

fn report(input: String): String =
    match sample_count(input) with
    | Count(n) -> "accepted {n} samples"
    | NotAnInteger -> "enter a whole number"
    | OutsideRange -> "enter a count from 2 through 10000"

test "minimum sample count is allowed" = report("2") == "accepted 2 samples"
test "fractional text fails before range checking" = report("2.5") == "enter a whole number"
test "unbounded input cannot reach the allocation stage" =
    report("1000000000000000000000") == "enter a count from 2 through 10000"

fn main(): IO Unit = do
    println(report("24"))
    println(report("2.5"))
    println(report("0"))
~~~

保存为 `sample_count.aev`。程序接受 `24`，为 `2.5` 报语法问题，为 `0` 报范围问题。运行 `aevia test sample_count.aev`。第三个用例中的长整数可以被 Aevia 表示，因此分配前仍需检查范围。

## 接入一个外部来源

按 [IO 与数据](05-io-and-data.md)说明扩展 `main`，从参数列表取得样本数。另行决定缺少参数时如何提示。报告错误时保留输入的任务名或数据行，方便定位。网页示例使用固定文本，因此无需终端输入即可演练成功和错误路径。

只把带 `Count` 标签的值交给分配样本的代码。多个入口共享范围时，把范围检查放在同一个函数。若两类任务有不同预算，就用类型化参数传入限制，并分别测试策略。

## 检查边界

为 `10000`、`10001`、`-1` 与空字符串补上测试，先预测分支再执行。处理测量时可改用 `parse_float`，在输入边界明确选择单位，再将带量纲的参数交给模型。 [量纲和单位](03-dimensions-and-units.md)

## 在输入边界附着单位

当外部文件或表单提供以毫米为单位的原始数字时，应在同一个边界函数中将其解析为 `Float`、校验其为正数并乘以 `1.0 mm`。下游函数只接收 `Float[Length]`，从而在类型层面杜绝单位混淆或负长度。

~~~aevia,run
fn parse_positive_mm(text: String): Result<Float[Length], String> =
    match parse_float(text) with
    | Err(_) -> Err("invalid float: {text}")
    | Ok(v) ->
        if v > 0.0 then Ok(v * 1.0 mm)
        else Err("length must be positive")

test "valid millimetre string converts to Length" =
    parse_positive_mm("25.0") == Ok(25.0 mm)

test "non-positive length is rejected" =
    parse_positive_mm("0.0") == Err("length must be positive")

fn main(): IO Unit = do
    println(parse_positive_mm("12.5"))
    println(parse_positive_mm("-3.0"))
~~~

> **常见陷阱：** 不要把无量纲 `Float` 一直传到物理公式深处、仅在输出时才补写单位。一旦中间缺少量纲约束，调用方误传米而非毫米时编译器将无法察觉。
