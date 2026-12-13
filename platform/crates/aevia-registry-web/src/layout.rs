//! The chrome every page shares: document head, top bar, footer.
//!
//! The layout is a function rather than a Leptos component because pages are
//! rendered one at a time and the result is a `String`. That keeps the page
//! functions free of component wiring and means a missing viewer, or an
//! identity without an avatar, cannot fail to render — the two states the
//! chrome has are both ordinary values here.
//!
//! # Language
//!
//! Every label in the chrome is a [`Msg`], so the top bar, the footer and the
//! skip link are translated. The language switch stores the reader's
//! preference, while explicit documentation URLs carry `?lang=en` or
//! `?lang=zh` so links are stable when shared.

use aevia_registry_core::Lang;
use aevia_registry_core::vm::OwnerView;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::AnyView;
use leptos::prelude::IntoAny;
use leptos::prelude::*;

use crate::Msg;
use crate::lang_attr;
use crate::render;

const SKIP: Msg = Msg::new("skip to content", "跳到正文");
const NAV_CRATES: Msg = Msg::new("crates", "包");
const NAV_DOCS: Msg = Msg::new("docs", "文档");
const NAV_STDLIB: Msg = Msg::new("stdlib", "标准库");
const NAV_CLI: Msg = Msg::new("cli", "命令行");
const NAV_SPEC: Msg = Msg::new("spec", "语言规范");
const NAV_BOOK: Msg = Msg::new("book", "教程");
const NAV_PLAYGROUND: Msg = Msg::new("playground", "演练场");
const NAV_ARCHITECTURE: Msg = Msg::new("architecture", "架构");
const NAV_PRIMARY: Msg = Msg::new("Primary", "主导航");
const SIGN_IN: Msg = Msg::new("sign in", "登录");
const ACCOUNT: Msg = Msg::new("account", "账户");
const SIGN_OUT: Msg = Msg::new("sign out", "退出");
const FOOTER_WHAT: Msg = Msg::new("Aevia package registry", "Aevia 包注册中心");
const FOOTER_TEXT: Msg = Msg::new("Documentation in plain text", "纯文本文档");
const FOOTER_STATUS: Msg = Msg::new("Status", "服务状态");
const FOOTER_SITES: Msg = Msg::new("Sibling sites", "相关站点");
const SWITCH_TO: Msg = Msg::new("switch language", "切换语言");
const THEME_TOGGLE: Msg = Msg::new("Toggle color theme", "切换明暗主题");
const THEME_AUTO: Msg = Msg::new("Theme: System", "主题：跟随系统");
const THEME_LIGHT: Msg = Msg::new("Theme: Light", "主题：浅色");
const THEME_DARK: Msg = Msg::new("Theme: Dark", "主题：深色");

