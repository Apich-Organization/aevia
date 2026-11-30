# Aevia 的 Zed 扩展

[English](README.md)

从本地检出安装时，在 **zed: install dev extension** 中选择 `editors/zed`（Zed 从仓库读取固定版本的语法）。如需测试本地语法改动，可运行 `python3 editors/zed/scripts/prepare-dev.py`（Windows 上运行 `pwsh editors/zed/scripts/prepare-dev.ps1`），并选择脚本输出的暂存目录。

打开 Aevia 源文件后，**task: spawn** 提供 **Run Aevia file**、**Test Aevia file** 和 **Aevia REPL**。也可使用 `fn main` 和 `test "名称" =` 声明旁的行内运行图标（测试图标会运行当前文件的所有测试）。当任务依赖相对数据路径时，请从 Aevia 包根目录打开项目。

在仓库根目录使用 Python 和 Tree-sitter CLI 检查运行图标查询：

```sh
python3 editors/zed/test/check_runnables.py
```

在调试启动菜单中选择 **Aevia**，或将以下配置加入 `.zed/debug.json`（`program` 支持相对于工作树根目录的路径）：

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
