# 静态教程与架构文档导出（`aevia-book-export`）

[English](book-export.md)

`aevia-book-export` 是 `aevia-registry-web` 中的独立二进制工具，无需数据库或运行中的服务器，即可将双语《Aevia 教程》和《架构手册》渲染为静态 HTML。

## 用法

```sh
cargo run --manifest-path platform/Cargo.toml -p aevia-registry-web --bin aevia-book-export -- --manuals platform/manuals --out dist/book
```

## 输出内容

输出目录包含：
- `index.html`：所有版本的入口索引页
- `site.css` 与 `app.js`：本地样式表与符合 CSP 规范的增强脚本（语法高亮、即时章节过滤、主题切换）
- `book/{en,zh}/` 与 `architecture/{en,zh}/`：多页静态 HTML（`index.html`、`<slug>.html`、`all.html`），包含侧边栏导航和上/下一章链接
- `aevia-book-{en,zh}.html` 与 `aevia-architecture-{en,zh}.html`：用于离线阅读的自包含单文件 HTML 版本
