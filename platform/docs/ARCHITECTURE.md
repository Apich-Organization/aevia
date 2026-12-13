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

## From source to reader

Run the server from `platform/` or set absolute paths. The chapter list for a request comes from one published snapshot.

| Input | Default | Reader |
| --- | --- | --- |
| `AEVIA_SPEC_DIR` | `../spec` | Chinese chapters at the root and English under `en/` |
| `AEVIA_MANUALS_DIR` | `manuals` | `book/` and `architecture/`, each with `en/` and `zh/` |
| `AEVIA_STDLIB_DOCS_DIR` | `stdlib-docs` | Generated module pages and `stdlib-docs.json` |

The reloader samples every two seconds and waits for two matching observations before loading a change. It validates the candidate before publishing it. A broken update leaves the last accepted snapshot available. When a translation is missing, compare chapter filenames in both languages and inspect the server log. Replacing the standalone specification HTML does not update the server's Markdown sources.

Published packages take a separate path. The registry records a release and queues documentation work. Check the package version and worker logs if only a package page is stale. Reading a manual requires no execution worker. Running an example sends a separate request to the playground, which needs its own execution environment.
