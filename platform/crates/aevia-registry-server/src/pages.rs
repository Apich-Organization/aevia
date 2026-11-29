//! The HTML pages, and the view models they render.
//!
//! Every handler here does the same three things: read rows, turn them into the
//! view models from `aevia_registry_core::vm`, and hand them to a page function
//! in `aevia_registry_web`. No markup lives in this file, and no SQL lives in
//! the page functions — the boundary is the view model, which is why a page can
//! be unit-tested without a database and a query can be changed without
//! touching a template.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use axum::Form;
use axum::extract::OriginalUri;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::Html;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::response::Response;
use chrono::Utc;
use serde::Deserialize;

use aevia_registry_core::Lang;
use aevia_registry_core::PackageId;
use aevia_registry_core::vm::AccountPage;
use aevia_registry_core::vm::CrateCard;
use aevia_registry_core::vm::CrateList;
use aevia_registry_core::vm::CratePage;
use aevia_registry_core::vm::DependencyView;
use aevia_registry_core::vm::DependentView;
use aevia_registry_core::vm::DocModulePage;
use aevia_registry_core::vm::DocsIndexPage;
use aevia_registry_core::vm::KeyView;
use aevia_registry_core::vm::LinkedIdentitiesView;
use aevia_registry_core::vm::OwnerView;
use aevia_registry_core::vm::PasskeyView;
use aevia_registry_core::vm::ProfileLink;
use aevia_registry_core::vm::UserPage;
use aevia_registry_core::vm::VersionView;
use aevia_registry_db::models::PackageSummary;
use aevia_registry_db::models::ProfileUpdate;
use aevia_registry_db::models::Publisher;
use aevia_registry_db::models::Version;
use aevia_registry_db::repo;
use aevia_registry_web as web;

use crate::error::PageError;
use crate::error::PageResult;
use crate::http::Language;
use crate::state::AppState;

/// How many packages a list page shows.
const PER_PAGE: i64 = 20;

/// How many entries the log page shows.
const LOG_PAGE: i64 = 100;

/// Percent-encodes a value for a query string.
#[must_use]
pub fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            | b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            },
            | _ => {
                let _ = write!(out, "%{byte:02X}");
            },
        }
    }
    out
}

/// `GET /`
///
/// # Errors
///
/// `E_DB` when the counts or the recent list cannot be read.
pub async fn home(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let catalog = repo::stats(&state.pool).await?;
    let (recent, _) = repo::list_packages(&state.pool, "", "recent", 6, 0).await?;
    let cards = cards_of(&recent);
    let viewer = state.viewer(&headers).await;
    Ok(Html(web::home(
        lang,
        &catalog,
        &cards,
        &state.config.base_url,
        viewer.as_ref(),
    )))
}

/// The query of `/crates`.
#[derive(Deserialize)]
pub struct ListQuery {
    /// The search text.
    pub q: Option<String>,
    /// `relevance`, `downloads`, `recent` or `name`.
    pub sort: Option<String>,
    /// The page, one-based.
    pub page: Option<i64>,
}

/// `GET /crates`
///
/// # Errors
///
/// `E_DB` when the list cannot be read.
pub async fn crates(
    State(state): State<AppState>,
    Language(lang): Language,
    Query(query): Query<ListQuery>,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let search = query.q.unwrap_or_default();
    let sort = query.sort.unwrap_or_else(|| "recent".to_string());
    let sort = match sort.as_str() {
        | "downloads" | "recent" | "name" | "relevance" => sort,
        | _ => "recent".to_string(),
    };
    let page = query.page.unwrap_or(1).max(1);
    let (items, total) = repo::list_packages(
        &state.pool,
        &search,
        &sort,
        PER_PAGE,
        page.saturating_sub(1).saturating_mul(PER_PAGE),
    )
    .await?;
    let list = CrateList {
        total,
        page,
        per_page: PER_PAGE,
        query: search,
        sort,
        items: cards_of(&items),
    };
    let viewer = state.viewer(&headers).await;
    Ok(Html(web::crate_list(lang, &list, viewer.as_ref())))
}