/// Wraps a page body in the full document.
///
/// `here` is the section the page belongs to, used only to mark the matching
/// top-bar link with `aria-current`; an unknown value simply marks nothing,
/// which is the right behaviour for a page that is not in the nav.
pub fn page<V>(
    lang: Lang,
    title: &str,
    here: &str,
    viewer: Option<&Viewer>,
    body: V,
) -> String
where
    V: RenderHtml,
{
    let description = match lang {
        | Lang::En => {
            format!(
                "{title}. Aevia scientific computing language, documentation and package registry."
            )
        },
        | Lang::Zh => format!("{title}。Aevia 科学计算语言、文档与包注册中心。"),
    };
    let page_title = format!("{title} · aevia");
    let og_locale = match lang {
        | Lang::En => "en_US",
        | Lang::Zh => "zh_CN",
    };
    let document = view! {
        <html lang=lang_attr(lang)>
            <head>
                <meta charset="utf-8"/>
                <meta name="description" content=description.clone()/>
                <meta name="viewport" content="width=device-width, initial-scale=1"/>
                {leptos::html::meta().attr("property", "og:site_name").attr("content", "aevia")}
                {leptos::html::meta().attr("property", "og:type").attr("content", "website")}
                {leptos::html::meta().attr("property", "og:locale").attr("content", og_locale)}
                {leptos::html::meta().attr("property", "og:title").attr("content", page_title.clone())}
                {leptos::html::meta().attr("property", "og:description").attr("content", description)}
                <meta name="twitter:card" content="summary"/>
                <link rel="alternate" type="application/atom+xml" title="Aevia releases" href="/feed.xml"/>
                <title>{page_title}</title>
                <link rel="stylesheet" href=format!("/static/site.css?v={}", crate::site_css_hash())/>
                <link rel="icon" href="data:,"/>
            </head>
            <body data-mermaid-src=format!("/static/mermaid.min.js?v={}", crate::mermaid_js_hash())>
                <a class="skip" href="#main">{SKIP.of(lang)}</a>
                <header class="topbar">
                    <a class="wordmark" href="/">"aevia"</a>
                    <nav class="topnav" aria-label=NAV_PRIMARY.of(lang)>
                        {nav_link(lang, "/crates", NAV_CRATES, here)}
                        {nav_link(lang, "/docs", NAV_DOCS, here)}
                        {nav_link(lang, "/stdlib", NAV_STDLIB, here)}
                        {nav_link(lang, "/cli", NAV_CLI, here)}
                        {nav_link(lang, "/spec", NAV_SPEC, here)}
                        {nav_link(lang, "/book", NAV_BOOK, here)}
                        {nav_link(lang, "/playground", NAV_PLAYGROUND, here)}
                        {nav_link(lang, "/architecture", NAV_ARCHITECTURE, here)}
                        <a href="https://github.com/Apich-Organization/aevia" rel="noreferrer">
                            "github"
                        </a>
                    </nav>
                    <div class="topbar-right">
                        <button
                            type="button"
                            class="btn btn-ghost theme-toggle"
                            id="theme-toggle"
                            aria-label=THEME_TOGGLE.of(lang)
                            title=THEME_TOGGLE.of(lang)
                            data-label-auto=THEME_AUTO.of(lang)
                            data-label-light=THEME_LIGHT.of(lang)
                            data-label-dark=THEME_DARK.of(lang)
                        >
                            "◐"
                        </button>
                        {language_switch(lang)}
                        {viewer_chrome(lang, viewer, here)}
                    </div>
                </header>
                <main id="main">{body}</main>
                <footer class="footer">
                    <div class="footer-inner">
                        <p>{FOOTER_WHAT.of(lang)}</p>
                        <nav aria-label=FOOTER_SITES.of(lang)>
                            <a href="https://docs.apich.org">"docs.apich.org"</a>
                            <a href="https://apich.org">"apich.org"</a>
                            <a href="https://status.apich.org" rel="noreferrer">{FOOTER_STATUS.of(lang)}</a>
                            <a href=format!("/llms.txt?lang={}", lang.code())>{FOOTER_TEXT.of(lang)}</a>
                        </nav>
                    </div>
                </footer>
                <script src=format!("/static/app.js?v={}", crate::app_js_hash()) defer></script>
            </body>
        </html>
    };
    format!("<!DOCTYPE html>{}", render(|| document))
}

/// One top-bar link, marked when it points at the current section.
fn nav_link(
    lang: Lang,
    href: &'static str,
    label: Msg,
    here: &str,
) -> AnyView {
    let current = (href == here).then_some("page");
    view! { <a href=href aria-current=current>{label.of(lang)}</a> }.into_any()
}

