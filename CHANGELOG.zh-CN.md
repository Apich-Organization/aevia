# 更新日志

[English](CHANGELOG.md)

本项目的主要变更记录在此，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循[语义化版本规范](https://semver.org/lang/zh-CN/)。

## [未发布]

- `prove` 和 `prove_report` 可将非线性不等式约束提升为平方等式，由类型化证明核核对多项式恒等式，再验证余项的平方和证书。严格比较会区分正因子与可能取零的非负因子。

## [0.1.1] - 2026-12-13

此版本将工具链更新至 RSSN 0.3.1。

### 语言与类型检查

- Prelude 新增持久化有序映射 `Map<k, v>`，与 `Set` 一同导出。嵌套张量支持 `flatten`，符号表达式可用 `subst_all` 同时替换多个变量。
- 显式 `forall` 注解绑定自身的类型参数，`do` 块中的局部 `let` 支持泛化。回调检查保留更精确的返回形状，同时校验输入类型和物理量纲。
- `..=` 切片可省略边界，缩进的变体声明可省略首个竖线，浮点指数可带分隔符。解析器拒绝空记录更新，格式化保留块内及匹配分支上的注释。
- 导入遵循选择性导出与局部别名。包查找支持相对路径、小写及蛇形模块名。诊断标出导入位置、重复绑定、未闭合括号和预期与实际形状。

### 符号推理与 RSSN

- AST 解释器与 Core IR 共享 `assuming` 作用域、`Prop`、`@predicate`、`@theorem` 和已验证重写的证明上下文。`prove_report` 解释未决目标。多项式证明支持分情况搜索，回放平方和、CAD 与有理 Bernstein 证书。[符号计算指南](examples/SYMBOLIC_GUIDE.zh-CN.md)
- 可调用对象的 `@contract` 条件经别名、泛型转发和内核注册后仍有效。静态事实可消解已证条件，原生标量特化校验机器级前提和返回值事实。
- 测度构造与诊断覆盖依赖边界、加权乘积、有限联合分布、积分换序和收敛性。[微积分参考](spec/08-stdlib.md)
- [算子清单](tools/rssn-api-audit/RSSN-COVERAGE.md) 从 6,255 项增至 6,373 项，领域模块中的类型化接口从 2,120 项增至 2,264 项，其余 4,109 项提供动态封装。新增认证复根、延拓、Taylor 导数、可复用子空间的 Krylov 方法、振荡积分和[自适应积分](examples/native_adaptive_quadrature.aev)接口。
- 拓扑、对称性、李代数和混沌模块为可选参数提供独立的类型化调用。`fp_group_words` 接受长度不同的关系词。无权图最短路径逐行返回顶点、距离与前驱。`rur` 将符号分量保留在同一会话中。

### 单位与数值行为

- 单位语法支持按上下文识别英寸 `in`、百分号、中点乘法、带括号的数值因子、有理幂及比特和字节的 IEC 前缀。温度换算使用精确有理数，角度换算保留符号 π 因子。
- 仿射点支持插值、最值、基准单位转换和减去差值。`delta_to` 拒绝点值。空和保留量纲，含零长度轴的张量保留形状。
- 十进制运算、`round`、`log2`、`log10`、`atan2` 与 `hypot` 改善精确输入的精度。`approx` 支持 Float 和容差。大参数 Bessel 函数使用 Payne–Hanek 约化。奇异矩阵求解和求逆会报错。
- 范数支持一般正阶数，最值运算处理 NaN 时不再依赖操作数顺序。负数阶乘报告定义域错误。`solve_complex` 接受复系数并返回可逐个使用的根。

### 迁移与工具链

- RSSN 桥接层在支持向量扩展的 RISC-V 主机上报告 RVV。直接使用 Cargo 构建时遵循目标平台的 CPU 基线。生成的参考文档保留 Markdown 标题层级，并移除仅 Rust 可解析的链接。

- 支持离线阅读双语教程、架构手册和语言规范，为本地包生成独立 HTML 索引，并按版本浏览已缓存的依赖文档。单文件和多页版均支持离线渲染 Mermaid 图表。
- 需要原顶点排列时请用 `graph_canonical_labeling`，`graph_canonical_form` 返回规范编号。用 `mode_option` 和 `primitive_root_option` 处理无结果情况。矩阵加法和乘法至少需要两个操作数。特征值可保留符号句柄。
- `check` 与 `run` 校验 `main`，返回 `Err` 时写入标准错误并以非零状态退出。`rng` 和 `sample_n` 的种子混合方式变更，依赖旧序列的快照需重新生成。
- REPL 支持前置注释和空行。编辑器高亮 `assuming` 和 `where`，LSP 增加定理与契约悬浮提示及假设修复。API 文档展示构造器、字段和别名定义。更新 Zed 运行项测试以及 JetBrains 和 VS Code 打包工具。
- 注册表支持无过期时间的签名，Windows 安装脚本遵循自定义目录。Bazel 和 CI 对有大小限制的 `.aevi` 缓存解码开展模糊测试，并用 `//:attributions_check_test` 检查许可声明。依赖升级后用 `//:refresh_attributions` 重新生成声明。
- 更新 Rust、平台与编辑器锁文件，升级至 Gradle 9.9.4 和 LSP4IJ 0.30.3，并更新 VS Code 打包工具链。两个项目均保留 num-bigint 0.4.8 以兼容 BigRational。

## [0.1.0]

Aevia 首个正式版本包含科学计算语言、配套工具和包注册中心。工具链使用 RSSN 0.3.0。

### 新增

- 物理量纲是类型的一部分。同一程序可以使用带单位字面量、精确与近似算术、符号微分和数值求值。语言提供带类型的记录、代数数据类型、模块、模式匹配和显式 `IO`。[语言规范](spec/README.md)
- 稠密与稀疏张量通过 RSSN 支持带量纲的线性代数、统计与仿真。经检查的 AST 和 Core IR 对复数幂一致采用主值，两条路径均支持显式并行计算，部分操作可用原生 JIT 或设备加速。浮点张量求和精确累积后只舍入一次，整数极值按精确数值比较。[数值指南](examples/NUMERICAL_GUIDE.zh-CN.md)
- 完整示例从模型或输入数据出发，给出经验证的结果。阻尼弹簧将数值轨迹与解析解对照并导出数据和图表，矩阵 Riemann–Hilbert 示例验证割线两侧的解，点云测量用独立的八边形几何计算检验持久区间。[科学计算工作流](examples/README.zh-CN.md)
- CLI 提供 REPL、类型检查、格式化、静态检查、测试、文档与调试。全项目检查会报告无法读取的源码路径。受支持的编辑器可通过 LSP 和 DAP 提供即时诊断、导航、补全、断点与单步调试。[编辑器支持](editors/README.zh-CN.md)
- 锁文件记录包依赖，工具链可按版本并存并配套切换 CLI、语言服务器与包客户端。从项目子目录添加本地依赖时，以项目根目录为基准记录路径。模块缓存可在多次运行之间复用仍然有效的依赖检查结果。安装脚本验证 SHA-256 校验和，也可通过 GitHub CLI 验证发布证明。[安装](README.zh-CN.md#安装与运行) · [包管理](platform/manuals/book/zh/10-modules-and-packages.md)
- 注册中心支持签名发布与撤回、归档校验、包搜索和托管 API 文档。透明日志记录发布与密钥事件。教程、语言规范和标准库参考均提供中英版本。[平台指南](platform/README.zh-CN.md)
- 配置隔离工作进程后，可在浏览器演练场运行和测试示例。无根工作进程会先在沙箱内验证运行环境，再接收请求。部署指南涵盖注册中心、PostgreSQL 和可选的工作进程。[演练场与部署](platform/docs/DEPLOY.zh.md)

[未发布]: https://github.com/Apich-Organization/aevia/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/Apich-Organization/aevia/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Apich-Organization/aevia/releases/tag/v0.1.0
