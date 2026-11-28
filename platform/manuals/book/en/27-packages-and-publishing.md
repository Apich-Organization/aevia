# Packages and publishing

Aevia separates local project management (`aevia`) from signed registry operations (`aevia-pkg`). Every package is described by `aevia.toml` and pinned deterministically by `aevia.lock`.

## Initialize and manage a package

Create a new project scaffold with `aevia init`:

```console
aevia init optics-lab
cd optics-lab
aevia test src/main.aev
```

`aevia init` creates `aevia.toml`, `src/main.aev`, and `aevia.lock`. Manage dependencies with `aevia add` and `aevia update`:

```toml
[package]
name = "optics-lab"
version = "0.1.0"
edition = "2026"
license = "Apache-2.0"

[dependencies]
# resolved from the sparse registry index or local path
```

```console
aevia add physical-constants@^1.0
aevia update
```

Keep your library modules cleanly separated from executable entry points so downstream callers can import dimensioned functions without running side effects.

```aevia,run
module Optics

fn snell_sin_theta2(n1: Float, n2: Float, sin_theta1: Float): Result<Float, String> =
    let s = (n1 / n2) * sin_theta1
    if abs(s) <= 1.0 then Ok(s)
    else Err("total internal reflection")

test "air to glass refracts cleanly" =
    match snell_sin_theta2(1.0, 1.5, 0.6) with
    | Ok(v) -> abs(v - 0.4) < 1e-12
    | Err(_) -> false

fn main(): IO Unit = do
    println(snell_sin_theta2(1.0, 1.5, 0.6))
    println(snell_sin_theta2(1.5, 1.0, 0.9))
```

## Sign and publish with `aevia-pkg`

Publishing a package to the Aevia registry uses a challenge-response signed statement (`aevia-publish-v1`) recorded in PostgreSQL's append-only transparency log:

1. **Authenticate**: `aevia-pkg login` completes the device-login flow and stores your session token.
2. **Register a signing key**: Upload your Ed25519 or OpenPGP public key via `aevia-pkg keys add`.
3. **Package & verify**: `aevia-pkg publish` builds a deterministic tarball, computes its SHA-256 digest, requests a one-time nonce challenge from the registry, signs the canonical statement, and uploads both.
4. **Docs generation**: Once committed, the registry's background docs queue (`docs_queue.rs`) extracts `##` doc comments using `aevia-doc` and publishes sanitized HTML without executing package code.

```console
aevia-pkg login
aevia-pkg publish --dry-run
aevia-pkg publish
```

> **Tip:** Run `aevia check`, `aevia test --doc`, `aevia lint`, and `aevia-pkg publish --dry-run` in CI before tagging a release so every published version arrives with verified doctests and clean documentation.
