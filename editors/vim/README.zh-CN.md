# Aevia 的 Vim 与 Neovim 支持

[English](README.md)

将 `editors/vim` 加入 `runtimepath`，并启用文件类型插件与语法高亮。Vim 语法规则支持普通、原始和三引号字符串以及转义与嵌套插值；未闭合的普通或原始字符串文本在换行处结束，插值表达式可跨行。

Vim 与 Neovim 从缓冲区开头扫描并缓存语法状态，即使跳转到长多行字符串之后也能恢复正确高亮。在仓库根目录运行共享字符串语料测试：

```sh
vim -Nu NONE -i NONE -n -es -S editors/vim/test/strings.vim
nvim --headless -u NONE -i NONE -n -S editors/vim/test/strings.vim
```
