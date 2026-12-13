//! Standalone static site exporter for the Aevia Book and Architecture manuals.
//!
//! Zero database or server required. Renders both multi-page static HTML (with
//! sidebar navigation, previous/next links, instant chapter filter, and local
//! `site.css` / `app.js`) and single-file HTML (`aevia-book-{en,zh}.html`,
//! `aevia-architecture-{en,zh}.html`) into an output directory.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;

use aevia_registry_core::Lang;
use aevia_registry_core::vm::ManualChapter;
use aevia_registry_core::vm::ManualKind;
use aevia_registry_core::vm::SpecHeading;
use aevia_registry_web::APP_JS;
use aevia_registry_web::MERMAID_JS;
use aevia_registry_web::SITE_CSS;
use aevia_registry_web::manual_download;

struct ChapterSource {
    title: String,
    body: String,
}

fn main() -> ExitCode {
    match run() {
        | Ok(()) => ExitCode::SUCCESS,
        | Err(err) => {
            eprintln!("aevia-book-export: {err}");
            ExitCode::FAILURE
        },
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut manuals_dir = PathBuf::from("manuals");
    let mut out_dir = PathBuf::from("dist/book");

    while let Some(arg) = args.next() {
        match arg.as_str() {
            | "--manuals" => {
                let val = args
                    .next()
                    .ok_or_else(|| "missing path after --manuals".to_string())?;
                manuals_dir = PathBuf::from(val);
            },
            | "--out" => {
                let val = args
                    .next()
                    .ok_or_else(|| "missing path after --out".to_string())?;
                out_dir = PathBuf::from(val);
            },
            | "--help" | "-h" => {
                println!(
                    "Usage: aevia-book-export [--manuals <dir>] [--out <dir>]\n\
                     Defaults: --manuals manuals --out dist/book"
                );
                return Ok(());
            },
            | other if !other.starts_with('-') => {
                if manuals_dir == Path::new("manuals") {
                    manuals_dir = PathBuf::from(other);
                } else {
                    out_dir = PathBuf::from(other);
                }
            },
            | flag => return Err(format!("unknown option: {flag}")),
        }
    }

    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    fs::write(out_dir.join("site.css"), SITE_CSS)
        .map_err(|e| format!("cannot write site.css: {e}"))?;
    fs::write(out_dir.join("app.js"), APP_JS).map_err(|e| format!("cannot write app.js: {e}"))?;
    fs::write(out_dir.join("mermaid.min.js"), MERMAID_JS)
        .map_err(|e| format!("cannot write mermaid.min.js: {e}"))?;

    let mut exported_any = false;
    for kind in [ManualKind::Book, ManualKind::Architecture] {
        let kind_name = &kind.route()[1..];
        for lang in [Lang::En, Lang::Zh] {
            let src_dir = manuals_dir.join(kind_name).join(lang.code());
            if !src_dir.is_dir() {
                continue;
            }
            let sources = read_edition(&src_dir)?;
            if sources.is_empty() {
                continue;
            }
            let chapters = render_edition(&sources);
            let single_name = format!("aevia-{kind_name}-{}.html", lang.code());
            let single_html = manual_download(kind, &chapters, lang);
            fs::write(out_dir.join(&single_name), single_html)
                .map_err(|e| format!("cannot write {single_name}: {e}"))?;

            let multi_dir = out_dir.join(kind_name).join(lang.code());
            fs::create_dir_all(&multi_dir)
                .map_err(|e| format!("cannot create {}: {e}", multi_dir.display()))?;

            let index_html = render_index_page(kind, &chapters, lang, &single_name);
            fs::write(multi_dir.join("index.html"), index_html)
                .map_err(|e| format!("cannot write index.html: {e}"))?;

            let all_html = render_all_page(kind, &chapters, lang);
            fs::write(multi_dir.join("all.html"), all_html)
                .map_err(|e| format!("cannot write all.html: {e}"))?;

            for (idx, chapter) in chapters.iter().enumerate() {
                let page_html = render_chapter_page(kind, &chapters, idx, lang);
                fs::write(multi_dir.join(format!("{}.html", chapter.slug)), page_html)
                    .map_err(|e| format!("cannot write {}.html: {e}", chapter.slug))?;
            }
            exported_any = true;
        }
    }

    if !exported_any {
        return Err(format!(
            "no manual editions found under {}",
            manuals_dir.display()
        ));
    }

    fs::write(out_dir.join("index.html"), render_root_index())
        .map_err(|e| format!("cannot write root index.html: {e}"))?;

    println!("Exported static manuals to {}", out_dir.display());
    Ok(())
}

fn read_edition(directory: &Path) -> Result<BTreeMap<String, ChapterSource>, String> {
    let entries =
        fs::read_dir(directory).map_err(|e| format!("cannot read {}: {e}", directory.display()))?;
    let mut chapters = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read entry: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
            continue;
        }
        let slug = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| {
                !s.is_empty()
                    && !matches!(*s, "all" | "download" | "index")
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            .ok_or_else(|| format!("invalid chapter slug in {}", path.display()))?;
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let (heading, body) = raw.trim_start().split_once('\n').unwrap_or((&raw, ""));
        let title = heading
            .strip_prefix("# ")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| format!("{} must start with '# Title'", path.display()))?;
        chapters.insert(
            slug.to_string(),
            ChapterSource {
                title: title.to_string(),
                body: body.to_string(),
            },
        );
    }
    Ok(chapters)
}

