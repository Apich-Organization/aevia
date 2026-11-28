# Aevia for Kate

[简体中文](README.zh-CN.md)

1. Copy [aevia.xml](aevia.xml) into the KSyntaxHighlighting syntax directory:
   - Linux: `~/.local/share/org.kde.syntax-highlighting/syntax/`
   - Windows: `%LOCALAPPDATA%\org.kde.syntax-highlighting\syntax\`
2. Enable **LSP Client**, merge [lspclient-settings.json](lspclient-settings.json) into **LSP Client → User Server Settings**, and restart Kate. Put `aevia-lsp` on Kate's `PATH` and approve the command when prompted. Kate locates the package root via `aevia.toml`.

The syntax highlights ordinary, raw, and triple-quoted strings, including nested interpolation. With `ksyntaxhighlighter6` on `PATH`, run the regression check:

```sh
python3 editors/kate/test/check_strings.py
```

Enable **External Tools** to configure run and test actions using executable `aevia`, working directory `%{Document:Path}`, saving the current document, and displaying output in a pane:

| Action | Arguments |
|---|---|
| Aevia Run | `run "%{Document:FilePath}"` |
| Aevia Test | `test "%{Document:FilePath}"` |

For debugging, enable Kate's **GDB** plugin, set its user configuration file to [dap-settings.json](dap-settings.json), select **aevia / launch** in Debug settings, and specify the source file. Run `aevia repl` in Kate's Terminal view for an interactive session.
