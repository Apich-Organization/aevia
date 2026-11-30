# Aevia 的 Kate 配置

[English](README.md)

1. 将 [aevia.xml](aevia.xml) 复制到 KSyntaxHighlighting 语法目录：
   - Linux：`~/.local/share/org.kde.syntax-highlighting/syntax/`
   - Windows：`%LOCALAPPDATA%\org.kde.syntax-highlighting\syntax\`
2. 启用 **LSP Client**，将 [lspclient-settings.json](lspclient-settings.json) 合并到 **LSP Client → User Server Settings** 并重启 Kate。确认 `aevia-lsp` 在 Kate 的 `PATH` 中，并在提示时允许启动。Kate 通过 `aevia.toml` 查找包根目录。

语法高亮支持普通、原始和三引号字符串及嵌套插值。将 `ksyntaxhighlighter6` 加入 `PATH` 后可运行回归检查：

```sh
python3 editors/kate/test/check_strings.py
```

启用 **External Tools** 可配置运行与测试动作：可执行文件设为 `aevia`，工作目录设为 `%{Document:Path}`，勾选保存当前文档并在面板显示输出：

| 动作 | 参数 |
|---|---|
| Aevia Run | `run "%{Document:FilePath}"` |
| Aevia Test | `test "%{Document:FilePath}"` |

调试时启用 Kate 的 **GDB** 插件，将用户配置文件设为 [dap-settings.json](dap-settings.json)，在 Debug 设置中选择 **aevia / launch** 并指定源文件。在 Kate 的 Terminal 面板运行 `aevia repl` 可进入交互式会话。
