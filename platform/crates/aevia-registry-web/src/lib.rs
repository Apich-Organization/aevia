//! Server-rendered pages for the Aevia package registry.
//!
//! # Why every page is a `String`
//!
//! The registry is a server-rendered site: there is no WASM bundle, no
//! hydration pass and no client-side router. Each page function therefore
//! returns one complete HTML document, and the HTTP layer writes it straight
//! to the response. Keeping the boundary at `String` means the server needs to
//! know nothing about Leptos, and a page can be exercised in a unit test
//! without a runtime, a database or a socket.
//!
//! # Rendering model
//!
//! Leptos 0.8 removed the `leptos::ssr::render_to_string` helper that earlier
//! versions exposed; the equivalent is `RenderHtml::to_html`. The private `render` helper wraps
//! that in the closure shape the pages are written against, and installs an
//! owner scope so that a view built inside the closure has a reactive scope to
//! attach to. Nothing here is reactive — the view models are plain data — but
//! the scope keeps that invariant true if a page later grows a signal.
//!
//! # Escaping
//!
//! Text is never escaped by hand. `view!` escapes every text node and every
//! attribute value it emits, which is why the only raw insertions in this
//! crate are the `inner_html` attributes fed from the server-side markdown
//! renderer (`readme_html` and the documentation `html` field).

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::indexing_slicing,
        clippy::nursery,
        clippy::panic,
        clippy::pedantic,
        clippy::single_call_fn,
        clippy::unreachable
    )
)]

mod account;
mod cli;
mod crates;
mod diagrams;
mod docs;
mod error;
mod home;
mod layout;
mod log;
mod login;
mod manual;
mod playground;
mod spec;
mod stdlib;
mod styles;
mod user;

pub use account::account;
pub use account::account_with_notice;
pub use account::activate;
pub use cli::cli_page;
pub use crates::crate_list;
pub use crates::crate_page;
pub use docs::docs_build_status;
pub use docs::docs_index;
pub use docs::docs_landing;
pub use docs::docs_module;
pub use error::error_page;
pub use home::home;
pub use log::log_page;
pub use login::login;
pub use manual::manual_all;
pub use manual::manual_chapter;
pub use manual::manual_download;
pub use manual::manual_index;
pub use playground::playground_page;
pub use spec::spec_all;
pub use spec::spec_index;
pub use spec::spec_page;
pub use stdlib::stdlib_index;
pub use stdlib::stdlib_module;
pub use styles::APP_JS;
pub use styles::MERMAID_JS;
pub use styles::SITE_CSS;
pub use styles::app_js_hash;
pub use styles::mermaid_js_hash;
pub use styles::site_css_hash;
pub use user::user_page;

use aevia_registry_core::Lang;
use leptos::prelude::AnyView;
use leptos::prelude::IntoAny as _;
use leptos::prelude::Owner;
use leptos::prelude::RenderHtml;
use leptos::prelude::*;
use std::fmt::Write as _;

const PLAYGROUND_LABEL: Msg = Msg::new("Aevia source code", "Aevia 源代码");
const PLAYGROUND_RUN: Msg = Msg::new("Run", "运行");
const PLAYGROUND_RUNNING: Msg = Msg::new("Running…", "正在运行…");
const PLAYGROUND_TIMEOUT: Msg = Msg::new(
    "The program reached the time limit.",
    "程序达到运行时间上限。",
);
const PLAYGROUND_LIMIT: Msg = Msg::new(
    "The program reached the output limit.",
    "程序达到输出量上限。",
);
const PLAYGROUND_EMPTY: Msg = Msg::new("Completed with no output.", "程序运行结束，无输出。");
const PLAYGROUND_FAILED: Msg = Msg::new(
    "The program did not complete successfully.",
    "程序未能成功运行。",
);
const PLAYGROUND_BUSY: Msg = Msg::new(
    "The runner is busy. Try again shortly.",
    "运行服务繁忙，请稍后重试。",
);
const PLAYGROUND_INPUT: Msg = Msg::new(
    "Enter up to 16 KiB of Aevia source.",
    "请输入不超过 16 KiB 的 Aevia 源代码。",
);
const PLAYGROUND_UNAVAILABLE: Msg = Msg::new("The runner is unavailable.", "运行服务暂不可用。");

