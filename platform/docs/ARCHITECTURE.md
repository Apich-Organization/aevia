# Registry Architecture

[简体中文](ARCHITECTURE.zh.md)

The platform workspace (`platform/Cargo.toml`) hosts the package CLI (`aevia-pkg`), the Axum registry server (`aevia-registry-server`), PostgreSQL persistence (`aevia-registry-db`), Leptos SSR views (`aevia-registry-web`), and the sanitized documentation renderer (`aevia-registry-docs`). It links `aevia-syntax`, `aevia-doc`, and `aevia-resolve` from the language workspace without linking the RSSN numerical engine.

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

## Detailed Chapters

- [Package registry and documentation](https://aevia.apich.org/architecture/05-registry?lang=en) · [Platform operations](https://aevia.apich.org/architecture/06-operations?lang=en) · [RSSN graph, rules and numerical backends](https://aevia.apich.org/architecture/03-rssn-engine?lang=en) · [Backend selection and profiling](https://aevia.apich.org/book/12-parallel-and-profiling?lang=en)
- Source editions live in [the architecture manual](../manuals/architecture/en/05-registry.md).
