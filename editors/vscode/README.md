# Aevia for VS Code

[简体中文](README.zh-CN.md)

Edit, run, test, and debug Aevia source in VS Code. Install `aevia` and `aevia-lsp` on the same host as the extension. Opening `.aev` files enables highlighting, diagnostics, hover, completions, navigation, edits, and formatting.

String highlighting covers ordinary, raw, and triple-quoted strings, including escapes and nested interpolation (unclosed ordinary/raw text ends at line breaks; interpolation can span lines). `aevia-lsp` reports invalid escapes and interpolation expressions.

| Command | Behavior |
|---|---|
| **Aevia: Run Current File** | Saves and runs the file in a task terminal. |
| **Aevia: Test Current File** | Saves and runs tests; per-test CodeLens runs only that test name. |
| **Aevia: Debug Current File** | Launches the debugger for the saved file (set a line breakpoint first). |
| **Aevia: Open REPL** | Opens an interactive terminal in the package directory. |
| **Aevia: Restart Language Server** | Restarts the server connection without closing open editors. |

## Debug configuration

Add an Aevia configuration under `configurations` in `.vscode/launch.json` (`args` passes program arguments; `stdin` supplies input lines):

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

## Settings and installation

Configure `aevia.server.path` and `aevia.cli.path` in user or remote settings when tools are outside `PATH`. The extension activates in trusted workspaces.

Download `aevia-<version>.vsix` from the release assets or extract it from the `aevia-editor-extensions` artifact of a [CI run][ci]. To build from source, install Node.js 22+ and run `bazel run //:editor_packages -- --editor vscode` from the repository root, then install `dist/editor-extensions/*.vsix` via **Extensions: Install from VSIX**.

Run `bazel test //:editor_vscode_test` to verify extension commands and TextMate highlighting.

[ci]: https://github.com/Apich-Organization/aevia/actions/workflows/ci.yml
