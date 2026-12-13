# Getting started with Aevia

Aevia checks physical dimensions as part of the program's type. In this book you will start with a quantity, write a model whose types express the equations, check it against known cases, and package it for reuse. The [language specification](/spec?lang=en) defines the rules and the [standard library](/stdlib?lang=en) describes the callable functions.

**Start in a browser.** Open the [playground](/playground?lang=en) and paste the complete program below. No package or input file is needed. If execution is unavailable on this installation, follow the local steps. Both routes use the same source.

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

## Check the model with a test

Replace the entire file with this version. The function specifies what the model consumes and produces. The test checks a prediction without copying a rounded decimal result.

```aevia,run
fn fall_time(height: Float[Length]): Float[Time] =
    sqrt(2.0 * height / (9.80665 m/s^2))

test "quadrupling the height doubles the time" =
    abs(fall_time(80.0 m) - 2.0 * fall_time(20.0 m)) < 1e-10 s

fn main(): IO Unit = println(fall_time(20.0 m))
```

From the directory containing `fall.aev`, run these commands in order.

```sh
aevia check fall.aev
aevia run fall.aev
aevia test fall.aev
```

The check validates the types without computing a fall. The run prints about `2.01962 s`. The test reports one pass. Its tolerance has units of seconds because both sides of `<` are times. Change the factor `2.0` in the test to `3.0` to see a well-typed prediction fail. Restore it before continuing.

## Read a dimension error

1. In the call inside `main`, change `20.0 m` to `80.0 m`. The program still checks. Predict the new fall time, then run it. Quadrupling the height doubles the time to about 4.04 s.
2. Change `80.0 m` to `80.0 s` and check again. Diagnostic `E0401` points to the argument. The function expects length (`L`) and received time (`T`). Restore the unit to run the model again.

The browser runs a single file with a time limit. Use the CLI for projects with multiple modules, input files, or longer computations. The downloadable edition includes the same examples for offline study.

Continue with [Values and functions](02-values-and-functions.md). For `Result` and `Option` diagnostics, see [Error handling](23-error-handling-and-relax-result.md).
