# Platform operations

The production layout comprises a public reverse proxy, a private registry application and PostgreSQL, and durable archive storage. The optional book runner is hosted separately under a dedicated rootless Podman account. Bind databases and private execution endpoints only to their required network interfaces.

## Build and configure

Bazel builds `//:registry_server` and packages it with `//:registry_image`.
Use `//:registry_image_from_binary` when deploying an existing registry binary
from a paired release. The container builds from the supplied executable and
Compose starts the tagged image. The application uses a database URL, a
secret used to verify sessions, a public base URL, and explicit paths for
archive data and document mounts. [Deployment runbook](https://github.com/Apich-Organization/aevia/blob/main/platform/docs/DEPLOY.md)

## Roll out and check

After deployment, validate the published origin over HTTPS, the health endpoint and a registry read. Verify document pages for both languages and test an offline HTML download. If the playground is enabled, run a short sample and observe success and error handling. Confirm the registry's environment and mounts exclude the private signing and container control interfaces used by administrators and other services.

Use a pinned image and preserve PostgreSQL and archive backups. An upgrade follows its migration compatibility rules. Check restores against a separate database and a separate archive destination. Select a database and archive snapshot from the same release state, then verify the index against available archives before directing traffic to a restored service.

## Update content

The mount directories provide canonical Markdown sources, or a generated JSON reference. A poller detects changes and loads the candidate snapshot before publishing it. Stage complete directory or file replacements where possible. Keep counterpart chapter slugs the same in both languages. A failed reload leaves the last valid snapshot active and records a diagnostic for the operator.

## Service topology

```mermaid
flowchart LR
    Proxy["Public TLS Proxy"] --> Reg["Registry Listener (Axum)"]
    Reg --> PG["PostgreSQL + Durable Archives"]
    Reg --> Mounts["Read-only Spec, Stdlib & Manual Mounts"]
    Reg --> Worker["Private Worker + Bearer Token"]
    Worker --> Podman["Rootless Podman Runtime"]
```

The configured public origin controls cookie security, origin checking and generated URLs. Trust forwarded addresses only when the proxy replaces the headers. Restrict PostgreSQL and the worker to the services that use them. HTTPS sessions use host-only cookies, and authentication responses suppress caching and referrer data. A language cookie records preference. An explicit `lang` query produces a stable URL that can be shared.

## Content publication and recovery

The binary and mounted content have separate lifecycles. Put complete first-party editions in read-only mounts. A directory mount sees an atomic rename inside the directory, while an individual bind-mounted file can continue to refer to its old inode. Stage all related files first and rotate a directory pointer within the mounted tree where possible.

An independent watcher for each source runs filesystem work off the async request executor. It observes a candidate across two polls. Scans and reads are bounded. On Unix the stamp includes device, inode and change time in addition to length and modification time. The parser checks the stamp before and after loading. A successful candidate replaces a shared `Arc` under a short lock, while requests with earlier snapshots can finish. Invalid JSON, missing published spec translations or modules, and incomplete bilingual manuals preserve the last good version. Repeated identical errors are suppressed and the source is retried. A deliberate removal of a protected spec chapter or standard-library module takes effect on a fresh start.

## Trace a stale page

| Symptom | First check |
|---|---|
| A changed specification chapter is missing | Inspect `AEVIA_SPEC_DIR` and the matching file under `en/`. The standalone HTML bundle is a separate output. |
| A book chapter stays at its old revision | Under `AEVIA_MANUALS_DIR`, compare both languages' filenames in the affected manual. Look for `documentation reload deferred` in the server logs. |
| Only the standard library is stale | In `AEVIA_STDLIB_DOCS_DIR`, inspect `stdlib-docs.json` first. The loader prefers it over Markdown when both exist. |

The three watchers operate independently. Publish matching revisions together and check a known change on each route. Restarting the process discards the last good in-memory snapshot, so validate the mounted candidate before restarting.

## Acceptance tests for a deployment

Verify HTTPS and a live package query. Read matching chapters in both languages and check the standalone HTML download. Fetch `/llms.txt`, a linked Markdown chapter and `/stdlib/catalog.json`. Confirm that sitemap URLs and canonical links point to the configured public origin. Replace content in a staging deployment and verify recovery after invalid input. If the runner is enabled, test a successful program, a failing program and a timeout. Use the [deployment runbook](https://github.com/Apich-Organization/aevia/blob/main/platform/docs/DEPLOY.md) for commands and restoration. `main.rs`, `config.rs`, `reload.rs` and `state.rs` are the runtime entry points.
