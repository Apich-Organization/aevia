# Aevia Tree-sitter grammar

[简体中文](README.zh-CN.md)

This grammar supplies lexical highlighting for [Helix](../helix/README.md) and [Zed](../zed/README.md). It highlights ordinary, raw, and multiline strings, including escape sequences and nested interpolation. Unclosed ordinary strings recover at the line break, and quantity suffixes may span line breaks inside brackets or interpolation (where the compiler suspends layout). `aevia-lsp` provides compiler diagnostics and semantic tokens.

From this directory, run Tree-sitter CLI 0.25.10 to regenerate the checked-in parser and verify the grammar and highlight queries:

```sh
tree-sitter generate
tree-sitter test
cc -std=c11 -fsyntax-only -I src src/parser.c src/scanner.c
```
