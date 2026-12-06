# Aevia examples

[简体中文](README.zh-CN.md)

Run a complete program with `aevia run examples/FILE.aev`. Use `aevia test examples/FILE.aev` for an example that contains assertions. The commands assume you are at the repository root.

## Quick start

| Start with | Learn |
|---|---|
| [Kinematics](kinematics.aev) and [units](units.aev) | Exact and approximate quantities, unit conversion and affine temperatures |
| [Tensors](tensors.aev) and [sparse tensors](sparse.aev) | Matrix products, reductions, storage formats |
| [Matrix operations](matrix_operations.aev) | Dense constructors (`fill`, `linspace`, `eye`, `diag`), `trace`, `tril`/`triu`, and `set` |
| [Calculus](calculus.aev) and [symbolic expressions](symbolic.aev) | Differentiation, integration, limits and equations |
| [Automated proving & interchange](automated_proving_and_interchange.aev) | `@theorem` lemmas, `PolySign` SOS `prove_report`, scoped `assuming`, and certified `swap_measure_integrals` |
| [Modules](modules/main.aev) ([Geometry.Shapes](modules/Geometry/Shapes.aev)) | Imports across a multi-file project |
| [Natural units](natural.aev) and [RSSN operators](rssn.aev) | Natural-unit dimension checks and the typed kernel interface |
| [Parallel computation](parallel.aev) | Ordered mapping, reductions and worker tasks |
| [Plotting sensor measurements](plot_series.aev) | Shared axes, error bars, histograms and SVG, HTML and animated GIF export |
| [Simulation I/O and visualization](sim_io_visualization.aev) | Solve a critically damped spring, validate every sample against its closed form, and export the same data to CSV, NumPy and plots |
| [Point-cloud persistence](point_cloud_persistence.aev) | Read a coordinate survey from CSV, recover the scale of its loop and test the effect of an added central sample |
| [Numerical guide](NUMERICAL_GUIDE.md) | Detailed RSSN examples, adaptive solvers, stochastic trajectories and measured models |

## Units, measurements, and calibration

| Example | What it demonstrates |
|---|---|
| [Sensor calibration](sensor_calibration.aev) and [relaxation fitting](relaxation_fit.aev) | Dimensioned residuals, quality thresholds and fitting a model |
| [Polynomial calibration](polynomial_calibration.aev) | Fit a measured trajectory, compose it with a clock calibration, and evaluate a batch of coordinates |
| [Measured vector updates](measured_vector_updates.aev) | Use a velocity and elapsed times to update positions in one vector call |
| [Measured mesh](measured_mesh.aev) | Triangulate measured coordinates, compute areas and volumes, and extract tetrahedron boundary faces |
| [Measured state-space simulation](measured_state_space.aev) | Discretise a measured model and simulate its continuous and discrete responses |
| [Dimensioned numerics](dimensioned_numerics.aev) | PCHIP, normalized polynomial fitting, OLS with velocity coefficients, Schur/matrix square roots, physical reverse AD, Romberg and scaled L-BFGS |
| [Physical functions](physical_functions.aev) | Generated SI physics contracts, sampled functional inner products/norms/projection and copied-input percentile |
| [Option numerics](option_numerics.aev) | Native typed Option bandwidths, statistical result fields and geometric intersections with units |

## Signal processing and control

| Example | What it demonstrates |
|---|---|
| [Frequency analysis](frequency_analysis.aev) | Centered frequencies and reconstructing an odd-length, dimensioned signal from its half spectrum |
| [Kalman tracking](kalman_tracking.aev) | Filter and smooth measured observations, reconstruct a differenced signal, and compute rolling statistics |
| [Zero-phase filtering](zero_phase_filter.aev) | Smooth a measured pressure pulse while preserving sample positions and units |
| [Tridiagonal spring chain](tridiagonal_spring_chain.aev) | Solve a measured system using only its diagonals |

## Exact arithmetic, algebra, and number theory

