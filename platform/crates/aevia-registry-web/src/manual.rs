use aevia_registry_core::Lang;
use aevia_registry_core::vm::ManualChapter;
use aevia_registry_core::vm::ManualKind;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::*;

use crate::Msg;
use crate::lang_attr;
use crate::layout::page;
use crate::render;
use crate::styles::SITE_CSS;

const CHAPTERS: Msg = Msg::new("Chapters", "章节");
const ON_PAGE: Msg = Msg::new("On this page", "本页目录");
const SINGLE_PAGE: Msg = Msg::new("Read on one page", "单页阅读");
const DOWNLOAD: Msg = Msg::new("Download HTML", "下载 HTML");
const SEARCH_CHAPTERS: Msg = Msg::new("Filter chapters…", "筛选章节…");
const PREVIOUS: Msg = Msg::new("Previous chapter", "上一章");
const NEXT: Msg = Msg::new("Next chapter", "下一章");
const UNAVAILABLE: Msg = Msg::new("This manual is unavailable.", "暂时无法阅读本手册。");

fn link(
    kind: ManualKind,
    suffix: &str,
    lang: Lang,
) -> String {
    format!("{}{suffix}?lang={}", kind.route(), lang.code())
}

fn chapter_link(
    kind: ManualKind,
    slug: &str,
    lang: Lang,
) -> String {
    link(kind, &format!("/{slug}"), lang)
}

fn chapters(
    kind: ManualKind,
    edition: &[ManualChapter],
    lang: Lang,
    current: Option<&str>,
    combined: bool,
) -> impl RenderHtml {
    view! {
        <nav aria-label=CHAPTERS.of(lang)>
            <ol class="manual-toc">
                {edition.iter().map(|chapter| {
                    let active = current == Some(chapter.slug.as_str());
                    let href = if combined {
                        format!("#section-{}", chapter.slug)
                    } else {
                        chapter_link(kind, &chapter.slug, lang)
                    };
                    view! {
                        <li><a class="spec-link" aria-current=active.then_some("page") href=href>
                            {chapter.title.clone()}
                        </a></li>
                    }
                }).collect_view()}
            </ol>
        </nav>
    }
    .into_owned()
}

/// Contents and edition links for a manual.
#[must_use]
pub fn manual_index(
    kind: ManualKind,
    edition: &[ManualChapter],
    lang: Lang,
    viewer: Option<&Viewer>,
) -> String {
    let body = view! {
        <article class="manual-index">
            <h1>{kind.title(lang)}</h1>
            {if edition.is_empty() {
                view! { <p>{UNAVAILABLE.of(lang)}</p> }.into_any()
            } else {
                view! {
                    <p class="manual-actions">
                        <a href=link(kind, "/all", lang)>{SINGLE_PAGE.of(lang)}</a>
                        <a href=link(kind, "/download", lang)>{DOWNLOAD.of(lang)}</a>
                    </p>
                    <div class="search manual-search">
                        <input
                            type="search"
                            placeholder=SEARCH_CHAPTERS.of(lang)
                            aria-label=SEARCH_CHAPTERS.of(lang)
                            data-filter-list=".manual-toc"
                        />
                    </div>
                    {chapters(kind, edition, lang, None, false)}
                }.into_any()
            }}
        </article>
    };
    page(lang, kind.title(lang), kind.route(), viewer, body)
}

/// An individual chapter with an optional executable example editor.
#[must_use]
pub fn manual_chapter(
    kind: ManualKind,
    edition: &[ManualChapter],
    index: usize,
    lang: Lang,
    viewer: Option<&Viewer>,
    playground: bool,
) -> String {
    let Some(chapter) = edition.get(index) else {
        return manual_index(kind, edition, lang, viewer);
    };
    let playground = playground && kind == ManualKind::Book;
    let body = view! {
        <div class="spec-shell">
            <aside class="spec-nav">
                <a class="spec-home" href=link(kind, "", lang)>{kind.title(lang)}</a>
                {chapters(kind, edition, lang, Some(&chapter.slug), false)}
            </aside>
            <article class="spec-body">
                <header class="spec-head">
                    <h1>{chapter.title.clone()}</h1>
                    <a href=chapter_link(kind, &format!("{}.md", chapter.slug), lang)>"Markdown"</a>
                </header>
                {(!chapter.toc.is_empty()).then(|| view! {
                    <nav class="manual-local-toc" aria-label=ON_PAGE.of(lang)>
                        <p>{ON_PAGE.of(lang)}</p>
                        <ul>
                            {chapter.toc.iter().map(|heading| view! {
                                <li class=format!("manual-toc-level-{}", heading.level)>
                                    <a href=format!("#{}", heading.id)>{heading.text.clone()}</a>
                                </li>
                            }).collect_view()}
                        </ul>
                    </nav>
                })}
                {crate::prose_block(lang, playground, chapter.html.clone())}
                <nav class="manual-actions" aria-label=CHAPTERS.of(lang)>
                    {index.checked_sub(1).and_then(|i| edition.get(i)).map(|previous| view! {
                        <a rel="prev" href=chapter_link(kind, &previous.slug, lang)>{PREVIOUS.of(lang)}</a>
                    })}
                    {edition.get(index.saturating_add(1)).map(|next| view! {
                        <a rel="next" href=chapter_link(kind, &next.slug, lang)>{NEXT.of(lang)}</a>
                    })}
                </nav>
            </article>
        </div>
    };
    page(lang, &chapter.title, kind.route(), viewer, body)
}

fn single_page(
    kind: ManualKind,
    edition: &[ManualChapter],
    lang: Lang,
    playground: bool,
) -> impl RenderHtml {
    let playground = playground && kind == ManualKind::Book;
    view! {
        <article class="manual-index manual-combined">
            <h1>{kind.title(lang)}</h1>
            {if edition.is_empty() {
                view! { <p>{UNAVAILABLE.of(lang)}</p> }.into_any()
            } else {
                view! {
                    {chapters(kind, edition, lang, None, true)}
                    {edition.iter().map(|chapter| view! {
                        <section class="spec-chapter" id=format!("section-{}", chapter.slug)>
                            <h2>{chapter.title.clone()}</h2>
                            {crate::prose_block(lang, playground, chapter.combined_html.clone())}
                        </section>
                    }).collect_view()}
                }.into_any()
            }}
        </article>
    }
    .into_owned()
}

/// A single-page edition in the site chrome.
#[must_use]
pub fn manual_all(
    kind: ManualKind,
    edition: &[ManualChapter],
    lang: Lang,
    viewer: Option<&Viewer>,
    playground: bool,
) -> String {
    page(
        lang,
        kind.title(lang),
        kind.route(),
        viewer,
        single_page(kind, edition, lang, playground),
    )
}

/// A standalone HTML edition for offline reading.
#[must_use]
pub fn manual_download(
    kind: ManualKind,
    edition: &[ManualChapter],
    lang: Lang,
) -> String {
    let document = render(|| {
        view! {
            <html lang=lang_attr(lang)>
                <head>
                    <meta charset="utf-8"/>
                    <meta name="viewport" content="width=device-width, initial-scale=1"/>
                    <title>{kind.title(lang)}</title>
                    <style>{SITE_CSS}</style>
                </head>
                <body><main>{single_page(kind, edition, lang, false)}</main></body>
            </html>
        }
    });
    let mut html = format!("<!DOCTYPE html>{document}");
    crate::diagrams::embed(&mut html);
    html
}
