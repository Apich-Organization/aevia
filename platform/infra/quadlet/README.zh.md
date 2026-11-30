# 使用 Quadlet 运行注册中心

[English](README.md) · [中文部署指南](../../docs/DEPLOY.zh.md)

Quadlet 通过无根 Podman 和 systemd 运行与 Compose 栈相同的注册中心、数据库和 TLS 代理（每台主机仅选择一种服务管理方式）。单元配置将 Caddy 与注册中心置于边缘网络，将注册中心与 PostgreSQL 置于独立的内部网络。

## 安装

以无根 Podman 用户身份在 `platform/infra/quadlet` 目录下执行。镜像构建需要 Bazel 及相邻的 RSSN 检出目录；若 Aevia 检出位置不在 `~/aevia`，请调整 `aevia-registry.container` 中的只读挂载路径。

```sh
umask 077
mkdir -p ~/.config/containers/systemd ~/.config/aevia
mkdir -p ~/.local/share/aevia/caddy/data ~/.local/share/aevia/caddy/config
cp aevia*.network aevia*.volume aevia*.container ~/.config/containers/systemd/
cp ../.env.example ~/.config/aevia/aevia.env
cp ../Caddyfile ~/.config/aevia/Caddyfile
${EDITOR:-vi} ~/.config/aevia/aevia.env
```

在 `~/.config/aevia/aevia.env` 中将 `AEVIA_BASE_URL` 设为公开访问地址，将 `AEVIA_SESSION_SECRET` 替换为 `openssl rand -hex 32` 的输出，并在 `DATABASE_URL` 中使用内部网络主机名 `db`。在 `~/.config/aevia/db.env` 中配置匹配的 `POSTGRES_USER`、`POSTGRES_PASSWORD` 和 `POSTGRES_DB`（文件权限设为 `600`）。如需自定义 TLS 域名或 ACME 邮箱，可在 `~/.config/aevia/caddy.env` 中设置 `AEVIA_DOMAIN` 和 `AEVIA_ACME_EMAIL`（缺省时使用 `Caddyfile` 默认值）。

```sh
../deploy.sh build
(cd ../../.. && bazel run //:postgres_image)
systemctl --user daemon-reload
systemctl --user start aevia-caddy.service
systemctl --user status aevia-db.service aevia-registry.service aevia-caddy.service
```

启动 `aevia-caddy.service` 会通过依赖自动拉起注册中心和数据库。注册中心在 `127.0.0.1:8080` 暴露本地检查端口，PostgreSQL 仅在内部网络可达。如需登出后继续运行请启用用户 linger，使用 `journalctl --user -u aevia-registry.service -f` 查看日志。

更新镜像后，运行 `../deploy.sh build` 并执行 `systemctl --user restart aevia-registry.service`。语言规范、标准库参考与手册会从只读挂载自动刷新。可选的教程代码运行使用独立的[工作进程部署](../../docs/DEPLOY.zh.md#启用教程运行功能)。

## 备份

保持 `aevia-db.service` 运行并停止注册中心（`systemctl --user stop aevia-registry.service`），以获取一致的 SQL 转储与归档备份：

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

完成后执行 `systemctl --user start aevia-registry.service` 重启服务。请将备份异地保存并演练恢复：恢复 SQL 前先将转储解压到私有临时文件再传入 `psql -X --single-transaction --set ON_ERROR_STOP=1 --file=-`，并在注册中心停止时将归档文件恢复到对应的命名 Podman 卷。另见[备份与恢复](../../docs/DEPLOY.zh.md#备份恢复与升级)。
