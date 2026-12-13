//! Portable documentation. Reading a package never loads or executes its code.
#[path = "../../../platform/crates/aevia-registry-web/src/diagrams.rs"]
mod diagrams;

use aevia_core::manifest::Manifest;
use aevia_core::manifest::Package;
use aevia_resolve::Version;
use pulldown_cmark::Event;
use pulldown_cmark::Options;
use pulldown_cmark::Parser;
use pulldown_cmark::Tag;
use pulldown_cmark::html;
use std::fmt::Write as _;
use std::fs;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;
use std::io;
use std::path::Path;
use std::path::PathBuf;

struct Chapter {
    file: String,
    title: String,
    body: String,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn render(
    title: &str,
    lang: &str,
    chapters: &[Chapter],
) -> String {
    let title = escape(title);
    let mut out = format!(
        r#"<!doctype html><html lang="{lang}"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; script-src 'sha256-wIkeTAQT0HEK0ZO0MdjLvp0DFjblHEZ9EdqkchuiIJQ=' 'sha256-Xp4B9cXEU7Uz/Sl7zlvTPajetV5riAo5OEpl2IoSqFA='; style-src 'unsafe-inline'; base-uri 'none'">
<title>{title}</title><style>
:root{{color-scheme:light dark}}body{{font:17px/1.65 system-ui;margin:auto;max-width:76ch;padding:1rem;overflow-wrap:anywhere}}
pre,table{{overflow:auto;display:block}}pre,td,th{{padding:.5rem;background:#8882}}section{{border-top:1px solid #8886;margin-top:2rem}}
a{{color:light-dark(#164daa,#91caff)}}nav a{{display:block}}code{{font-size:.92em}}
</style><body><nav id="contents"><h1>{title}</h1>"#
    );
    for (i, c) in chapters.iter().enumerate() {
        let _ = write!(out, "<a href=\"#chapter-{i}\">{}</a>", escape(&c.title));
    }
    out.push_str("</nav><main>");
    for (i, c) in chapters.iter().enumerate() {
        let _ = write!(out, "<section id=\"chapter-{i}\">");
        let events = Parser::new_ext(
            &c.body,
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
        )
        .map(|event| {
            match event {
                | Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
                | Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let url = chapters
                        .iter()
                        .position(|ch| ch.file == *dest_url)
                        .map_or_else(
                            || {
                                if dest_url.starts_with('/') && !dest_url.starts_with("//") {
                                    format!("https://aevia.apich.org{dest_url}")
                                } else if dest_url.starts_with("https://")
                                    || dest_url.starts_with("http://")
                                {
                                    dest_url.to_string()
                                } else {
                                    "#contents".to_owned()
                                }
                            },
                            |n| format!("#chapter-{n}"),
                        );
                    Event::Start(Tag::Link {
                        link_type,
                        dest_url: url.into(),
                        title,
                        id,
                    })
                },
                | Event::Start(Tag::Image { .. }) | Event::End(pulldown_cmark::TagEnd::Image) => {
                    Event::Text("".into())
                },
                | other => other,
            }
        });
        html::push_html(&mut out, events);
        out.push_str("<a href=\"#contents\">↑ ");
        out.push_str(&title);
        out.push_str("</a></section>");
    }
    out.push_str("</main></body></html>");
    diagrams::embed(&mut out);
    out
}

/// Build the same portable page for an explicit export and the local cache.
pub fn project(
    name: &str,
    modules: &[aevia_doc::ModuleDoc],
) -> String {
    let chapters = modules
        .iter()
        .map(|m| {
            Chapter {
                file: m.page(),
                title: m.path.clone(),
                body: aevia_doc::render_module(m),
            }
        })
        .collect::<Vec<_>>();
    render(name, "en", &chapters)
}

fn cache(body: &str) -> io::Result<PathBuf> {
    let dir = crate::toolchain::home()?.join("cache/docs");
    fs::create_dir_all(&dir)?;
    let mut hash = DefaultHasher::new();
    body.hash(&mut hash);
    let path = dir.join(format!("{:016x}.html", hash.finish()));
    if fs::read(&path).as_deref().ok() != Some(body.as_bytes()) {
        fs::write(&path, body)?;
    }
    Ok(path)
}

fn manual_html(
    root: &Path,
    kind: &str,
    lang: &str,
) -> io::Result<String> {
    let dir = root.join("platform/manuals").join(kind).join(lang);
    let mut chapters = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if !entry
            .path()
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let body = fs::read_to_string(entry.path())?;
        let title = body
            .lines()
            .find_map(|line| line.strip_prefix("# "))
            .unwrap_or(&file)
            .to_owned();
        chapters.push(Chapter { file, title, body });
    }
    if chapters.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            dir.display().to_string(),
        ));
    }
    chapters.sort_by(|a, b| a.file.cmp(&b.file));
    let title = match (kind, lang) {
        | ("book", "zh") => "Aevia 入门指南",
        | ("book", _) => "The Aevia Book",
        | (_, "zh") => "Aevia 架构",
        | _ => "Aevia Architecture",
    };
    Ok(render(title, lang, &chapters))
}

/// Render the selected edition from a source checkout.
#[allow(
    clippy::single_call_fn,
    reason = "adapts the shared manual renderer to the CLI cache"
)]
pub fn manual(
    root: &Path,
    kind: &str,
    lang: &str,
) -> Result<PathBuf, String> {
    manual_html(root, kind, lang)
        .and_then(|body| cache(&body))
        .map_err(|e| format!("{kind} ({lang}) under {}: {e}", root.display()))
}

