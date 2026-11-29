//! Plain-text Markdown editions of every public registry and documentation page.
//!
//! Appending `.md` to any public route serves a clean, agent-ready `text/markdown`
//! representation in the requested language (`?lang=en` / `?lang=zh`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;

use aevia_registry_core::Lang;
use aevia_registry_core::vm::CratePage;
use aevia_registry_core::vm::DocModulePage;
use aevia_registry_core::vm::DocsIndexPage;
use aevia_registry_core::vm::ManualChapter;
use aevia_registry_core::vm::ManualKind;
use aevia_registry_core::vm::StdlibModule;
use aevia_registry_core::vm::UserPage;
use aevia_registry_db::repo;

use crate::error::PageResult;
use crate::http::Language;
use crate::seo::markdown_response;
use crate::state::AppState;

const fn tr<'a>(
    lang: Lang,
    en: &'a str,
    zh: &'a str,
) -> &'a str {
    match lang {
        | Lang::En => en,
        | Lang::Zh => zh,
    }
}

/// Strips HTML tags into readable plain text for Markdown documentation fallbacks.
#[must_use]
pub fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            | '<' => in_tag = true,
            | '>' => in_tag = false,
            | _ if !in_tag => out.push(ch),
            | _ => {},
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// `GET /index.md`
///
/// # Errors
///
/// `E_DB` when statistics or recent releases cannot be read.
pub async fn home_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> PageResult<Response> {
    let (site_stats, (recent, _)) = tokio::try_join!(
        repo::stats(&state.pool),
        repo::list_packages(&state.pool, "", "recent", 6, 0),
    )?;
    let base = &state.config.base_url;
    let code = lang.code();
    let mut md = format!(
        "# {}\n\n> {}\n\n## {}\n\n```sh\ncurl -fsSL '{base}/install.sh' | sh\n```\n\n## {}\n\n- {}: {}\n- {}: {}\n- {}: {}\n- {}: {}\n\n## {}\n\n",
        tr(
            lang,
            "Aevia — Signed packages for the Aevia language",
            "Aevia — 为 Aevia 语言提供带签名的包"
        ),
        tr(
            lang,
            "Every version is signed by a verified publisher, checked against the archive it names, and recorded in a public hash chain.",
            "每个版本都由已验证的发布者签名，与它声明的归档逐字节比对，并记入公开的哈希链。"
        ),
        tr(lang, "Install", "安装"),
        tr(lang, "Registry Statistics", "注册中心统计"),
        tr(lang, "Packages", "包"),
        site_stats.packages,
        tr(lang, "Versions", "版本"),
        site_stats.versions,
        tr(lang, "Downloads", "下载"),
        site_stats.downloads,
        tr(lang, "Publishers", "发布者"),
        site_stats.publishers,
        tr(lang, "Recently Published", "最近发布"),
    );
    for pkg in &recent {
        let ver = pkg.latest_version.as_deref().unwrap_or("—");
        let desc = pkg.description.as_deref().unwrap_or("");
        let _ = writeln!(
            md,
            "- [{}/{}]({base}/crates/{}/{}.md?lang={code}) `{ver}` — {desc}",
            pkg.owner_handle, pkg.name, pkg.owner_handle, pkg.name
        );
    }
    let _ = write!(
        md,
        "\n## {}\n\n- [{}]({base}/crates.md?lang={code})\n- [{}]({base}/docs.md?lang={code})\n- [{}]({base}/stdlib.md?lang={code})\n- [{}]({base}/spec.md?lang={code})\n- [{}]({base}/book.md?lang={code})\n- [{}]({base}/architecture.md?lang={code})\n- [{}]({base}/cli.md?lang={code})\n- [{}]({base}/playground.md?lang={code})\n- [{}]({base}/log.md?lang={code})\n",
        tr(lang, "Navigation", "导航"),
        tr(lang, "Crates", "包列表"),
        tr(lang, "Documentation", "文档"),
        tr(lang, "Standard Library", "标准库"),
        tr(lang, "Language Specification", "语言规范"),
        tr(lang, "The Aevia Book", "Aevia 教程"),
        tr(lang, "Architecture", "架构"),
        tr(lang, "CLI Guide", "命令行指南"),
        tr(lang, "Playground", "在线演练场"),
        tr(lang, "Transparency Log", "透明日志"),
    );
    Ok(markdown_response(md, lang))
}