/// The two-language switch.
///
/// Both languages are listed rather than a single toggle button: a reader who
/// does not read the current language cannot be expected to recognise a
/// two-letter code, but they can recognise their own language's name.
#[allow(
    clippy::single_call_fn,
    reason = "the language selector owns language links and accessibility labels"
)]
fn language_switch(lang: Lang) -> AnyView {
    let link = |target: Lang| {
        let current = (target == lang).then_some("page");
        view! {
            <a
                class="lang"
                href=format!("/lang/{}", target.code())
                aria-current=current
                lang=target.code()
            >
                {target.label()}
            </a>
        }
        .into_any()
    };
    view! {
        <div class="langswitch" role="group" aria-label=SWITCH_TO.of(lang)>
            {link(Lang::En)}
            {link(Lang::Zh)}
        </div>
    }
    .into_any()
}

/// The right-hand side of the top bar: either a sign-in entry point or the
/// viewer's identity and the two actions that follow from being signed in.
///
/// The sign-out control is a form because signing out is a state change; a
/// link would let a prefetcher or a crawler end a session.
#[allow(
    clippy::single_call_fn,
    reason = "the signed-in and signed-out navigation states share one layout section"
)]
fn viewer_chrome(
    lang: Lang,
    viewer: Option<&Viewer>,
    here: &str,
) -> AnyView {
    match viewer {
        | None => {
            view! {
                <a class="btn btn-ghost" href="/login">{SIGN_IN.of(lang)}</a>
            }
            .into_any()
        },
        | Some(viewer) => {
            let handle = viewer.handle.clone();
            let profile = viewer.as_owner().profile_url();
            let account_current = (here == "/account").then_some("page");
            view! {
                <div class="who">
                    {avatar(&viewer.as_owner())}
                    <a class="who-handle" href=profile>{handle}</a>
                    <a href="/account" aria-current=account_current>{ACCOUNT.of(lang)}</a>
                    <form class="inline" method="post" action="/logout">
                        <button type="submit" class="linkish">{SIGN_OUT.of(lang)}</button>
                    </form>
                </div>
            }
            .into_any()
        },
    }
}

/// A publisher's avatar, with a monogram when the provider did not give one.
///
/// The fallback is not decoration: an ORCID iD has no avatar, and a broken
/// image icon next to every ORCID owner would read as a registry fault rather
/// than as a provider without pictures.
pub fn avatar(owner: &OwnerView) -> AnyView {
    match &owner.avatar_url {
        | Some(url) if !url.is_empty() => {
            view! {
                <img class="avatar" src=url.clone() alt="" width="20" height="20" loading="lazy"/>
            }
            .into_any()
        },
        | _ => view! {
            <span class="avatar avatar-fallback" aria-hidden="true">{initial(&owner.handle)}</span>
        }
        .into_any(),
    }
}

/// The first character of a handle, for the avatar fallback.
#[allow(
    clippy::single_call_fn,
    reason = "avatar fallback extracts and uppercases a Unicode character"
)]
fn initial(handle: &str) -> String {
    handle.chars().next().map_or_else(
        || "?".to_string(),
        |character| character.to_uppercase().to_string(),
    )
}

/// A badge naming the identity provider.
pub fn provider_badge(owner: &OwnerView) -> AnyView {
    view! { <span class="badge">{owner.provider()}</span> }.into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_links_point_to_docs_and_apich_org() {
        let has_status_link = |html: &str, label: &str| {
            let suffix = format!(">{label}");
            html.split("<a ")
                .filter_map(|anchor| anchor.split_once("</a>"))
                .any(|(link, _)| {
                    link.contains("href=\"https://status.apich.org\"") && link.ends_with(&suffix)
                })
        };
        let html = page(Lang::En, "test", "/", None, view! { <p>"ok"</p> });
        assert!(html.contains("href=\"https://docs.apich.org\""));
        assert!(html.contains("href=\"https://apich.org\""));
        assert!(has_status_link(&html, "Status"));
        assert!(!html.contains("https://rssn.apich.org"));

        let html_zh = page(Lang::Zh, "test", "/", None, view! { <p>"ok"</p> });
        assert!(has_status_link(&html_zh, "服务状态"));
    }
}
