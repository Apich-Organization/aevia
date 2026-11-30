# Registry security

[简体中文](SECURITY.zh.md)

## Publication and signing

The registry issues a five-minute statement for each requested publish or yank. A publish statement binds the package name, version, and SHA-256 digest. It is authorised by a registered signing key, and the nonce can be consumed once. PostgreSQL commits the version, dependency metadata, and transparency entry together after the archive is durably installed. A client can verify the stored archive against the signature and the digest, including for a yanked release. [HTTP API](API.md)

OpenPGP supports signing subkeys certified by the registered primary key. New actions require a current certificate and signing key. The registry evaluates the certificate supplied at binding time. If a key is compromised, revoke its binding in the account page. A retired key remains available for historical verification. To reactivate it, its original publisher must approve a fresh device request created after revocation. Binding and revocation each commit together with their transparency log entry. A signed publish or yank also holds a shared lock on its active key through commit, so the log records that operation and a concurrent revocation in commit order. SSH signatures use Ed25519 and the `aevia` SSHSIG namespace. [OpenPGP specification](https://www.rfc-editor.org/rfc/rfc9580.html)

Package archives are bounded by compressed size, decompressed size, and entry count. Entry names are validated for portable relative paths. Documentation builds parse source as data and never execute package code. The site sanitizes all package Markdown and restricts its browser content policy to same-origin scripts and styles.

## Identity and sessions

GitHub and ORCID verify publisher identity. OAuth state is bound to the initiating browser by a provider-specific cookie and is consumed on callback. Browser sessions expire after 30 days. New sessions store an HMAC-derived lookup key in PostgreSQL, with the random session value held in a host-only HTTPS cookie. Session cookies use `HttpOnly`, `SameSite=Lax`, and `Secure` on HTTPS. Browser mutations also check request origin. The API for signed publication and yanking accepts signing-key proofs independently of browser sessions.

GitHub account and organization bindings use numeric provider IDs. The Aevia namespace stays with its original publisher row when a GitHub login changes. Organization grants require active membership and App installation access for the same numeric organization ID. Starting a new check clears previous grants. A completed check grants access for at most one day. [Legacy GitHub binding procedure](DEPLOY.md#bind-legacy-github-accounts-during-upgrade)

Requests to challenge, publish, sign-in, device, resolver, and execution endpoints have per-client and service-wide limits. Clients reaching a request limit receive HTTP 429 and a `Retry-After` value. Configure forwarded addresses only behind a proxy that overwrites the incoming address header. [Deployment](DEPLOY.md)

## Tutorial execution

Execution is optional. A dedicated worker accepts authenticated requests from the registry, then runs each source file in a fresh rootless Podman container with no network or shared host mounts. The worker enforces input, output, time and concurrency limits. The container constrains CPU, memory, processes, and writable storage, and the interpreter starts with an empty Aevia capability set. The registry remains separate from the worker’s Podman socket and filesystem. [Worker deployment](DEPLOY.md#enable-book-execution)

The development launcher can also start a local Aevia interpreter for trusted source when the registry listens on loopback and its advertised origin is local. The interpreter runs under the developer’s OS account. Keep it off reverse proxies and tunnels. Use the Podman worker described above for public execution.

## Dependency audit for 0.1.0

The OpenPGP and passkey verification paths compile `crypto-bigint 0.5.5` and `rsa 0.9.10`. Their timing advisories concern operations on secret values. The registry verifies public keys and signatures. The package client delegates private-key signing to GnuPG or OpenSSH. The current OpenPGP dependency, `pgp 0.21.1`, still selects the affected dependency lines. Recheck these paths when changing key handling or upgrading OpenPGP. [RustSec on crypto-bigint](https://rustsec.org/advisories/RUSTSEC-2026-0387) · [RustSec on rsa](https://rustsec.org/advisories/RUSTSEC-2023-0071)

The registry enables SQLx’s PostgreSQL driver. Cargo also resolves its optional SQLite driver in the lockfile. The platform build does not select `libsqlite3-sys 0.30.1` or open SQLite files. [RustSec on SQLite](https://rustsec.org/advisories/RUSTSEC-2026-0459)

## Transparency and reporting

The append-only log links each entry to the previous entry’s hash. Retain a known head hash to check for changes to previously recorded history. The log gives readers a way to compare published history across observations. [Registry design](../manuals/architecture/en/05-registry.md)

Report vulnerabilities privately through the repository’s [security reporting channel](../../SECURITY.md).
