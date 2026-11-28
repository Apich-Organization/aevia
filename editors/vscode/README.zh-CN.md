# Aevia 的 VS Code 扩展

[English](README.md)

在 VS Code 中编辑、运行、测试和调试 Aevia 源码。请将 `aevia` 与 `aevia-lsp` 安装在扩展所在主机上；打开 `.aev` 文件即可启用语法高亮、诊断、悬停提示、补全、跳转、编辑和格式化。

字符串高亮支持普通、原始和三引号字符串以及转义与嵌套插值（未闭合的普通/原始字符串文本在换行处结束，插值表达式可跨行）。`aevia-lsp` 会报告无效转义与插值表达式错误。

| 命令 | 功能 |
|---|---|
| **Aevia: Run Current File** | 保存并在任务终端中运行当前文件。 |
| **Aevia: Test Current File** | 保存并运行测试；单个测试的 CodeLens 按精确名称运行该测试。 |
| **Aevia: Debug Current File** | 启动调试器运行已保存的当前文件（请先设置行断点）。 |
| **Aevia: Open REPL** | 在包目录中打开交互式终端。 |
| **Aevia: Restart Language Server** | 在不关闭打开编辑器的情况下重启语言服务器连接。 |

## 调试配置

在 `.vscode/launch.json` 的 `configurations` 列表中添加 Aevia 配置（`args` 传入程序参数，`stdin` 提供标准输入行）：

```json
{
  "type": "aevia",
  "request": "launch",
  "name": "Debug Aevia File",
  "program": "${file}",
  "args": [],
  "stdin": [],
  "stopOnEntry": true
}
```

## 设置与安装

当工具未加入 `PATH` 时，在用户设置或远程设置中配置 `aevia.server.path` 和 `aevia.cli.path`。扩展在受信任的工作区中激活。

从发布附件下载 `aevia-<版本>.vsix`，或从 [CI 运行][ci]的 `aevia-editor-extensions` 产物中解压。若从源码构建，请安装 Node.js 22+ 并在仓库根目录运行 `bazel run //:editor_packages -- --editor vscode`，然后通过 **Extensions: Install from VSIX** 安装 `dist/editor-extensions` 中的 `.vsix` 文件。

运行 `bazel test //:editor_vscode_test` 可验证扩展命令与 TextMate 高亮。

[ci]: https://github.com/Apich-Organization/aevia/actions/workflows/ci.yml
