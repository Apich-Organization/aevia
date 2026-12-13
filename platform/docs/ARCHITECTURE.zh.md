# 注册表架构

[English](ARCHITECTURE.md)

平台工作区（`platform/Cargo.toml`）包含包命令行工具（`aevia-pkg`）、Axum 注册表服务器（`aevia-registry-server`）、PostgreSQL 持久化层（`aevia-registry-db`）、Leptos SSR 视图（`aevia-registry-web`）以及经过净化的文档渲染器（`aevia-registry-docs`）。它仅从语言工作区链接 `aevia-syntax`、`aevia-doc` 和 `aevia-resolve`，不链接 RSSN 数值引擎。

```mermaid
flowchart LR
    CLI["aevia-pkg / Browser"] --> Axum["aevia-registry-server (Axum)"]
    Axum --> Core["aevia-registry-core (statement, tarball, index, signature)"]
    Axum --> DB["aevia-registry-db (PostgreSQL catalogue + transparency log)"]
    Axum --> Store["storage.rs (SHA-256 tarball store)"]
    Axum --> DocsQ["docs_queue.rs -> aevia-registry-docs (aevia-doc + ammonia)"]
    Axum --> Web["aevia-registry-web (Leptos SSR)"]
    Axum --> Reload["reload.rs (spec, manuals, stdlib snapshots)"]
    Axum --> Sandbox["playground.rs -> Rootless Podman Worker"]
```

## 详细章节

- [包注册表与文档](https://aevia.apich.org/architecture/05-registry?lang=zh) · [平台运行维护](https://aevia.apich.org/architecture/06-operations?lang=zh) · [RSSN 图、规则与数值后端](https://aevia.apich.org/architecture/03-rssn-engine?lang=zh) · [后端选择与性能分析](https://aevia.apich.org/book/12-parallel-and-profiling?lang=zh)
- 源码版本见[架构手册](../manuals/architecture/zh/05-registry.md)。

## 从源文件到读者

从 `platform/` 启动服务，或配置绝对路径。每次请求从同一份已发布快照读取章节列表。

| 输入 | 默认路径 | 内容 |
| --- | --- | --- |
| `AEVIA_SPEC_DIR` | `../spec` | 根目录存放中文规范，`en/` 存放英文规范 |
| `AEVIA_MANUALS_DIR` | `manuals` | `book/` 和 `architecture/` 各含 `en/` 与 `zh/` |
| `AEVIA_STDLIB_DOCS_DIR` | `stdlib-docs` | 生成的模块页面和 `stdlib-docs.json` |

重载器每两秒采样一次，连续两次观察到相同的变更才读取文件。候选快照通过验证后才会发布。更新失败时仍可读取上次通过验证的快照。遇到缺失译文时，先核对两种语言的章节文件名，再查服务日志。替换独立版规范 HTML 不会更新服务读取的 Markdown 源文件。

已发布包走另一条路径。注册表记录发布版本并将文档任务加入队列。若只有包页面未更新，检查版本与工作进程日志。阅读手册无需运行执行服务。点击运行示例会单独请求在线实验环境，后者需要配置执行进程。
