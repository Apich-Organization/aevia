# 更新日志

[English](CHANGELOG.md)

本项目的主要变更记录在此，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循[语义化版本规范](https://semver.org/lang/zh-CN/)。

## [未发布]

### 新增

- 作用域内的 `Prop` 假设、类型化证明报告与受检源码重写在 AST 和 Core IR 中共用 RSSN 证明上下文。离开作用域的化简结果保留所需前提。[符号推理指南](examples/SYMBOLIC_GUIDE.zh-CN.md)
- 源码测度构造器、换序诊断和受检换序覆盖所支持的依赖域、加权积及有限联合测度。收敛诊断区分通常、条件和绝对收敛。[微积分参考](spec/08-stdlib.md)
- `@contract` 的前置条件和带条件后置条件可随可调用值经别名、泛型转发、接口及 RSSN 算子注册传播。本机标量路径核查守卫和支持的返回事实后，才省去冗余检查。[扩展机制](spec/13-extensibility.md)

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

[未发布]: https://github.com/Apich-Organization/aevia/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Apich-Organization/aevia/releases/tag/v0.1.0