/// `GET /crates/{owner}/{name}` (or `/crates/{owner}/{name}.md`)
///
/// # Errors
///
/// `404` when the package does not exist, `E_DB` when a read fails.
pub async fn crate_detail(
    State(state): State<AppState>,
    Language(lang): Language,
    Path((owner, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> PageResult<Response> {
    if let Some(real_name) = name.strip_suffix(".md") {
        let (page, _, raw_readme) =
            build_crate_page_with_readme(&state, &headers, &owner, real_name, None).await?;
        return Ok(crate::seo::markdown_response(
            crate::markdown_pages::crate_detail_md(&page, raw_readme.as_deref(), lang),
            lang,
        ));
    }
    let (page, viewer) = build_crate_page(&state, &headers, &owner, &name, None).await?;
    Ok(Html(web::crate_page(lang, &page, viewer.as_ref())).into_response())
}

/// `GET /crates/{owner}/{name}/{version}` (or `/crates/{owner}/{name}/{version}.md`)
///
/// # Errors
///
/// `404` when the package or the version does not exist.
pub async fn crate_version(
    State(state): State<AppState>,
    Language(lang): Language,
    Path((owner, name, version)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> PageResult<Response> {
    if let Some(real_version) = version.strip_suffix(".md") {
        let (page, _, raw_readme) = build_crate_page_with_readme(
            &state,
            &headers,
            &owner,
            &name,
            Some(real_version.to_string()),
        )
        .await?;
        return Ok(crate::seo::markdown_response(
            crate::markdown_pages::crate_detail_md(&page, raw_readme.as_deref(), lang),
            lang,
        ));
    }
    let (page, viewer) = build_crate_page(&state, &headers, &owner, &name, Some(version)).await?;
    Ok(Html(web::crate_page(lang, &page, viewer.as_ref())).into_response())
}

pub(crate) async fn build_crate_page(
    state: &AppState,
    headers: &HeaderMap,
    owner: &str,
    name: &str,
    version: Option<String>,
) -> PageResult<(CratePage, Option<aevia_registry_core::vm::Viewer>)> {
    let (page, viewer, _) =
        build_crate_page_with_readme(state, headers, owner, name, version).await?;
    Ok((page, viewer))
}

async fn build_crate_page_with_readme(
    state: &AppState,
    headers: &HeaderMap,
    owner: &str,
    name: &str,
    version: Option<String>,
) -> PageResult<(
    CratePage,
    Option<aevia_registry_core::vm::Viewer>,
    Option<String>,
)> {
    let id = PackageId::new(owner, name)?;
    let Some((package, owner_row)) =
        repo::package_by_handle(&state.pool, id.owner(), &id.name_key()).await?
    else {
        return Err(PageError::not_found(format!(
            "There is no package called {id}."
        )));
    };
    let versions = repo::versions(&state.pool, package.id).await?;
    let selected = match &version {
        | Some(version) => {
            versions
                .iter()
                .find(|row| &row.version == version)
                .cloned()
                .ok_or_else(|| PageError::not_found(format!("{id} has no version {version}.")))?
        },
        | None => {
            repo::latest_version(&state.pool, package.id)
                .await?
                .or_else(|| versions.first().cloned())
                .ok_or_else(|| PageError::not_found(format!("{id} has no published versions.")))?
        },
    };
    let downloads = repo::package_downloads(&state.pool, package.id).await?;
    let viewer = state.current(headers).await;
    let can_manage = match viewer.as_ref() {
        | Some((_, publisher)) => {
            repo::resolve_publishing_owner(&state.pool, publisher.id, &owner_row.handle).await?
                == Some(package.owner_id)
        },
        | None => false,
    };
    let dependencies: Vec<DependencyView> =
        aevia_registry_core::index::deps_from_json(&selected.dependencies)
            .into_iter()
            .map(|dependency| {
                DependencyView {
                    import: dependency.label(),
                    package: dependency.package,
                    req: dependency.req,
                }
            })
            .collect();
    let package_id = PackageId::new(&owner_row.handle, &package.name)?;
    let dependents: Vec<DependentView> =
        repo::reverse_dependencies(&state.pool, &package_id.key(), 20)
            .await?
            .into_iter()
            .map(|row| {
                DependentView {
                    package: format!("{}/{}", row.owner_handle, row.name),
                    version: row.version,
                    req: row.req,
                }
            })
            .collect();
    let viewer_view = viewer
        .as_ref()
        .map(|(_, publisher)| crate::state::viewer_of(publisher));
    Ok((
        CratePage {
            id: package_id,
            edition: package.edition.clone(),
            authors: package.authors.clone(),
            description: package.description.clone(),
            license: package.license.clone(),
            license_file: package.license_file.clone(),
            repository: package.repository.clone(),
            homepage: package.homepage.clone(),
            documentation: package.documentation.clone(),
            keywords: package.keywords.clone(),
            categories: package.categories.clone(),
            readme_html: selected
                .readme
                .as_deref()
                .map(aevia_registry_docs::render_markdown),
            versions: versions.iter().map(version_view).collect(),
            selected: version_view(&selected),
            owners: vec![owner_view(&owner_row)],
            dependencies,
            dependents,
            created_at: package.created_at.to_rfc3339(),
            updated_at: package.updated_at.to_rfc3339(),
            downloads,
            can_manage,
        },
        viewer_view,
        selected.readme,
    ))
}

/// `GET /cli`
pub async fn cli(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> Html<String> {
    Html(web::cli_page(
        lang,
        &state.config.base_url,
        state.viewer(&headers).await.as_ref(),
    ))
}

/// `GET /playground`
pub async fn playground(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> Html<String> {
    Html(web::playground_page(
        lang,
        state.config.playground.is_some(),
        state.viewer(&headers).await.as_ref(),
    ))
}

/// `GET /users/{handle}` (or `/users/{handle}.md`)
///
/// # Errors
///
/// `404` when nobody has that handle, `E_DB` when a read fails.
pub async fn user(
    State(state): State<AppState>,
    Language(lang): Language,
    Path(handle): Path<String>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let md_requested = handle.strip_suffix(".md");
    let lookup_handle = md_requested.unwrap_or(&handle).trim();
    let Some(publisher) = repo::publisher_by_any_handle(&state.pool, lookup_handle).await? else {
        return Err(PageError::not_found(match lang {
            | Lang::En => format!("There is no publisher called {lookup_handle}."),
            | Lang::Zh => format!("没有名为 {lookup_handle} 的发布者。"),
        })
        .in_lang(lang));
    };
    let packages = repo::packages_for_publisher(&state.pool, publisher.id).await?;
    let page = UserPage {
        owner: owner_view(&publisher),
        joined_at: publisher.created_at.to_rfc3339(),
        downloads: packages.iter().map(|package| package.downloads).sum(),
        packages: cards_of(&packages),
    };
    if md_requested.is_some() {
        return Ok(crate::seo::markdown_response(
            crate::markdown_pages::user_md(&page, publisher.about.as_deref(), lang),
            lang,
        ));
    }
    Ok(Html(web::user_page(
        lang,
        &page,
        state.viewer(&headers).await.as_ref(),
    ))
    .into_response())
}

/// `GET /docs`
///
/// # Errors
///
/// `E_DB` when the list cannot be read.
pub async fn docs_landing(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let (items, _) = repo::list_packages(&state.pool, "", "recent", 60, 0).await?;
    let documented: Vec<PackageSummary> = items.into_iter().filter(|item| item.has_docs).collect();
    let cards = cards_of(&documented);
    Ok(Html(web::docs_landing(
        lang,
        &cards,
        state.viewer(&headers).await.as_ref(),
    )))
}

/// `GET /docs/{owner}/{name}` — the newest documented version.
///
/// # Errors
///
/// `404` when the package has no documentation.
pub async fn docs_latest(
    State(state): State<AppState>,
    Language(lang): Language,
    Path((owner, name)): Path<(String, String)>,
    OriginalUri(uri): OriginalUri,
) -> PageResult<Response> {
    let md_requested = name.strip_suffix(".md");
    let real_name = md_requested.unwrap_or(&name);
    let id = PackageId::new(&owner, real_name)?;
    let Some((package, _)) =
        repo::package_by_handle(&state.pool, id.owner(), &id.name_key()).await?
    else {
        return Err(PageError::not_found(match lang {
            | Lang::En => format!("There is no package called {id}."),
            | Lang::Zh => format!("没有名为 {id} 的包。"),
        })
        .in_lang(lang));
    };
    let documented = repo::versions_with_docs(&state.pool, package.id).await?;
    let Some(version) = documented.first() else {
        return Err(PageError::not_found(match lang {
            | Lang::En => format!("{id} has no built documentation yet."),
            | Lang::Zh => format!("{id} 尚未生成文档。"),
        })
        .in_lang(lang));
    };
    let suffix = if md_requested.is_some() {
        ".md"
    } else {
        ""
    };
    let mut destination = format!("/docs/{id}/{version}{suffix}");
    if let Some(language) = uri.query().and_then(crate::http::query_language) {
        destination.push_str("?lang=");
        destination.push_str(language.code());
    }
    Ok(Redirect::to(&destination).into_response())
}

/// `GET /docs/{owner}/{name}/{version}` (or `.md`)
///
/// # Errors
///
/// `404` when the version has no documentation.
pub async fn docs_index(
    State(state): State<AppState>,
    Language(lang): Language,
    Path((owner, name, version)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let md_requested = version.strip_suffix(".md");
    let real_version = md_requested.unwrap_or(&version);
    let (id, package, row) = resolve_version(&state, &owner, &name, real_version).await?;
    if let Some(status) = docs_build_status(&id, &row, lang) {
        return Ok(status);
    }
    let (modules, index, other_versions) = tokio::try_join!(
        repo::docs_outline(&state.pool, row.id),
        repo::docs_page(&state.pool, row.id, ""),
        repo::versions_with_docs(&state.pool, package.id),
    )?;
    let total_decls: usize = modules.iter().map(|module| module.decls).sum();
    let undocumented: usize = modules.iter().map(|module| module.undocumented).sum();
    let page = DocsIndexPage {
        id,
        version: row.version.clone(),
        modules,
        total_decls,
        undocumented,
        readme_html: index.map(|page| page.html),
        generated_at: row.docs_generated_at.unwrap_or(row.created_at).to_rfc3339(),
        other_versions,
    };
    if md_requested.is_some() {
        return Ok(crate::seo::markdown_response(
            crate::markdown_pages::docs_index_md(&page, lang),
            lang,
        ));
    }
    Ok(Html(web::docs_index(
        lang,
        &page,
        state.viewer(&headers).await.as_ref(),
    ))
    .into_response())
}

/// `GET /docs/{owner}/{name}/{version}/{module}` (or `.md`)
///
/// # Errors
///
/// `404` when the module page does not exist.
pub async fn docs_module(
    State(state): State<AppState>,
    Language(lang): Language,
    Path((owner, name, version, module)): Path<(String, String, String, String)>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let md_requested = module.strip_suffix(".md");
    let real_module = md_requested.unwrap_or(&module);
    let (id, _package, row) = resolve_version(&state, &owner, &name, &version).await?;
    if let Some(status) = docs_build_status(&id, &row, lang) {
        return Ok(status);
    }
    let (modules, page) = tokio::try_join!(
        repo::docs_outline(&state.pool, row.id),
        repo::docs_page(&state.pool, row.id, real_module),
    )?;
    let Some(page) = page else {
        return Err(PageError::not_found(match lang {
            | Lang::En => format!("{id} {version} has no module `{real_module}`."),
            | Lang::Zh => format!("{id} {version} 中没有模块 `{real_module}`。"),
        })
        .in_lang(lang));
    };
    let model = DocModulePage {
        id,
        version: row.version.clone(),
        module: page.path.clone(),
        html: page.html.clone(),
        modules,
        source_file: page.source_file.clone(),
        decls: usize::try_from(page.decls).unwrap_or(0),
        undocumented: usize::try_from(page.undocumented).unwrap_or(0),
    };
    if md_requested.is_some() {
        return Ok(crate::seo::markdown_response(
            crate::markdown_pages::docs_module_md(&model, lang),
            lang,
        ));
    }
    Ok(Html(web::docs_module(
        lang,
        &model,
        state.viewer(&headers).await.as_ref(),
    ))
    .into_response())
}

fn docs_build_status(
    id: &PackageId,
    row: &Version,
    lang: Lang,
) -> Option<Response> {
    let (status, message) = match (row.docs_status.as_str(), lang) {
        | ("built", _) => return None,
        | ("pending", Lang::En) => {
            (
                StatusCode::ACCEPTED,
                "Documentation is queued. Refresh this page shortly.",
            )
        },
        | ("pending", Lang::Zh) => (StatusCode::ACCEPTED, "文档正在排队生成，请稍后刷新。"),
        | ("failed", Lang::En) => {
            (
                StatusCode::NOT_FOUND,
                "Documentation could not be built for this release.",
            )
        },
        | ("failed", Lang::Zh) => (StatusCode::NOT_FOUND, "此版本的文档生成失败。"),
        | (_, Lang::En) => {
            (
                StatusCode::NOT_FOUND,
                "This release has no hosted documentation.",
            )
        },
        | (_, Lang::Zh) => (StatusCode::NOT_FOUND, "此版本没有托管文档。"),
    };
    let html = web::docs_build_status(lang, id, &row.version, message);
    let mut response = (status, Html(html)).into_response();
    if status == StatusCode::ACCEPTED {
        response.headers_mut().insert(
            header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("3"),
        );
    }
    Some(response)
}

async fn resolve_version(
    state: &AppState,
    owner: &str,
    name: &str,
    version: &str,
) -> PageResult<(PackageId, aevia_registry_db::models::Package, Version)> {
    let requested = PackageId::new(owner, name)?;
    let Some((package, owner_row)) =
        repo::package_by_handle(&state.pool, requested.owner(), &requested.name_key()).await?
    else {
        return Err(PageError::not_found(format!(
            "There is no package called {requested}."
        )));
    };
    let Some(row) = repo::version(&state.pool, package.id, version).await? else {
        return Err(PageError::not_found(format!(
            "{requested} has no version {version}."
        )));
    };
    // The canonical spelling comes from the database, not from the URL, so a
    // link typed in the wrong case still resolves and then redirects the reader
    // to the name the author chose.
    let id = PackageId::new(&owner_row.handle, &package.name)?;
    Ok((id, package, row))
}

/// `GET /account`
///
/// # Errors
///
/// `403` when nobody is signed in, `E_DB` when a read fails.
pub async fn account(
    State(state): State<AppState>,
    Language(lang): Language,
    Query(query): Query<BTreeMap<String, String>>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Ok(Redirect::to("/login?next=/account").into_response());
    };
    let (keys, packages, passkeys) = tokio::try_join!(
        repo::signing_keys(&state.pool, publisher.id),
        repo::packages_for_publisher(&state.pool, publisher.id),
        repo::passkeys_for_publisher(&state.pool, publisher.id),
    )?;
    let page = AccountPage {
        viewer: crate::state::viewer_of(&publisher),
        profile_status: publisher.status_text.clone(),
        profile_bio: publisher.bio.clone(),
        profile_about: publisher.about.clone(),
        profile_affiliation: publisher.affiliation.clone(),
        profile_location: publisher.location.clone(),
        profile_public_email: publisher.public_email.clone(),
        profile_website: publisher.website.clone(),
        profile_social_links: parse_social_links_json(&publisher.social_links),
        identities: LinkedIdentitiesView {
            github_configured: state.config.github.is_some(),
            orcid_configured: state.config.orcid.is_some(),
            github_login: publisher
                .github_login
                .clone()
                .or_else(|| (publisher.kind == "github").then(|| publisher.handle.clone())),
            can_unlink_github: publisher.github_id.is_some() && publisher.orcid_id.is_some(),
            orcid_id: publisher
                .orcid_id
                .clone()
                .or_else(|| (publisher.kind == "orcid").then(|| publisher.handle.clone())),
            can_unlink_orcid: publisher.orcid_id.is_some() && publisher.github_id.is_some(),
        },
        passkeys: passkeys
            .iter()
            .map(|pk| {
                PasskeyView {
                    id: pk.id,
                    label: pk.label.clone(),
                    algorithm: crate::auth::webauthn::algorithm_name(pk.cose_alg).to_string(),
                    created_at: pk.created_at.to_rfc3339(),
                    last_used_at: pk.last_used_at.map(|dt| dt.to_rfc3339()),
                }
            })
            .collect(),
        keys: keys
            .iter()
            .map(|key| {
                KeyView {
                    id: key.id,
                    kind: key.kind.clone(),
                    fingerprint: key.fingerprint.clone(),
                    label: key.label.clone(),
                    created_at: key.created_at.to_rfc3339(),
                    revoked: key.revoked_at.is_some(),
                }
            })
            .collect(),
        packages: cards_of(&packages),
    };
    let notice = query
        .get("notice")
        .or_else(|| query.get("key"))
        .map(String::as_str);
    Ok(Html(web::account_with_notice(lang, &page, notice)).into_response())
}

/// The form of `POST /account/profile`.
#[derive(Deserialize)]
pub struct ProfileForm {
    /// Display name.
    pub display_name: Option<String>,
    /// Short current status text.
    pub status_text: Option<String>,
    /// One-sentence bio.
    pub bio: Option<String>,
    /// Extended Markdown about section.
    pub about: Option<String>,
    /// Institution or organisation affiliation.
    pub affiliation: Option<String>,
    /// Geographic location.
    pub location: Option<String>,
    /// Public contact email.
    pub public_email: Option<String>,
    /// Website URL.
    pub website: Option<String>,
    /// Custom social links, one per line (`Label | https://...`).
    pub social_links_text: Option<String>,
}

fn clean_single_line(
    raw: Option<&str>,
    max_chars: usize,
) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let normalized: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect();
    (!normalized.is_empty()).then_some(normalized)
}

#[allow(
    clippy::single_call_fn,
    reason = "isolates multiline profile bio normalization"
)]
fn clean_multiline(
    raw: Option<&str>,
    max_chars: usize,
) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let normalized: String = text.replace("\r\n", "\n").chars().take(max_chars).collect();
    let trimmed = normalized.trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[allow(
    clippy::single_call_fn,
    reason = "isolates social link list parsing and URL validation"
)]
fn parse_social_links_text(
    raw: Option<&str>,
    lang: Lang,
) -> PageResult<Vec<ProfileLink>> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let mut links = Vec::new();
    for line in text.lines().take(8) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (raw_label, raw_url) = match trimmed.split_once('|') {
            | Some((l, u)) => (Some(l.trim()), u.trim()),
            | None => (None, trimmed),
        };
        let parsed = url::Url::parse(raw_url).map_err(|_| {
            PageError::from(aevia_registry_core::Error::new(
                "E_INPUT",
                match lang {
                    | Lang::En => {
                        format!("Social link `{raw_url}` must be a valid http:// or https:// URL.")
                    },
                    | Lang::Zh => {
                        format!("社交链接 `{raw_url}` 必须是有效的 http:// 或 https:// 网址。")
                    },
                },
            ))
            .in_lang(lang)
        })?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(PageError::from(aevia_registry_core::Error::new(
                "E_INPUT",
                match lang {
                    | Lang::En => format!("Social link `{raw_url}` must use http:// or https://."),
                    | Lang::Zh => format!("社交链接 `{raw_url}` 必须使用 http:// 或 https://。"),
                },
            ))
            .in_lang(lang));
        }
        let label = raw_label.filter(|l| !l.is_empty()).map_or_else(
            || parsed.host_str().unwrap_or("Link").to_string(),
            |l| l.chars().take(40).collect::<String>(),
        );
        links.push(ProfileLink {
            label,
            url: parsed.to_string(),
        });
    }
    Ok(links)
}

fn parse_social_links_json(value: &serde_json::Value) -> Vec<ProfileLink> {
    serde_json::from_value::<Vec<ProfileLink>>(value.clone()).unwrap_or_default()
}

/// `POST /account/profile`
///
/// # Errors
///
/// `403` when nobody is signed in, `400` when the website, email, or links are invalid.
pub async fn account_update_profile(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
    Form(form): Form<ProfileForm>,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden(match lang {
            | Lang::En => "Sign in before updating your profile.",
            | Lang::Zh => "请先登录再更新个人资料。",
        })
        .in_lang(lang));
    };
    let display_name = clean_single_line(form.display_name.as_deref(), 80);
    let status_text = clean_single_line(form.status_text.as_deref(), 100);
    let bio = clean_single_line(form.bio.as_deref(), 200);
    let about = clean_multiline(form.about.as_deref(), 2000);
    let affiliation = clean_single_line(form.affiliation.as_deref(), 120);
    let location = clean_single_line(form.location.as_deref(), 100);
    let public_email = match clean_single_line(form.public_email.as_deref(), 120) {
        | None => None,
        | Some(email) => {
            let valid = email.split_once('@').is_some_and(|(local, domain)| {
                !local.is_empty() && domain.contains('.') && !email.contains(char::is_whitespace)
            });
            if !valid {
                return Err(PageError::from(aevia_registry_core::Error::new(
                    "E_INPUT",
                    match lang {
                        | Lang::En => "Public email must be a valid email address.",
                        | Lang::Zh => "公开联系邮箱必须是有效的电子邮箱地址。",
                    },
                ))
                .in_lang(lang));
            }
            Some(email)
        },
    };
    let website = match clean_single_line(form.website.as_deref(), 200) {
        | None => None,
        | Some(raw) => {
            let parsed = url::Url::parse(&raw).map_err(|_| {
                PageError::from(aevia_registry_core::Error::new(
                    "E_INPUT",
                    match lang {
                        | Lang::En => "Website must be a valid http:// or https:// URL.",
                        | Lang::Zh => "个人主页必须是有效的 http:// 或 https:// 网址。",
                    },
                ))
                .in_lang(lang)
            })?;
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                return Err(PageError::from(aevia_registry_core::Error::new(
                    "E_INPUT",
                    match lang {
                        | Lang::En => "Website must be a valid http:// or https:// URL.",
                        | Lang::Zh => "个人主页必须是有效的 http:// 或 https:// 网址。",
                    },
                ))
                .in_lang(lang));
            }
            Some(parsed.to_string())
        },
    };
    let social_links = parse_social_links_text(form.social_links_text.as_deref(), lang)?;
    let social_links_json = serde_json::to_value(&social_links).unwrap_or_default();
    repo::update_publisher_profile(
        &state.pool,
        publisher.id,
        &ProfileUpdate {
            display_name: display_name.as_deref(),
            status_text: status_text.as_deref(),
            bio: bio.as_deref(),
            about: about.as_deref(),
            affiliation: affiliation.as_deref(),
            location: location.as_deref(),
            public_email: public_email.as_deref(),
            website: website.as_deref(),
            social_links: social_links_json,
        },
    )
    .await?;
    Ok(Redirect::to("/account?notice=profile_saved").into_response())
}

