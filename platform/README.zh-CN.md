# Aevia 平台

[English](README.md)

平台提供包注册中心、托管包文档、语言规范和 Aevia 教程。`platform/` 是独立的 Cargo 工作区（`platform/Cargo.toml`），包含 `aevia-pkg` 客户端、Rust 服务端、PostgreSQL 查询、文档渲染器和 HTML 页面。

| 所需内容 | 入口 |
| --- | --- |
| 学习语言 | [Aevia 教程](manuals/book/zh/01-getting-started.md) · [交互版](https://aevia.apich.org/book?lang=zh) |
| 查询库、函数或单位 | [标准库概览](../spec/08-stdlib.md) · [托管包文档](https://aevia.apich.org/docs?lang=zh) |
| 查找或发布包 | [注册中心](https://aevia.apich.org/crates?lang=zh) · [命令行指南](https://aevia.apich.org/cli?lang=zh) |
| 了解系统设计 | [语言规范](../spec/README.md) · [架构](manuals/architecture/zh/05-registry.md) |
| 运维或集成注册中心 | [部署](docs/DEPLOY.zh.md) · [HTTP API](docs/API.zh.md) · [安全](docs/SECURITY.zh.md) |

## 安装语言工具

发布安装脚本需要支持 `gh release verify-asset` 的 GitHub CLI，并提前运行 `gh auth login`。在仓库根目录执行对应系统的安装命令：

```sh
sh platform/install.sh --version 0.1.0-beta.1
```

```powershell
.\platform\install.ps1 -Version 0.1.0-beta.1
```

默认渠道为 `stable`（每日构建使用 `--channel nightly` 或 `-Channel nightly`）。Linux 与 macOS 默认安装至 `~/.aevia`，Windows 默认安装至 `%LOCALAPPDATA%\aevia`，可通过 `AEVIA_HOME`、`--home` 或 `-HomeDirectory` 覆盖。使用 `--no-activate` / `-NoActivate` 可并行安装并保留当前活动工具链；使用 `--no-path` / `-NoPath` 可跳过 `PATH` 和 Shell 补全配置。[Linux 与 macOS 安装脚本](install.sh) · [Windows 安装脚本](install.ps1)

## 开发注册中心

在仓库根目录运行 `bazel run //:platform_dev -- run` 可在 `http://127.0.0.1:8080` 启动注册中心（可通过 `AEVIA_BIND` 和 `AEVIA_BASE_URL` 覆盖）。脚本优先使用 Podman（也支持 Docker），在 `127.0.0.1:55432` 启动名为 `aevia-dev-db` 的 PostgreSQL 18 容器，将本地归档写入 `platform/target/packages`，并从仓库 `spec/` 读取语言规范。仅需数据库时运行 `bazel run //:platform_dev -- up` 并输出环境变量（`platform/scripts/dev.sh` 转发到此目标）。

[`Cargo.toml`](Cargo.toml) 声明了最低支持的 Rust 版本。使用 `bazel run //:registry_image -- --tag localhost/aevia/registry:0.1.0` 构建注册中心镜像。

```sh
bazel test //:platform_unit_test
AEVIA_TEST_DATABASE_URL=postgres://aevia:aevia@127.0.0.1:55432/aevia \
    bazel test --test_env=AEVIA_TEST_DATABASE_URL //:platform_test
```

数据库集成测试需要 PostgreSQL 18 及创建模式的权限（每项测试使用独立模式，并为 OpenPGP 发布测试创建一次性签名密钥）。
