# Aevia 与 RSSN 系统架构

Aevia 是检查量纲的科学计算语言。RSSN 为它提供符号和数值引擎，同时也提供独立的 Rust 和 C API。平台分发工具链，索引已签名的包，并提供规范、库参考和手册。

| 边界 | 输入 | 输出 |
|---|---|---|
| Aevia 前端 | UTF-8 源码与解析后的导入 | 已定型模块、量纲证据与诊断 |
| Aevia 运行时 | 已检查模块、参数与执行选项 | 值、IO 效果和诊断 |
| RSSN 内核 | 项或类型化值、算子签名与配置 | 约简项、数值与结构化结果 |
| 注册表 | 已验证的发布包及元数据 | 版本化归档、索引、透明日志与生成文档 |
| 教程执行服务 | 简短的独立程序 | 有上限的输出、错误与退出状态 |

## 仓库与依赖结构

从源码构建时两个项目位于相邻目录。语言 Cargo 工作区包含编译器、工具和适配器。平台使用独立 Cargo 工作区和锁文件，引用语言中的解析、包解析和文档工具。发布包时生成文档用的是语言自身的解析器，因此生产注册表可以生成文档而不链接数值引擎。

RSSN 管理算子标识和科学元数据。Aevia 定义语法、语言类型与运行行为。平台负责包协议和部署协议。新增 RSSN 算子通常只需类型或明确的动态边界，不需要修改语言解析器。

## 按入口阅读

- [语言流水线](02-language-toolchain.md)跟踪文件从源码到执行，以及编辑器请求如何定位源码。
- [RSSN 引擎](03-rssn-engine.md)说明项的哈希驻留、重写和提取。
- [内核约定](04-abi-and-persistence.md)说明清单、量纲与二进制兼容。
- [注册表](05-registry.md)说明包、文档和执行隔离。
- [运行维护](06-operations.md)说明部署、备份及多语言文档服务。
- [质量与交付](07-quality-and-delivery.md)说明持续验证与发布产物。

[语言规范](/spec?lang=zh)定义对使用者可见的语义，架构手册描述实现边界和运行行为。

## 运行时与进程边界

```mermaid
flowchart TD
    subgraph Lang["语言与工具链 (Cargo.toml)"]
        Src["源码文件或编辑器缓冲区"] --> Front["aevia-resolve + aevia-syntax + aevia-types/dim"]
        Front --> Checked["CheckedModule (.aevi 磁盘缓存)"]
        Checked --> IR["aevia-ir (ANF + BooleanFacts)"]
        IR --> Eval["aevia-core (eval_ir / Cranelift JIT / wgpu)"]
        Eval <-->|"受检查的值与 HostWitness"| RSSN["RSSN 会话 (aevia-rssn)"]
    end

    subgraph Platform["平台与注册表 (platform/Cargo.toml)"]
        Client["浏览器或 aevia-pkg"] --> Proxy["HTTPS 公共来源 -> Axum 注册中心"]
        Proxy --> PG["PostgreSQL 目录与透明日志"]
        Proxy --> Store["持久归档存储"]
        Proxy --> DocsQ["包文档队列 (aevia-registry-docs)"]
        Proxy --> Mounts["挂载规范、标准库与手册快照"]
        Proxy --> Worker["私有执行服务 -> Rootless Podman"]
    end
```

上下两条流程通过路径依赖共用包和文档语法，交接点是签名归档和生成的接口。注册中心从已发布包提取注释来渲染文档。教程执行器在独立入口编译执行本次提交的源码。开发者的解释器保留本地权限和内核对象，教程执行器为每个程序建立独立的受限进程。

CLI 从入口文件和模块解析上下文开始。LSP 叠加编辑器中尚未保存的内容，然后复用检查流程和诊断位置规则。DAP 在程序运行时查询帧和值。静态检查通过的文件仍可能在执行时产生错误，这时由调试器报告。

## 权威数据与产物

| 产物 | 权威来源 | 使用方 |
|---|---|---|
| 语言行为 | 双语规范与可执行用例 | CLI、编辑器和用户 |
| 算子签名及可用性 | RSSN 安装的算子表及生成清单 | Aevia 适配器、C 宿主和文档 |
| 包身份与字节 | 版本记录、签名声明与归档摘要 | 解析器、下载及透明日志 |
| 官方文档 | 挂载源码与生成的标准库目录 | 网页、独立 HTML 和 Markdown 读者 |
| 发布身份 | Git 提交、目标三元组、锁文件与不可变附件 | 安装器与部署操作者 |

模块缓存可重新计算，发布归档可重新校验，包数据库恢复需与归档存储配对。这些产物的生命周期分别由消费方决定。

## 跟踪一次计算

以[下落时间程序](/book/01-getting-started?lang=zh)为例，同一份源码可以帮助区分三类问题。

| 现象 | 优先检查的边界 | 复现步骤 |
|---|---|---|
| 函数要求长度，却传入了时间 | 源码位置与类型约束 | 执行 `aevia check fall.aev`，查看 `E0401` 标出的实参。 |
| 检查成功，但比例关系错误 | 先检查模型，再检查求值 | 执行 `aevia test fall.aev`，比较 `aevia --backend ast run fall.aev` 与 `aevia --backend ir run fall.aev`。 |
| 本地运行成功，浏览器无法执行 | 注册表配置、工作进程与沙箱 | 修改模型前，先核对提交的单文件内容与执行服务状态。 |

编辑器检查的可能是尚未保存的缓冲区。比较 CLI 输出前先保存。报告语言与内核交界处的差异时，同时记录 Aevia 和 RSSN 的版本或提交。

## 源码入口

文件执行从 `crates/aevia-core/src/driver.rs` 进入，编辑器请求从 `crates/aevia-lsp/src/server.rs` 进入。语言与内核交接处分别是 `crates/aevia-rssn/src/kernel.rs` 和 RSSN 的 `src/api/mod.rs`、`src/kernel/call.rs`。平台路由入口是 `platform/crates/aevia-registry-server/src/lib.rs`，数据库操作、Markdown 渲染与 HTML 视图分属不同的 crate。 [注册中心内部结构](05-registry.md) · [部署与生命周期](06-operations.md)
