# Aevia 编辑器支持

[English](README.md)

将 `aevia` 和 `aevia-lsp` 安装到编辑器的 `PATH` 中。若只安装了 CLI，可在支持自定义服务器命令的客户端中配置 `aevia lsp --stdio`。语言服务器为 `.aev` 文件提供诊断、悬停提示、符号跳转、补全、签名提示、重命名、格式化、快速修复、整篇文档或可见范围的语义高亮以及文档内同符号高亮。

| 编辑器 | 安装 |
|---|---|
| VS Code | [扩展](vscode/README.zh-CN.md) |
| JetBrains IDEs | [插件](jetbrains/README.zh-CN.md) |
| Zed | [扩展](zed/README.zh-CN.md) |
| GNU Emacs | [主模式](#emacs) |
| Vim / Neovim | [运行时文件](#vim--neovim) |
| Helix | [语言与语法](helix/README.zh-CN.md) |
| Sublime Text | [语法与 LSP](#sublime-text) |
| Kate | [语法与 LSP](kate/README.zh-CN.md) |

## 运行、测试与调试

在包根目录运行 `aevia run`、`aevia test path/to/file.aev` 或 `aevia repl`。在 REPL 中输入 `:help` 查看命令，输入 `:type EXPR` 检查表达式类型。编辑器运行命令均作用于已保存文件。

VS Code、JetBrains、Zed 和 Kate 可直接从调试界面启动 Aevia 调试器。在可执行表达式所在行设置断点，即可使用步入、步过、步出、查看调用栈和词法绑定，以及监视和悬停求值。调试会话串行执行带类型 AST，程序输入取自启动配置的 `stdin` 列表。其他支持 DAP 的编辑器可通过 `aevia debug --stdio` 启动适配器，并在 `launch` 请求的 `program` 中传入源文件路径。

## Emacs

将 `editors/emacs` 加入 `load-path`，然后启用 Eglot 或 `lsp-mode`。使用 `C-c C-r` 运行、`C-c C-t` 测试，`M-x aevia-repl` 或 `C-c C-z` 打开 REPL，并通过 `aevia-cli-command` 指定自定义 CLI 路径。

```elisp
(add-to-list 'load-path "/path/to/aevia/editors/emacs")
(require 'aevia-mode)
(add-hook 'aevia-mode-hook #'eglot-ensure)  ; or lsp-deferred
```

使用 Dape 调试时，先保存缓冲区，再通过 `M-x dape` 选择以下配置：

```elisp
(with-eval-after-load 'dape
  (add-to-list 'dape-configs
               '(aevia modes (aevia-mode)
                       command "aevia"
                       command-args ("debug" "--stdio")
                       :request "launch"
                       :program dape-buffer-default)))
```

## Vim / Neovim

将 `editors/vim` 加入 `runtimepath` 并启用文件类型插件。在 Aevia 缓冲区使用 `:AeviaRun`、`:AeviaTest` 和 `:AeviaRepl`（`g:aevia_cli` 可指定 CLI 可执行文件）。Neovim 0.11+ 打开文件时会自动启动 LSP（设为 `g:aevia_lsp_autostart = v:false` 可手动配置）。Vim 支持 `vim-lsp` 或 `yegappan/lsp`；`coc.nvim` 配置如下：

```json
{
  "languageserver": {
    "aevia": {
      "command": "aevia-lsp",
      "args": ["--stdio"],
      "filetypes": ["aevia"],
      "rootPatterns": ["aevia.toml"]
    }
  }
}
```

安装 `nvim-dap` 后，添加以下配置并在已保存源文件中使用 `:DapToggleBreakpoint` 和 `:DapContinue`：

```lua
local dap = require('dap')
dap.adapters.aevia = { type = 'executable', command = 'aevia', args = { 'debug', '--stdio' } }
dap.configurations.aevia = {
  { type = 'aevia', request = 'launch', name = 'Debug Aevia file', program = '${file}' },
}
```

## Sublime Text

安装 `LSP` 包。通过 **Preferences → Browse Packages** 打开 `Packages/`，将 [Aevia](sublime/Aevia) 和 [LSP-aevia](sublime/LSP-aevia) 复制或链接进去。保存源文件后使用 **Build** 运行，或在 **Tools → Build With** 下选择 **Test**。安装 `Terminus` 后可用 **Aevia: Open REPL** 打开交互式终端。

## 验证

使用构建好的工具链运行协议冒烟测试：

```sh
node editors/test/lsp-smoke.js target/debug/aevia-lsp
node editors/test/dap-smoke.js target/debug/aevia
npm --prefix editors/vscode test
```