/// `GET /crates.md`
///
/// # Errors
///
/// `E_DB` when packages cannot be listed.
pub async fn crates_md(
    State(state): State<AppState>,
    Language(lang): Language,
    Query(query): Query<BTreeMap<String, String>>,
) -> PageResult<Response> {
    let q = query.get("q").map_or("", String::as_str);
    let sort = query.get("sort").map_or("recent", String::as_str);
    let page = query
        .get("page")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let offset = page.saturating_sub(1).saturating_mul(20);
    let (items, total) = repo::list_packages(&state.pool, q, sort, 20, offset).await?;
    let base = &state.config.base_url;
    let code = lang.code();
    let mut md = format!(
        "# {}\n\n{}: {total}\n\n",
        tr(lang, "Packages", "包目录"),
        tr(lang, "Total", "总计"),
    );
    for item in &items {
        let ver = item.latest_version.as_deref().unwrap_or("—");
        let desc = item.description.as_deref().unwrap_or("");
        let _ = writeln!(
            md,
            "- [{}/{}]({base}/crates/{}/{}.md?lang={code}) `{ver}` ({} {}) — {desc}",
            item.owner_handle,
            item.name,
            item.owner_handle,
            item.name,
            item.downloads,
            tr(lang, "downloads", "次下载")
        );
    }
    Ok(markdown_response(md, lang))
}

/// Renders a package page in Markdown.
#[must_use]
pub fn crate_detail_md(
    page: &CratePage,
    raw_readme: Option<&str>,
    lang: Lang,
) -> String {
    let mut md = format!("# {} `{}`\n\n", page.id, page.selected.version);
    if let Some(desc) = &page.description {
        let _ = writeln!(md, "> {desc}\n");
    }
    let _ = writeln!(md, "```sh\n{}\n```\n", page.install_command());
    let _ = writeln!(md, "## {}\n", tr(lang, "Metadata", "元数据"));
    if let Some(license) = page.license.as_ref().or(page.license_file.as_ref()) {
        let _ = writeln!(md, "- {}: `{license}`", tr(lang, "License", "许可证"));
    }
    if let Some(repo) = &page.repository {
        let _ = writeln!(md, "- {}: {repo}", tr(lang, "Repository", "仓库"));
    }
    if let Some(home) = &page.homepage {
        let _ = writeln!(md, "- {}: {home}", tr(lang, "Homepage", "主页"));
    }
    let _ = writeln!(
        md,
        "- {}: {}",
        tr(lang, "Downloads", "下载量"),
        page.downloads
    );
    let _ = writeln!(
        md,
        "- {}: `{}`",
        tr(lang, "Checksum", "校验和"),
        page.selected.checksum
    );
    if !page.owners.is_empty() {
        let _ = writeln!(md, "\n## {}\n", tr(lang, "Publishers", "发布者"));
        for owner in &page.owners {
            let _ = writeln!(
                md,
                "- [@{}](/users/{}.md?lang={}) ({})",
                owner.handle,
                owner.handle,
                lang.code(),
                owner.provider()
            );
        }
    }
    if !page.dependencies.is_empty() {
        let _ = writeln!(md, "\n## {}\n", tr(lang, "Dependencies", "依赖"));
        for dep in &page.dependencies {
            let _ = writeln!(md, "- `{}` (`{}` `{}`)", dep.import, dep.package, dep.req);
        }
    }
    if !page.versions.is_empty() {
        let _ = writeln!(md, "\n## {}\n", tr(lang, "Versions", "版本"));
        for ver in &page.versions {
            let yanked = if ver.yanked {
                tr(lang, " [yanked]", " [已撤回]")
            } else {
                ""
            };
            let _ = writeln!(md, "- `{}`{yanked} — {}", ver.version, ver.published_at);
        }
    }
    if let Some(readme) = raw_readme {
        let _ = write!(md, "\n## README\n\n{readme}\n");
    }
    md
}

