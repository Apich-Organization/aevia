# System Architecture

[简体中文](ARCHITECTURE.zh-CN.md)

Aevia is a dimension-checked scientific programming language backed by the **RSSN** symbolic and numerical engine. Its implementation spans two Cargo workspaces in this repository plus the sibling `../rssn` repository, separating language semantics, scientific kernels, developer tooling, and the package registry platform.

For narrative deep dives, read the [Aevia and RSSN architecture manual](platform/manuals/architecture/en/01-system.md) or the [hosted edition](https://aevia.apich.org/architecture?lang=en). Observable language semantics are defined in the [language specification](spec/en/README.md).

---

## 1. Dual-Workspace & Sibling `rssn` Crate Topology

The root workspace (`Cargo.toml`) builds the compiler, runtime, standard library, and developer tools. The platform workspace (`platform/Cargo.toml`) builds the package CLI (`aevia-pkg`), registry server (`aevia-registry-server`), PostgreSQL store, Leptos SSR frontend, and documentation renderer—sharing only `aevia-syntax`, `aevia-doc`, and `aevia-resolve` via path dependencies so the web registry never links the numerical engine.

```mermaid
flowchart TD
    subgraph RSSN["Sibling Repository: ../rssn"]
        RssnAPI["rssn::api / graph / rules"]
        RssnKernels["rssn::kernels / sim"]
        RssnManifest["rssn::kernel::manifest + call + lir_jit"]
    end

    subgraph LangWS["Language Workspace (Cargo.toml)"]
        Dim["aevia-dim"]
        Syntax["aevia-syntax"]
        Resolve["aevia-resolve"]
        StdModel["aevia-stdlib-model"]
        RssnBridge["aevia-rssn"]
        Types["aevia-types"]
        IR["aevia-ir"]
        Std["aevia-std (41 modules)"]
        Core["aevia-core"]
        Analysis["aevia-analysis"]
        Fmt["aevia-fmt"]
        Doc["aevia-doc"]
        Lint["aevia-lint"]
        LSP["aevia-lsp"]
        CLI["aevia-cli (aevia)"]
    end

    subgraph PlatformWS["Platform Workspace (platform/Cargo.toml)"]
        RegCore["aevia-registry-core"]
        RegDB["aevia-registry-db"]
        RegDocs["aevia-registry-docs"]
        RegWeb["aevia-registry-web"]
        RegSrv["aevia-registry-server"]
        Pkg["aevia-pkg"]
    end

    RssnManifest --> RssnBridge
    RssnKernels --> Std
    RssnAPI --> Core

    Dim --> Syntax
    Dim --> Types
    RssnBridge --> Types
    Syntax --> Types
    Types --> IR
    StdModel --> Std
    Dim --> Core
    Syntax --> Core
    Types --> Core
    IR --> Core
    Resolve --> Core
    RssnBridge --> Core
    Std --> Core

    Core --> Analysis
    Analysis --> LSP
    Core --> CLI
    Fmt --> CLI
    Doc --> CLI
    Lint --> CLI
    LSP --> CLI

    Syntax --> RegDocs
    Doc --> RegDocs
    Resolve --> RegCore
    RegCore --> RegDB
    RegCore --> RegWeb
    RegCore --> RegDocs
    RegDB --> RegSrv
    RegDocs --> RegSrv
    RegWeb --> RegSrv
    RegCore --> Pkg
```

---

## 2. End-to-End Compiler & Execution Pipeline

Every entry point (`aevia run`, `aevia test`, REPL, LSP, and DAP) drives `aevia-core/src/driver.rs` so diagnostics, module resolution, and dimension checking never diverge.

```mermaid
flowchart LR
    Src["UTF-8 Source + Package Context"] --> Lex["aevia-syntax: lex + parse_module"]
    Lex --> Resolve["aevia-resolve + driver.rs: post-order module graph"]
    Resolve --> Check["aevia-types + aevia-dim: type, row, shape, DimUnifier"]
    Check --> Cache["aevia-core/disk_cache.rs: .aevi cache (AEVI v5, FNV-1a)"]
    Check --> Lower["aevia-ir/lower.rs: ANF + closure conversion + tail marks"]
    Lower --> Opt["aevia-ir/facts.rs + verify.rs + optimize.rs: BooleanFacts & Domain/Contract pass"]
    Opt --> EvalIR["aevia-core/eval_ir.rs: slot-frame IR evaluator + trampoline"]
    Check --> EvalAST["aevia-core/eval.rs: typed AST evaluator"]
    EvalIR --> JIT["aevia-core/jit.rs: LIR -> Cranelift (@jit scalar)"]
    EvalIR --> GPU["aevia-core/jit.rs + aevia-rssn/device.rs: wgpu tape offload"]
    EvalIR --> Par["aevia-core/parallel.rs: Rayon worker replicas"]
```

- **`.aevi` Disk Cache (`crates/aevia-core/src/disk_cache.rs`)**: Persists `CheckedModule` and `ModuleInterface` via `aevia-types/src/persist.rs` (`bincode-next` 3.2). Its 40-byte header holds magic `"AEVI"`, `FORMAT_VERSION = 5`, a 128-bit dependency-closure key, body length, and an FNV-1a 64-bit checksum; nominal `AdtId` values re-intern on load.
- **Core IR (`crates/aevia-ir`)**: Lowers typed ASTs to Administrative Normal Form (`Atom`, `Stmt`, `Tail`, `Block`), performs explicit closure conversion (`Capture`), marks tail calls for trampolined execution, and runs conservative `BooleanFacts` dead-branch elimination without reassociating floating-point math.
- **Native & Parallel Execution (`crates/aevia-core/src/{jit,parallel}.rs`)**: Eligible pure `Float`/`Int`/`Bool` functions lower to RSSN LIR and compile via Cranelift (`@jit` or hot-call threshold); `map_floats` can emit a `Builder` tape for `wgpu` offload. Parallel tasks run interpreter replicas on Rayon with portable closures, avoiding shared thread-local `Rc` graphs.

---

## 3. RSSN Kernel Bridge, `aevia-std` & Witness Verification

Aevia delegates computer algebra, rewrite rules, and heavy numerical kernels to `../rssn` across two seams:

```mermaid
flowchart TD
    AeviaVal["aevia-core::Value + HostWitness"] --> Bridge["aevia-rssn/kernel.rs + value.rs"]
    Manifest["RSSN Kernel Manifest (BLAKE3 hash)"] --> Registry["aevia-rssn/registry.rs (OpEntry, OpKey, UnitInfo)"]
    Registry --> Codegen["aevia-rssn/codegen.rs -> Rssn module"]
    Bridge --> Session["RSSN Session (NodeId, ClassId, rules, units)"]
    AeviaStd["aevia-std (41 §8.20 modules: linalg, ode, fft, stats, ...)"] --> DirectKernels["rssn::kernels / rssn::sim"]
    Session --> HostCB["aevia-core/callback.rs (@op / @rule callbacks)"]
    HostCB --> Witness["aevia-core/host_witness.rs (constructor_fields, concrete schema)"]
    Witness --> AeviaVal
```

- **Kernel Manifest & `OpKey`**: `aevia-rssn/src/registry.rs` indexes kernel operators, overload signatures, units, and physical constants from RSSN's manifest. `OpKey` pins resolved overloads at type-checking time (`aevia-types/src/rssn_resolve.rs`).
- **41 Standard Library Modules (`crates/aevia-std`)**: Implements §8.1–§8.20 (`calc`, `complex`, `dist`, `fft`, `geom`, `interp`, `linalg`, `npy`, `number`, `ode`, `pde`, `sde`, `sim`, `sparse`, `special`, `stats`, `table`, and embedded `.aev` sources in `stdlib.rs`) without coupling to `aevia-core::Value`.
- **Host Callbacks & `HostWitness` (`crates/aevia-core/src/{callback,host_witness}.rs`)**: `@op` and `@rule` callbacks cross the kernel boundary via capability-scoped callback banks. `host_witness.rs` ensures nominal constructor identity and tensor schemas are minted only by checked constructors and tensor creation, never inferred from raw kernel tags.

The AST and Core IR evaluators share the assumption scope in `aevia-core/src/assumptions.rs`. A `Prop` carries comparisons, analytic declarations and logical connectives as structured values. Function contracts address the actual symbolic-function identity, which remains stable across aliases. `assuming` and the arms of `by_cases` translate supported propositions into RSSN proof contexts. Scoped scalar requests use the same bridge for simplification and calculus. A symbolic calculus callback can retain an unresolved inner request for the outer operator. A refinement that leaves the scope carries its premise and the original expression, which numeric evaluation uses when it cannot establish the premise. Interpreter work with local symbolic identities uses the sequential path for non-portable closures. Hosts can also ask RSSN which premises are needed to interchange operators.

`prove_report` maps explicitly bound source symbols into typed `Prop` proof goals. `proof_source.rs` queries `DeductionContext` first and falls back to `rssn::deduction::prove_sparse_poly_sign` (SOS/CAD), returning structured abductive `ProofDiagnostic`s with minimal missing premises or rational counterexamples on failure. The RSSN e-graph (`CERG`) automatically infers `O(n)` polynomial SOS facts, collapses `exact_ite` branches, and dispatches `DifferentiateIntegral` (fixed-interval & `ImproperLeibniz`), `SchwarzSymmetry`, and `LimitIntegralInterchange` kernels during normal `compute`. [Source guide](examples/SYMBOLIC_GUIDE.md)

A checked dependency slice lets an escaping symbolic refinement carry the premises used by the chosen rewrite and the finite inputs it requires. A conjunct can become its own guard when the checker proves that it suffices. The exact runtime selector evaluates this guard before using the candidate or falling back to the original expression.

The numeric JIT tracks binary64 classes along comparisons and classification predicates such as `is_finite`, then joins the classes allowed by incoming paths. Negation, short-circuit conditions and match guards preserve that evidence. For instance, `is_finite(x) && x > 0.0` establishes the complete `ln(x)` domain on that branch. Bounds at ±1 distinguish the closed domain of `asin` and `acos` from the open interval used for `atanh` specialization.

For each skipped runtime check, lowering records the required class set at the generated instruction. RSSN verifies it from the executable LIR. If verification cannot establish a requirement, Aevia lowers again with the runtime checks and can still use native code.

`@contract` obligations follow the checked declaration through aliases, generic calls and interface serialization. A verified binary64 return can establish a concrete entry guard for a later native caller. The machine verifier checks guard dominance and can replay return facts across linked scalar functions.

---

## 4. Tooling & IDE Layer

`aevia-analysis` exposes a protocol-agnostic semantic layer over `aevia-core` and `aevia-types`, isolating LSP/JSON-RPC inside `aevia-lsp`.

```mermaid
flowchart LR
    Core["aevia-core + aevia-types + aevia-syntax"] --> Analysis["aevia-analysis (AnalysisCache, cursor_index, occurrence, actions)"]
    Analysis --> LSP["aevia-lsp (JSON-RPC stdio server)"]
    Core --> Lint["aevia-lint (@allow / @warn / @deny / @forbid)"]
    Syntax["aevia-syntax"] --> Fmt["aevia-fmt"]
    Syntax --> Doc["aevia-doc"]
    Core --> Debugger["aevia-core/debugger.rs + aevia-cli/debugger.rs (DAP)"]
    LSP --> CLI["aevia-cli (run, test, bench, repl, fmt, doc, lint, lsp, dap)"]
    Lint --> CLI
    Fmt --> CLI
    Doc --> CLI
    Debugger --> CLI
```

- **`aevia-analysis` (`crates/aevia-analysis`)**: Maintains `AnalysisCache` snapshots and lazy `cursor_index` / `occurrence` tables for go-to-definition, references, rename, signature help, completion, and viewport semantic tokens.
- **`aevia-lsp` (`crates/aevia-lsp`)**: Runs separate reader, writer, and dispatcher threads over channels so diagnostics never block incoming requests; supports unsaved multi-module buffer overlays.

---

## 5. Platform & Registry Architecture

The platform workspace (`platform/crates/*`) serves package downloads, transparency logs, rendered documentation, and an isolated book playground.

```mermaid
flowchart LR
    Client["Browser / aevia-pkg CLI"] --> Proxy["HTTPS Reverse Proxy"]
    Proxy --> Server["aevia-registry-server (Axum)"]
    Server --> DB["PostgreSQL (aevia-registry-db)"]
    Server --> Archives["Durable Tarball Store"]
    Server --> Web["aevia-registry-web (Leptos SSR)"]
    Server --> DocsWorker["docs_queue.rs -> aevia-registry-docs (ammonia + aevia-doc)"]
    Server --> Mounts["Read-only Spec / Manuals / Stdlib Mounts (reload.rs)"]
    Server --> Playground["Private Worker -> Rootless Podman (no net, read-only root)"]
```

For publication flows, transparency logs, sandbox isolation, and deployment, see [platform/docs/ARCHITECTURE.md](platform/docs/ARCHITECTURE.md) and [Platform Manuals](platform/manuals/architecture/en/05-registry.md).