// A file opened from disk has no registry origin for routes such as /spec.
fn external_link(href: &str) -> String {
    if href.starts_with('/') && !href.starts_with("//") {
        format!("https://aevia.apich.org{href}")
    } else {
        href.to_owned()
    }
}

fn render_edition(sources: &BTreeMap<String, ChapterSource>) -> Vec<ManualChapter> {
    sources
        .iter()
        .map(|(slug, source)| {
            let html = aevia_registry_docs::render_manual_markdown(&source.body, &|href| {
                match local_chapter(sources, href) {
                    | Some((target, fragment)) => format!("{target}.html{fragment}"),
                    | None => external_link(href),
                }
            });
            let (html, toc) = extract_headings(&html, "");
            let combined = aevia_registry_docs::render_manual_markdown(&source.body, &|href| {
                if let Some(fragment) = href.strip_prefix('#') {
                    return format!("#section-{slug}-{fragment}");
                }
                if let Some((target, fragment)) = local_chapter(sources, href) {
                    match fragment.strip_prefix('#') {
                        | Some(f) => format!("#section-{target}-{f}"),
                        | None => format!("#section-{target}"),
                    }
                } else {
                    external_link(href)
                }
            });
            let (combined_html, _) = extract_headings(&combined, &format!("section-{slug}-"));
            ManualChapter {
                slug: slug.clone(),
                title: source.title.clone(),
                markdown: format!("# {}\n{}", source.title, source.body),
                html,
                toc,
                combined_html,
            }
        })
        .collect()
}

fn local_chapter<'a>(
    sources: &BTreeMap<String, ChapterSource>,
    href: &'a str,
) -> Option<(&'a str, &'a str)> {
    let split = href.find('#').unwrap_or(href.len());
    let (path, fragment) = href.split_at(split);
    let path = path.split('?').next().unwrap_or(path);
    let path = path.strip_prefix("./").unwrap_or(path);
    let slug = path.strip_suffix(".md").unwrap_or(path);
    sources.contains_key(slug).then_some((slug, fragment))
}

fn extract_headings(
    html: &str,
    prefix: &str,
) -> (String, Vec<SpecHeading>) {
    let mut out = String::with_capacity(html.len());
    let mut headings = Vec::new();
    let mut rest = html;
    let mut idx = 0usize;
    while let Some(pos) = rest.find("<h") {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let bytes = rest.as_bytes();
        if bytes.len() >= 4
            && matches!(bytes[2], b'2' | b'3' | b'4')
            && bytes[3] == b'>'
            && let Some(end) = rest.find(&format!("</h{}>", bytes[2] - b'0'))
        {
            let level = bytes[2] - b'0';
            let text_raw = &rest[4..end];
            let text = strip_tags(text_raw);
            idx = idx.saturating_add(1);
            let id = format!("{prefix}h-{idx}");
            let _ = write!(out, "<h{level} id=\"{id}\">{text_raw}</h{level}>");
            headings.push(SpecHeading { level, id, text });
            rest = &rest[end + 5..];
            continue;
        }
        out.push_str("<h");
        rest = &rest[2..];
    }
    out.push_str(rest);
    (out, headings)
}

fn strip_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            | '<' => in_tag = true,
            | '>' => in_tag = false,
            | c if !in_tag => out.push(c),
            | _ => {},
        }
    }
    out
}

fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            | '&' => out.push_str("&amp;"),
            | '<' => out.push_str("&lt;"),
            | '>' => out.push_str("&gt;"),
            | '"' => out.push_str("&quot;"),
            | c => out.push(c),
        }
    }
    out
}

