# Aevia for JetBrains IDEs

[简体中文](README.zh-CN.md)

Use a JetBrains IDE from the 2025.2 series or newer with the TextMate and [LSP4IJ](https://plugins.jetbrains.com/plugin/23257-lsp4ij) plugins enabled. The Aevia plugin uses LSP4IJ for language features and source debugging.

The bundled TextMate grammar highlights ordinary, raw, and triple-quoted strings (including escapes and nested interpolation). The JetBrains build reuses language registration, editor settings, and the grammar from the [VS Code extension](../vscode/README.md) for `.aev` files and Aevia shebangs, while LSP4IJ receives compiler diagnostics and semantic highlighting from `aevia-lsp`.

## Run and debug

- **Run Aevia File** and **Test Aevia File** appear in the Run and editor context menus.
- **Open Aevia REPL** opens a terminal with the CLI (requires the IDE Terminal plugin).
- To debug, create a **Debug Adapter Protocol** configuration, select the **Aevia** server, set the `.aev` file, and place a breakpoint on an executable line.

The IDE searches `PATH`, `~/.cargo/bin`, and `~/.local/bin`; set `AEVIA_LSP` or `AEVIA_CLI` to override. View server logs under **View → Tool Windows → Language Servers**.

## Build and install

Download `aevia-jetbrains-<version>.zip` from the release assets or extract it from the `aevia-editor-extensions` artifact of a [CI run][ci], then install via **Settings → Plugins → Install Plugin from Disk**.

The Kotlin toolchain targets JDK 21. The IntelliJ Platform plugin requires Gradle 9 or later. Use Gradle 9.9.4 to match CI. In `editors/jetbrains`, point `JAVA_HOME` at a JDK 21 installation and check the launcher and daemon JVMs before building.

```sh
gradle --version
gradle --no-daemon --max-workers=2 buildPlugin verifyPluginStructure
```

The archive appears in `build/distributions/`. Set `AEVIA_IDE_PATH` to a local IDE installation to reuse it. For the workspace packaging test, place the selected Gradle on `PATH` and run `bazel test //:editor_package_test --test_env=JAVA_HOME`. Add `--test_env=AEVIA_IDE_PATH` if you set that variable.

[ci]: https://github.com/Apich-Organization/aevia/actions/workflows/ci.yml
