# Aevia for Vim and Neovim

[简体中文](README.zh-CN.md)

Add `editors/vim` to `runtimepath`, then enable filetype plugins and syntax highlighting. The legacy syntax rules highlight ordinary, raw, and triple-quoted strings, including escapes and nested interpolation; unclosed ordinary or raw string text ends at the line break, and interpolation can span lines.

Vim and Neovim cache syntax state from the start of the buffer, allowing jumps past long multiline strings to recover highlighting. Run the shared string corpus checks from the repository root:

```sh
vim -Nu NONE -i NONE -n -es -S editors/vim/test/strings.vim
nvim --headless -u NONE -i NONE -n -S editors/vim/test/strings.vim
```