fn render_shell(
    lang: Lang,
    title: &str,
    asset_prefix: &str,
    body: &str,
) -> String {
    let lang_attr = match lang {
        | Lang::En => "en",
        | Lang::Zh => "zh-CN",
    };
    let esc_title = html_escape(title);
    format!(
        "<!DOCTYPE html><html lang=\"{lang_attr}\"><head><meta charset=\"utf-8\"/>\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"/>\
         <title>{esc_title} · aevia</title>\
         <link rel=\"stylesheet\" href=\"{asset_prefix}site.css\"/>\
         </head><body data-mermaid-src=\"{asset_prefix}mermaid.min.js\">\
         <header class=\"topbar\"><a class=\"wordmark\" href=\"{asset_prefix}index.html\">aevia</a>\
         <div class=\"topbar-right\">\
         <button type=\"button\" class=\"btn btn-ghost theme-toggle\" id=\"theme-toggle\" aria-label=\"Toggle theme\">◐</button>\
         </div></header>\
         <main id=\"main\">{body}</main>\
         <script src=\"{asset_prefix}app.js\" defer></script>\
         </body></html>"
    )
}

fn render_index_page(
    kind: ManualKind,
    chapters: &[ManualChapter],
    lang: Lang,
    single_file: &str,
) -> String {
    let title = kind.title(lang);
    let (single_lbl, dl_lbl, search_lbl) = match lang {
        | Lang::En => ("Read on one page", "Single-file HTML", "Filter chapters…"),
        | Lang::Zh => ("单页阅读", "单文件 HTML", "筛选章节…"),
    };
    let mut list = String::new();
    for ch in chapters {
        let _ = writeln!(
            list,
            "<li><a class=\"spec-link\" href=\"{}.html\">{}</a></li>",
            html_escape(&ch.slug),
            html_escape(&ch.title)
        );
    }
    let body = format!(
        "<article class=\"manual-index\"><h1>{}</h1>\
         <p class=\"manual-actions\"><a href=\"all.html\">{single_lbl}</a>\
         <a href=\"../../{single_file}\">{dl_lbl}</a></p>\
         <div class=\"search manual-search\">\
         <input type=\"search\" placeholder=\"{search_lbl}\" aria-label=\"{search_lbl}\" data-filter-list=\".manual-toc\"/>\
         </div>\
         <nav><ol class=\"manual-toc\">{list}</ol></nav></article>",
        html_escape(title)
    );
    render_shell(lang, title, "../../", &body)
}

fn render_all_page(
    kind: ManualKind,
    chapters: &[ManualChapter],
    lang: Lang,
) -> String {
    let title = kind.title(lang);
    let mut toc = String::new();
    let mut sections = String::new();
    for ch in chapters {
        let slug = html_escape(&ch.slug);
        let t = html_escape(&ch.title);
        let _ = writeln!(
            toc,
            "<li><a class=\"spec-link\" href=\"#section-{slug}\">{t}</a></li>"
        );
        let _ = writeln!(
            sections,
            "<section class=\"spec-chapter\" id=\"section-{slug}\"><h2>{t}</h2><div class=\"prose\">{}</div></section>",
            ch.combined_html
        );
    }
    let body = format!(
        "<article class=\"manual-index manual-combined\"><h1>{}</h1>\
         <nav><ol class=\"manual-toc\">{toc}</ol></nav>{sections}</article>",
        html_escape(title)
    );
    render_shell(lang, title, "../../", &body)
}

