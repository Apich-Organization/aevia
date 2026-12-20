# Aevia

[简体中文](README.zh-CN.md) · [Try the Playground](https://aevia.apich.org/playground?lang=en) · [The Aevia Book](https://aevia.apich.org/book?lang=en)

[![Discord Server](https://img.shields.io/discord/1459399539403522074.svg?label=Discord&logo=discord&color=blue)](https://discord.gg/D5e2czMTT9)
[![Zulip Chat](https://img.shields.io/badge/chat-on%20Zulip-5e7ce2?logo=zulip&logoColor=white)](https://apich.zulipchat.com/)
[![License](https://img.shields.io/crates/l/aevia)](https://opensource.org/license/apache-2.0)
[![Scc Count Badge Code](https://sloc.xyz/github/Apich-Organization/aevia/?category=code)](https://github.com/Apich-Organization/aevia/)
[![DOI](https://zenodo.org/badge/DOI/10.6084/m9.figshare.35156686.svg)](https://doi.org/10.6084/m9.figshare.35156686)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/17322/badge)](https://www.bestpractices.dev/projects/17322)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Apich-Organization/aevia/badge)](https://securityscorecards.dev/viewer/?uri=github.com/Apich-Organization/aevia)
[![CodeScene Average Code Health](https://codescene.io/projects/88793/status-badges/average-code-health)](https://codescene.io/projects/88793)
[![CodeFactor](https://www.codefactor.io/repository/github/apich-organization/aevia/badge)](https://www.codefactor.io/repository/github/apich-organization/aevia)

Aevia is a functional language for scientific computing. Differentiating a potential energy with respect to displacement gives a gradient in newtons. Its negative is the restoring force. Aevia tracks those dimensions through symbolic differentiation, numerical solvers and tensor operations. The [RSSN kernel](https://github.com/Apich-Organization/rssn) supplies the algebra and numerical algorithms.

```aevia,test
fn energy(x: Real[Length]): Real[Energy] = (2 N/m) * x^2 / 2

test "restoring force at three metres" =
    let gradient = diff(energy)
    approx(-gradient(3 m)) == Ok(-6.0 N)
```

The [adaptive quadrature example](examples/native_adaptive_quadrature.aev) shows how to integrate across a jump, pass a vector to a sparse grid integrand, and recover the physical units of the answer.

## Reason about a formula in scope

Use `assuming` to refine a symbolic expression. `prove_report` lists the premises and proof methods that establish a goal. In the example below, `x^2 > y` makes the first factor positive. The second is $(y-1)^2+1$, so it is always positive. With `x^2 >= y`, the product could be zero.

Polynomial reports can cite Bernstein, TPK+SOS, SOS or CAD. Unresolved goals include diagnostics. Use `explain_interchange` and `swap_measure_integrals` to check and execute certified calculus transformations. Callable contracts carry verified conditions across aliases and generic calls.

```aevia,test
let x: Real = symbol("x")
let y: Real = symbol("y")
fn refined_sqrt(t: Real): Real = assuming t > 0 { simplify(sqrt(t^2)) }

test "automated SOS proving and scoped simplification" =
    let sos = match prove_report(x^4 + 2 * y^2 + 1 > 0) with
        | Ok(r) -> r.status == "Proven"
        | Err(_) -> false
    sos && approx(refined_sqrt(3)) == Ok(3.0)

test "a strict nonlinear bound preserves positivity" =
    let p = (x^2 - y)*(y^2 - 2*y + 2)
    match assuming x^2 > y { prove_report(p > 0) } with
    | Ok(r) -> r.status == "Proven"
    | Err(_) -> false
```

```console
aevia test examples/automated_proving_and_interchange.aev
aevia run examples/automated_proving_and_interchange.aev
```

[Automated proving & interchange example](examples/automated_proving_and_interchange.aev) · [Symbolic reasoning guide](examples/SYMBOLIC_GUIDE.md)

## Recover a matrix jump from 18 samples

The [Riemann–Hilbert example](examples/riemann_hilbert_jump.aev) specifies a triangular matrix jump on the segment [−1, 1]. RSSN samples it at 16 Gauss–Legendre nodes and both endpoints. The program reuses the resulting solution at four complex points and compares its upper-right entry with an independently evaluated Cauchy integral.

| Probe | Numerical result | Analytic check |
|---|---:|---|
| Upper-right entry at `z = i` | 0.18169011381620936 | Absolute error 5.56 × 10⁻¹⁷ from ½ − 1/π |
| Upper minus lower entry at `z = ±10⁻⁸ i` | 0.9999999872676045 | The boundary jump at the midpoint is 1 |

```console
aevia test examples/riemann_hilbert_jump.aev
aevia run examples/riemann_hilbert_jump.aev
```

![Eighteen samples of the prescribed matrix jump and two branches of the solution on the imaginary axis](examples/figures/riemann-hilbert-jump.png)

The left panel shows the 18 samples of the jump. The right compares 48 evaluations of the same solution with the analytic curve. The largest absolute discrepancy on those 48 points was $3.89 \times 10^{-16}$.

## Round a floating-point sum once

Aevia accumulates each represented binary64 value as an integer multiple of $2^{-1074}$. It cancels the positive and negative totals before rounding once to nearest, with ties to even. Whole-tensor and axis reductions use the same accumulator for contiguous buffers, strided views and boxed floats. Parallel partial sums can be merged in any order.

```aevia,test
let samples = [1.7e308 m, 1.7e308 m, -1.7e308 m]

test "the measured sum survives overflow in an intermediate order" =
    sum(samples) == samples[0] && sum(reverse(samples)) == samples[0]
```

The exact integer total remains representable after the two large positive terms cancel against the negative term. The result retains its length dimension. [Superaccumulator background](https://arxiv.org/abs/1505.05571)

## From a physical model to a measurement

Release a critically damped spring from rest. Where is it after one second, and do eight synthetic sensor readings agree with the model? In the [complete program](examples/sim_io_visualization.aev), the state carries position in metres and velocity in metres per second. The adaptive Runge–Kutta solver accepts a separate absolute tolerance for each.

Run these commands from the source checkout or the extracted release archive. The last command writes the exports in the current directory.

```console
aevia check examples/sim_io_visualization.aev
aevia test examples/sim_io_visualization.aev
aevia run examples/sim_io_visualization.aev
```

![Numerical displacement and eight synthetic readings over 3.5 seconds, with residuals in millimetres](examples/figures/damped-spring.png)

Starting at 1 m, the predicted position at 1 s is **0.735759 m**. The test compares all eight predictions against the closed-form solution within 1 µm, then checks the sensor residuals against a 15 mm tolerance. The CSV and NumPy exports contain the same eight rows. The program also writes an SVG overlay, an HTML residual plot and an animated GIF.

## Find a loop in a point cloud

The [point-cloud workflow](examples/point_cloud_persistence.aev) reads eight simulated survey points from CSV, assigns millimetre units, and computes Vietoris–Rips persistent homology. The longest loop lives from **0.771 m to 1.848 m**. At a connection distance of **1.2 m**, adding one observation at the centre fills the loop. Tests use an independent regular-octagon calculation to check the two endpoints and the effect of the centre point.

```console
aevia test examples/point_cloud_persistence.aev
aevia run examples/point_cloud_persistence.aev
```

![Surveyed points and their 1.2 m connections, with and without a centre observation, above their persistence intervals](examples/figures/point-cloud-persistence.png)

| Explore | What to try |
|---|---|
| [Exact arithmetic](examples/multiprecision_interval.aev) | Enclose √2 between two dyadics rounded in opposite directions. |
| [Natural units](examples/natural.aev) | Compute a Compton wavelength with ℏ = c = 1 and convert the result back to SI. |
| [Sparse systems](examples/sparse.aev) | Assemble a heat-conduction stencil and compare conjugate-gradient and sparse LU solutions. |
| [All examples](examples/README.md) | Explore signal processing, symbolic algebra, multiprecision and ODE, PDE and SDE solvers. |
| [Automated proving & interchange](examples/automated_proving_and_interchange.aev) | Prove nonlinear polynomial inequalities via SOS, refine under `assuming`, and swap certified measure integrals. |

## Install and run

The installers select the latest stable release by default. You can run the following command to install it on your system.

```console
curl -fsSL https://aevia.apich.org/install.sh | sh
```

```powershell
& ([scriptblock]::Create((irm 'https://aevia.apich.org/install.ps1')))
```

Both installers verify the archive checksum. With an authenticated GitHub CLI that supports `gh release verify-asset`, they also verify the release attestation. The archive contains `aevia`, `aevia-lsp`, `aevia-pkg`, examples and the specification. [Manual installation and nightly builds](https://aevia.apich.org/cli)

Run `aevia` for the REPL. Try `2 m + 30 cm`, then `:type 2 m + 30 cm`. To start a package, run `aevia init model`, change to the new directory and use `aevia run` or `aevia test`. [Package guide](platform/manuals/book/en/10-modules-and-packages.md)

## Build from source

Use Rust 1.100 or later and place the matching RSSN checkout beside Aevia. For the stable v0.1.0 toolchain, use RSSN v0.3.0. The default native toolchain includes Cranelift, wgpu and NumPy I/O. Run `aevia devices` to inspect the available backends and use `--jobs` to limit parallel workers.

```console
bazel build //:toolchain //:platform_cli
bazel test //:rust_all_features_test
```

The [Bazel guide](BAZEL.md) covers joint testing with RSSN, generated sources and distributions. The [platform guide](platform/README.md) covers signing and publishing packages, browser-based evaluation and deployment.

[Standard library](platform/stdlib-docs/stdlib.md) · [Specification](spec/en/README.md) · [Editors](editors/README.md) · [Architecture](ARCHITECTURE.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Apache License 2.0](LICENSE)
