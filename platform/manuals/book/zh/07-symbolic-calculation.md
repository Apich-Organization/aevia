# 符号计算

Aevia 能保留精确表达式，并由 RSSN 对其做变换。先求出公式再代入具体输入时可以使用这种计算。保留待变换函数的纯性，并在有助于理解运算时显式标注参数的量纲。

## 对位置模型求导

给定起始速度 v 与恒定加速度 a，位置为 v t + a t²/2。导数的量纲为速度。在两个时间点求值，观察速度变化。

```aevia,run
fn position(t: Real[Time]): Real[Length] =
    (2 m / 1 s) * t + (3 m / 1 s^2) * t^2 / 2

fn main(): IO Unit = do
    let speed = diff(position)
    println(position(4 s))
    println(speed(0 s))
    println(speed(4 s))
```

四秒时的位置恰好为 32 m。导数从零时刻的 2 m/s 变为四秒时的 14 m/s。测试零时刻的值有助于发现遗漏的系数，测试非零时刻有助于发现遗漏的幂次。

## 选择精确计算或数值计算

`diff(f)` 返回可调用的导函数。定积分接收函数和上下界。符号积分可能保留尚未求值的项，精确根也可以采用符号形式。要得到数值，使用 `approx` 并处理其结果。求根时，分析解集和从给定位置出发的数值求解是不同的操作。通过方程残差验证结果，多根问题可尝试不同初值。

对带单位的函数求导时，结果量纲为输出量纲除以输入量纲。积分则将两者相乘。在每次变换的边界跟踪量纲，让模型修改的影响可见。

## 查找 RSSN 算子并传入经过检查的函数

运行 `aevia rssn --describe num_native_par_map_slice` 查看当前链接内核的签名、量纲规则
及可用绑定。`Rssn.call_ho` 分别接收普通值列表和经过检查的回调列表。每组内部都按签名中的
顺序排列。这个示例将带量纲的向量和两个整数控制量作为普通值，回调将距离转换为时间。

```aevia,run
fn round_trip_time(distance: Float[Length]): Float[Time] =
    (distance / 1.0 m) * 2.0 s

fn round_trip_times(): Result<Tensor<1, Float[Time]>, OpError> =
    let ordinary = [to_value([1.0 m, 2.0 m, 3.0 m]), to_value(1), to_value(3)]
    match Rssn.call_ho("num_native_par_map_slice", ordinary, [to_callback(round_trip_time)]) with
    | Ok(value) -> from_value<Tensor<1, Float[Time]>>(value)
    | Err(error) -> Err(error)

test "the returned values retain order and time units" =
    round_trip_times() == Ok([2.0 s, 4.0 s, 6.0 s])

fn main(): IO Unit = do
    println(round_trip_times())
```

`from_value` 校验返回张量的秩、元素类型和量纲。回调同步执行，句柄在本次调用期间有效。
使用 `aevia rssn --audit` 查看链接内核的覆盖情况，或运行
`aevia rssn --emit --out generated --namespaces` 导出其模块。

## 作用域假设与原生 `Prop` 证明示例

使用 `assuming <Prop> { ... }` 在局部作用域内提供定义域前提，用 `where` 约束形式化定理参数，并用 `prove` / `prove_report` 核查线性或非线性多项式（`PolySign` SOS/CAD）命题：

```aevia
@theorem
@budget(nodes = 4096, time_ms = 500)
fn positive_step(x: Real): Prop where x >= 0 = x + 1 >= 1

@contract(requires = x > 0)
fn inv_pos(x: Real): Real = 1 / x

fn demo(): _ = do
    let x = symbol("x")
    let y = symbol("y")
    let simplified = assuming x > 0 { simplify(sqrt(x^2)) }
    let sos_ok = prove_report(x^4 + 2 * y^2 + 1 > 0)
    let refuted = prove_report(x^2 - 1 > 0)
    (simplified, sos_ok, refuted)
```

其中 `sos_ok` 通过 `PolySign(SOS/CAD)` 返回 `Proven`，而 `refuted` 返回 `Unresolved` 并附带精确有理数反例与结构化诊断。

## 改变实验

用表示恒定加加速度的三次项替换恒定加速度项，选取单位使位置仍为长度。先预测导数的量纲和零时刻的值，再运行修改后的程序。

## 动手检验

选一个远离奇点的点，对符号导数求值。再用原函数的中心差分近似同一导数，将步长减半后继续比较。相符说明模型在该邻域的结果一致。定义域假设和单点求值分别约束符号计算的不同环节。

## 检查证明的作用域

四次方是否大于 16？下面两个分支合起来排除了从 −2 到 2 的整个闭区间。离开假设块后，再查询一次同一命题。

```aevia,run
fn main(): IO Unit = do
    let x: Real = symbol("x")
    let bounded = assuming (x > 2) || (x < -2) { prove_report(x^4 > 16) }
    let free = prove_report(x^4 > 16)
    match (bounded, free) with
    | (Ok(a), Ok(b)) -> println((a.status, b.status))
    | _ -> println("proof request failed")
```

预期输出为 `("Proven", "Unresolved")`。第一次查询需要在两个分支上都证明命题。第二次没有对 `x` 的约束。未决报告表示查询成功但未获得证明，`Err` 表示请求本身失败。把 `x < -2` 改为 `x < 0`，尝试用 −1 解释新结果。

## 常见陷阱

- **符号表达式中的 `Real` 与 `Float`**：为符号参数标注 `Real[...]`，使十进制字面量保持精确有理数，避免在 RSSN 化简前被舍入为二进制 `Float`。
- **显式调用 `approx`**：精确根与积分会保留符号形式（如 `sqrt(2)`、`pi`）；仅在需要浮点数值的边界显式调用 `approx`。完整工作流见[符号与数值工作流](24-symbolic-and-numeric-workflows.md)。
- **作用域假设与原生 `Prop` 证明**：使用 `assuming x > 0 { ... }` 或 `where` 约束提供局部定义域前提，并通过 `prove(Prop)` / `prove_report(Prop)` 验证线性或非线性多项式（`PolySign` SOS/CAD）命题并获取结构化诊断。
