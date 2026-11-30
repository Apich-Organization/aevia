# 性能、JIT 与并行计算

当科学计算模型已经正确并通过测试后，可以借助 Core IR 优化、Cranelift JIT 编译（`@jit`）、数据并行工作池（`par_map`、`par_tabulate`）以及受控基准测试（`@bench`）加速热点计算。

## 使用 `@jit` 进行标量即时编译

为纯函数标注 `@jit` 会将其降低为 RSSN 的类型化寄存器中间表示（LIR），并通过 Cranelift 编译为原生机器码。`@jit` 适用于参数和返回值均为具体无量纲 `Float`、`Int` 或 `Bool` 的函数；副作用、带捕获的闭包、精确 `Real` 有理数和张量仍由 Core IR 求值器执行。

```aevia,run
@jit
fn logistic_step(r: Float, x: Float): Float =
    r * x * (1.0 - x)

fn iterate_logistic(r: Float, x0: Float, steps: Int): Float =
    if steps <= 0 then x0
    else iterate_logistic(r, logistic_step(r, x0), steps - 1)

test "fixed point at r = 2.0 converges to 0.5" =
    abs(iterate_logistic(2.0, 0.2, 20) - 0.5) < 1e-12

fn main(): IO Unit = do
    println(iterate_logistic(3.5, 0.4, 100))
```

这里 `iterate_logistic` 是尾递归函数：Core IR 会标记尾调用，由 `eval_ir` 以常量栈空间通过跳板执行，而 `logistic_step` 则直接运行编译后的机器码。

## 数据并行映射与制表

`par_map` 和 `par_tabulate` 会将彼此独立的计算分发到 Rayon 工作线程池（由 `--jobs` 或 `AEVIA_JOBS` 控制），并保持输入索引顺序。工作线程只重建可移植闭包，不共享线程局部 `Rc` 状态。

```aevia,run
fn grid_energy(i: Int): Float =
    let x = match to_float(i) with | Ok(v) -> v * 0.1 | Err(_) -> 0.0
    x * x + 0.5 * x

test "par_tabulate matches sequential map over indices" =
    par_tabulate(8, grid_energy) == map(grid_energy, [0, 1, 2, 3, 4, 5, 6, 7])

fn main(): IO Unit = do
    let energies = par_tabulate(8, grid_energy)
    println(energies)
    println(sum(energies))
```

## 使用 `@bench` 与 `--release` 进行基准测试

使用 `@bench` 声明可复现的微基准测试，并通过 `aevia bench` 运行：

```aevia
@bench
fn bench_sum(): Float =
    sum(par_tabulate(1000, grid_energy))
```

```console
aevia bench workloads.aev --save-baseline main
aevia --release run workloads.aev
aevia --backend ir run workloads.aev
```

- `--release` 会对已检查程序启用 Core IR 死分支消除（`BooleanFacts`）。
- `--backend auto`（默认）结合 Core IR、Cranelift JIT 与符合条件的 `wgpu` 矩阵卸载；`--backend ir` 或 `--backend ast` 可用于对照参考求值器。
- 在 x86-64 Windows 上，可通过 `bazel run //:profile -- run workloads.aev` 无提权采样子进程，并在设置 `AEVIA_PROF_FOLDED` 时导出折叠栈。

> **常见陷阱：** 在引用任何并行或 GPU 计时结果之前，务必先与 `--backend ast --jobs 1` 校验数值等价性。

## 下一步

继续阅读[测试、文档测试与代码检查](26-testing-doctests-and-linting.md)，或回顾[并行执行与性能分析](12-parallel-and-profiling.md)了解 RSSN 后端标志。