/// `POST /account/identities/github/unlink`
///
/// # Errors
///
/// `403` when nobody is signed in or GitHub is the primary namespace.
pub async fn account_unlink_github(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden("Sign in before unlinking GitHub."));
    };
    if !repo::unlink_github_from_publisher(&state.pool, publisher.id).await? {
        return Err(PageError::forbidden(
            "Cannot unlink your primary GitHub namespace identity.",
        ));
    }
    Ok(Redirect::to("/account?notice=unlinked_github").into_response())
}

/// `POST /account/identities/orcid/unlink`
///
/// # Errors
///
/// `403` when nobody is signed in or ORCID is the primary namespace.
pub async fn account_unlink_orcid(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden("Sign in before unlinking ORCID."));
    };
    if !repo::unlink_orcid_from_publisher(&state.pool, publisher.id).await? {
        return Err(PageError::forbidden(
            "Cannot unlink your primary ORCID namespace identity.",
        ));
    }
    Ok(Redirect::to("/account?notice=unlinked_orcid").into_response())
}

/// The form of `POST /account/keys`.
#[derive(Deserialize)]
pub struct KeyForm {
    /// The ASCII-armoured public key.
    pub armored: String,
    /// A label the human will recognise.
    pub label: Option<String>,
}

/// `POST /account/keys`
///
/// # Errors
///
/// `403` when nobody is signed in, `400` when the key does not parse.
pub async fn account_add_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<KeyForm>,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden("Sign in before adding a key."));
    };
    let key = aevia_registry_core::signature::SignerKey::detect(&form.armored)?;
    key.validate()?;
    let fingerprint = key.fingerprint()?;
    repo::add_signing_key(
        &state.pool,
        publisher.id,
        key.kind.as_str(),
        &fingerprint,
        &key.armored,
        form.label.as_deref(),
    )
    .await?;
    repo::append_log(
        &state.pool,
        "key",
        &format!("{} added a {} key", publisher.handle, key.kind.as_str()),
        serde_json::json!({
            "publisher": publisher.handle,
            "fingerprint": fingerprint,
            "kind": key.kind.as_str(),
        }),
    )
    .await?;
    Ok(Redirect::to("/account?key=added").into_response())
}

