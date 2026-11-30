# Aevia 的 Helix 配置

[English](README.md)

安装时需在 `PATH` 中提供 Helix、Git 和 C/C++ 工具链。将 `aevia-lsp` 加入 `PATH` 即可使用悬停文档和诊断。

```sh
sh editors/helix/scripts/install.sh --build
hx --health aevia
```

Windows 上使用 PowerShell 7：

```powershell
pwsh -File editors/helix/scripts/install.ps1 -Build
hx --health aevia
```

构建参数会使用临时 Helix 配置仅编译 Aevia 解析器并安装到 `runtime/grammars`；省略该参数则仅安装语言定义与查询。可通过 `sh` 的最后一个参数或 PowerShell 的 `-ConfigDir` 指定自定义配置目录，并用 `hx --health` 检查生效路径。

在 Linux 或 macOS 上运行 `sh editors/helix/test/install.sh`，或在 PowerShell 中运行 `./editors/helix/test/install.ps1`，可验证已有语法选择及已加载的解析器和查询。

使用 `:write` 保存文件后，可在包根目录运行 `:sh aevia run`，或按 `Space` + `k` 查看悬停文档。调试时将 `aevia` 加入 `PATH`，保存文件并设置断点，然后执行 `:debug-start source path/to/main.aev`。
