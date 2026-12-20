# 系统架构

[English](ARCHITECTURE.md)

Aevia 是基于 **RSSN** 符号与数值引擎的量纲检查科学编程语言。其实现横跨本仓库中的两个 Cargo 工作区以及相邻的 `../rssn` 仓库，将语言语义、科学计算内核、开发工具链与包注册表平台清晰解耦。

如需深入了解设计细节，请参阅 [Aevia 与 RSSN 架构手册](platform/manuals/architecture/zh/01-system.md) 或[在线版本](https://aevia.apich.org/architecture?lang=zh)。可观测语言语义由[语言规范](spec/README.md)定义。

---

## 数值回调与证书

内核清单提供可调用签名。Aevia 将归一化坐标传入数值回调，并在接口处检查物理参考尺度。积分报告分别记录估计值、误差指标、回调次数和收敛标志。回调失败通过宿主错误通道返回。

根隔离与延拓证书由创建它们的会话保存。[源码清单](tools/rssn-api-audit/inventory.tsv) 将声明映射到适配器。[宿主边界审查表](tools/rssn-api-audit/source-boundaries.tsv) 记录依赖 Rust 所有权、线程安全回调或调用方证书的操作。新增公开内核接口需要映射或明确的审查记录。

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
    Check --> Cache["aevia-core/disk_cache.rs: .aevi cache (AEVI v5, FNV-1a)"]
    Check --> Lower["aevia-ir/lower.rs: ANF + closure conversion + tail marks"]
    Lower --> Opt["aevia-ir/facts.rs + verify.rs + optimize.rs: BooleanFacts & Domain/Contract pass"]
    Opt --> EvalIR["aevia-core/eval_ir.rs: slot-frame IR evaluator + trampoline"]
    Check --> EvalAST["aevia-core/eval.rs: typed AST evaluator"]
    EvalIR --> JIT["aevia-core/jit.rs: LIR -> Cranelift (@jit scalar)"]
    EvalIR --> GPU["aevia-core/jit.rs + aevia-rssn/device.rs: wgpu tape offload"]
    EvalIR --> Par["aevia-core/parallel.rs: Rayon worker replicas"]
```

- **`.aevi` 磁盘缓存（`crates/aevia-core/src/disk_cache.rs`）**：通过 `aevia-types/src/persist.rs`（`bincode-next` 3.2）持久化 `CheckedModule` 与 `ModuleInterface`。40 字节文件头包含魔数 `"AEVI"`、`FORMAT_VERSION = 5`、128 位依赖闭包键、主体长度及 FNV-1a 64 位校验和；加载时重新驻留名义 `AdtId`。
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
- **领域签名来源**。[覆盖报告](tools/rssn-api-audit/RSSN-COVERAGE.md) 分别统计 Aevia 手写包装、由 RSSN 审核签名生成的包装和从回放证据推导的包装。只有最后一组引用内核调用记录。生成的包装会校验解码结果，无法表达签名的算子保留动态接口。
- **41 个标准库模块（`crates/aevia-std`）**：实现 §8.1–§8.20（`calc`、`complex`、`dist`、`fft`、`geom`、`interp`、`linalg`、`npy`、`number`、`ode`、`pde`、`sde`、`sim`、`sparse`、`special`、`stats`、`table` 及 `stdlib.rs` 中嵌入的 `.aev` 源码），且不与 `aevia-core::Value` 耦合。
- **宿主回调与 `HostWitness`（`crates/aevia-core/src/{callback,host_witness}.rs`）**：`@op` 和 `@rule` 回调通过能力作用域的回调库跨越内核边界。`host_witness.rs` 确保名义构造器标识与张量模式仅由受检构造器和受检张量创建过程签发，绝不从原始内核标签推断。

AST 与核心 IR 求值器共用 `aevia-core/src/assumptions.rs` 中的假设作用域。`Prop` 用结构化值保留比较、分析声明与逻辑联结词。函数契约引用实际的符号函数标识，经过别名后标识仍相同。`assuming` 和 `by_cases` 的各分支将支持的命题转换为 RSSN 证明上下文。标量化简与微积分使用同一个作用域桥接入口。符号微积分回调可以将未求闭的内层请求保留给外层算子。依赖前提的化简结果离开作用域时携带前提和原表达式，数值求值无法确认前提时使用原表达式。依赖本地符号标识的解释器任务沿用不可跨线程闭包的顺序执行路径。宿主还可以查询交换算子所需的前提。

`prove_report` 将显式绑定的源码符号映射到类型化 `Prop` 证明目标。`proof_source.rs` 优先查询 `DeductionContext`，未决时自动调用 `rssn::deduction::prove_sparse_poly_sign`（SOS/CAD）求解非线性多项式不等式，并在失败时返回携带最小缺失前提或精确反例的结构化 `ProofDiagnostic`。在常规计算中，RSSN 等价图会自动执行 `O(n)` SOS 符号推断、`exact_ite` 分支合并以及 `DifferentiateIntegral`（含广义积分）、`SchwarzSymmetry`、`LimitIntegralInterchange` 换序内核。[源码指南](examples/SYMBOLIC_GUIDE.zh-CN.md)

依赖回放让离开作用域的符号化简结果携带该改写实际使用的前提和所需的有限实输入。若检查器证明某个合取项已足够，可直接用该项作为守卫。精确选择器根据运行时绑定判断守卫，并使用候选表达式或原表达式。

数值 JIT 沿比较和 `is_finite` 等分类命题的控制流边追踪 binary64 数值类别，在汇合处合并各条路径可能出现的类别。取反、短路表达式和模式守卫都参与这项分析。例如 `is_finite(x) && x > 0.0` 可在真分支中证明 `ln(x)` 的完整定义域。对 ±1 的比较能区分 `asin`、`acos` 的闭区间定义域，以及 `atanh` 专用化所用的开区间。

每次省去运行时检查，降级器都会在生成的指令处记录所需的值类别。RSSN 从可执行 LIR 独立验证该前提。若某项前提无法验证，Aevia 会保留运行时检查重新降级，仍可使用原生代码。

`@contract` 义务随受检声明经过别名、泛型调用和接口序列化。已核查的 binary64 返回值可为后续本机调用建立具体的入口守卫。机器验证器检查守卫对所需指令的支配关系，并能跨链接的标量函数重放返回事实。

### 带作用域的多项式证明

AST 与 Core IR 共用 [proof_source](crates/aevia-core/src/proof_source.rs)。解释器线程将带正负极性的条件转换为稀疏有理多项式，对析取保留按集合包含关系极小的合取分支。上限为 32 个分支。超限后只允许无条件证明，不能截取部分分支。无法翻译的带符号原子按真处理，因而扩大搜索域，此时丢弃放宽后得到的反例。

有局部前提时，先尝试一次全局平方和证明。无法证明时，每批至多分派四个分支，限制并存的 CAD 单元表数量。对相关仿射约束，选择独立法向量并以坐标行补齐矩阵 $M$，核对 $MM^{-1}=M^{-1}M=I$ 后将 $x=M^{-1}y$ 代入原式。固定由等式决定的坐标，其他不能化为轴向界的条件可安全放宽。贪心择基可能漏掉可行的换元。

在每个区间或半轴上取射影坐标 $x_i=N_i(t_i)/D_i(t_i)$，其中 $N_i,D_i$ 仿射且 $D_i$ 在所含点上为正。若另有自由坐标，则用 $(2t-1)/(t(1-t))$ 将开区间 $(0,1)$ 映到整条实轴，该轴的张量次数翻倍。对原次数向量 $d$，核查 $p(x)\prod_i D_i^{d_i}$ 的张量 Bernstein 系数非负。严格正性另要求每个包含在定义域中的极小面都有正系数贡献。搜索以 de Casteljau 细分，证书只记录广度优先的切分轴。回放重建覆盖树，并从原始多项式重新计算每个叶子的系数。

若上述方法无法判定，[商环求解器](crates/aevia-core/src/proof_source/cases/quotient.rs) 为每个不等式 $g\ge 0$ 引入新的实松弛变量，得到 $g=s^2$。严格不等式还保证 $s\ne 0$。稀疏除法给出目标多项式 $p$ 的候选余式 $r$，RSSN 类型化证明核依据提升后的等式 $f_i=0$ 核查 $r-p=\sum_i q_i f_i$。符号核查可先约去非零松弛变量的公共偶次幂，再验证平方和。例如，只有在 $s$ 不可能为零时，才能断言 $s^2((z-1)^2+1)$ 严格为正。任一核查失败或搜索超出预算时，该分支转交 RSSN 的 SOS/CAD 路径。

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
