# RSSN 内核 API 清单

[English](README.md)

CI 通过 `bazel test //:rssn_api_audit_test` 验证可调用清单。运行 `bazel run //:refresh_kernel` 可连同其他内核产物一并重新生成。

## 清单与宿主边界

- **快照与覆盖检查**：`--verify` 在单次内核源码扫描中同时检查已提交快照和可调用覆盖率。审查有意变更后，使用 `--write-checked` 验证覆盖率并更新快照（`--check`、`--coverage-check` 和 `--write` 支持分步执行）。
- **发布产物审计**：在目标安装环境运行 `aevia rssn --manifest-json > manifest.json`，并传入 `--manifest manifest.json` 以校验清单摘要与源码树的一致性。任何缺失 Rust 路径的 ABI 描述符均会被拒绝；当外部声明适配器的完全限定公开函数可在 crate 源码中解析时，也会被纳入清单。
- **宿主接口边界**：每项纳入清单的可调用函数都必须具备适配器或在 [source-boundaries.tsv](source-boundaries.tsv) 中经过审查的边界记录（例如接收 `&mut` Rust 回调或写入调用方存储的求解器）。解析到同一可调用项的重导出继承该审查；不同源码标识的 `cfg` 定义需各自覆盖。过时条目会被拒绝，声明适配器后必须移除对应边界条目。结构体字面量与 trait 运算符适配器辅助项不声明缺失的固有方法来源。

清单每行记录完全限定 Rust 路径、分类、数值 ABI 导出名、`cfg` 属性及 Rust 签名。`declared` 行记录清单来源与已验证键；未映射函数仍可能通过旧版手写规则可达。

### 源码解析规则

- 审计会逐层追踪私有子模块中通过 `super` 具名导入的类型，收录公开类型的固有方法，包括具名重导出和重命名的接收者。通配符导入和无关的私有声明不能作为公开接收者的依据。
- 工具直接解析 Rust 语法（含 `#[path]` 文件与具名局部 `pub use`），不展开宏也不求值 `cfg`。
- 仅当源码解析证明两路径指向同一 Rust 项时，`declared-alias` 才继承已有适配器。
- `pub use` 语句带有解析指纹：`resolved-reexport`（全部具名项均产出条目）、`partial-reexport`（部分解析）与 `unresolved-reexport`（无条目）。条件 JIT/GPU 适配器会显式报告所需特性。

## RSSN 绑定与结构化生成器

使用 `bazel run @rssn//:refresh_contracts` 重新生成 RSSN 产物，使用 `bazel test @rssn//:generated_sources_check_test` 进行比对检查。

- **数值绑定（`--bindings-report`、`--bindings-check`、`--bindings-write`）**：基于公开 Rust 函数语法与 `rssn/tools/rssn-api-gen/numerical-policy.tsv` 生成 RSSN 数值绑定片段（包含 ABI 名称、命名空间、量纲关系、非有限输出契约及可选第六列描述覆盖）。不支持、条件编译、泛型、缺失或非公开函数会被拒绝；Rust 编译器会校验生成函数指针与适配器类型的一致性。
- **结构化编解码器（`--structured-report`、`--structured-check`、`--structured-write`）**：基于公开具名 Rust 结构体与 `rssn/tools/rssn-api-gen/structured-policy.tsv` 生成记录编解码器。具名契约允许同一结构体共享一个编解码器并赋予多种量纲解释；`unbound` 行仅生成可复用编解码器而不注册算子。私有、泛型、条件编译、不支持或缺失字段会被拒绝，生成的解构代码会在结构体字段变更时触发编译错误，直到策略完成审查。

## 清单覆盖报告

- `aevia rssn --describe OPERATOR` 显示实时内核中指定算子的文档、重载、量纲规则与扁平绑定。
- `RSSN-COVERAGE.md`（自动生成，勿手动编辑）基于实时内核清单与 `crates/aevia-rssn/domains.overlay`，汇总每个内核算子族的暴露方式（Aevia 手写类型化包装、由 RSSN 审核签名或回放证据分别生成的类型化包装、动态包装或带原因排除）以及扁平门面 `Rssn.<op>` 的覆盖情况。
- 运行 `bazel run //:rssn_api_audit -- --domains-report --manifest PATH` 可基于发布清单渲染报告（省略 `--manifest` 则使用链接清单）。`bazel run //:refresh_kernel` 重新生成报告，`bazel test //:contracts_test` 进行校验。 `--domains-check` 与 `--domains-write` 都会先校验域归属、签名和编解码器，再接受报告快照。

### 认证分析与作用域内证明

- `Rssn_AlgebraicCurve` 按因变量的升幂接收精确系数向量。用 `to_value` 分别封装每一行，以保留次数不同的多项式。分支和截面可以共用微分算子。回放 Puiseux 级数或局部原函数时，需使用对应的 Newton 图和相同的终止条件。
- `Rssn_CertifiedTube.system` 分别保存坐标和残差的参考量。使用仿射包围或置换结果前，请用原系统、种子和顶点回放路径或回路。仿射图尚未确定时返回 `Ok(None)`。会话句柄保留原物理量纲。
- `Rssn_Numeric` 提供 Taylor 索引、GCROT 检查点、Krylov 作用、外推、Parareal 和编译式振荡积分。用 `from_value` 按实际量纲解码异构状态分量和缓存的 Filon 估计。四个自适应积分回调使用 `Rssn_numerical_callback` 中以 `_typed` 结尾的函数。
- 在 `assuming` 中使用 `prove_report` 或 `explain_interchange` 获取当前作用域内的证明依据。内核中的假设构造器仅表示前提，构造前提本身不能证明命题。

