# 作用域符号推理

[English](SYMBOLIC_GUIDE.md) · [语言规范](../spec/README.md)

## 局部化简表达式

```aevia
let x = symbol("x")
let refined = assuming(x > 0, fn () => simplify(sqrt(x^2)))
```

`assuming` 在求值闭包时将 `Prop` 交给检查器。符号结果离开作用域时保留适用的守卫和原表达式。这里受检分支可以使用 `x`，而 `x = -2` 时仍由原表达式求值。若一个符号条件对应两个显式结果，使用 `by_cases`。[作用域与前提来源示例](../crates/aevia-core/tests/assumptions.rs)

## 查询类型化证明

```aevia
let report = prove_report("forall(fn (x: Real) => implies(0 <= x, 1 <= x + 1))")
```

结构正确的请求返回 `Proven`、`Budget` 或 `Unresolved`。证明通过时报告独立检查器实际使用的前提和定理名。在上下文引文中声明带类型的自由参数，通过映射连接到外围符号标识。搜索支持函数变量、函数抽象和交替量词。闭定理及字面量 `@rule(..., verified = true)` 模式在使用前经过检查。[证明语法与结果](../spec/08-stdlib.md) · [源码回归](../crates/aevia-core/tests/proof_source.rs)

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
