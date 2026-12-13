# Symbolic and numeric workflows

Aevia bridges exact computer algebra and floating-point numerical solvers in one typed program. You can derive an analytical expression in `Real[...]`, differentiate or integrate it symbolically via RSSN, and then evaluate it numerically with `approx` or pass it to a numerical solver.

## Symbolic differentiation with dimensions

When you annotate a pure function with `Real[...]` parameters, decimal literals remain exact rationals. Calling `diff(f)` returns a callable derivative whose dimension is `OutputDim / InputDim`.

```aevia,run
fn potential(x: Real[Length]): Real[Mass * Length^2 / Time^2] =
    (2 kg / 1 s^2) * x^2 / 2

fn main(): IO Unit = do
    let force_mag = diff(potential)
    println(potential(3 m))
    println(force_mag(3 m))
    println(approx(force_mag(3 m)))
```

## Exact roots vs numerical approximation

Exact expressions such as `sqrt(2)` or rational multiples of `pi` stay symbolic in `Real` contexts so algebraic cancellations remain exact. Call `approx` at the point where you need a floating-point `Float` for display, comparison, or feeding a numerical kernel.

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

## Integrating and checking against closed form

Combine symbolic differentiation with numerical quadrature (`quadrature`) to verify that an analytical antiderivative and a numerical integral agree within a dimensioned tolerance.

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

> **Tip:** Keep symbolic models in `Real[...]` when deriving formulas and identities, then lower to `Float[...]` at the numerical solver boundary. Use `aevia rssn --describe <op>` to inspect any linked RSSN operator's dimension rule.

## Follow a typed graph across the kernel boundary

A graph handle preserves connectivity while two calls share the current RSSN session. Construct a path and query it before converting any values to text.

```aevia,run
import Rssn_Graph as Graph

fn main(): IO Unit =
    match Graph.graph_path(3) with
    | Err(_) -> println("could not construct the path")
    | Ok(path) ->
        match Graph.graph_shortest_path_unweighted(path, 0) with
        | Ok(rows) -> println(rows)
        | Err(_) -> println("invalid graph or start vertex")
```

The rows are `[[0, 0, -1], [1, 1, 0], [2, 2, 1]]`. Each row gives the vertex, distance in edges and predecessor. The source has no predecessor. Follow the third column from 2 back to 0. Changing the start to 3 reaches the error branch because the vertices are numbered from 0 to 2. For the distinction between an invalid request and a missing mathematical answer, see [Error handling](23-error-handling-and-relax-result.md).

## Next steps

Continue to [Performance, JIT, and parallelism](25-performance-jit-and-parallelism.md) to accelerate pure numerical kernels.