/// Renders a user profile page in Markdown.
#[must_use]
pub fn user_md(
    page: &UserPage,
    raw_about: Option<&str>,
    lang: Lang,
) -> String {
    let title = page
        .owner
        .display_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&page.owner.handle);
    let mut md = format!("# {title} (`@{}`)\n\n", page.owner.handle);
    if let Some(status) = &page.owner.status_text {
        let _ = writeln!(md, "**{}:** {status}\n", tr(lang, "Status", "状态"));
    }
    if let Some(bio) = &page.owner.bio {
        let _ = writeln!(md, "> {bio}\n");
    }
    let _ = writeln!(md, "## {}\n", tr(lang, "Profile Overview", "个人概览"));
    let _ = writeln!(
        md,
        "- {}: {}",
        tr(lang, "Primary provider", "主身份提供方"),
        page.owner.provider()
    );
    let _ = writeln!(md, "- {}: {}", tr(lang, "Joined", "加入于"), page.joined_at);
    let _ = writeln!(
        md,
        "- {}: {}",
        tr(lang, "Packages", "包数量"),
        page.packages.len()
    );
    let _ = writeln!(
        md,
        "- {}: {}",
        tr(lang, "Total downloads", "总下载量"),
        page.downloads
    );
    if let Some(aff) = &page.owner.affiliation {
        let _ = writeln!(md, "- {}: {aff}", tr(lang, "Affiliation", "所属机构"));
    }
    if let Some(loc) = &page.owner.location {
        let _ = writeln!(md, "- {}: {loc}", tr(lang, "Location", "所在地"));
    }
    if let Some(email) = &page.owner.public_email {
        let _ = writeln!(md, "- {}: {email}", tr(lang, "Contact", "联系邮箱"));
    }
    if let Some(site) = &page.owner.website {
        let _ = writeln!(md, "- {}: {site}", tr(lang, "Website", "个人主页"));
    }
    if let Some(orcid) = page.owner.orcid_profile_url() {
        let _ = writeln!(md, "- ORCID: {orcid}");
    }
    if let Some(github) = page.owner.github_profile_url() {
        let _ = writeln!(md, "- GitHub: {github}");
    }
    if !page.owner.social_links.is_empty() {
        let _ = writeln!(md, "\n## {}\n", tr(lang, "Links", "个人与社交链接"));
        for link in &page.owner.social_links {
            let _ = writeln!(md, "- [{}]({})", link.label, link.url);
        }
    }
    if let Some(about) = raw_about.filter(|s| !s.trim().is_empty()) {
        let _ = write!(md, "\n## {}\n\n{about}\n", tr(lang, "About", "个人简介"));
    }
    let _ = writeln!(md, "\n## {}\n", tr(lang, "Published Packages", "发布的包"));
    if page.packages.is_empty() {
        let _ = writeln!(
            md,
            "{}",
            tr(lang, "No packages published yet.", "尚无已发布的包。")
        );
    } else {
        for pkg in &page.packages {
            let desc = pkg.description.as_deref().unwrap_or("");
            let _ = writeln!(
                md,
                "- [{}](/crates/{}.md?lang={}) `{}` ({} {}) — {desc}",
                pkg.id,
                pkg.id.to_path(),
                lang.code(),
                pkg.version,
                pkg.downloads,
                tr(lang, "downloads", "次下载")
            );
        }
    }
    md
}

/// `GET /docs.md`
///
/// # Errors
///
/// `E_DB` when packages cannot be listed.
pub async fn docs_landing_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> PageResult<Response> {
    let (items, _) = repo::list_packages(&state.pool, "", "recent", 60, 0).await?;
    let mut md = format!("# {}\n\n", tr(lang, "Package Documentation", "包文档"));
    for item in items.into_iter().filter(|item| item.has_docs) {
        let ver = item.latest_version.as_deref().unwrap_or("latest");
        let desc = item.description.as_deref().unwrap_or("");
        let _ = writeln!(
            md,
            "- [{}/{}](/docs/{}/{}/{ver}.md?lang={}) (`{ver}`) — {desc}",
            item.owner_handle,
            item.name,
            item.owner_handle,
            item.name,
            lang.code()
        );
    }
    Ok(markdown_response(md, lang))
}

/// Renders a package documentation index in Markdown.
#[must_use]
pub fn docs_index_md(
    page: &DocsIndexPage,
    lang: Lang,
) -> String {
    let mut md = format!(
        "# {} `{}` — {}\n\n{}: {}% ({} {})\n\n## {}\n\n",
        page.id,
        page.version,
        tr(lang, "Documentation", "文档"),
        tr(lang, "Documented", "文档覆盖率"),
        page.documented_percent(),
        page.total_decls,
        tr(lang, "declarations", "个声明"),
        tr(lang, "Modules", "模块"),
    );
    for module in &page.modules {
        let _ = writeln!(
            md,
            "- [{}](/docs/{}/{}/{}.md?lang={}) ({} {})",
            module.path,
            page.id,
            page.version,
            module.path,
            lang.code(),
            module.decls,
            tr(lang, "decls", "个声明")
        );
    }
    if let Some(readme) = &page.readme_html {
        let _ = write!(md, "\n## README\n\n{}\n", strip_html_tags(readme));
    }
    md
}

