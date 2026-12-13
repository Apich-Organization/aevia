# Error handling and `@relax_result`

Scientific pipelines fail in predictable ways: malformed inputs, singular matrices, or missing keys. Aevia models recoverable failure with `Result<T, E>` and absence with `Option<T>`, and enforces that callers handle them rather than silently discarding an error.

## Propagate errors with `?`

The `?` operator unwraps `Ok(v)` or `Some(v)` and returns `Err(e)` or `None` early from the enclosing function. Keep the error type consistent across a pipeline, or map domain-specific errors at the boundary.

```aevia,run
fn parse_positive(text: String): Result<Float[Length], String> =
    match parse_float(text) with
    | Err(_) -> Err("expected a number, got: {text}")
    | Ok(v) ->
        if v > 0.0 then Ok(v * 1.0 m)
        else Err("length must be positive")

fn compute_speed(dist_text: String, time_text: String): Result<Float[Length/Time], String> =
    let d = parse_positive(dist_text)?
    let t = match parse_float(time_text) with
        | Err(_) -> Err("invalid time")?
        | Ok(v) -> if v > 0.0 then v * 1.0 s else Err("time must be positive")?
    Ok(d / t)

test "valid inputs produce speed" =
    compute_speed("10.0", "2.0") == Ok(5.0 m/s)

test "zero time short-circuits with Err" =
    compute_speed("10.0", "0.0") == Err("time must be positive")

fn main(): IO Unit = do
    println(compute_speed("100.0", "12.5"))
    println(compute_speed("-5.0", "2.0"))
```

## Convert between `Option` and `Result`

Use `Option<T>` when a lookup can legitimately have no value, and convert it to `Result<T, E>` with `match` when the caller needs a diagnostic reason. Avoid inventing sentinel numbers such as `-1.0` or `0.0` to represent missing measurements, because downstream unit arithmetic will silently treat them as real quantities.

```aevia,run
fn find_reading(readings: Tensor<1, Float[Length]>, index: Int): Option<Float[Length]> =
    if index >= 0 && index < shape(readings)[0] then Some(readings[index])
    else None

fn require_reading(readings: Tensor<1, Float[Length]>, index: Int): Result<Float[Length], String> =
    match find_reading(readings, index) with
    | Some(v) -> Ok(v)
    | None -> Err("missing reading at index {index}")

test "in-bounds reading returns Some" =
    find_reading([1.5 m, 2.5 m], 1) == Some(2.5 m)

test "out-of-bounds reading returns Err" =
    require_reading([1.5 m, 2.5 m], 5) == Err("missing reading at index 5")

fn main(): IO Unit = do
    let samples = [1.5 m, 2.5 m, 3.5 m]
    println(require_reading(samples, 2))
    println(require_reading(samples, 9))
```

## `@relax_result` vs CLI `--relax-result`

Aevia provides two distinct relaxation mechanisms that solve different problems:

| Mechanism | Scope | What it relaxes |
|---|---|---|
| `@relax_result` attribute | Single declaration | Relaxes `Result`/`Option` strictness (`W0204` discarded `Result`, `W0205` implicit unwrap/`?`, `W0206` non-exhaustive `Result`/`Option` match) into warnings instead of hard errors |
| `--relax-result` CLI flag | Whole `run`, `check`, or `test` invocation | Alias for `-A W0202`; silences only discarded `IO` action result warnings (`W0202`) |

> **Pitfall:** Passing `--relax-result` on the command line does **not** disable `Result`/`Option` checking. When prototyping a quick script where a `Result` or `Option` is intentionally handled loosely on one helper, annotate that specific declaration with `@relax_result` and remove it before publishing.

## Return a failure to the shell

An entry action can return `Result<Unit, String>`. Save the following file as `reading.aev`.

```aevia,run
fn main(): IO (Result<Unit, String>) = do
    let elapsed = 2.0 s
    if elapsed > 0.0 s then pure(Ok(())) else pure(Err("invalid reading"))
```

Run `aevia run reading.aev`. Success is silent. Change the duration to `0.0 s` and run again. The diagnostic includes `invalid reading` on standard error. Immediately inspect `echo $?` in a POSIX shell or `$LASTEXITCODE` in PowerShell. Both report 1. Printing a message alone would leave the calling script without this failure signal.

## Next steps

Continue to [Symbolic and numeric workflows](24-symbolic-and-numeric-workflows.md), or review [Validate external input](19-validate-external-input.md) for boundary parsing patterns.
