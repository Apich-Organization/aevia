# Aevia 平台

[English](README.md)

打开[在线演练场](https://aevia.apich.org/playground?lang=zh)，选“入门与量纲”并运行，即可看到物体自由下落 3.2 m 需要多长时间。点击“测试”，验证从 4.903325 m 高处下落需要一秒。从 3.2 m 高处下落约需 0.808 s。下载 `main.aev` 后，可以在本机运行 `aevia run main.aev` 复算，或运行 `aevia test main.aev` 验证断言。[示例源码](crates/aevia-registry-web/examples/hello_units.aev)

| 任务 | 入口 |
| --- | --- |
| 学习语言 | [Aevia 教程](manuals/book/zh/01-getting-started.md) · [交互版](https://aevia.apich.org/book?lang=zh) |
| 查询库、函数或单位 | [标准库概览](../spec/08-stdlib.md) · [语言规范](../spec/README.md) |
| 查找、核验或发布包 | [包注册中心](https://aevia.apich.org/crates?lang=zh) · [命令行指南](https://aevia.apich.org/cli?lang=zh) · [托管包文档](https://aevia.apich.org/docs?lang=zh) |
| 集成或运维注册中心 | [HTTP API](docs/API.zh.md) · [部署](docs/DEPLOY.zh.md) · [安全](docs/SECURITY.zh.md) |
| 查看服务可用性和故障进展 | [服务状态](https://status.apich.org) |

发布者签署的声明包含包名、版本与归档摘要。读者可以用 `aevia-pkg verify owner/name@version` 核验下载的归档。默认配置下，后台任务会读取已发布源码，为该版本生成文档。[注册中心架构](manuals/architecture/zh/05-registry.md)

```mermaid
flowchart LR
    CLI["aevia-pkg"] -->|"带签名的发布请求"| Registry["注册中心"]
    Registry -->|"已验证的摘要"| Archive["归档存储"]
    Registry -->|"版本和日志条目"| DB["PostgreSQL"]
    Browser["浏览器"] -->|"教程和演练场"| Registry
    Registry -->|"可选的执行请求"| Worker["隔离的 Podman 工作进程"]
```

## 安装语言工具

两个安装脚本都会校验 SHA-256 校验和。如果本机的 GitHub CLI 支持 `gh release verify-asset`，安装脚本还会验证发布证明。在 Unix 上，自动查找版本需要 Python 3 或 GitHub CLI。在仓库根目录执行对应系统的安装命令：

```sh
sh platform/install.sh --version 0.1.0
```

```powershell
.\platform\install.ps1 -Version 0.1.0
```

默认渠道为 `stable`（每日构建使用 `--channel nightly` 或 `-Channel nightly`）。Linux 与 macOS 默认安装至 `~/.aevia`，Windows 默认安装至 `%LOCALAPPDATA%\aevia`，可通过 `AEVIA_HOME`、`--home` 或 `-HomeDirectory` 覆盖。使用 `--no-activate` / `-NoActivate` 可并行安装并保留当前活动工具链；使用 `--no-path` / `-NoPath` 可跳过 `PATH` 和 Shell 补全配置。[Linux 与 macOS 安装脚本](install.sh) · [Windows 安装脚本](install.ps1)

## 离线阅读

从[第一个程序](manuals/book/zh/01-getting-started.md)入手，沿着[编译与执行流程](manuals/architecture/zh/02-language-toolchain.md)了解实现，再查阅[语言规则](../spec/00-overview.md)。安装并注册工具链后，或在仓库根目录执行

```sh
aevia docs --local --section book --lang zh --open
aevia docs --local --section architecture --lang en --open
aevia docs --local --section spec --lang zh --open
```

省略 `--open` 可只打印路径。在任意包内运行 `aevia docs --local . --open`。对于已下载的依赖，将 `aevia docs --local owner/name@1.2.3 --open` 中的名称和版本换成实际值。若要分享文档，运行 `aevia doc --out api` 并复制 `api/index.html`。带图表渲染的版本见[离线导出](docs/book-export.zh.md)。

## 开发注册中心

在仓库根目录运行 `bazel run //:platform_dev -- run`，然后打开 `http://127.0.0.1:8080/playground`。启动器通过 Podman 或 Docker 启动 PostgreSQL 18，将归档写入 `platform/target/packages`。注册中心监听地址和站点地址均为本机回环地址时，启动器还会启动本地解释器。解释器以当前操作系统用户的身份运行，适合运行可信的本地程序。对外提供在线执行服务时，应单独配置无根 Podman 工作进程。[部署运行服务](docs/DEPLOY.zh.md#启用教程运行功能)

仅需数据库时，运行 `bazel run //:platform_dev -- up`。命令会输出服务端所需的环境变量，其中包含会话密钥。开发用数据库监听 `127.0.0.1:55432`。

[`Cargo.toml`](Cargo.toml) 声明了最低支持的 Rust 版本。使用 `bazel run //:registry_image -- --tag localhost/aevia/registry:0.1.0` 构建注册中心镜像。

```sh
bazel test //:platform_unit_test
AEVIA_TEST_DATABASE_URL=postgres://aevia:aevia@127.0.0.1:55432/aevia \
    bazel test --test_env=AEVIA_TEST_DATABASE_URL //:platform_test
```

数据库集成测试需要 PostgreSQL 18 及创建模式的权限。每项测试使用独立模式。Bazel 测试目标为发布测试创建一次性 OpenPGP 签名密钥。
