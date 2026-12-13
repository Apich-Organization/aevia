# Aevia 的 JetBrains 插件

[English](README.md)

使用 2025.2 系列或更新版本的 JetBrains IDE，并启用 TextMate 和 [LSP4IJ](https://plugins.jetbrains.com/plugin/23257-lsp4ij) 插件。Aevia 插件通过 LSP4IJ 提供语言功能与源码调试。

内置 TextMate 语法支持普通、原始和三引号字符串高亮（含转义与嵌套插值）。JetBrains 构建复用了 [VS Code 扩展](../vscode/README.zh-CN.md)中的语言注册、编辑器设置与语法（支持 `.aev` 文件与 Aevia shebang），LSP4IJ 则从 `aevia-lsp` 接收编译器诊断和语义高亮。

## 运行与调试

- **Run Aevia File** 和 **Test Aevia File** 位于 Run 菜单和编辑器右键菜单。
- **Open Aevia REPL** 在终端中启动 CLI（需启用 IDE 的 Terminal 插件）。
- 调试时创建 **Debug Adapter Protocol** 配置，选择 **Aevia** 服务器，指定 `.aev` 文件并在可执行行设置断点。

IDE 会在 `PATH`、`~/.cargo/bin` 和 `~/.local/bin` 中查找工具，也可通过 `AEVIA_LSP` 或 `AEVIA_CLI` 指定路径。在 **View → Tool Windows → Language Servers** 查看服务器日志。

## 构建与安装

从发布附件下载 `aevia-jetbrains-<版本>.zip`，或从 [CI 运行][ci]的 `aevia-editor-extensions` 产物中解压，然后通过 **Settings → Plugins → Install Plugin from Disk** 安装。

Kotlin 工具链使用 JDK 21。IntelliJ Platform 插件要求 Gradle 9 或更高版本。建议使用与 CI 一致的 Gradle 9.9.4。在 `editors/jetbrains` 目录下，将 `JAVA_HOME` 指向 JDK 21 安装目录，构建前先检查启动器与守护进程使用的 JVM。

```sh
gradle --version
gradle --no-daemon --max-workers=2 buildPlugin verifyPluginStructure
```

构建产物位于 `build/distributions/`。设置 `AEVIA_IDE_PATH` 可复用本地 IDE。运行工作区打包测试时，请确保 `PATH` 优先使用选定的 Gradle，再执行 `bazel test //:editor_package_test --test_env=JAVA_HOME`。如果设置了本地 IDE 路径，请追加 `--test_env=AEVIA_IDE_PATH`。

[ci]: https://github.com/Apich-Organization/aevia/actions/workflows/ci.yml
