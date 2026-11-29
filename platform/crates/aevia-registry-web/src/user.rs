//! `/users/{handle}` — a publisher's public page.
//!
//! The account page is private (keys, sessions); this one is what a reader
//! reaches from a package's owner line: who published it, since when, and
//! everything else they publish. It shows no key material — the fingerprints
//! that matter are on each version.

use aevia_registry_core::Lang;
use aevia_registry_core::vm::UserPage;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::AnyView;
use leptos::prelude::*;

use crate::Msg;
use crate::crates::card_in;
use crate::date_only;
use crate::layout;
use crate::layout::provider_badge;
use crate::thousands;

const PACKAGES: Msg = Msg::new("packages", "包");
const NO_PACKAGES: Msg = Msg::new("This publisher has no packages yet.", "该发布者尚无包。");
const JOINED: Msg = Msg::new("joined", "加入于");
const DOWNLOADS: Msg = Msg::new("downloads", "下载");
const DOCUMENTED: Msg = Msg::new("documented", "含文档");
const EDIT_PROFILE: Msg = Msg::new("Edit profile", "编辑资料");
const ORCID_LABEL: Msg = Msg::new("ORCID", "ORCID");
const GITHUB_LABEL: Msg = Msg::new("GitHub", "GitHub");
const AFFILIATION_LABEL: Msg = Msg::new("Affiliation", "所属机构");
const LOCATION_LABEL: Msg = Msg::new("Location", "所在地");
const EMAIL_LABEL: Msg = Msg::new("Contact", "联系邮箱");
const WEBSITE_LABEL: Msg = Msg::new("Website", "个人主页");
const ABOUT_SECTION: Msg = Msg::new("about", "个人简介");
const LINKS_SECTION: Msg = Msg::new("links", "个人与社交链接");
const PLAIN_TEXT_PROFILE: Msg = Msg::new("Markdown", "Markdown");
const JSON_PROFILE: Msg = Msg::new("JSON", "JSON");