可运行示例见 `tests/domain_certified_analysis.aev`、`tests/domain_numeric_plans.aev`、`tests/domain_scaled_integration.aev` 和 `tests/domain_proof_scope.aev`。

## 基于源码的可组合绑定

`bazel run //:rssn_api_audit -- --codecs-report` 可预览 `rssn/src/rules/numerical_abi/codec_generated.rs` 的变更（由 `rssn/tools/rssn-api-gen/codec-policy.tsv` 生成）。策略行仅需提供公开 Rust 路径、ABI 名称、数值命名空间及量纲策略；参数名、切片借用、元数、校验和内核调用均从 Rust 源码和共享编解码器推导。

- **单位策略**：`contracts.tsv` 与 `codec-policy.tsv` 中的契约规定单位传播（如插值分离坐标与纵坐标量纲；线性求解返回右端项/矩阵单位；超越函数与矩阵指数要求无量纲输入）。`extent_pow(D,arg,axis,multiplier)` 用于声明依赖运行时形状的结果量纲（如行列式、多元密度），并通过运行时单位见证保留精确量纲。
- **支持的编解码器**：受检有符号/无符号整数、实数标量、布尔值、整数/实数向量、矩形矩阵、定宽点数组、可选结果、元组记录（`item0`、`item1` 等）以及 `structured-policy.tsv` 生成的公开结果结构体。泛型闭包、有状态句柄和回调继续使用专用受检 ABI 适配器。
- **表达式自动微分（AD）**：`num_ad_forward_gradient`、`num_ad_reverse_gradient`、`num_ad_hessian`、`num_ad_jacobian` 和 `num_ad_vjp`（位于 `Rssn_numerical_vector` 及 `Rssn`）在 RSSN 对偶/反向/超对偶磁带上对无量纲表达式字符串求导，不使用有限差分近似。`num_ad_gradient_scaled` 与 `num_ad_hessian_scaled` 接受物理点及正坐标/输出尺度以恢复量纲。
- **不透明与有状态句柄**：可移植模型（`num_kdtree_*`、`num_bspline_*`）使用不可变、带版本的数据载荷与独立单位见证，不含进程局部句柄。有状态反向 AD、编译后端与精确同调使用受限于会话的有界原生句柄，每次使用均校验类型、所属会话与生命周期；反向回调句柄在返回时失效，且仅允许 `NativeAdVar` 作为不透明回调叶节点。

## 原生泛型与不透明适配器

`rssn/src/rules/numerical_abi/native_object_api.rs` 从类型化 `object_binding!` 声明自动推导元数、模式、受检编解码器、量纲参数、来源及注册信息。泛型 API 显式选择具体标量、定维、采样提供者或自有函数实例，原生算法仍保留在 RSSN 中。

## 定向验证

可在不以不同优化配置重建 RSSN 的情况下运行宿主数值单元测试与契约测试：

```sh
bazel test //:rust_tests --test_arg=-p --test_arg=aevia-rssn --test_arg=--test --test_arg=kernel_contracts --test_arg=--test --test_arg=source_generated
```

`kernel_contracts` 在 Aevia 构建配置下执行 RSSN 的安全 ABI、AD 与回调回归测试，C 指针清单测试则保留在 RSSN 的 `callbacks_ffi` 目标中。可执行语言示例见 `examples/NUMERICAL_GUIDE.md` 及其配套中文指南。

### 桥接层的符号结果

- `Rssn_Logic.assumption_integer(x)` 把未决命题保留为 `Value`，可直接交给 `exact_ite`，无需强制转成布尔值。
- `Rssn_Calculus.measure_lebesgue()`、`measure_counting()` 和 `measure_named(identifier)` 返回当前会话的 `Measure`，可传给 `measure_weighted`、`measure_restrict` 或 `measure_integral`。积分请求可以保持符号形式。用 `measure_atom(point, mass)` 构造精确原子，再用 `atomic_measure([first, second])` 将各个原子作为独立参数交给内核。
- 只有每个输入都具有无量纲标量见证时，`Rssn_Elementary.cbrt`、`Rssn_Special.elliptic_e` 和 `elliptic_f` 的符号结果才继承该见证。不完全椭圆积分依次接受振幅和参数。参见[可运行示例](../../tests/domain_symbolic_contracts.aev)。
- `Rssn_Statistics.mode_option([1, 1, 2, 2])` 返回 `Ok(None)`。存在唯一整数众数时返回 `Ok(Some(winner))`。标量包装 `mode` 要求存在唯一众数。
- `Rssn_Polynomial.rur(polynomials, variables)` 返回包含 `polynomial`、`derivative`、`numerators` 和 `separator` 的记录。分子按变量顺序排列。请在同一会话中使用这些符号句柄，以保持各分量对同一新引入的不定元的引用。
- `Rssn_LinearAlgebra.nnz` 和 `sp_nnz` 都在合并重复的稀疏坐标后统计非零项。

### 可选参数与符号数组

RSSN 的部分可变参数算子具有多种调用形式。Aevia 模块为它们提供独立的名称。例如，`Rssn_LieAlgebra.exp_map(A)` 计算闭式矩阵指数，`exp_map_taylor(A, n)` 另接收一个整数阶数。`Rssn_Topology.cubical_betti(image)` 默认使用八邻域，四邻域请使用 `cubical_betti_connected(image, 4)`。

当输入具有无量纲证据时，李代数和洛伦兹系统的封装可以返回符号实数数组。实矩阵也可能有非实特征值，因此 `Rssn_LinearAlgebra.eigenvals(A)` 返回 `Result<Tensor<1, Value>, OpError>`。每个根都保留所属内核会话。参见[可执行示例](../../tests/domain_optional_arguments.aev)。