/// `POST /account/keys/{id}/revoke`
///
/// # Errors
///
/// `403` when nobody is signed in, `404` when the key is not theirs.
pub async fn account_revoke_key(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden("Sign in before revoking a key."));
    };
    if !repo::revoke_signing_key(&state.pool, publisher.id, id).await? {
        return Err(PageError::not_found(
            "That key is not yours, or is already revoked.",
        ));
    }
    Ok(Redirect::to("/account?key=revoked").into_response())
}

/// `GET /login`
///
/// # Errors
///
/// Never fails; a missing provider is shown as unavailable.
pub async fn login(
    State(state): State<AppState>,
    Language(lang): Language,
    Query(query): Query<BTreeMap<String, String>>,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let next = crate::state::safe_next(query.get("next").map(String::as_str));
    let viewer = state.viewer(&headers).await;
    Ok(Html(web::login(
        lang,
        viewer.as_ref(),
        &next,
        state.config.github.is_some(),
        state.config.orcid.is_some(),
    )))
}

/// `POST /logout`
///
/// # Errors
///
/// `E_DB` when the session cannot be removed.
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> PageResult<Response> {
    if let Some(id) = state.session_key(&headers) {
        repo::delete_session(&state.pool, &id).await?;
    }
    let mut response = Redirect::to("/").into_response();
    response.headers_mut().append(
        crate::http::set_cookie_header(),
        crate::http::clear_session_cookie(false),
    );
    if crate::http::is_secure(&state.config.base_url) {
        response.headers_mut().append(
            crate::http::set_cookie_header(),
            crate::http::clear_session_cookie(true),
        );
    }
    Ok(response)
}

