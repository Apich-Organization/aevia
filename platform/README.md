# Aevia platform

[简体中文](README.zh-CN.md)

Start with the [Playground](https://aevia.apich.org/playground?lang=en). Choose **Hello & Units** and run it to see how long a body takes to fall 3.2 m. Select **Test** to check the one-second case at 4.903325 m. The 3.2 m case takes about 0.808 s. Download `main.aev` and run `aevia run main.aev` or `aevia test main.aev` to repeat the calculation or test on your machine. [Example source](crates/aevia-registry-web/examples/hello_units.aev)

| Task | Entry point |
| --- | --- |
| Learn the language | [The Aevia Book](manuals/book/en/01-getting-started.md) · [Interactive edition](https://aevia.apich.org/book?lang=en) |
| Look up a library, function or unit | [Standard library](stdlib-docs/stdlib.md) · [Language specification](../spec/en/README.md) |
| Find, verify or publish a package | [Package registry](https://aevia.apich.org/crates) · [CLI guide](https://aevia.apich.org/cli) · [Hosted package docs](https://aevia.apich.org/docs) |
| Integrate or operate the registry | [HTTP API](docs/API.md) · [Deployment](docs/DEPLOY.md) · [Security](docs/SECURITY.md) |
| Check service availability and incident updates | [Service status](https://status.apich.org) |

The publisher signs a statement that names the package, version and archive digest. Readers can verify those same bytes with `aevia-pkg verify owner/name@version`. In the default configuration, a separate job reads the published sources and renders documentation for that version. [Registry architecture](manuals/architecture/en/05-registry.md)

```mermaid
flowchart LR
    CLI["aevia-pkg"] -->|"Signed release"| Registry
    Registry -->|"Verified digest"| Archive["Archive storage"]
    Registry -->|"Version and log entry"| DB["PostgreSQL"]
    Browser -->|"Book and Playground"| Registry
    Registry -->|"Optional execution"| Worker["Isolated Podman worker"]
```

## Install the language tools

Both installers verify the SHA-256 checksum. If GitHub CLI supports `gh release verify-asset`, they also verify the release attestation. On Unix, automatic version lookup uses Python 3 or GitHub CLI. From the repository root, run the command for your OS:

```sh
sh platform/install.sh --version 0.1.0
```

```powershell
.\platform\install.ps1 -Version 0.1.0
```

The default channel is `stable` (`--channel nightly` or `-Channel nightly` for daily builds). Linux and macOS install to `~/.aevia`; Windows installs to `%LOCALAPPDATA%\aevia`. Override with `AEVIA_HOME`, `--home`, or `-HomeDirectory`. Pass `--no-activate` / `-NoActivate` to keep your active toolchain, and `--no-path` / `-NoPath` to skip `PATH` and shell completion changes. [Linux and macOS installer](install.sh) · [Windows installer](install.ps1)

## Read offline

Start with [the first program](manuals/book/en/01-getting-started.md), follow the [compiler and runtime](manuals/architecture/en/02-language-toolchain.md), then look up the [language rules](../spec/en/00-overview.md). With a registered toolchain or from the repository root, try

```sh
aevia docs --local --section book --lang zh --open
aevia docs --local --section architecture --lang en --open
aevia docs --local --section spec --lang zh --open
```

Remove `--open` to print the path. Inside any package, run `aevia docs --local . --open`. For an already fetched dependency use `aevia docs --local owner/name@1.2.3 --open` with its actual name and version. To share the result, run `aevia doc --out api` and copy `api/index.html`. See [offline exports](docs/book-export.md) for editions with interactive diagrams.

## Develop the registry

Run `bazel run //:platform_dev -- run` from the repository root and open `http://127.0.0.1:8080/playground`. The launcher starts PostgreSQL 18 with Podman or Docker, stores archives in `platform/target/packages` and starts a local interpreter for a loopback registry. This interpreter runs as your OS user. Use it for trusted local programs. A shared registry requires a separately configured rootless Podman worker to execute programs. [Worker deployment](docs/DEPLOY.md#enable-book-execution)

Use `bazel run //:platform_dev -- up` for the database alone. The command prints the environment for the server, including its session secret. The development database listens on `127.0.0.1:55432`.

[`Cargo.toml`](Cargo.toml) declares the minimum supported Rust version. Build the registry image with `bazel run //:registry_image -- --tag localhost/aevia/registry:0.1.0`.

```sh
bazel test //:platform_unit_test
AEVIA_TEST_DATABASE_URL=postgres://aevia:aevia@127.0.0.1:55432/aevia \
    bazel test --test_env=AEVIA_TEST_DATABASE_URL //:platform_test
```

Database integration tests require PostgreSQL 18 and permission to create schemas. Each test uses an isolated schema. The Bazel target creates a disposable OpenPGP signing key for the publication tests.
