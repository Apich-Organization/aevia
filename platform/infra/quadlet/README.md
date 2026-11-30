# Run the registry with Quadlet

[简体中文](README.zh.md) · [Deployment guide](../../docs/DEPLOY.md)

Quadlet runs the same registry, database, and edge as the Compose stack via rootless Podman and systemd (choose one service manager per host). Units use an edge network for Caddy and the registry, and a separate internal network for the registry and PostgreSQL.

## Install

Run from `platform/infra/quadlet` as the rootless Podman user. Image builds use Bazel and the adjacent RSSN checkout; adjust the read-only mount paths in `aevia-registry.container` if your Aevia checkout is outside `~/aevia`.

```sh
umask 077
mkdir -p ~/.config/containers/systemd ~/.config/aevia
mkdir -p ~/.local/share/aevia/caddy/data ~/.local/share/aevia/caddy/config
cp aevia*.network aevia*.volume aevia*.container ~/.config/containers/systemd/
cp ../.env.example ~/.config/aevia/aevia.env
cp ../Caddyfile ~/.config/aevia/Caddyfile
${EDITOR:-vi} ~/.config/aevia/aevia.env
```

In `~/.config/aevia/aevia.env`, set `AEVIA_BASE_URL` to the public origin, replace `AEVIA_SESSION_SECRET` with `openssl rand -hex 32`, and set `DATABASE_URL` with host `db` on the internal network. Put matching `POSTGRES_USER`, `POSTGRES_PASSWORD`, and `POSTGRES_DB` in `~/.config/aevia/db.env` (mode `600`). Optionally set `AEVIA_DOMAIN` and `AEVIA_ACME_EMAIL` in `~/.config/aevia/caddy.env` (defaults come from `Caddyfile`).

```sh
../deploy.sh build
(cd ../../.. && bazel run //:postgres_image)
systemctl --user daemon-reload
systemctl --user start aevia-caddy.service
systemctl --user status aevia-db.service aevia-registry.service aevia-caddy.service
```

Starting `aevia-caddy.service` brings up the registry and PostgreSQL via dependencies. The registry binds `127.0.0.1:8080` for local checks; PostgreSQL is reachable only on the internal network. Enable user linger for background persistence, and follow logs with `journalctl --user -u aevia-registry.service -f`.

To apply image updates, rebuild with `../deploy.sh build` and run `systemctl --user restart aevia-registry.service`. The specification, standard-library reference, and manuals refresh from their read-only mounts. Optional tutorial execution uses the separate [worker deployment](../../docs/DEPLOY.md#enable-book-execution).

## Back up

Stop `aevia-registry.service` (`systemctl --user stop aevia-registry.service`) while keeping `aevia-db.service` running to capture a consistent SQL dump and tarball archive:

```sh
(
  set -eu
  umask 077
  backup=$(mktemp -d ./aevia-backup.XXXXXXXX)
  trap 'rm -rf -- "$backup"' EXIT
  trap 'exit 1' HUP INT TERM
  podman exec aevia-db sh -c \
    'pg_dump --format=plain --compress=gzip:9 --no-owner --clean --if-exists -U "$POSTGRES_USER" -d "$POSTGRES_DB"' \
    > "$backup/aevia-db.sql.gz"
  podman run --rm --network=none --user 0:0 -v aevia-data:/data:ro \
    --entrypoint /usr/bin/tar localhost/aevia/registry:0.1.0 \
    --exclude='*.partial' -czf - -C /data . > "$backup/aevia-data.tar.gz"
  test -s "$backup/aevia-db.sql.gz"
  test -s "$backup/aevia-data.tar.gz"
  trap - EXIT
  printf 'Backup written to %s\n' "$backup"
)
```

Restart the registry with `systemctl --user start aevia-registry.service`. Store backups off-site and rehearse recovery: decompress the SQL dump to a private temp file before `psql -X --single-transaction --set ON_ERROR_STOP=1 --file=-`, and restore archive files into the named Podman volume with the registry stopped.