/// `GET /log`
///
/// # Errors
///
/// `E_DB` when the log cannot be read.
pub async fn log(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let (entries, head) = repo::log_page(&state.pool, 0, LOG_PAGE).await?;
    let (seq, hash) = head.map_or_else(
        || (0, "0".repeat(64)),
        |entry| (entry.seq, entry.entry_hash),
    );
    Ok(Html(web::log_page(
        lang,
        &entries,
        seq,
        &hash,
        state.viewer(&headers).await.as_ref(),
    )))
}

// --------------------------------------------------------------------- spec

/// `GET /spec`
///
/// # Errors
///
/// Never fails: a deployment without a mounted specification renders the
/// explanation of how to mount one.
pub async fn spec_index(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let spec = state.spec.read().await.clone();
    Ok(Html(web::spec_index(
        spec.book(),
        lang,
        state.viewer(&headers).await.as_ref(),
    )))
}

/// `GET /spec/all`
///
/// # Errors
///
/// Never fails, for the same reason as [`spec_index`].
pub async fn spec_all(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let spec = state.spec.read().await.clone();
    Ok(Html(web::spec_all(
        spec.book(),
        lang,
        state.viewer(&headers).await.as_ref(),
        state.config.playground.is_some(),
    )))
}

/// `GET /spec/{slug}`
///
/// # Errors
///
/// `404` when the specification has no such chapter.
pub async fn spec_chapter(
    State(state): State<AppState>,
    Language(lang): Language,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let spec = state.spec.read().await.clone();
    if let Some(name) = slug.strip_suffix(".md") {
        let name = if name == "README" {
            "index"
        } else {
            name
        };
        let markdown = spec.markdown(name, lang).ok_or_else(|| {
            PageError::not_found(match lang {
                | Lang::En => "This chapter has no Markdown edition in English.",
                | Lang::Zh => "本章没有中文 Markdown 版本。",
            })
            .in_lang(lang)
        })?;
        return Ok(crate::seo::markdown_response(markdown.to_owned(), lang));
    }
    let book = spec.book();
    let Some(chapter) = book.chapter(&slug) else {
        return Err(
            PageError::not_found(format!("The specification has no chapter `{slug}`."))
                .in_lang(lang),
        );
    };
    Ok(Html(web::spec_page(
        book,
        chapter,
        lang,
        state.viewer(&headers).await.as_ref(),
        state.config.playground.is_some(),
    ))
    .into_response())
}

