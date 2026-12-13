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

## Verify an offline copy

Copy the whole tree for the multi-page edition, including `mermaid.min.js`, `site.css` and `app.js`. For a single file, copy one standalone edition into an empty directory. Disconnect the network, open the file and follow a chapter link. Links to the hosted playground and other online services require a connection.

Set `AEVIA_DOCS` to the export directory for `aevia docs --local --section book --lang en --open`. To include the specification, copy `Aevia-Language-Specification.en.html` and `Aevia-Language-Specification.html` from the repository root. The CLI can also render manual sources directly, showing diagram source as code. Package API pages come from `aevia doc`.