/// Renders a documented module page in Markdown.
#[must_use]
pub fn docs_module_md(
    page: &DocModulePage,
    lang: Lang,
) -> String {
    format!(
        "# {} `{}` — {}\n\n{}: `{}`\n\n{}\n",
        page.id,
        page.version,
        page.module,
        tr(lang, "Source", "源文件"),
        page.source_file,
        strip_html_tags(&page.html),
    )
}

/// `GET /log.md`
///
/// # Errors
///
/// `E_DB` when the log cannot be read.
pub async fn log_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> PageResult<Response> {
    let (entries, head) = repo::log_page(&state.pool, 0, 100).await?;
    let (seq, hash) = head.map_or_else(
        || (0, "0".repeat(64)),
        |entry| (entry.seq, entry.entry_hash),
    );
    let mut md = format!(
        "# {}\n\n- {}: {seq}\n- {}: `{hash}`\n\n",
        tr(lang, "Transparency Log", "透明日志"),
        tr(lang, "Head sequence", "链头序号"),
        tr(lang, "Head hash", "链头哈希"),
    );
    for entry in &entries {
        let _ = writeln!(
            md,
            "- #{}: [{}] {} (`{}`) — {}",
            entry.seq, entry.kind, entry.summary, entry.hash, entry.at
        );
    }
    Ok(markdown_response(md, lang))
}

/// `GET /cli.md`
pub async fn cli_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> Response {
    let base = &state.config.base_url;
    let md = format!(
        "# {}\n\n## {}\n\n```sh\ncurl -fsSL '{base}/install.sh' | sh\n```\n\n```powershell\nirm '{base}/install.ps1' | iex\n```\n\n## {}\n\n- `aevia login` — {}\n- `aevia add <owner>/<name>` — {}\n- `aevia publish` — {}\n- `aevia yank <owner>/<name>@<version>` — {}\n- `aevia search <query>` — {}\n",
        tr(lang, "Aevia CLI Guide", "Aevia 命令行指南"),
        tr(lang, "Install", "安装"),
        tr(lang, "Commands", "常用命令"),
        tr(
            lang,
            "authenticate with GitHub, ORCID, or Passkey and bind a signing key",
            "通过浏览器验证身份并绑定签名密钥"
        ),
        tr(
            lang,
            "add a dependency to aevia.toml",
            "添加依赖到 aevia.toml"
        ),
        tr(
            lang,
            "sign and publish a package version",
            "签名并发布包版本"
        ),
        tr(lang, "yank a published version", "撤回已发布的版本"),
        tr(lang, "search the registry", "搜索注册中心包"),
    );
    markdown_response(md, lang)
}

/// `GET /playground.md`
pub async fn playground_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> Response {
    let enabled = state.config.playground.is_some();
    let md = format!(
        "# {}\n\n{}: {}\n\n`POST /api/v1/playground/run` `{{\"source\": \"...\", \"mode\": \"run\"}}`\n",
        tr(lang, "Aevia Playground", "Aevia 在线演练场"),
        tr(lang, "Status", "状态"),
        if enabled {
            tr(lang, "Available", "可用")
        } else {
            tr(lang, "Disabled on this deployment", "当前部署未启用")
        },
    );
    markdown_response(md, lang)
}

/// `GET /spec.md`
pub async fn spec_index_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> Response {
    let spec = state.spec.read().await.clone();
    let book = spec.book();
    let mut md = format!(
        "# {} (rev {})\n\n",
        tr(lang, "Aevia Language Specification", "Aevia 语言规范"),
        book.revision
    );
    for ch in &book.chapters {
        let title = if lang == Lang::En {
            &ch.title_en
        } else {
            &ch.title
        };
        let _ = writeln!(
            md,
            "- [{} {}](/spec/{}.md?lang={})",
            ch.number,
            title,
            ch.slug,
            lang.code()
        );
    }
    markdown_response(md, lang)
}

/// `GET /spec/all.md`
pub async fn spec_all_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> Response {
    let spec = state.spec.read().await.clone();
    let book = spec.book();
    let mut md = String::new();
    for ch in &book.chapters {
        if let Some(raw) = spec.markdown(&ch.slug, lang) {
            md.push_str(raw);
            md.push_str("\n\n---\n\n");
        }
    }
    markdown_response(md, lang)
}