// ------------------------------------------------------------------- stdlib

/// `GET /stdlib`
///
/// # Errors
///
/// Never fails: a deployment without stdlib docs renders the explanation of
/// how to mount them.
pub async fn stdlib_index(
    State(state): State<AppState>,
    Language(lang): Language,
    headers: HeaderMap,
) -> PageResult<Html<String>> {
    let stdlib = state.stdlib_docs.read().await.clone();
    Ok(Html(web::stdlib_index(
        stdlib.book_for(lang),
        lang,
        state.viewer(&headers).await.as_ref(),
    )))
}

/// `GET /stdlib/{module}` (or `/stdlib/{module}.md`)
///
/// # Errors
///
/// `404` when no such stdlib module exists.
pub async fn stdlib_module(
    State(state): State<AppState>,
    Language(lang): Language,
    Path(module): Path<String>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let md_requested = module.strip_suffix(".md");
    let real_module = md_requested.unwrap_or(&module);
    let stdlib = state.stdlib_docs.read().await.clone();
    let book = stdlib.book_for(lang);
    let Some(found) = book.module(real_module) else {
        return Err(PageError::not_found(match lang {
            | Lang::En => format!("The standard library has no module `{real_module}`."),
            | Lang::Zh => format!("标准库中没有模块 `{real_module}`。"),
        })
        .in_lang(lang));
    };
    if md_requested.is_some() {
        return Ok(crate::seo::markdown_response(
            crate::markdown_pages::stdlib_module_md(found, lang),
            lang,
        ));
    }
    Ok(Html(web::stdlib_module(
        book,
        found,
        lang,
        state.viewer(&headers).await.as_ref(),
    ))
    .into_response())
}

