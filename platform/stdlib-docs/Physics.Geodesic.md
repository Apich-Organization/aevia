# `Physics.Geodesic`

Source: `stdlib/Physics/Geodesic.aev`

The `Physics/Geodesic` module of §8.20.

## `type Params`

```aevia
type Params = { black_hole_mass: Float[M], initial_state: Tensor<1, Float>, proper_time_end: Float[T], initial_dt: Float[T] }
```

The parameters of the `geodesic` simulation, one field per setting.
## `type GeodesicResult`

```aevia
type GeodesicResult = { orbit: Tensor<2, Float> }
```

What the `geodesic` simulation returns.
## `fn run`

```aevia
fn run(p: Params): Result<GeodesicResult, SimError>
```

Runs the `geodesic` simulation with the given parameters and returns its result, or `Err(SimError)` if the parameters are rejected.
