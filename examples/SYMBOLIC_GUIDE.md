# Scoped symbolic reasoning

[简体中文](SYMBOLIC_GUIDE.zh-CN.md) · [Language specification](../spec/en/README.md)

## Refine an expression locally

```aevia
let x = symbol("x")
let refined = assuming x > 0 { simplify(sqrt(x^2)) }
```

`assuming <prop> { ... }` exposes a typed `Prop` to the checker during evaluation of the scoped block. A symbolic result that leaves the scope carries the applicable guard and the original expression. Here the refined branch simplifies to `x`, while the ordinary expression still provides the value at `x = -2`. Use `where` on function signatures or `by_cases` when a symbolic condition should select between two explicit results. [Scope and provenance examples](../crates/aevia-core/tests/assumptions.rs)

## Ask for a typed proof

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

For well-formed `Prop` requests `prove` returns `Result<Option<ProofSources>, String>` and `prove_report` gives `Proven`, `Budget`, or `Unresolved` with structured abductive diagnostics (attempted strategies, minimal missing premises, or rational counterexamples). `prove_report` queries `DeductionContext` and automatically falls back to `PolySign` (Bernstein/SOS/CAD) for nonlinear polynomial inequalities. `@theorem`, `@predicate`, `@budget`, and literal `@rule(..., verified = true)` schemas are checked before use. [Proof syntax and results](../spec/en/08-stdlib.md) · [Source regressions](../crates/aevia-core/tests/proof_source.rs) · [Extreme formal tests](../crates/aevia-core/tests/extreme_formal.rs)

In `oblique`, the linear forms `x+y` and `x-y` become independent coordinates. Each open ray of `tails` admits a strict sign proof. Changing `x < -2` to `x < 0` admits the counterexample `x = -1` in the second branch, so the whole request cannot succeed. Scoped proofs report the conditions they rely on. Global sums of squares can discharge the goal without those conditions.

## Inspect a calculus transformation

`explain_interchange(request)` reports the theorem or a missing prerequisite for a recognized transformation. Use `explain_convergence` on a formal integral or a callback to distinguish its supported absolute, conditional and ordinary convergence outcomes. Supported measure integrals include dependent domains, weights and restrictions, integer counting, atoms, and finite labeled joint laws. `swap_measure_integrals` has a `Result` interface. Inspect an `Err` for the failed prerequisite. [Calculus coverage and constructors](../spec/en/08-stdlib.md) · [Joint-law example](../crates/aevia-core/tests/joint_measure_source.rs)

## Declare a callable contract

```aevia
@contract(ensures = result > 0, when = x > 0)
fn produce(x: Float): Float = x

let alias = produce
fn forward<a>(f: Float -> a, x: Float): a = f(x)

@jit
fn consumer(x: Float): Float = ln(x)

fn pipeline(x: Float): Float = consumer(forward(alias, x))
```

Add `requires` for a precondition. Checked declarations follow the callable through aliases, generic forwarding and module interfaces. A definitely false obligation produces `E0804`. A fact with an undecided condition grants no optimization. On supported binary64 calls the receiving native function uses a checked entry guard before eliding redundant checks inside its body. The ordinary evaluation path remains available when the guard cannot be established. [Contract declaration and execution](../spec/en/13-extensibility.md) · [Runtime regressions](../crates/aevia-core/tests/call_contracts.rs)