/// Renders `/users/{handle}`.
#[must_use]
pub fn user_page(
    lang: Lang,
    page: &UserPage,
    viewer: Option<&Viewer>,
) -> String {
    let handle = page.owner.handle.clone();
    let is_self = viewer.is_some_and(|v| v.handle.eq_ignore_ascii_case(&handle));
    let avatar_el = match &page.owner.avatar_url {
        | Some(url) if !url.is_empty() => {
            view! {
                <img class="avatar avatar-lg" src=url.clone() alt="" width="64" height="64" loading="lazy"/>
            }
            .into_any()
        },
        | _ => {
            let initial = page.owner.handle.chars().next().map_or_else(
                || "?".to_string(),
                |character| character.to_uppercase().to_string(),
            );
            view! {
                <span class="avatar avatar-lg avatar-fallback" aria-hidden="true">{initial}</span>
            }
            .into_any()
        },
    };
    let title = page
        .owner
        .display_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| handle.clone());

    let status_pill = page
        .owner
        .status_text
        .clone()
        .filter(|s| !s.is_empty())
        .map(|s| view! { <span class="status-pill">{s}</span> });

    let bio = page.owner.bio.clone().filter(|b| !b.is_empty()).map(|b| {
        view! { <p class="profile-bio">{b}</p> }
    });

    let about_section = page
        .owner
        .about_html
        .clone()
        .filter(|html| !html.is_empty())
        .map(|html| {
            view! {
                <section class="profile-about">
                    <h2>{ABOUT_SECTION.of(lang)}</h2>
                    <div class="prose" inner_html=html></div>
                </section>
            }
        });

    let orcid_pill = page.owner.orcid_profile_url().map(|url| {
        let id = page
            .owner
            .orcid_id
            .clone()
            .unwrap_or_else(|| page.owner.handle.clone());
        view! {
            <a class="identity-pill" href=url rel="noreferrer">
                <span class="identity-pill-k">{ORCID_LABEL.of(lang)}</span>
                <code>{id}</code>
            </a>
        }
    });
    let github_pill = page.owner.github_profile_url().map(|url| {
        let login = page.owner.github_login.clone().unwrap_or_default();
        view! {
            <a class="identity-pill" href=url rel="noreferrer">
                <span class="identity-pill-k">{GITHUB_LABEL.of(lang)}</span>
                <code>{format!("@{login}")}</code>
            </a>
        }
    });
    let affiliation_pill = page
        .owner
        .affiliation
        .clone()
        .filter(|a| !a.is_empty())
        .map(|aff| {
            view! {
                <span class="identity-pill">
                    <span class="identity-pill-k">{AFFILIATION_LABEL.of(lang)}</span>
                    <span>{aff}</span>
                </span>
            }
        });
    let location_pill = page
        .owner
        .location
        .clone()
        .filter(|loc| !loc.is_empty())
        .map(|loc| {
            view! {
                <span class="identity-pill">
                    <span class="identity-pill-k">{LOCATION_LABEL.of(lang)}</span>
                    <span>{loc}</span>
                </span>
            }
        });
    let email_pill = page
        .owner
        .public_email
        .clone()
        .filter(|e| !e.is_empty())
        .map(|email| {
            let href = format!("mailto:{email}");
            view! {
                <a class="identity-pill" href=href>
                    <span class="identity-pill-k">{EMAIL_LABEL.of(lang)}</span>
                    <span>{email}</span>
                </a>
            }
        });
    let website_pill = page
        .owner
        .website
        .clone()
        .filter(|w| w.starts_with("http://") || w.starts_with("https://"))
        .map(|url| {
            let label = url
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string();
            view! {
                <a class="identity-pill" href=url rel="noreferrer noopener">
                    <span class="identity-pill-k">{WEBSITE_LABEL.of(lang)}</span>
                    <span>{label}</span>
                </a>
            }
        });
    let social_items: Vec<AnyView> = page
        .owner
        .social_links
        .iter()
        .filter(|link| link.url.starts_with("http://") || link.url.starts_with("https://"))
        .map(|link| {
            let href = link.url.clone();
            let label = link.label.clone();
            view! {
                <a class="identity-pill" href=href rel="noreferrer noopener">{label}</a>
            }
            .into_any()
        })
        .collect();
    let social_section = (!social_items.is_empty()).then(|| {
        view! {
            <div class="social-links" aria-label=LINKS_SECTION.of(lang)>
                {social_items}
            </div>
        }
    });
    let has_identities = orcid_pill.is_some()
        || github_pill.is_some()
        || affiliation_pill.is_some()
        || location_pill.is_some()
        || email_pill.is_some()
        || website_pill.is_some();

    let edit_btn = is_self.then(|| {
        view! {
            <a class="btn btn-ghost small" href="/account#profile">{EDIT_PROFILE.of(lang)}</a>
        }
    });

    let joined = date_only(&page.joined_at).to_string();
    let joined_at = page.joined_at.clone();
    let downloads = thousands(page.downloads);
    let count = thousands(i64::try_from(page.packages.len()).unwrap_or(0));
    let documented_count =
        thousands(i64::try_from(page.packages.iter().filter(|p| p.has_docs).count()).unwrap_or(0));
    let cards: Vec<AnyView> = page
        .packages
        .iter()
        .map(|item| card_in(lang, item, &format!("/crates/{}", item.id.to_path())))
        .collect();
    let packages = if cards.is_empty() {
        view! { <p class="muted">{NO_PACKAGES.of(lang)}</p> }.into_any()
    } else {
        view! { <div class="cards">{cards}</div> }.into_any()
    };
    let page_title = title.clone();
    let md_href = format!("/users/{handle}.md?lang={}", lang.code());
    let json_href = format!("/api/v1/users/{handle}");
    layout::page(
        lang,
        &page_title,
        "",
        viewer,
        view! {
            <section class="profile-header">
                {avatar_el}
                <div class="profile-summary">
                    <div class="profile-title-row">
                        <h1>
                            {title}
                            " "
                            {provider_badge(&page.owner)}
                        </h1>
                        <div class="profile-actions">
                            {edit_btn}
                            <a class="btn btn-ghost small" href=md_href>{PLAIN_TEXT_PROFILE.of(lang)}</a>
                            <a class="btn btn-ghost small" href=json_href>{JSON_PROFILE.of(lang)}</a>
                        </div>
                    </div>
                    <p class="muted profile-handle">
                        <code>{handle}</code>
                        {status_pill}
                    </p>
                    {bio}
                    {has_identities.then(|| view! {
                        <div class="identity-links">
                            {orcid_pill}
                            {github_pill}
                            {affiliation_pill}
                            {location_pill}
                            {email_pill}
                            {website_pill}
                        </div>
                    })}
                    {social_section}
                </div>
            </section>
            <div class="stats profile-stats">
                <div class="stat">
                    <span class="stat-value">{count}</span>
                    <span class="stat-label">{PACKAGES.of(lang)}</span>
                </div>
                <div class="stat">
                    <span class="stat-value">{downloads}</span>
                    <span class="stat-label">{DOWNLOADS.of(lang)}</span>
                </div>
                <div class="stat">
                    <span class="stat-value">{documented_count}</span>
                    <span class="stat-label">{DOCUMENTED.of(lang)}</span>
                </div>
                <div class="stat">
                    <span class="stat-value">
                        <time datetime=joined_at>{joined}</time>
                    </span>
                    <span class="stat-label">{JOINED.of(lang)}</span>
                </div>
            </div>
            {about_section}
            <section>
                <h2>{PACKAGES.of(lang)}</h2>
                {packages}
            </section>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aevia_registry_core::vm::CrateCard;
    use aevia_registry_core::vm::OwnerView;

    fn page() -> UserPage {
        UserPage {
            owner: OwnerView {
                kind: "github".to_string(),
                handle: "apich".to_string(),
                display_name: Some("Apich <Org>".to_string()),
                avatar_url: None,
                ..OwnerView::default()
            },
            joined_at: "2026-10-01T08:00:00Z".to_string(),
            downloads: 4096,
            packages: vec![CrateCard {
                id: "apich/units".parse().expect("valid identity"),
                description: Some("Units".to_string()),
                version: "1.2.0".to_string(),
                updated_at: "2026-11-01T10:00:00Z".to_string(),
                downloads: 4096,
                has_docs: true,
            }],
        }
    }

    #[test]
    fn a_profile_lists_the_packages_and_escapes_the_name() {
        let html = user_page(Lang::En, &page(), None);
        assert!(html.contains("apich/"), "owner prefix of the card");
        assert!(
            html.contains("Apich &lt;Org&gt;"),
            "display name is escaped"
        );
        assert!(html.contains("4,096"), "downloads grouped");
        assert!(html.contains("2026-10-01"), "join date");
        assert!(!html.contains("https://github.com/apich"));
    }

    #[test]
    fn the_orcid_profile_links_to_the_durable_identifier() {
        let mut researcher = page();
        researcher.owner.kind = "orcid".to_string();
        researcher.owner.handle = "0000-0002-1825-0097".to_string();
        let html = user_page(Lang::En, &researcher, None);
        assert!(html.contains("https://orcid.org/0000-0002-1825-0097"));
    }

    #[test]
    fn a_profile_displays_bio_linked_identities_and_edit_button_for_owner() {
        use aevia_registry_core::vm::ProfileLink;
        let mut p = page();
        p.owner.status_text = Some("Working on PDE solvers".to_string());
        p.owner.bio = Some("Scientific computing researcher.".to_string());
        p.owner.about_html = Some("<p>Detailed research notes.</p>".to_string());
        p.owner.affiliation = Some("Apich Lab".to_string());
        p.owner.location = Some("Zurich".to_string());
        p.owner.public_email = Some("research@apich.org".to_string());
        p.owner.website = Some("https://apich.org".to_string());
        p.owner.github_login = Some("apich".to_string());
        p.owner.orcid_id = Some("0000-0002-1825-0097".to_string());
        p.owner.social_links = vec![ProfileLink {
            label: "Google Scholar".to_string(),
            url: "https://scholar.google.com/example".to_string(),
        }];
        let viewer = Viewer {
            handle: "apich".to_string(),
            kind: "github".to_string(),
            display_name: Some("Apich".to_string()),
            avatar_url: None,
        };
        let html = user_page(Lang::En, &p, Some(&viewer));
        assert!(html.contains("Working on PDE solvers"));
        assert!(html.contains("Scientific computing researcher."));
        assert!(html.contains("Detailed research notes."));
        assert!(html.contains("Apich Lab"));
        assert!(html.contains("Zurich"));
        assert!(html.contains("mailto:research@apich.org"));
        assert!(html.contains("https://apich.org"));
        assert!(html.contains("https://github.com/apich"));
        assert!(html.contains("https://orcid.org/0000-0002-1825-0097"));
        assert!(html.contains("Google Scholar"));
        assert!(html.contains("/users/apich.md?lang=en"));
        assert!(html.contains("/account#profile"));
    }

    #[test]
    fn an_empty_profile_says_so_in_chinese() {
        let mut empty = page();
        empty.packages.clear();
        let html = user_page(Lang::Zh, &empty, None);
        assert!(html.contains("该发布者尚无包"));
    }
}
