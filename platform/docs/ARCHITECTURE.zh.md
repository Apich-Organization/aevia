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
