# 系统架构

[English](ARCHITECTURE.md)

Aevia 是基于 **RSSN** 符号与数值引擎的量纲检查科学编程语言。其实现横跨本仓库中的两个 Cargo 工作区以及相邻的 `../rssn` 仓库，将语言语义、科学计算内核、开发工具链与包注册表平台清晰解耦。

如需深入了解设计细节，请参阅 [Aevia 与 RSSN 架构手册](platform/manuals/architecture/zh/01-system.md) 或[在线版本](https://aevia.apich.org/architecture?lang=zh)。可观测语言语义由[语言规范](spec/README.md)定义。

---

## 1. 双工作区与相邻 `rssn` Crate 拓扑

根工作区（`Cargo.toml`）构建编译器、运行时、标准库和开发工具。平台工作区（`platform/Cargo.toml`）构建包命令行工具（`aevia-pkg`）、注册表服务器（`aevia-registry-server`）、PostgreSQL 存储、Leptos SSR 前端及文档渲染器——仅通过路径依赖共享 `aevia-syntax`、`aevia-doc` 和 `aevia-resolve`，使 Web 注册表无需链接数值引擎。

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

## 2. 端到端编译与执行管线

所有入口（`aevia run`、`aevia test`、REPL、LSP 和 DAP）均驱动 `aevia-core/src/driver.rs`，确保诊断信息、模块解析和量纲检查保持一致。

```mermaid
flowchart LR
    Src["UTF-8 Source + Package Context"] --> Lex["aevia-syntax: lex + parse_module"]
    Lex --> Resolve["aevia-resolve + driver.rs: post-order module graph"]
    Resolve --> Check["aevia-types + aevia-dim: type, row, shape, DimUnifier"]
    Check --> Cache["aevia-core/disk_cache.rs: .aevi cache (AEVI v4, FNV-1a)"]
    Check --> Lower["aevia-ir/lower.rs: ANF + closure conversion + tail marks"]
    Lower --> Opt["aevia-ir/optimize.rs: BooleanFacts dead-branch pass"]
    Opt --> EvalIR["aevia-core/eval_ir.rs: slot-frame IR evaluator + trampoline"]
    Check --> EvalAST["aevia-core/eval.rs: typed AST evaluator"]
    EvalIR --> JIT["aevia-core/jit.rs: LIR -> Cranelift (@jit scalar)"]
    EvalIR --> GPU["aevia-core/jit.rs + aevia-rssn/device.rs: wgpu tape offload"]
    EvalIR --> Par["aevia-core/parallel.rs: Rayon worker replicas"]
```

- **`.aevi` 磁盘缓存（`crates/aevia-core/src/disk_cache.rs`）**：通过 `aevia-types/src/persist.rs`（`bincode-next` 3.2）持久化 `CheckedModule` 与 `ModuleInterface`。40 字节文件头包含魔数 `"AEVI"`、`FORMAT_VERSION = 4`、128 位依赖闭包键、主体长度及 FNV-1a 64 位校验和；加载时重新驻留名义 `AdtId`。
- **核心 IR（`crates/aevia-ir`）**：将带类型 AST 降级为 ANF 形式（`Atom`、`Stmt`、`Tail`、`Block`），执行显式闭包转换（`Capture`），标记尾调用以支持蹦床（trampoline）执行，并在不重排浮点运算的前提下运行保守的 `BooleanFacts` 死分支消除。
- **原生与并行执行（`crates/aevia-core/src/{jit,parallel}.rs`）**：符合条件的纯 `Float`/`Int`/`Bool` 函数降级为 RSSN LIR 并通过 Cranelift 编译（`@jit` 或热点调用阈值）；`map_floats` 可生成 `Builder` 磁带以卸载到 `wgpu` 设备。并行任务在 Rayon 线程池上运行解释器副本并重建可移植闭包，避免共享线程局部 `Rc` 图。

---

## 3. RSSN 内核桥接、`aevia-std` 与见证验证

Aevia 通过两条边界将符号代数、重写规则与重型数值内核委托给 `../rssn`：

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

- **内核清单与 `OpKey`**：`aevia-rssn/src/registry.rs` 从 RSSN 清单索引全部内核算子、重载签名、单位与物理常数。`OpKey` 在类型检查阶段固定已解析的重载（`aevia-types/src/rssn_resolve.rs`）。
- **41 个标准库模块（`crates/aevia-std`）**：实现 §8.1–§8.20（`calc`、`complex`、`dist`、`fft`、`geom`、`interp`、`linalg`、`npy`、`number`、`ode`、`pde`、`sde`、`sim`、`sparse`、`special`、`stats`、`table` 及 `stdlib.rs` 中嵌入的 `.aev` 源码），且不与 `aevia-core::Value` 耦合。
- **宿主回调与 `HostWitness`（`crates/aevia-core/src/{callback,host_witness}.rs`）**：`@op` 和 `@rule` 回调通过能力作用域的回调库跨越内核边界。`host_witness.rs` 确保名义构造器标识与张量模式仅由受检构造器和受检张量创建过程签发，绝不从原始内核标签推断。

---

## 4. 工具链与 IDE 层

`aevia-analysis` 在 `aevia-core` 与 `aevia-types` 之上提供协议无关的语义层，将 LSP/JSON-RPC 严格隔离在 `aevia-lsp` 内部。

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

- **`aevia-analysis`（`crates/aevia-analysis`）**：维护 `AnalysisCache` 程序快照，按需构建 `cursor_index` 与 `occurrence` 表以支持跳转定义、查找引用、重命名、签名提示、补全及视口语义着色。
- **`aevia-lsp`（`crates/aevia-lsp`）**：通过通道连接独立的读取、写入和分发线程，确保诊断发布不会阻塞编辑器请求；支持未保存的多模块缓冲区覆盖。

---

## 5. 平台与注册表架构

平台工作区（`platform/crates/*`）提供包下载、透明日志、渲染文档以及隔离的教程交互运行环境。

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

有关包发布流程、透明日志、沙箱隔离和部署方式，请参阅 [platform/docs/ARCHITECTURE.zh.md](platform/docs/ARCHITECTURE.zh.md) 和[平台架构手册](platform/manuals/architecture/zh/05-registry.md)。
