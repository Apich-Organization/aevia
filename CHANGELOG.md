# Changelog

[简体中文](CHANGELOG.zh-CN.md)

This project follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Scoped `Prop` assumptions, typed proof reports and verified source rewrite schemas share RSSN's proof context in both AST and Core IR execution. Escaping refinements retain their needed premises. [Symbolic reasoning guide](examples/SYMBOLIC_GUIDE.md)
- Source measure constructors, interchange diagnostics and checked reversal cover supported dependent domains, weighted products and finite joint laws. Convergence diagnostics distinguish ordinary, conditional and absolute convergence. [Calculus reference](spec/en/08-stdlib.md)
- `@contract` preconditions and conditional postconditions follow callables through aliases, generic forwarding, interfaces and RSSN operator registration. Native scalar paths verify guards and supported return facts before eliding redundant checks. [Extensibility](spec/en/13-extensibility.md)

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

[Unreleased]: https://github.com/Apich-Organization/aevia/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Apich-Organization/aevia/releases/tag/v0.1.0