| Example | What it demonstrates |
|---|---|
| [Exact dyadic arithmetic](dyadic_real.aev) | Compare and compute with explicitly rounded binary multiprecision values |
| [Multiprecision interval](multiprecision_interval.aev) | Enclose $\sqrt{2}$ using dyadics rounded in opposite directions |
| [Exact modular vectors](exact_modular_vectors.aev) | Use full-width residues, modular dot products, batch inverses and wide modular powers |
| [Exact congruences](exact_congruences.aev) | Exact modular congruences and number-theoretic reductions |
| [Wide congruences](wide_congruences.aev) | Solve a generalized CRT system whose period exceeds 128 bits |
| [Modular polynomial products](modular_polynomials.aev) | Convolve polynomial coefficients and inspect exact generators and Bézout coefficients |
| [Exact matrix normal form](exact_matrix_normal_form.aev) | Normalize measured coefficients and recover the two Smith transforms |
| [Polynomial root bounds](polynomial_root_bounds.aev) | Bound polynomial roots and compute Koebe growth bounds on the unit disk |
| [Combinatorial probabilities](combinatorial_probabilities.aev) | Use exact counts for log binomial and multinomial coefficients and compute a beta quantile |
| [RSSN square-free factors](rssn_square_free_factors.aev) | Square-free factorization over the rationals grouped by multiplicity |
| [RSSN verification](rssn_verification.aev) | Symbolic claims verified by RSSN and decoded as Aevia Booleans |

## Symbolic mathematics and special functions

[Scoped symbolic reasoning](SYMBOLIC_GUIDE.md) walks through assumptions, typed proof reports, measure interchange and callable contracts.

| Example | What it demonstrates |
|---|---|
| [Matrix Riemann–Hilbert jump](riemann_hilbert_jump.aev) | Fit a triangular jump, evaluate the solution on both sides of a segment and check its Cauchy integral against a closed form. |
| [Complex coordinate maps](complex_coordinate_maps.aev) | Dimensionless stereographic coordinates, finite inverse projection and both inverse Joukowsky branches |
| [Complex special functions](complex_special_functions.aev) | Analytically continued polynomials and named complex results |
| [Hyperbolic charts](hyperbolic_charts.aev) | Geodesic distances in the upper half-plane and Poincaré disk |
| [Weierstrass periods](weierstrass_periods.aev) | Weierstrass derivative and invariants of an oblique period lattice |
| [Symbolic Bessel roots](symbolic_bessel_roots.aev) | Symbolic differential Bessel root computation |
| [Symbolic bootstrap](symbolic_bootstrap.aev) | Symbolic numeric bootstrap evaluation |
| [Symbolic distribution tails](symbolic_distribution_tails.aev) | Checked scalar probabilities from the generated RSSN distribution interface |
| [Symbolic Hill equation](symbolic_hill.aev) | Symbolic PDE analysis of the Hill equation |
| [Symbolic Poisson boundary](symbolic_poisson_boundary.aev) | Differential wrapper validation and dynamic RSSN kernel output |

## Numerical interpolation, differentiation, and linear algebra

| Example | What it demonstrates |
|---|---|
| [Column interpolation](numerical_column_interpolation.aev) | Interpolative decomposition returning dimensionless coefficients in input order |
| [PCHIP segments](numerical_pchip_segments.aev) | Piecewise cubic Hermite interpolating polynomial segments with physical units |
| [Scaled RBF](numerical_rbf_scaled.aev) | Scaled radial basis function interpolation |
| [Richardson extrapolation](numerical_richardson_extrapolation.aev) | Richardson extrapolation preserving the measured tensor domain |
| [Riemann tensor](numerical_riemann_tensor.aev) | Numerical Riemann curvature tensor evaluation on a measured metric |
| [Shepard IDW](numerical_shepard_idw.aev) | Inverse-distance weighting retaining ordinate units |
| [Resampling](resampling.aev) | Bootstrap/jackknife callbacks with independent sample/statistic units, seeds and budgets |
| [Sparse spectral dimensions](sparse_spectral_dimensions.aev) | Lanczos, Arnoldi, shift-invert, AMG and physical eigenvalue/residual dimensions |

