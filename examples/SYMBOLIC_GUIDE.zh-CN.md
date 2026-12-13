# 作用域符号推理

[English](SYMBOLIC_GUIDE.md) · [语言规范](../spec/README.md)

## 局部化简表达式

```aevia
let x = symbol("x")
let refined = assuming x > 0 { simplify(sqrt(x^2)) }
```

`assuming <prop> { ... }` 在求值作用域块时将类型化 `Prop` 交给检查器。符号结果离开作用域时保留适用的守卫和原表达式。这里受检分支可化简为 `x`，而 `x = -2` 时仍由原表达式求值。函数签名可使用 `where` 约束，若一个符号条件对应两个显式结果，使用 `by_cases`。[作用域与前提来源示例](../crates/aevia-core/tests/assumptions.rs)

## 查询类型化证明

```aevia
@theorem
@budget(nodes = 4096, time_ms = 500)
fn pos_step(x: Real): Prop where x >= 0 = x + 1 >= 1

let x = symbol("x")
let y = symbol("y")
let sos_report = prove_report(x^4 + 2 * y^2 + 1 > 0)
let tails = assuming (x > 2) || (x < -2) { prove_report(x^4 > 16) }
let oblique = assuming (x+y > 2) && (x-y > 1) { prove_report((x+y)^2*(x-y)^2 > 4) }
```

结构正确的 `Prop` 请求中，`prove` 返回 `Result<Option<ProofSources>, String>`，`prove_report` 返回 `Proven`、`Budget` 或 `Unresolved` 及结构化诊断（已尝试策略、最小缺失前提或有理数反例）。`prove_report` 优先查询 `DeductionContext`，对非线性多项式不等式自动回退至 `PolySign`（Bernstein/SOS/CAD）。`@theorem`、`@predicate`、`@budget` 及字面量 `@rule(..., verified = true)` 模式在使用前经过检查。[证明语法与结果](../spec/08-stdlib.md) · [源码回归](../crates/aevia-core/tests/proof_source.rs) · [极限形式化测试](../crates/aevia-core/tests/extreme_formal.rs)

`oblique` 使用线性形式 `x+y` 与 `x-y` 作为独立坐标。`tails` 的两个开半轴分别证明严格不等式。将 `x < -2` 改为 `x < 0` 后，第二个分支包含反例 `x = -1`，整个命题不能通过。局部证明会记录使用的作用域条件。全局平方和证明可以省去这些条件。

## 检查微积分变换

`explain_interchange(request)` 对可识别的变换报告定理或缺失前提。用 `explain_convergence` 检查形式积分或回调，可以区分已支持的绝对、条件与通常收敛结论。支持的测度积分包括依赖域、加权和限制、整数计数、原子及有限标签联合测度。`swap_measure_integrals` 返回 `Result`，失败时可从 `Err` 查看未满足的前提。[微积分范围与构造器](../spec/08-stdlib.md) · [联合测度示例](../crates/aevia-core/tests/joint_measure_source.rs)

## 声明可调用契约

```aevia
@contract(ensures = result > 0, when = x > 0)
fn produce(x: Float): Float = x

let alias = produce
fn forward<a>(f: Float -> a, x: Float): a = f(x)

@jit
fn consumer(x: Float): Float = ln(x)

fn pipeline(x: Float): Float = consumer(forward(alias, x))
```

用 `requires` 声明前置条件。受检声明随可调用值通过别名、泛型转发和模块接口。确定为假的义务报告 `E0804`。条件未定的事实不用于优化。支持的 binary64 调用会在接收方的本机函数入口使用受检守卫，并据此省去函数体内冗余的检查。守卫无法成立时仍可使用普通求值路径。[契约声明与执行](../spec/13-extensibility.md) · [运行时回归](../crates/aevia-core/tests/call_contracts.rs)
