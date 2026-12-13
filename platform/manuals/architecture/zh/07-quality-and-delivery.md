# 质量、持续集成与发布交付

检查应覆盖错误会被观察到的边界。算法单元测试可以证明边界行为，调用者实际收到该结果则需要 ABI 测试。源码检查可以证明文档覆盖率，渲染检查能证明读者实际看到了文档。

| 边界 | 检查 |
|---|---|
| RSSN 算法 | 精确恒等式、参考值、非有限值、退化输入和量纲约定 |
| RSSN 引擎 | 增量与全量搜索对照、稳定提取、重复及并行请求 |
| 语言 | 解析与诊断、类型与量纲规则、AST/IR 对照、分配及性能样本 |
| ABI | 清单和记录往返、生成绑定、C 头文件和冒烟测试 |
| 文档 | 两种语言、生成的标准库、可执行课程及包文档解析 |
| 平台 | PostgreSQL 迁移与事务、包发布和签名流程、HTML 及镜像构建 |
| 编辑器 | stdio LSP 冒烟测试、扩展语法或构建、共享文法检查 |

## 保持正确性与性能可观察

选择最靠近所改接口的 Rust 测试目标，将昂贵的集成验证集中到组合改动之后。并行工作应使用不同的构建目录或机器。将缓存和工作副本分开。发布二进制使用通用目标设置，性能测量固定输入、构建配置和线程数。未测量耗时的优化用可核实的工作量或分配变化来描述。

## 持续验证与发布

两个 CI 工作流运行格式检查、lint、测试、接口生成检查和文档检查。Aevia 还构建平台和编辑器扩展。Linux 与 Windows 运行语言及内核工作区的测试。平台数据库集成使用一次性的 PostgreSQL 服务。汇总门禁要求所有必需任务成功。

Bazel 统一定义特性选择、门禁顺序和产物输入。运行 `bazel test //:contracts_test` 校验
Aevia 绑定及文档，运行 `bazel run //:refresh_spec` 重新生成两种语言的规范。
`//:joint_all_features_test` 运行两个 Rust 工作区的全特性测试。契约和发布冒烟计划均用
AST 与 IR 求值器执行选定的 RSSN 数值域用例。发布入口为 `//:package_release`，使用
`--config=release-max`，以全特性、RSSN LLVM 优化器、fat LTO 和一个代码生成单元构建。
[Bazel 目标和发布输入](https://github.com/Apich-Organization/aevia/blob/main/BAZEL.zh-CN.md)

推送与 Cargo 版本一致的 `vMAJOR.MINOR.PATCH` 标签后会启动发布流程。`v0.1.0-beta.1` 等预发布版本走同一流程。打标签前可手动运行 **Release** 工作流并启用 **dry_run**。两个仓库都在构建提交上运行完整 CI，生成归档和校验和，并将附件上传到草稿。核对提交和附件后再发布。GitHub 在发布时锁定标签和附件并为它们签发证明。RSSN 的 crates.io 任务还需要在 `crates-io` 环境中批准。

每日构建在仓库默认分支运行，使用 UTC 日期 `nightly-YYYY-MM-DD` 发布不可变的预发布。每个日期标签只使用一次。每日构建不会发布到 crates.io 或更新注册表容器。Aevia 将 RSSN 检出固定到具体提交。正式版本的 RSSN 标签必须与 Aevia 锁文件中的版本一致。每日构建使用配置的 `RSSN_REF` 或 RSSN 的 `v0.3` 分支，同时校验包版本与锁文件一致。

安装器按 Rust 目标三元组选择归档。Windows 使用 ZIP，Linux 和 macOS 使用 tar.gz。安装器先验证 SHA-256 和不可变发布证明，再交给工具链管理器。每个标签对应独立目录，三个命令共用一个活动版本。`stable` 跟随最新发布的稳定版，`nightly` 跟随当前目标的最新每日构建，显式指定的版本保持固定。

## 产物流向

```mermaid
flowchart TD
    Commit["源码提交、锁文件与固定 RSSN"] --> Gate1["Lint、Rust 测试、PostgreSQL 与 C/C++ 契约测试"]
    Commit --> Gate2["Bazel contracts_test、标准库目录与 check_manuals.py"]
    Commit --> Gate3["LSP/DAP 协议测试 -> 已验证的编辑器发行包"]
    Commit --> Gate4["原生目标矩阵 -> 运行探针 -> 归档与 SHA-256"]
    Gate1 --> Release["所有必需门槛通过 -> 版本草稿或每日构建"]
    Gate2 --> Release
    Gate3 --> Release
    Gate4 --> Release
```

默认与全特性的语言任务使用独立缓存键。平台测试可要求真实数据库及签名工具。RSSN 在 Linux 验证数值代码和软件 Vulkan 路径。每个 C/C++ 冒烟任务通过本平台链接器和 ABI 运行。可执行边界与参考值、性质及错误契约检查互相补充。

手册检查器配对章节、组合多文件示例并调用工具链。标准库门槛核对生成源码、渲染声明与站点参考。LSP 和 DAP 测试驱动真实协议进程。发布直接消费通过 CI 的编辑器包，并验证原生归档的启动、命名与校验和。

门槛失败后从相应产物的生产入口定位。内核契约差异检查注册与生成表，参考差异检查 CLI 渲染与源码注释，打包问题检查三元组和归档内容。托管发布在上传前校验标签身份和已有发布。后续发布使用独立不可变标签，安装器能并存运行已发布旧版。

## 复现文档检查

在 Aevia 仓库根目录操作，将配套的 RSSN 检出到 `../rssn`。如果只改入门教程，可用已构建的 CLI 运行手册检查器。语言规则改变时，先更新两种语言的规范。以下命令重新生成合订本并执行相关 Bazel 测试。

```sh
bazel run //:refresh_spec
bazel test //:contracts_test //:doc_snippets_test
```

算子变更时，先用 `bazel run` 依次运行 `//:refresh_kernel`、`//:refresh_stdlib`、`//:refresh_stdlib_reference` 和 `//:rssn_api_audit`。将生成物差异与领域测试一起审查。修改依赖后，在受影响的仓库中用 `bazel run //:refresh_attributions` 刷新许可声明，再用 `bazel test //:attributions_check_test` 校验。