## Adaptive ODE, PDE, and SDE solvers

| Example | What it demonstrates |
|---|---|
| [Adaptive geometric ODEs](ode_adaptive_geometric.aev) | RK4, Verlet, Ruth4, implicit midpoint and Gauss–Legendre methods with error control, dense output and terminal events |
| [Adaptive DAEs](ode_adaptive_dae.aev) | Residual and semi-explicit DAEs with explicit dimensions and nondimensionalization scales |
| [Adaptive DDEs](ode_adaptive_dde.aev) | Delay differential equations with history and accepted-step interpolation |
| [Adaptive heat PDEs](pde_adaptive_heat.aev) | Explicit, backward Euler, Crank–Nicolson and ADI diffusion on 1D–3D grids |
| [Adaptive wave PDEs](pde_adaptive_wave_event.aev) | Separate displacement/velocity dimensions and terminal events |
| [Advanced adaptive PDEs](pde_adaptive_advanced.aev) | FEM theta methods, FVM reconstructions, DG SSPRK3 and spectral ETDRK4 |
| [Implicit adaptive SDEs](sde_adaptive_implicit.aev) | Adaptive implicit Brownian methods and reproducible paths |
| [Jump-diffusion SDEs](sde_adaptive_jump.aev) | Adaptive jump diffusion with preserved arrival times and marks |
| [Lévy-driven SDEs](sde_adaptive_levy.aev) | Stable Lévy noise with an explicit reference-time convention |
| [Yee plane wave](yee_plane_wave.aev) | Normal-incidence TF/SF line keeping electric and magnetic samples staggered |

## Native kernel objects and physics models

| Example | What it demonstrates |
|---|---|
| [Portable models](portable_models.aev) | Opaque k-d-tree/B-spline adapters, measured nearest distances, scaled RBF and clamped slopes |
| [Native autodiff](native_autodiff.aev) | Native Dual callbacks, scoped reverse tapes, physical derivatives and reference-scale invariance |
| [Native backend](native_backend.aev) | Session-owned interpreter compilation, mixed physical reference scales and unit rejection |
| [Native algebra models](native_algebra_models.aev) | Portable Float/exact matrices, normalized polynomial calculus, spline/Chebyshev methods and native factors |
| [Native B-spline](native_bspline.aev) | Native B-spline evaluation and differentiation |
| [Native callback slots](native_callback_slots.aev) | Typed callback slot invocation with physical units |
| [Native kernel families](native_kernel_families.aev) | Coding, finite fields, permutations, topology, integral homology, persistence, fractals and robust statistics |
| [Native execution](native_execution.aev) | Mixed-unit tape values/gradients, physical device columns and geometrized relativity |
| [Native discrete objects](native_discrete_objects.aev) | Stateful random streams, exact groups/Lie models, measured graphics and complex enclosures |
| [Native linear tensors](native_linear_tensors.aev) | Explicit tensor-train and compressed linear algebra objects |
| [Native mechanics](native_mechanics.aev) | Native finite-element materials, models and physical stress |
| [Native Jacobian](native_jacobian.aev) | Native Jacobian providers and checked structured callbacks |
| [Native ODE objects](native_ode_objects.aev) | Mixed position/velocity state, retained native trajectories and solver budgets |
| [Native particle engines](native_particle_engines.aev) | Native MD geometry, SI particle energy, measured multigrid, GPE normalization and split-step wave norms |
| [Native flow conservation](native_flow_conservation.aev) | DG/FV conservation and prepared exact gas Riemann sampling |
| [Native EPD Goursat](native_epd_goursat.aev) | Measured sampled characteristic data at ordered field points |
| [Native FVM advection 3D](native_fvm_advection3.aev) | Three-dimensional finite-volume advection with measured fields and boundary masks |
| [Native continuum models](native_continuum_models.aev) | BEM geometry, periodic Helmholtz batches, Ricci curvature, gas fluxes, hyperelastic stresses and finite elements |

The [book](https://aevia.apich.org/book?lang=en) uses small programs in order and includes exercises for changing inputs and verifying results.