// ---------------------------------------------------------- install scripts

const EMBEDDED_INSTALL_SH: &str = include_str!("../../../install.sh");
const EMBEDDED_INSTALL_PS1: &str = include_str!("../../../install.ps1");

async fn installer_script(
    path: std::path::PathBuf,
    fallback: &'static str,
) -> impl IntoResponse {
    let body = tokio::task::spawn_blocking(move || {
        crate::reload::read_document(&path, crate::reload::MARKDOWN_LIMIT)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .filter(|script| !script.trim().is_empty())
    .unwrap_or_else(|| fallback.to_owned());
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=60"),
        ],
        body,
    )
}

/// `GET /install.sh`
pub async fn install_sh(State(state): State<AppState>) -> impl IntoResponse {
    installer_script(
        state.config.install_dir.join("install.sh"),
        EMBEDDED_INSTALL_SH,
    )
    .await
}

/// `GET /install.ps1`
pub async fn install_ps1(State(state): State<AppState>) -> impl IntoResponse {
    installer_script(
        state.config.install_dir.join("install.ps1"),
        EMBEDDED_INSTALL_PS1,
    )
    .await
}

/// `GET /lang/{code}` — remembers a language and returns to the page.
///
/// A GET, not a POST: choosing a language is not a state change anyone needs to
/// protect, and a link works from every page without a form. The redirect target
/// is taken from the `Referer` and reduced to its path, so the endpoint cannot
/// be turned into an open redirect.
pub async fn set_language(
    State(state): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> Response {
    let language = aevia_registry_core::Lang::parse(&code).unwrap_or(aevia_registry_core::Lang::En);
    let target = headers
        .get(axum::http::header::REFERER)
        .and_then(|value| value.to_str().ok())
        .and_then(|referer| url::Url::parse(referer).ok())
        .filter(|url| url.origin().ascii_serialization() == state.config.base_url)
        .map(|url| {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(url.query_pairs().filter(|(key, _)| key != "lang"))
                .finish();
            if query.is_empty() {
                url.path().to_owned()
            } else {
                format!("{}?{query}", url.path())
            }
        })
        .filter(|path| path.starts_with('/') && !path.starts_with("//"))
        .unwrap_or_else(|| "/".to_string());
    let mut response = Redirect::to(&target).into_response();
    response.headers_mut().insert(
        crate::http::set_cookie_header(),
        crate::http::language_cookie(
            language.code(),
            crate::http::is_secure(&state.config.base_url),
        ),
    );
    response
}

/// `GET /static/site.css`
pub async fn site_css(Query(query): Query<BTreeMap<String, String>>) -> impl IntoResponse {
    static_asset(
        "text/css; charset=utf-8",
        web::SITE_CSS,
        web::site_css_hash(),
        query.get("v").map(String::as_str),
    )
}

/// `GET /static/app.js`
pub async fn app_js(Query(query): Query<BTreeMap<String, String>>) -> impl IntoResponse {
    static_asset(
        "text/javascript; charset=utf-8",
        web::APP_JS,
        web::app_js_hash(),
        query.get("v").map(String::as_str),
    )
}

/// `GET /static/mermaid.min.js`
pub async fn mermaid_js(Query(query): Query<BTreeMap<String, String>>) -> impl IntoResponse {
    static_asset(
        "text/javascript; charset=utf-8",
        web::MERMAID_JS,
        web::mermaid_js_hash(),
        query.get("v").map(String::as_str),
    )
}

fn static_asset(
    content_type: &'static str,
    body: &'static str,
    hash: &str,
    version: Option<&str>,
) -> Response {
    let cache_control = if version == Some(hash) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=300"
    };
    let etag = format!("\"{hash}\"");
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, cache_control),
            (header::ETAG, &etag),
        ],
        body,
    )
        .into_response()
}