/// Preserve version-specific pages before the installer removes its staging tree.
/// Older archives can omit individual documents.
#[allow(
    clippy::single_call_fn,
    reason = "keeps document installation inside the staged toolchain transaction"
)]
pub fn install(
    root: &Path,
    dest: &Path,
) -> io::Result<()> {
    for lang in ["en", "zh"] {
        for kind in ["book", "architecture"] {
            let name = format!("aevia-{kind}-{lang}.html");
            if root.join(&name).is_file() {
                fs::create_dir_all(dest)?;
                fs::copy(root.join(&name), dest.join(name))?;
            } else if root.join("platform/manuals").join(kind).join(lang).is_dir() {
                fs::create_dir_all(dest)?;
                fs::write(dest.join(name), manual_html(root, kind, lang)?)?;
            }
        }
    }
    for file in [
        "Aevia-Language-Specification.en.html",
        "Aevia-Language-Specification.html",
        "platform/stdlib-docs/stdlib.md",
    ] {
        if root.join(file).is_file() {
            fs::create_dir_all(if file.starts_with("platform/") {
                dest.join("platform/stdlib-docs")
            } else {
                dest.to_owned()
            })?;
            fs::copy(root.join(file), dest.join(file))?;
        }
    }
    Ok(())
}

#[allow(
    clippy::single_call_fn,
    reason = "keeps version and manifest checks separate from document generation"
)]
fn cached(
    root: &Path,
    id: &str,
    version: Option<Version>,
) -> Result<Package, String> {
    let base = root.join(".aevia/registry/src").join(id);
    let missing = || {
        format!(
            "no local sources for {id} under {}. Fetch the dependency before going offline",
            base.display()
        )
    };
    let version = if let Some(v) = version {
        v
    } else {
        let mut versions = fs::read_dir(&base).map_err(|_| missing())?.filter_map(|e| {
            let entry = e.ok()?;
            if !entry.path().join("aevia.toml").is_file() {
                return None;
            }
            Version::parse(entry.file_name().to_str()?).ok()
        });
        let v = versions.next().ok_or_else(missing)?;
        if versions.next().is_some() {
            return Err(format!(
                "multiple local versions of {id}, specify {id}@VERSION"
            ));
        }
        v
    };
    let dir = base.join(version.to_string());
    let path = dir.join("aevia.toml");
    if !path.is_file() {
        return Err(missing());
    }
    let manifest = Manifest::load(&path).map_err(|e| e.render())?;
    if manifest.semver() != version || id.rsplit('/').next() != Some(manifest.name.as_str()) {
        return Err(format!("manifest does not match {id}@{version}"));
    }
    Ok(Package { dir, manifest })
}

/// Resolve the current package or a locally available registry version.
pub fn package(target: Option<(&str, Option<Version>)>) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let current = Package::find(&cwd).map_err(|e| e.render())?;
    let pkg = match target {
        | Some((id, v)) => cached(current.as_ref().map_or(cwd.as_path(), |p| &p.dir), id, v)?,
        | None => current.ok_or("no aevia.toml found in this directory or its parents")?,
    };
    let files = aevia_core::manifest::source_files(&pkg.source_dir()).map_err(|e| e.render())?;
    if files.is_empty() {
        return Err(format!("no sources in {}", pkg.source_dir().display()));
    }
    let modules = crate::tooling::project_modules(&files, Some(&pkg))
        .map_err(|_| "cannot document package sources")?;
    cache(&project(&pkg.manifest.name, &modules)).map_err(|e| e.to_string())
}
