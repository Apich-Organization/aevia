# Static Book & Architecture Export (`aevia-book-export`)

[简体中文](book-export.zh.md)

`aevia-book-export` is a standalone binary in `aevia-registry-web` that renders the bilingual Aevia Book and Architecture manuals to static HTML without requiring a database or running server.

## Usage

```sh
cargo run --manifest-path platform/Cargo.toml -p aevia-registry-web --bin aevia-book-export -- --manuals platform/manuals --out dist/book
```

## Output

The output directory contains:
- `index.html`: landing page for all editions
- `site.css` and `app.js`: local stylesheet and CSP-safe enhancement script (syntax highlighting, instant chapter filter, theme toggle)
- `book/{en,zh}/` and `architecture/{en,zh}/`: multi-page static HTML (`index.html`, `<slug>.html`, `all.html`) with sidebar navigation and previous/next links
- `aevia-book-{en,zh}.html` and `aevia-architecture-{en,zh}.html`: self-contained single-file HTML editions for offline reading
