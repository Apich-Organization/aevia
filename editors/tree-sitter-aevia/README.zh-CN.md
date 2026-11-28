# Aevia Tree-sitter 语法

[English](README.md)

本语法为 [Helix](../helix/README.zh-CN.md) 和 [Zed](../zed/README.zh-CN.md) 提供词法高亮，支持普通、原始和多行字符串以及转义与嵌套插值。普通字符串缺少闭合引号时在换行处恢复高亮；在括号或插值内（编译器暂停布局检查的位置），量纲后缀允许跨行。编译器诊断与语义标记由 `aevia-lsp` 提供。

在当前目录使用 Tree-sitter CLI 0.25.10 重新生成已提交的解析器并验证语法与高亮查询：

```sh
tree-sitter generate
tree-sitter test
cc -std=c11 -fsyntax-only -I src src/parser.c src/scanner.c
```
