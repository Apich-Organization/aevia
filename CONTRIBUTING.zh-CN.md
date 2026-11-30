# 参与 Aevia 开发

[English](CONTRIBUTING.md)

## 构建并运行语言测试

将版本匹配的 `aevia/` 和 `rssn/` 并列检出。Aevia 通过本地路径引用 RSSN，Aevia v0.1.0 对应 RSSN v0.3.0。使用 Rust 1.100 或更高版本、Python 3.11 或更高版本，以及 Bazelisk。Bazelisk 会读取 `.bazelversion` 选择 Bazel 版本。在 Aevia 根目录构建 CLI 和语言服务器，然后用 AST 和 IR 解释器分别运行同一份源文件。

```console
bazel build //:toolchain
bazel run //:aevia -- --backend ast test tests/domain_complex.aev
bazel run //:aevia -- --backend ir test tests/domain_complex.aev
```

## 按改动选择检查项

| 改动 | 源码与测试 | 对应的 CI 检查 |
|---|---|---|
| 语言语义或诊断 | `crates/` 下的 `aevia-syntax`、`aevia-types`、`aevia-ir` 和 `aevia-core`。可执行的语言用例放在 `tests/*.aev`。 | `bazel test //:rust_all_features_test //:contracts_test` |
| CLI 或编辑器行为 | `crates/aevia-cli`、`crates/aevia-lsp`、`editors/`。命令行测试位于 `crates/aevia-cli/tests/`。 | `bazel test //:rust_all_features_test //:editor_protocol_test` |
| RSSN 桥接层或标准库 | `crates/aevia-rssn`、`crates/aevia-std`、`tools/aevia-stdlib-gen` | `bazel test //:contracts_test //:rssn_api_audit_test` |
| 用户文档或示例 | `spec/`、`platform/manuals/`、`examples/` | `bazel test //:doc_snippets_test //:contracts_test` |
| 包注册表、在线运行环境或打包 | `platform/` 是独立的 Rust 工作区 | `bazel test //:platform_test //:platform_scripts_test`。数据库集成测试使用 PostgreSQL。 |

修改语言行为时，用一个小程序给出预期值或预期诊断，并在两个解释器上运行。如果变更影响语言契约，请同时更新中英文规范。生成器命令和数据库配置见构建指南。[架构](ARCHITECTURE.zh-CN.md) · [Bazel 指南](BAZEL.zh-CN.md) · [平台指南](platform/README.zh-CN.md)

修改语言工作区后，运行 `bazel test //:fmt_test //:clippy_test`。修改平台 Rust 代码后，运行 `bazel test //:platform_clippy_test`。

## 提交改动

在拉取请求中说明用户能观察到的变化，并列出实际运行的命令。如果改动依赖 RSSN 补丁，请附上补丁链接以及测试时使用的 RSSN 版本或提交号。需要保密的问题请通过[安全策略](SECURITY.zh-CN.md)中的渠道报告。

如需提交带有开发者来源证明（DCO）签署和加密签名的提交，请先阅读 DCO，并配置 Git 身份和签名密钥。暂存改动后运行 `git commit -s -S`。小写 `-s` 在提交说明中加入你的 `Signed-off-by` 行，大写 `-S` 使用已配置的密钥为提交签名。运行 `git log -1 --show-signature --format=full` 可同时查看两者。[DCO 1.1](https://developercertificate.org/) · [Git 提交选项](https://git-scm.com/docs/git-commit)
