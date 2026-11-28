# Testing, doctests, and linting

Aevia integrates unit tests, negative compile-time tests (`compile_fail`), executable documentation examples (`##` doctests), and configurable lint levels directly into the toolchain.

## Unit tests and `compile_fail`

A `test "name" = <Bool expr>` declaration is checked alongside your module and executed by `aevia test`. To verify that invalid dimensional arithmetic or type mismatches are rejected by the compiler, use `compile_fail("<source>")`, which compiles the snippet in an isolated Prelude-only environment and returns `true` when at least one compile error occurs.

```aevia,run
fn momentum(mass: Float[Mass], velocity: Float[Length/Time]): Float[Mass * Length / Time] =
    mass * velocity

test "momentum computes expected quantity" =
    momentum(2.0 kg, 3.0 m/s) == 6.0 kg * m / s

test "adding length and time fails to compile" =
    compile_fail("let bad = 1.0 m + 2.0 s")

fn main(): IO Unit = do
    println(momentum(2.0 kg, 3.0 m/s))
```

## Executable `##` doctests

Documentation comments (`##`) can contain fenced `aevia` blocks. Running `aevia test --doc` compiles and runs each fenced block as its own synthetic module. Prefix a fence with `compile_fail` or `compile_fail E0401` when the example intentionally demonstrates a compiler error:

```aevia
## Computes kinetic energy from mass and speed.
##
## ```aevia
## let e = 0.5 * 2.0 kg * (3.0 m/s)^2
## ```
##
## Adding incompatible dimensions is rejected:
##
## ```aevia
## compile_fail E0401
## let bad = 1.0 m + 2.0 s
## ```
fn kinetic(mass: Float[Mass], speed: Float[Length/Time]): Float[Mass * Length^2 / Time^2] =
    0.5 * mass * speed^2
```

## Controlling lints with attributes and `aevia.toml`

Aevia's linter (`aevia lint`) supports four diagnostic levels: `@allow(...)`, `@warn(...)`, `@deny(...)`, and `@forbid(...)`. You can also pass `-A`, `-W`, `-D`, or `-F` on the CLI or configure `[lints]` in `aevia.toml`.

```aevia,run
@allow(W0201)
fn helper_with_unused_param(x: Int, _unused: Int): Int =
    x * 2

test "helper doubles first argument" =
    helper_with_unused_param(5, 99) == 10

fn main(): IO Unit = do
    println(helper_with_unused_param(21, 0))
```

> **Pitfall:** Once an outer scope sets `@forbid(CODE)`, an inner declaration cannot lower it with `@allow(CODE)` or `@warn(CODE)` — the compiler reports `E0211`.

## Next steps

Continue to [Packages and publishing](27-packages-and-publishing.md) to structure, sign, and publish reusable Aevia libraries.
