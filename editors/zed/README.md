# Aevia for Zed

[简体中文](README.zh-CN.md)

Install from this checkout by selecting `editors/zed` in **zed: install dev extension** (Zed loads the pinned grammar from the repository). To test local grammar changes, run `python3 editors/zed/scripts/prepare-dev.py` (or `pwsh editors/zed/scripts/prepare-dev.ps1` on Windows) and select the printed staging directory.

With an Aevia file open, **task: spawn** lists **Run Aevia file**, **Test Aevia file**, and **Aevia REPL**. Use the gutter runnables next to `fn main` and `test "name" =` headers (the test runnable runs all tests in the file). Open the project at its Aevia package root when tasks use relative data paths.

Run the gutter-query checks from the repository root with Python and Tree-sitter CLI:

```sh
python3 editors/zed/test/check_runnables.py
```

Select **Aevia** in the debugger's launch menu or add a configuration to `.zed/debug.json` (`program` accepts paths relative to the worktree root):

```json
[
  {
    "label": "Debug current Aevia file",
    "adapter": "aevia",
    "request": "launch",
    "program": "$ZED_FILE",
    "stopOnEntry": true
  }
]
```