/// `GET /stdlib.md`
pub async fn stdlib_index_md(
    State(state): State<AppState>,
    Language(lang): Language,
) -> Response {
    let stdlib = state.stdlib_docs.read().await.clone();
    let book = stdlib.book_for(lang);
    let mut md = format!(
        "# {}\n\n",
        tr(lang, "Aevia Standard Library", "Aevia 标准库")
    );
    for module in &book.modules {
        let summary = module.summary.as_deref().unwrap_or("");
        let _ = writeln!(
            md,
            "- [{}](/stdlib/{}.md?lang={}) — {summary}",
            module.name,
            module.slug,
            lang.code()
        );
    }
    markdown_response(md, lang)
}

/// Renders a standard library module in Markdown.
#[must_use]
pub fn stdlib_module_md(
    module: &StdlibModule,
    lang: Lang,
) -> String {
    let mut md = format!("# {}\n\n", module.name);
    if let Some(summary) = &module.summary {
        let _ = writeln!(md, "> {summary}\n");
    }
    if !module.html.is_empty() {
        let _ = writeln!(md, "{}\n", strip_html_tags(&module.html));
    }
    if !module.items.is_empty() {
        let _ = writeln!(md, "## {}\n", tr(lang, "Declarations", "声明"));
        for item in &module.items {
            let _ = writeln!(
                md,
                "### `{}` ({})\n\n```aevia\n{}\n```\n",
                item.name, item.kind, item.signature
            );
            if let Some(doc) = &item.doc {
                let _ = writeln!(md, "{doc}\n");
            }
            for ex in &item.examples {
                let _ = writeln!(md, "```aevia\n{ex}\n```\n");
            }
        }
    }
    md
}

/// Renders a manual's chapter index in Markdown.
#[must_use]
pub fn manual_index_md(
    kind: ManualKind,
    chapters: &[ManualChapter],
    lang: Lang,
) -> String {
    let mut md = format!("# {}\n\n", kind.title(lang));
    for ch in chapters {
        let _ = writeln!(
            md,
            "- [{}]({}/{}.md?lang={})",
            ch.title,
            kind.route(),
            ch.slug,
            lang.code()
        );
    }
    md
}

/// Renders a manual's combined single-document Markdown.
#[must_use]
pub fn manual_all_md(
    kind: ManualKind,
    chapters: &[ManualChapter],
    lang: Lang,
) -> String {
    let mut md = format!("# {}\n\n", kind.title(lang));
    for ch in chapters {
        md.push_str(&ch.markdown);
        md.push_str("\n\n---\n\n");
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use aevia_registry_core::vm::OwnerView;
    use aevia_registry_core::vm::ProfileLink;

    #[test]
    fn user_md_includes_rich_profile_fields_in_both_languages() {
        let page = UserPage {
            owner: OwnerView {
                kind: "github".to_string(),
                handle: "apich".to_string(),
                display_name: Some("Apich".to_string()),
                status_text: Some("Working on PDEs".to_string()),
                bio: Some("Scientific computing lab.".to_string()),
                affiliation: Some("Apich Institute".to_string()),
                location: Some("Zurich".to_string()),
                public_email: Some("hi@apich.org".to_string()),
                website: Some("https://apich.org".to_string()),
                github_login: Some("apich".to_string()),
                orcid_id: Some("0000-0002-1825-0097".to_string()),
                social_links: vec![ProfileLink {
                    label: "Scholar".to_string(),
                    url: "https://scholar.google.com/x".to_string(),
                }],
                ..OwnerView::default()
            },
            joined_at: "2026-10-01T00:00:00Z".to_string(),
            downloads: 42,
            packages: Vec::new(),
        };
        let en = user_md(&page, Some("Longer **bio**."), Lang::En);
        assert!(en.contains("Working on PDEs"));
        assert!(en.contains("Longer **bio**."));
        assert!(en.contains("https://orcid.org/0000-0002-1825-0097"));
        assert!(en.contains("[Scholar](https://scholar.google.com/x)"));

        let zh = user_md(&page, Some("中文简介"), Lang::Zh);
        assert!(zh.contains("个人概览"));
        assert!(zh.contains("中文简介"));
    }

    #[test]
    fn strip_html_tags_decodes_entities() {
        assert_eq!(strip_html_tags("<p>a &lt; b &amp; c</p>"), "a < b & c");
    }
}
