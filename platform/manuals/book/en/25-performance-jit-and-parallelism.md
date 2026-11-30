# Performance, JIT, and parallelism

Once a scientific model is correct and tested, you can speed up hot loops using Core IR optimizations, Cranelift JIT compilation (`@jit`), data-parallel workers (`par_map`, `par_tabulate`), and controlled benchmarking (`@bench`).

## Scalar JIT with `@jit`

Annotating a pure function with `@jit` lowers it to RSSN's typed register IR (LIR) and compiles it to native machine code via Cranelift. `@jit` applies to functions with concrete dimensionless `Float`, `Int`, or `Bool` parameters and return type. Effects, closures with captures, exact `Real` rationals, and tensors stay in the Core IR evaluator.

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

Notice that `iterate_logistic` is tail-recursive: Core IR marks tail calls so `eval_ir` trampolines them in constant stack space, while `logistic_step` runs as compiled machine code.

## Data-parallel maps and tabulations

`par_map` and `par_tabulate` distribute independent work across the Rayon worker pool (`--jobs` or `AEVIA_JOBS`) while preserving input index order. Workers reconstruct portable closures without sharing thread-local `Rc` state.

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

## Benchmarking with `@bench` and `--release`

Declare reproducible microbenchmarks with `@bench` and run them via `aevia bench`:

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

- `--release` enables Core IR dead-branch elimination (`BooleanFacts`) on the checked program.
- `--backend auto` (default) uses Core IR + Cranelift JIT and eligible `wgpu` matrix offload; `--backend ir` or `--backend ast` selects the reference evaluators for differential verification.
- On x86-64 Windows, `bazel run //:profile -- run workloads.aev` samples the child process via `aevia-prof` without elevation and writes folded stacks when `AEVIA_PROF_FOLDED` is set.

> **Pitfall:** Always verify numerical equivalence against `--backend ast --jobs 1` before quoting parallel or GPU timings.

## Next steps

Continue to [Testing, doctests, and linting](26-testing-doctests-and-linting.md), or revisit [Parallel execution and profiling](12-parallel-and-profiling.md) for RSSN backend flags.
