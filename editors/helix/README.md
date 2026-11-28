# Aevia for Helix

[简体中文](README.zh-CN.md)

Install the language definition and queries with Helix, Git, and a C/C++ toolchain on `PATH`. Put `aevia-lsp` on `PATH` for hover documentation and diagnostics.

```sh
sh editors/helix/scripts/install.sh --build
hx --health aevia
```

On Windows, use PowerShell 7:

```powershell
pwsh -File editors/helix/scripts/install.ps1 -Build
hx --health aevia
```

The build flag compiles only the Aevia parser using a temporary Helix config and installs it under `runtime/grammars`; omit it to install only the language definition and queries. Pass a custom config directory as the last argument in `sh` or via `-ConfigDir` in PowerShell, and check active paths with `hx --health`.

On Linux or macOS, run `sh editors/helix/test/install.sh` to verify installation with an existing grammar selection and check the loaded parser and queries.

Save with `:write`, then run `:sh aevia run` from the package root or use `Space` + `k` for hover docs. To debug, put `aevia` on `PATH`, save the file, set a breakpoint, and run `:debug-start source path/to/main.aev`.
