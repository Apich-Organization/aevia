# Aevia editor support

[简体中文](README.zh-CN.md)

Install `aevia` and `aevia-lsp` on your editor's `PATH`. If you installed the CLI alone, configure `aevia lsp --stdio` in a client that accepts a custom server command. The server provides diagnostics, hover, navigation, completion, signature help, rename, formatting, quick fixes, semantic highlighting (whole document or visible ranges), and document symbol highlights for `.aev` files.

| Editor | Setup |
|---|---|
| VS Code | [Extension](vscode/README.md) |
| JetBrains IDEs | [Plugin](jetbrains/README.md) |
| Zed | [Extension](zed/README.md) |
| GNU Emacs | [Major mode](#emacs) |
| Vim / Neovim | [Runtime files](#vim--neovim) |
| Helix | [Language and grammar](helix/README.md) |
| Sublime Text | [Syntax and LSP](#sublime-text) |
| Kate | [Syntax and LSP](kate/README.md) |

## Run, test, and debug

From the package root, run `aevia run`, `aevia test path/to/file.aev`, or `aevia repl`. In the REPL, `:help` lists commands and `:type EXPR` inspects an expression. Editor launchers operate on saved files.

VS Code, JetBrains, Zed, and Kate launch the Aevia debugger from their UI. Set line breakpoints on executable expressions to step in/over/out, inspect the call stack and lexical bindings, and evaluate watches or hover values. Debug sessions execute the typed AST serially and read input lines from the launch configuration's `stdin` list. Any DAP client can start the adapter with `aevia debug --stdio` and a `launch` request passing the source path in `program`.

## Emacs

Add `editors/emacs` to `load-path`, then enable Eglot or `lsp-mode`. Run and test with `C-c C-r` and `C-c C-t`, open a REPL with `M-x aevia-repl` or `C-c C-z`, and set `aevia-cli-command` for a custom CLI path.

```elisp
(add-to-list 'load-path "/path/to/aevia/editors/emacs")
(require 'aevia-mode)
(add-hook 'aevia-mode-hook #'eglot-ensure)  ; or lsp-deferred
```

To debug with Dape, save the buffer and select this configuration via `M-x dape`:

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

Add `editors/vim` to `runtimepath` and enable filetype plugins. In an Aevia buffer, use `:AeviaRun`, `:AeviaTest`, and `:AeviaRepl` (`g:aevia_cli` selects the CLI executable). Neovim 0.11+ starts the LSP client on file open (set `g:aevia_lsp_autostart` to `v:false` for manual setup). Vim supports `vim-lsp` or `yegappan/lsp`; for `coc.nvim`, configure:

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

With `nvim-dap`, add the configuration below and use `:DapToggleBreakpoint` and `:DapContinue` on a saved source file:

```lua
local dap = require('dap')
dap.adapters.aevia = { type = 'executable', command = 'aevia', args = { 'debug', '--stdio' } }
dap.configurations.aevia = {
  { type = 'aevia', request = 'launch', name = 'Debug Aevia file', program = '${file}' },
}
```

## Sublime Text

Install the `LSP` package. From **Preferences → Browse Packages**, copy or symlink [Aevia](sublime/Aevia) and [LSP-aevia](sublime/LSP-aevia) into `Packages/`. Save the source before using **Build** or **Tools → Build With → Test**. Install `Terminus` to open a terminal with **Aevia: Open REPL**.

## Verification

Run the protocol smoke checks against your toolchain build:

```sh
node editors/test/lsp-smoke.js target/debug/aevia-lsp
node editors/test/dap-smoke.js target/debug/aevia
npm --prefix editors/vscode test
```
