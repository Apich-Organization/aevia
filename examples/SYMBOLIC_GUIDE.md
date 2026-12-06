# Scoped symbolic reasoning

[简体中文](SYMBOLIC_GUIDE.zh-CN.md) · [Language specification](../spec/en/README.md)

## Refine an expression locally

```aevia
let x = symbol("x")
let refined = assuming(x > 0, fn () => simplify(sqrt(x^2)))
```

`assuming` exposes a `Prop` to the checker during evaluation of the closure. A symbolic result that leaves the scope carries the applicable guard and the original expression. Here the refined branch can use `x`, and the ordinary expression still provides the value at `x = -2`. Use `by_cases` when a symbolic condition should select between two explicit results. [Scope and provenance examples](../crates/aevia-core/tests/assumptions.rs)

## Ask for a typed proof

```aevia
let report = prove_report("forall(fn (x: Real) => implies(0 <= x, 1 <= x + 1))")
```

For well-formed requests `prove_report` gives `Proven`, `Budget`, or `Unresolved`. A proven report includes the premise and theorem names used by the independent checker. In a context quotation, declare free typed parameters and use a mapping to connect them to surrounding symbolic identities. The search supports function variables, lambda terms and alternating quantifiers. Closed theorem declarations and literal `@rule(..., verified = true)` schemas are checked before use. [Proof syntax and results](../spec/en/08-stdlib.md) · [Source regressions](../crates/aevia-core/tests/proof_source.rs)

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
