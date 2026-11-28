# Aevia platform

[简体中文](README.zh-CN.md)

The platform serves the package registry, hosted package documentation, the language specification, and the Aevia Book. The separate Cargo workspace (`platform/Cargo.toml`) includes the `aevia-pkg` client and the registry's Rust server, PostgreSQL queries, documentation renderer, and HTML views.

| Read | Open |
| --- | --- |
| Learn the language | [The Aevia Book](manuals/book/en/01-getting-started.md) · [Interactive edition](https://aevia.apich.org/book?lang=en) |
| Look up a library, function, or unit | [Standard library](stdlib-docs/stdlib.md) · [Hosted package docs](https://aevia.apich.org/docs) |
| Find or publish a package | [Registry](https://aevia.apich.org/crates) · [CLI guide](https://aevia.apich.org/cli) |
| Understand the system | [Language specification](../spec/en/README.md) · [Architecture](manuals/architecture/en/05-registry.md) |
| Operate or integrate the registry | [Deployment](docs/DEPLOY.md) · [HTTP API](docs/API.md) · [Security](docs/SECURITY.md) |

## Install the language tools

The release installers require GitHub CLI with `gh release verify-asset` and a session from `gh auth login`. Run the installer for your OS from the repository root:

```sh
sh platform/install.sh --version 0.1.0-beta.1
```

```powershell
.\platform\install.ps1 -Version 0.1.0-beta.1
```

The default channel is `stable` (`--channel nightly` or `-Channel nightly` for daily builds). Linux and macOS install to `~/.aevia`; Windows installs to `%LOCALAPPDATA%\aevia`. Override with `AEVIA_HOME`, `--home`, or `-HomeDirectory`. Pass `--no-activate` / `-NoActivate` to keep your active toolchain, and `--no-path` / `-NoPath` to skip `PATH` and shell completion changes. [Linux and macOS installer](install.sh) · [Windows installer](install.ps1)

## Develop the registry

From the repository root, run `bazel run //:platform_dev -- run` to start the registry at `http://127.0.0.1:8080` (override with `AEVIA_BIND` and `AEVIA_BASE_URL`). The script prefers Podman (also supports Docker), starts a PostgreSQL 18 container (`aevia-dev-db` on `127.0.0.1:55432`), stores archives in `platform/target/packages`, and reads `spec/`. Use `bazel run //:platform_dev -- up` to start only the database and print environment exports (`platform/scripts/dev.sh` forwards to this target).

[`Cargo.toml`](Cargo.toml) declares the minimum supported Rust version. Build the registry image with `bazel run //:registry_image -- --tag localhost/aevia/registry:0.1.0`.

```sh
bazel test //:platform_unit_test
AEVIA_TEST_DATABASE_URL=postgres://aevia:aevia@127.0.0.1:55432/aevia \
    bazel test --test_env=AEVIA_TEST_DATABASE_URL //:platform_test
```

Database integration tests require PostgreSQL 18 with schema-creation privileges (each test uses an isolated schema and creates a disposable OpenPGP signing key for publish tests).
