# Getting started with Aevia

Aevia checks physical dimensions as part of the program's type. In this book you will start with a quantity, write a model whose types express the equations, check it against known cases, and package it for reuse. The [language specification](/spec?lang=en) defines the rules and the [standard library](/stdlib?lang=en) describes the callable functions.

## Use the toolchain

Install the Aevia toolchain from the registry's [installation page](/cli?lang=en). Put its binaries on your PATH and run `aevia --version`. The CLI and the optional registry client are separate executables. Running a local example requires only `aevia`. Package downloads and publishing also use `aevia-pkg`.

Start the REPL with `aevia`. Enter `2 m + 30 cm`, then `:type 2 m + 30 cm`. The type describes length. Enter `2 m + 30 s` and read the expected and actual dimensions in the diagnostic. Use `:help` to see the commands and `:quit` to end the session.

## Write and run a file

Save this program as `fall.aev`, or select **Run** in the interactive edition.

```aevia,run
fn main(): IO Unit = do
    let height: Float[Length] = 20.0 m
    let gravity: Float[Length/Time^2] = 9.80665 m/s^2
    let elapsed = sqrt(2.0 * height / gravity)
    println(elapsed)
```

Run `aevia check fall.aev`, then `aevia run fall.aev`. The intermediate value `2h/g` has the dimension of time squared, so its square root is a time. Falling 20 m takes about 2.02 s under the model’s constant gravity.

## Try two changes

1. Change `20.0 m` to `80.0 m`. The program still checks. Predict the new fall time, then run it. Quadrupling the height doubles the time to about 4.04 s.
2. Change `80.0 m` to `80.0 s` and check again. The checker points to the mismatch between the declared length and the time you supplied. Restore the unit to run the model again.

The browser runs a single file with a time limit. Use the CLI for projects with multiple modules, input files, or longer computations. The downloadable edition includes the same examples for offline study.

Continue with [Values and functions](02-values-and-functions.md). For `Result` and `Option` diagnostics, see [Error handling](23-error-handling-and-relax-result.md).