/// `GET /healthz`
///
/// # Errors
///
/// `503` when the database does not answer.
pub async fn healthz(State(state): State<AppState>) -> Response {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
    {
        | Ok(_) => {
            (
                StatusCode::OK,
                axum::Json(serde_json::json!({
                    "status": "ok",
                    "registry": state.config.registry_name,
                    "time": Utc::now().to_rfc3339(),
                })),
            )
                .into_response()
        },
        | Err(error) => {
            tracing::warn!(%error, "health check cannot reach PostgreSQL");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({
                    "status": "degraded",
                })),
            )
                .into_response()
        },
    }
}

// ------------------------------------------------------------- conversions

pub(crate) fn cards_of(items: &[PackageSummary]) -> Vec<CrateCard> {
    items
        .iter()
        .filter_map(|item| {
            let id = PackageId::new(&item.owner_handle, &item.name).ok()?;
            Some(CrateCard {
                id,
                description: item.description.clone(),
                version: item
                    .latest_version
                    .clone()
                    .unwrap_or_else(|| "—".to_string()),
                updated_at: item.updated_at.to_rfc3339(),
                downloads: item.downloads,
                has_docs: item.has_docs,
            })
        })
        .collect()
}

pub(crate) fn owner_view(publisher: &Publisher) -> OwnerView {
    OwnerView {
        kind: publisher.kind.clone(),
        handle: publisher.handle.clone(),
        display_name: publisher.display_name.clone(),
        avatar_url: publisher.avatar_url.clone(),
        github_login: publisher
            .github_login
            .clone()
            .or_else(|| (publisher.kind == "github").then(|| publisher.handle.clone())),
        orcid_id: publisher
            .orcid_id
            .clone()
            .or_else(|| (publisher.kind == "orcid").then(|| publisher.handle.clone())),
        status_text: publisher.status_text.clone(),
        bio: publisher.bio.clone(),
        about_html: publisher
            .about
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(aevia_registry_docs::render_markdown),
        affiliation: publisher.affiliation.clone(),
        location: publisher.location.clone(),
        public_email: publisher.public_email.clone(),
        website: publisher.website.clone(),
        social_links: parse_social_links_json(&publisher.social_links),
    }
}

fn version_view(row: &Version) -> VersionView {
    VersionView {
        version: row.version.clone(),
        checksum: row.checksum.clone(),
        size: u64::try_from(row.size_bytes).unwrap_or(0),
        published_at: row.created_at.to_rfc3339(),
        yanked: row.yanked,
        docs: row.docs_status == "built",
        key_kind: row.key_kind.clone(),
        fingerprint: row.fingerprint.clone(),
        downloads: row.downloads,
    }
}
