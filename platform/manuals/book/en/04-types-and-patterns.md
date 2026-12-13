# Types, variants and patterns

A record groups fields that exist together. A variant describes alternatives, each with its own payload. Use a variant when a reading can legitimately be missing or rejected. A `match` handles each case where the decision is made.

## Represent the decision in the result

This program filters a reading using the physical range of a sensor. An accepted reading carries a length. A rejection carries a reason suitable for a report.

```aevia,run
type Reading = | Accepted(Float[Length]) | Rejected(String)

fn calibrate(raw: Float[Length]): Reading =
    if raw < 0.0 m then Rejected("below the sensor range")
    else Accepted(raw + 0.02 m)

fn describe(reading: Reading): String =
    match reading with
    | Accepted(value) -> "calibrated: {value}"
    | Rejected(reason) -> "invalid: {reason}"

fn main(): IO Unit = do
    println(describe(calibrate(0.8 m)))
    println(describe(calibrate(-0.1 m)))
```

Remove one branch from `describe` and check the file. The type checker reports the missing case. Use a wildcard when all other cases really share a response. Cases with distinct scientific meaning should have separate handling.

## Handle `Option` and `Result`

`Some(value)` and `None` describe presence. `Ok(value)` and `Err(reason)` describe success or failure visible to the caller. Inspect the signature before combining library calls, especially when numerical functions return a diagnostic or a structured convergence record.

A useful initial policy is to surface a failure in a `match`. Choosing a replacement requires a scientific reason. For example, a missing humidity value should not be counted as zero humidity in an average.

## Add a regression case

Add an `OutOfRange` variant for measurements over 2 m, then update `describe` and add a `test` that exercises the boundary. Check a value just below and just above the limit. Continue with [IO, data and errors](05-io-and-data.md) for returning and reporting failures during file processing.

## Look up a reading without guessing a default

A missing sensor and a measured zero require different decisions. An ordered map returns an `Option` on lookup. Predict which reading survives for B and which map the update changes.

```aevia,run
fn main(): IO Unit = do
    let original = map_of([("B", 2), ("A", 1), ("B", 20)])
    let revised = map_insert(original, "B", 21)
    println(map_keys(original))
    println(map_get("B", original))
    println(map_get("B", revised))
    println(map_get("C", revised))
```

The keys print in order as `["A", "B"]`. For duplicate keys `map_of` keeps the last reading. The next lines show `Some(20)`, `Some(21)` and `None`. Inserting into the new version leaves the original intact. Match on the result before calculating a mean, so missing values cannot silently lower it.

## Check your understanding

Add a variant case for a missing sensor. Update a match by handling the new case explicitly, then test one value of each case. A catch-all is useful when the remaining cases have a shared policy. For a model with distinct failure decisions, give each case its own branch so a later addition has an obvious place to be handled.