/// Renders a `.prose` container with optional inline playground attributes.
pub(crate) fn prose_block(
    lang: Lang,
    playground: bool,
    html: String,
) -> AnyView {
    view! {
        <div
            class="prose"
            data-playground=playground.then_some("/api/v1/playground/run")
            data-label=playground.then_some(PLAYGROUND_LABEL.of(lang))
            data-run=playground.then_some(PLAYGROUND_RUN.of(lang))
            data-running=playground.then_some(PLAYGROUND_RUNNING.of(lang))
            data-timeout=playground.then_some(PLAYGROUND_TIMEOUT.of(lang))
            data-limit=playground.then_some(PLAYGROUND_LIMIT.of(lang))
            data-empty=playground.then_some(PLAYGROUND_EMPTY.of(lang))
            data-failed=playground.then_some(PLAYGROUND_FAILED.of(lang))
            data-busy=playground.then_some(PLAYGROUND_BUSY.of(lang))
            data-input=playground.then_some(PLAYGROUND_INPUT.of(lang))
            data-unavailable=playground.then_some(PLAYGROUND_UNAVAILABLE.of(lang))
            inner_html=html
        ></div>
    }
    .into_any()
}

/// One string, in both languages.
///
/// The pair lives next to the markup that uses it rather than in a central
/// catalogue: a translator editing `crates.rs` should not have to open a second
/// file to find the label they are looking at, and a deleted section should
/// take its strings with it. `of` is the only way to read one, so a page cannot
/// accidentally render the wrong language.
#[derive(Clone, Copy)]
pub(crate) struct Msg {
    en: &'static str,
    zh: &'static str,
}

impl Msg {
    /// Builds a pair.
    pub(crate) const fn new(
        en: &'static str,
        zh: &'static str,
    ) -> Self {
        Self { en, zh }
    }

    /// The string in `lang`.
    pub(crate) const fn of(
        &self,
        lang: Lang,
    ) -> &'static str {
        match lang {
            | Lang::En => self.en,
            | Lang::Zh => self.zh,
        }
    }
}

/// The `lang` attribute for the document element.
pub(crate) const fn lang_attr(lang: Lang) -> &'static str {
    match lang {
        | Lang::En => "en",
        | Lang::Zh => "zh-CN",
    }
}

/// Renders one view into a document string.
///
/// This exists instead of calling `to_html` at each call site so that every
/// page is rendered inside an owner scope. A page that panics on a missing
/// owner would be a production incident triggered by markup; giving the view a
/// root here removes that class of failure from the whole crate.
pub(crate) fn render<V, F>(view: F) -> String
where
    F: FnOnce() -> V,
    V: RenderHtml,
{
    Owner::new().with(move || view().to_html())
}

/// Truncates a hash or fingerprint to a length a table column can hold.
///
/// Full `OpenPGP` fingerprints are 40 hexadecimal characters; a table that shows
/// them all forces every other column to wrap. The prefix is enough to match a
/// key against `gpg --list-keys`, and the full value is shown on the detail
/// panel of the package page.
pub(crate) fn shorten(
    value: &str,
    keep: usize,
) -> String {
    let mut characters = value.chars();
    let head: String = characters.by_ref().take(keep).collect();
    if characters.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Groups an integer with commas.
///
/// Download counts are the one number on these pages large enough that a
/// reader cannot group digits by eye at a glance.
pub(crate) fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(
        digits
            .len()
            .saturating_add(digits.len() / 3)
            .saturating_add(1),
    );
    if value < 0 {
        grouped.push('-');
    }
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && digits.len().saturating_sub(index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(character);
    }
    grouped
}

/// The date part of an RFC 3339 timestamp.
///
/// The view models carry timestamps as strings, and the pages show a day, not
/// a second: a publish time to the second invites the reader to infer an
/// ordering the log already states explicitly.
pub(crate) fn date_only(timestamp: &str) -> &str {
    timestamp.get(..10).unwrap_or(timestamp)
}

/// Percent-encodes a value for use in a query string.
///
/// The pages build their own links (search, sort, paging) and the crate
/// deliberately has no `url` dependency, so the small subset of encoding a
/// query value needs lives here. Everything outside the unreserved set is
/// escaped, which is the conservative choice: a search term is user text.
pub(crate) fn query_param(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            | b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            },
            | b' ' => encoded.push('+'),
            | _ => {
                let _ = write!(encoded, "%{byte:02X}");
            },
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_keep_their_prefix() {
        assert_eq!(shorten("0123456789abcdef0123", 8), "01234567…");
        assert_eq!(shorten("abc", 8), "abc");
    }

    #[test]
    fn large_counts_are_grouped() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1204), "1,204");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(-1204), "-1,204");
    }

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(query_param("units extra"), "units+extra");
        assert_eq!(query_param("a/b&c"), "a%2Fb%26c");
        assert_eq!(query_param("plain-1.0_~"), "plain-1.0_~");
    }

    #[test]
    fn dates_survive_short_input() {
        assert_eq!(date_only("2026-11-08T09:00:00Z"), "2026-11-08");
        assert_eq!(date_only("bad"), "bad");
    }
}