fn render_chapter_page(
    kind: ManualKind,
    chapters: &[ManualChapter],
    index: usize,
    lang: Lang,
) -> String {
    let chapter = &chapters[index];
    let (prev_lbl, next_lbl, on_page) = match lang {
        | Lang::En => ("Previous chapter", "Next chapter", "On this page"),
        | Lang::Zh => ("上一章", "下一章", "本页目录"),
    };
    let mut nav_items = String::new();
    for (i, ch) in chapters.iter().enumerate() {
        let current = if i == index {
            " aria-current=\"page\""
        } else {
            ""
        };
        let _ = writeln!(
            nav_items,
            "<li><a class=\"spec-link\"{current} href=\"{}.html\">{}</a></li>",
            html_escape(&ch.slug),
            html_escape(&ch.title)
        );
    }
    let mut local_toc = String::new();
    if !chapter.toc.is_empty() {
        local_toc.push_str(&format!(
            "<nav class=\"manual-local-toc\"><p>{on_page}</p><ul>"
        ));
        for h in &chapter.toc {
            let _ = writeln!(
                local_toc,
                "<li class=\"manual-toc-level-{}\"><a href=\"#{}\">{}</a></li>",
                h.level,
                html_escape(&h.id),
                html_escape(&h.text)
            );
        }
        local_toc.push_str("</ul></nav>");
    }
    let prev_link = index
        .checked_sub(1)
        .and_then(|i| chapters.get(i))
        .map(|p| {
            format!(
                "<a rel=\"prev\" href=\"{}.html\">{prev_lbl}</a>",
                html_escape(&p.slug)
            )
        })
        .unwrap_or_default();
    let next_link = chapters
        .get(index.saturating_add(1))
        .map(|n| {
            format!(
                "<a rel=\"next\" href=\"{}.html\">{next_lbl}</a>",
                html_escape(&n.slug)
            )
        })
        .unwrap_or_default();
    let body = format!(
        "<div class=\"spec-shell\">\
         <aside class=\"spec-nav\"><a class=\"spec-home\" href=\"index.html\">{}</a>\
         <ol class=\"manual-toc\">{nav_items}</ol></aside>\
         <article class=\"spec-body\"><header class=\"spec-head\"><h1>{}</h1></header>\
         {local_toc}<div class=\"prose\">{}</div>\
         <nav class=\"manual-actions\">{prev_link}{next_link}</nav></article></div>",
        html_escape(kind.title(lang)),
        html_escape(&chapter.title),
        chapter.html
    );
    render_shell(lang, &chapter.title, "../../", &body)
}

fn render_root_index() -> String {
    let body = "<section class=\"page-head\"><h1>Aevia Documentation</h1>\
        <p>Static multi-page and single-file editions.</p></section>\
        <div class=\"cols\">\
        <section class=\"col\"><h2>The Aevia Book</h2><ul>\
        <li><a href=\"book/en/index.html\">English (multi-page)</a> · <a href=\"aevia-book-en.html\">single-file</a></li>\
        <li><a href=\"book/zh/index.html\">中文（多页版）</a> · <a href=\"aevia-book-zh.html\">单文件</a></li>\
        </ul></section>\
        <section class=\"col\"><h2>Architecture Guide</h2><ul>\
        <li><a href=\"architecture/en/index.html\">English (multi-page)</a> · <a href=\"aevia-architecture-en.html\">single-file</a></li>\
        <li><a href=\"architecture/zh/index.html\">中文（多页版）</a> · <a href=\"aevia-architecture-zh.html\">单文件</a></li>\
        </ul></section></div>";
    render_shell(Lang::En, "Documentation", "", body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_diagrams_use_local_assets_or_an_embedded_renderer() {
        let sources = BTreeMap::from([(
            "01-diagram".to_owned(),
            ChapterSource {
                title: "Diagram".to_owned(),
                body: "```mermaid\nflowchart LR\n  A --> B\n```".to_owned(),
            },
        )]);
        let chapters = render_edition(&sources);
        let kind = ManualKind::Architecture;
        let download = manual_download(kind, &chapters, Lang::En);
        assert!(download.contains(MERMAID_JS));
        assert!(download.contains("renderer.render("));
        assert!(!manual_download(kind, &[], Lang::En).contains("<script>"));
        for page in [
            render_chapter_page(kind, &chapters, 0, Lang::En),
            render_all_page(kind, &chapters, Lang::En),
        ] {
            assert!(page.contains("data-mermaid-src=\"../../mermaid.min.js\""));
            assert!(page.contains("class=\"language-mermaid\""));
        }
    }

    #[test]
    fn exported_chapters_keep_local_navigation_and_resolve_registry_routes() {
        let sources = BTreeMap::from([(
            "01-start".to_owned(),
            ChapterSource {
                title: "Start".to_owned(),
                body: "[local](01-start.md) [spec](/spec?lang=zh) [other](https://example.org/x)"
                    .to_owned(),
            },
        )]);
        let chapters = render_edition(&sources);
        let chapter = &chapters[0];
        assert!(chapter.html.contains("href=\"01-start.html\""));
        assert!(chapter.combined_html.contains("href=\"#section-01-start\""));
        for html in [&chapter.html, &chapter.combined_html] {
            assert!(html.contains("href=\"https://aevia.apich.org/spec?lang=zh\""));
            assert!(html.contains("href=\"https://example.org/x\""));
        }
    }
}
