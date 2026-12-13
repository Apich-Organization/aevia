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

## 验证离线副本

多页版需复制整个目录，包括 `mermaid.min.js`、`site.css` 和 `app.js`。验证单文件版时，将一份独立 HTML 复制到空目录，断网打开并点击章节链接。访问在线实验环境等服务仍需联网。

将 `AEVIA_DOCS` 指向导出目录后，运行 `aevia docs --local --section book --lang en --open`。如需规范，从仓库根目录复制 `Aevia-Language-Specification.en.html` 和 `Aevia-Language-Specification.html`。平台下载的单文件、CLI 安装的手册和 `aevia doc` 生成的包页面在含有 Mermaid 代码块时会内嵌渲染器。用浏览器断网打开架构手册，检查图表并切换系统明暗主题。禁用 JavaScript 或图表语法有误时，页面保留对应源代码。
