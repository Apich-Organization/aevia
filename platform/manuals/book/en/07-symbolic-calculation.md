# Symbolic calculation

Aevia can retain an exact expression and ask RSSN to transform it. That is useful when you need a formula before substituting a particular input. Keep the function you want to transform pure and write its dimensioned parameters explicitly where they clarify the operation.

## Differentiate a position model

For a constant speed (v) and acceleration (a), position is (v t + a t^2 / 2). The derivative is a speed. Evaluate it at two times to see how the speed changes.

```aevia,run
fn position(t: Real[Time]): Real[Length] =
    (2 m / 1 s) * t + (3 m / 1 s^2) * t^2 / 2

fn main(): IO Unit = do
    let speed = diff(position)
    println(position(4 s))
    println(speed(0 s))
    println(speed(4 s))
```

The exact position at four seconds is 32 m. The derivative runs from 2 m/s at zero to 14 m/s at four seconds. Test the result at zero to catch a missing coefficient and at a nonzero input to catch a missing power.

## Select exact or numerical operations

`diff(f)` returns a callable derivative. A definite integral uses a function and bounds. A symbolic integral can retain an unresolved term, and exact roots may have a symbolic representation. Use `approx` to evaluate an exact expression numerically and handle its result. For root finding, distinguish the analytic solution set from a numerical solve that starts near one location. Use the equation residual and consider other starting values when roots may be multiple.

When differentiating with units, the result has the output dimension divided by the input dimension. Integration multiplies the dimensions. Track dimensions at the boundary of each transformation so that a change to the model stays visible.

## Find an RSSN operator and call it with a checked function

Run `aevia rssn --describe num_native_par_map_slice` to see the linked signature,
dimension rule and available bindings. `Rssn.call_ho` receives ordinary values and
checked callbacks in separate lists. Keep each list in its order within the
signature. This example supplies the measured vector and the two integer
controls as ordinary values. The callback transforms a distance into a time.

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

`from_value` checks the returned tensor's rank, element type and dimension.
The callback runs synchronously and its handle belongs to this call. Use
`aevia rssn --audit` to explore the coverage of the linked build, or emit its
modules with `aevia rssn --emit --out generated --namespaces`.

## Scoped assumptions and native `Prop` proofs

Use `assuming <Prop> { ... }` to supply local domain premises during symbolic simplification, `where` to constrain formal theorem parameters, and `prove` / `prove_report` to verify linear or nonlinear polynomial (`PolySign` SOS/CAD) obligations:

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

In `sos_ok`, `prove_report` returns `Proven` via `PolySign(SOS/CAD)`. In `refuted`, it returns `Unresolved` together with a structured abductive diagnostic and rational counterexample.

## Change the experiment

Replace the constant acceleration term with a cubic term representing a constant jerk. Choose its units to make position a length again. Predict the derivative's dimensions and its value at 0 s before running the modified example.

## Check your understanding

Choose a point away from singularities and evaluate the symbolic derivative there. Approximate the same derivative with a centered difference using the original function. Halve the step and compare again. Agreement checks your model in that neighborhood. Domain assumptions and a successful evaluation at one point have distinct roles in the symbolic calculation.

## Inspect the scope of a proof

Is the fourth power greater than 16? The two branches below exclude the entire closed interval from −2 to 2. Compare the same claim after leaving the block.

```aevia,run
fn main(): IO Unit = do
    let x: Real = symbol("x")
    let bounded = assuming (x > 2) || (x < -2) { prove_report(x^4 > 16) }
    let free = prove_report(x^4 > 16)
    match (bounded, free) with
    | (Ok(a), Ok(b)) -> println((a.status, b.status))
    | _ -> println("proof request failed")
```

Expect `("Proven", "Unresolved")`. The first query needs a proof on both branches. The second has no bound on `x`. An unresolved report is a successful query without a proof. An `Err` means the request itself failed. Try replacing `x < -2` with `x < 0` and use −1 to explain the new result.

## Common pitfalls

- **`Real` vs `Float` in symbolic expressions**: Annotate symbolic parameters with `Real[...]` so decimal literals remain exact rationals instead of rounding to binary `Float` before RSSN simplifies them.
- **Explicit `approx`**: Exact roots and integrals can remain symbolic (`sqrt(2)`, `pi`); call `approx` only at the numerical boundary where you need a `Float`. See [Symbolic and numeric workflows](24-symbolic-and-numeric-workflows.md) for end-to-end patterns.
- **Scoped assumptions & native `Prop` proofs**: Use `assuming x > 0 { ... }` or `where` constraints to supply domain premises locally, and `prove(Prop)` / `prove_report(Prop)` to verify linear or nonlinear polynomial (`PolySign` SOS/CAD) obligations with structured diagnostics.
