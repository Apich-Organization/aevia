# RSSN Kernel API Inventory

[简体中文](README.zh-CN.md)

`bazel test //:rssn_api_audit_test` verifies the callable inventory in CI. Run `bazel run //:refresh_kernel` to regenerate it alongside other kernel artifacts.

## Inventory & Host Boundaries

- **Snapshot & coverage**: `--verify` checks both the checked-in snapshot and callable coverage from one pass over the kernel sources. After reviewing an intentional change, use `--write-checked` to validate coverage and update the snapshot (`--check`, `--coverage-check`, and `--write` run individual steps).
- **Release artifact audit**: Run `aevia rssn --manifest-json > manifest.json` from the release binary and pass `--manifest manifest.json` to verify the manifest digest against the source tree. Any ABI descriptor with a missing Rust path is rejected; external declared adapters are inventoried when their fully qualified public function resolves in crate source.
- **Host interface boundaries**: Every inventoried callable requires an adapter or a reviewed boundary in [source-boundaries.tsv](source-boundaries.tsv) (for example, solvers taking `&mut` Rust callbacks or writing to caller storage). Re-exports resolving to the same callable inherit that review; distinct `cfg` definitions require separate coverage. Stale boundary entries are rejected and must be removed once an adapter is declared. Struct-literal and trait-operator adapter helpers omit provenance rather than claiming a missing inherent method.

Each inventory row records the fully qualified Rust path, classification, numerical ABI exports, `cfg` attributes, and Rust signature. `declared` rows include manifest provenance and verified keys; unmapped functions may still be reachable via legacy hand-written rules.

### Source Resolution Rules

- Public parent-type inherent methods in private child modules are included when they import that type directly from `super`; other private-module paths require review.
- The tool parses Rust syntax (including `#[path]` files and named local `pub use` items) without expanding macros or evaluating `cfg`.
- `declared-alias` inherits an adapter only when source resolution proves both paths name the same Rust item.
- `pub use` statements carry resolution fingerprints: `resolved-reexport` (all named items yield rows), `partial-reexport` (mixed), and `unresolved-reexport` (no callable rows). Conditional JIT/GPU adapters report their required feature explicitly.

## RSSN Binding & Structured Generators

Regenerate RSSN artifacts with `bazel run @rssn//:refresh_contracts` and check them with `bazel test @rssn//:generated_sources_check_test`.

- **Numerical bindings (`--bindings-report`, `--bindings-check`, `--bindings-write`)**: Generate RSSN's numerical binding fragment from public Rust function syntax and `rssn/tools/rssn-api-gen/numerical-policy.tsv` (ABI name, namespace, dimension relation, nonfinite-output contract, and optional sixth-field description override). Unsupported, conditional, generic, missing, or non-public functions are rejected; Rust type-checks generated function pointers against their adapter types.
- **Structured codecs (`--structured-report`, `--structured-check`, `--structured-write`)**: Generate record codecs from public named Rust structs and `rssn/tools/rssn-api-gen/structured-policy.tsv`. Named contracts allow multiple dimensional interpretations over one shared codec; `unbound` rows generate reusable codecs without registering an operator. Private, generic, conditional, unsupported, or missing fields are rejected, and generated destructuring turns struct field changes into compile errors until the policy is reviewed.

## Manifest Coverage Report

- `aevia rssn --describe OPERATOR` prints an operator's documentation, overloads, dimension rule, and flat bindings from the live kernel.
- `RSSN-COVERAGE.md` (generated, do not edit) summarizes how Aevia exposes every kernel operator family (curated typed wrapper, generated dynamic wrapper, or excluded with reason) and whether the flat `Rssn.<op>` facade covers it, based on the Kernel Manifest and `crates/aevia-rssn/domains.overlay`.
- Run `bazel run //:rssn_api_audit -- --domains-report --manifest PATH` to render from a release manifest (omitting `--manifest` uses the linked manifest). `bazel run //:refresh_kernel` regenerates it; `bazel test //:contracts_test` verifies it. Both `--domains-check` and `--domains-write` validate domain placement, signatures and codecs before accepting the snapshot.

## Source-Derived Composable Bindings

`bazel run //:rssn_api_audit -- --codecs-report` previews changes to `rssn/src/rules/numerical_abi/codec_generated.rs`, which is generated from `rssn/tools/rssn-api-gen/codec-policy.tsv`. Each policy row supplies only a public Rust path, ABI name, numerical namespace, and dimension policy; parameter names, slice borrowing, arity, validation, and kernel calls derive from Rust source and shared codecs.

- **Unit policies**: Contracts in `contracts.tsv` and `codec-policy.tsv` govern unit propagation (e.g., interpolation separates coordinate/ordinate dimensions; linear solves return RHS/matrix units; transcendental functions and matrix exponentials require dimensionless inputs). `extent_pow(D,arg,axis,multiplier)` declares runtime-shape-dependent result dimensions (e.g., determinants, multivariate densities) with runtime unit witnesses.
- **Supported codecs**: Checked signed/unsigned integers, real scalars, booleans, integer/real vectors, rectangular matrices, fixed-width point arrays, optional results, tuple records (`item0`, `item1`, ...), and public structs from `structured-policy.tsv`. Generic closures, stateful handles, and callbacks use dedicated checked ABI adapters.
- **Expression AD**: `num_ad_forward_gradient`, `num_ad_reverse_gradient`, `num_ad_hessian`, `num_ad_jacobian`, and `num_ad_vjp` (in `Rssn_numerical_vector` and flat `Rssn`) evaluate dimensionless expression strings over RSSN dual/reverse/hyper-dual tapes with no finite-difference fallback. `num_ad_gradient_scaled` and `num_ad_hessian_scaled` accept physical points with positive coordinate and output scales.
- **Opaque & stateful handles**: Portable models (`num_kdtree_*`, `num_bspline_*`) use immutable, versioned payloads with separate unit witnesses and no process-local handles. Stateful reverse AD, compiled backends, and exact homology use bounded session-owned handles validated by kind, owning session, and lifetime; reverse-callback handles expire on return, and only `NativeAdVar` is admitted as an opaque callback leaf.

## Native Generic & Opaque Adapters

`rssn/src/rules/numerical_abi/native_object_api.rs` derives arity, schemas, checked codecs, dimension parameters, provenance, and registration from typed `object_binding!` declarations. Generic APIs explicitly select concrete scalar, constant-dimension, sampled-provider, or owned-function instances while keeping native algorithms inside RSSN.

## Targeted Verification

Run the host numerical unit target and contract tests without rebuilding RSSN under a separate test profile:

```sh
bazel test //:rust_tests --test_arg=-p --test_arg=aevia-rssn --test_arg=--test --test_arg=kernel_contracts --test_arg=--test --test_arg=source_generated
```

`kernel_contracts` executes RSSN's safe ABI, AD, and callback regression sources in Aevia's build profile, while C-pointer manifest tests remain in RSSN's `callbacks_ffi` target. See `examples/NUMERICAL_GUIDE.md` for executable language examples.
