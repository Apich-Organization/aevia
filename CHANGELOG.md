# Changelog

[简体中文](CHANGELOG.zh-CN.md)

This project follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

## [Unreleased]

- `prove` and `prove_report` can establish polynomial signs under nonlinear constraints by lifting inequalities to squares, checking a polynomial identity in the typed kernel and verifying the remaining sum of squares. Strict comparisons retain the distinction between positive and nonnegative factors.

## [0.1.1] - 2026-12-13

This release updates the toolchain to RSSN 0.3.1.

### Language and type checking

- Persistent ordered `Map<k, v>` joins `Set` in the Prelude. Nested tensors support `flatten`, and `subst_all` applies symbolic substitutions simultaneously.
- Explicit `forall` annotations bind their parameters. Local `let` bindings generalize inside `do` blocks. Callback checks preserve more precise return shapes while enforcing input types and physical dimensions.
- The parser accepts open bounds in `..=` slices, indented variants without a leading bar and separators in floating-point exponents. Empty record updates are rejected. Formatting retains comments inside bodies and on match arms.
- Imports respect selected exports and local aliases. Package discovery resolves relative paths and lowercase or snake_case modules. Diagnostics identify import sites, repeated binders, unmatched brackets and expected versus actual shapes.

### Symbolic reasoning and RSSN

- Scoped `assuming` blocks, `Prop`, `@predicate`, `@theorem` and verified rewrites share a proof context across the AST interpreter and Core IR. `prove_report` explains unresolved goals. Polynomial proofs split cases and replay SOS, CAD and rational Bernstein certificates. [Symbolic guide](examples/SYMBOLIC_GUIDE.md)
- Callable `@contract` conditions survive aliasing, generic forwarding and kernel registration. Static facts discharge proven conditions. Native scalar specialization checks machine-level guards and return facts.
- Measure constructors and diagnostics cover dependent bounds, weighted products, finite joint laws, reversal of integration order and convergence. [Calculus reference](spec/en/08-stdlib.md)
- The [operator inventory](tools/rssn-api-audit/RSSN-COVERAGE.md) grew from 6,255 to 6,373. Typed domain entries rose from 2,120 to 2,264. The remaining 4,109 have dynamic wrappers. New calls cover certified complex roots, continuation, Taylor derivatives, recycled Krylov methods, oscillatory and [adaptive quadrature](examples/native_adaptive_quadrature.aev).
- Typed calls distinguish optional arguments in topology, symmetry, Lie algebra and chaos. `fp_group_words` accepts relations of different lengths. Unweighted graph paths return vertex, distance and predecessor rows. `rur` keeps symbolic components in the same session.

### Units and numerical behavior

- Units accept contextual `in` for inches, `%`, middle-dot products, parenthesized numeric factors, rational powers and IEC prefixes for bits and bytes. Temperature conversions use exact rationals. Angle conversions retain symbolic π factors.
- Affine points support interpolation, extrema, base conversion and subtraction of differences. `delta_to` rejects points. Empty sums retain dimensions and zero-sized tensors retain shape.
- Exact inputs retain precision in decimal arithmetic, `round`, `log2`, `log10`, `atan2` and `hypot`. `approx` accepts Float and a tolerance. Large-argument Bessel functions use Payne–Hanek reduction. Singular solves and inverses report errors.
- General positive p-norms work across supported inputs. Extrema handle NaNs independently of operand order. Negative factorials report a domain error. `solve_complex` accepts complex coefficients and exposes individual roots.

### Migration and tooling

- The RSSN bridge reports RVV on capable RISC-V hosts. Direct Cargo builds respect the target CPU baseline. Generated reference pages preserve Markdown headings and avoid Rust-only links.

- Read the bilingual book, architecture manual and specification offline. Generate a standalone HTML index for a local package or browse a cached dependency by version. Mermaid diagrams render offline in both standalone and multi-page editions.
- Use `graph_canonical_labeling` for the original vertex permutation. `graph_canonical_form` returns canonical indices. Use `mode_option` and `primitive_root_option` for absent answers. Matrix sums and products need at least two operands. Eigenvalues can retain symbolic handles.
- `check` and `run` validate `main`. Returning `Err` writes to stderr and exits unsuccessfully. Seed mixing changed for `rng` and `sample_n`, so regenerate snapshots that depend on the old sequence.
- The REPL handles leading comments and blank lines. Editors highlight `assuming` and `where`. The LSP adds theorem and contract hovers and assumption fixes. API docs expose constructors, fields and alias bodies. Zed runnable tests and JetBrains and VS Code packaging were updated.
- The registry handles signatures without expiration. The Windows installer respects the installation directory override. Bazel and CI fuzz bounded `.aevi` cache decoding and check license notices with `//:attributions_check_test`. Regenerate notices with `//:refresh_attributions` after dependency updates.
- Updated the Rust, platform and editor lockfiles, Gradle 9.9.4, LSP4IJ 0.30.3 and the VS Code packaging toolchain. Both projects keep num-bigint 0.4.8 for compatibility with BigRational.

## [0.1.0]

The first public release of Aevia includes the scientific language, its tools and its package registry. The toolchain uses RSSN 0.3.0.

### Added

- Physical dimensions are part of the type system. Unit literals, exact and approximate arithmetic, symbolic differentiation and numerical evaluation work in the same program. The language includes typed records, algebraic data types, modules, pattern matching and explicit `IO`. [Language specification](spec/en/README.md)
- Dense and sparse tensors support dimensioned linear algebra, statistics and simulation through RSSN. The checked AST and Core IR agree on principal complex powers and support explicit parallel computation, with native JIT and device acceleration for supported operations. Floating-point tensor sums round once after exact accumulation, and integer extrema retain exact ordering. [Numerical guide](examples/NUMERICAL_GUIDE.md)
- Complete examples run from model or input data to a checked result. The damped spring compares a numerical trajectory with an analytic solution and exports plots and data. The matrix Riemann–Hilbert workflow checks both sides of a cut. The point-cloud survey checks a persistence interval against independent octagon geometry. [Scientific workflows](examples/README.md)
- The CLI ships a REPL, type checking, formatter, linter, tests, documentation and debugging. Project-wide checks report unreadable source paths. LSP and DAP integrations provide live diagnostics, navigation, completion, breakpoints and stepping in supported editors. [Editor support](editors/README.md)
- Lockfiles and versioned toolchain installations let projects reproduce dependencies and select a matching CLI, language server and package client. Local dependencies added from a project subdirectory are recorded relative to the project. Checked-module caches reuse valid dependencies across runs. The install scripts verify SHA-256 checksums and can verify GitHub attestations with the GitHub CLI. [Installation](README.md#install-and-run) · [Packages](platform/manuals/book/en/10-modules-and-packages.md)
- The registry provides signed publication and yanking, archive verification, package search and hosted API documentation. A transparency log records publication and key events. The book, language specification and library reference are available in English and Chinese. [Platform guide](platform/README.md)
- The browser playground runs and tests examples when an isolated worker is configured. The rootless worker verifies its runtime inside the sandbox before accepting requests. The deployment guide covers the registry, PostgreSQL and the optional worker. [Playground and deployment](platform/docs/DEPLOY.md)

[Unreleased]: https://github.com/Apich-Organization/aevia/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/Apich-Organization/aevia/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Apich-Organization/aevia/releases/tag/v0.1.0
