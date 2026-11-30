# 符号与数值工作流

Aevia 在同一个类型化程序中打通了精确计算机代数与浮点数值求解。你可以用 `Real[...]` 推导解析表达式，借助 RSSN 进行符号微分或积分，再通过 `approx` 转为数值结果或送入数值求解器。

## 带量纲的符号微分

为纯函数标注 `Real[...]` 参数时，十进制字面量会保持为精确有理数。调用 `diff(f)` 返回一个可调用的导函数，其输出量纲自动为 `OutputDim / InputDim`。

```aevia,run
fn potential(x: Real[Length]): Real[Mass * Length^2 / Time^2] =
    (2 kg / 1 s^2) * x^2 / 2

fn main(): IO Unit = do
    let force_mag = diff(potential)
    println(potential(3 m))
    println(force_mag(3 m))
    println(approx(force_mag(3 m)))
```

## 精确根与数值近似

在 `Real` 上下文中，`sqrt(2)` 或 `pi` 的有理倍数等精确表达式会保持符号形式，以便代数约简保持精确。仅在需要用于显示、比较或传入数值内核的边界处调用 `approx` 转换为 `Float`。

```aevia,run
fn kinetic_energy(m: Real[Mass], v: Real[Length/Time]): Real[Mass * Length^2 / Time^2] =
    m * v^2 / 2

test "exact kinetic energy simplifies cleanly" =
    approx(kinetic_energy(4 kg, 3 m/s)) == Ok(18.0 J)

fn main(): IO Unit = do
    let e = kinetic_energy(2 kg, sqrt(2) * 1 m/s)
    println(e)
    println(approx(e))
```

## 积分并与闭式解交叉验证

将符号微分与数值求积（`quadrature`）结合，可以在带量纲的容差内验证解析原函数与数值积分结果一致。

```aevia,run
fn integrand(t: Float[Time]): Float[Length/Time] =
    (2.0 m/s^2) * t

test "numerical integral matches analytical distance" =
    match quadrature(integrand, 0.0 s, 4.0 s) with
    | Ok(dist) -> abs(dist - 16.0 m) < 1e-9 m
    | Err(_) -> false

fn main(): IO Unit = do
    println(quadrature(integrand, 0.0 s, 4.0 s))
```

> **实践建议：** 在推导公式和恒等式时使用 `Real[...]` 保留符号形式，在进入数值求解器的边界再降为 `Float[...]`。使用 `aevia rssn --describe <op>` 可以查看任意已链接 RSSN 算子的量纲规则。

## 下一步

继续阅读[性能、JIT 与并行计算](25-performance-jit-and-parallelism.md)，学习如何加速纯数值计算核心。
