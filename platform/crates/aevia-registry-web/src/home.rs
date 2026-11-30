//! The front page.
//!
//! This is the only page that has to answer, in one screen, what the registry
//! is, how to install from it, and why it is not crates.io. The order of the
//! sections is that argument: a sentence, the command, an example of the
//! language, the size of the registry, then the three properties that make it
//! worth using.

use aevia_registry_core::Lang;
use aevia_registry_core::vm::CrateCard;
use aevia_registry_core::vm::SiteStats;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::AnyView;
use leptos::prelude::*;

use crate::Msg;
use crate::cli::INSTALL_PREREQUISITES;
use crate::cli::installer_commands;
use crate::crates::card_in;
use crate::layout;
use crate::thousands;

/// The same runnable source that opens as the first Playground example.
const SNIPPET: &str = include_str!("../examples/hello_units.aev");

const TITLE: Msg = Msg::new(
    "signed packages for the Aevia language",
    "为 Aevia 语言提供带签名的包",
);
const HEADLINE: Msg = Msg::new(
    "Signed packages for the Aevia language",
    "为 Aevia 语言提供带签名的包",
);
const LEDE: Msg = Msg::new(
    "Inspect each release’s archive digest, publisher signature and entry in the public transparency log.",
    "每个已发布版本都可查询归档摘要、发布者签名和公开透明日志条目。",
);
const COPY_LABEL: Msg = Msg::new("Copy the install command", "复制安装命令");
const COPY: Msg = Msg::new("copy", "复制");
const INSTALL_UNIX: Msg = Msg::new("macOS / Linux", "macOS / Linux");
const INSTALL_WINDOWS: Msg = Msg::new("Windows PowerShell", "Windows PowerShell");
const INSTALL_PKG: Msg = Msg::new("package", "安装包");
const BROWSE: Msg = Msg::new("browse crates", "浏览包");
const READ_BOOK: Msg = Msg::new("Read the Book", "阅读入门手册");
const PLAYGROUND_CTA: Msg = Msg::new("Playground", "在线演练场");
const OPEN_IN_PLAYGROUND: Msg = Msg::new("Open in Playground", "在演练场中打开");
const CLI_GUIDE: Msg = Msg::new("command line", "命令行");
const READ_DOCS: Msg = Msg::new("read the docs", "阅读文档");
const STAT_PACKAGES: Msg = Msg::new("packages", "包");
const STAT_VERSIONS: Msg = Msg::new("versions", "版本");
const STAT_DOWNLOADS: Msg = Msg::new("downloads", "下载");
const STAT_PUBLISHERS: Msg = Msg::new("publishers", "发布者");
const RECENT: Msg = Msg::new("recently published", "最近发布");
const IDENTITIES_TITLE: Msg = Msg::new("Verified identities", "身份已验证");
const IDENTITIES_BODY: Msg = Msg::new(
    "Packages live under an account or organization namespace. Publishers can verify a GitHub account or link an ORCID iD.",
    "包按账户或组织划分命名空间。发布者可以验证 GitHub 账户或关联 ORCID iD。",
);
const SIGNATURE_TITLE: Msg = Msg::new("Signed releases", "带签名的版本");
const SIGNATURE_BODY: Msg = Msg::new(
    "The publisher signs the package name, version and archive digest. Readers can verify the downloaded bytes with aevia-pkg verify.",
    "发布者签署包名、版本与归档摘要。读者可用 aevia-pkg verify 核验下载的归档。",
);
const DOCS_TITLE: Msg = Msg::new("Documentation for each version", "按版本查阅文档");
const DOCS_BODY: Msg = Msg::new(
    "Each build reads declarations and ## comments from the published archive. Open a version's documentation to see the API shipped with it.",
    "文档构建会读取已发布归档中的声明和 ## 注释。打开指定版本的文档，即可查看该版本提供的 API。",
);

/// Renders `/`.
///
/// `recent` is truncated to six here rather than by the caller: the front page
/// is the only consumer that wants a fixed count, and keeping the cut next to
/// the grid means the grid and the count cannot drift apart.
#[must_use]
pub fn home(
    lang: Lang,
    stats: &SiteStats,
    recent: &[CrateCard],
    base_url: &str,
    viewer: Option<&Viewer>,
) -> String {
    let cards: Vec<AnyView> = recent
        .iter()
        .take(6)
        .map(|item| card_in(lang, item, &format!("/crates/{}", item.id.to_path())))
        .collect();

    let packages = thousands(stats.packages);
    let versions = thousands(stats.versions);
    let downloads = thousands(stats.downloads);
    let publishers = thousands(stats.publishers);
    let [sh_install, ps_install] = installer_commands(base_url);

    layout::page(
        lang,
        TITLE.of(lang),
        "/",
        viewer,
        view! {
            <section class="hero">
                <h1>{HEADLINE.of(lang)}</h1>
                <p class="lede">{LEDE.of(lang)}</p>
                <p>{INSTALL_PREREQUISITES.of(lang)}</p>
                <div class="install-stack">
                    <div class="install">
                        <span class="install-tag">{INSTALL_UNIX.of(lang)}</span>
                        <code id="install-sh">{sh_install}</code>
                        <button
                            type="button"
                            class="copy"
                            data-copy="#install-sh"
                            aria-label=COPY_LABEL.of(lang)
                        >
                            {COPY.of(lang)}
                        </button>
                    </div>
                    <div class="install">
                        <span class="install-tag">{INSTALL_WINDOWS.of(lang)}</span>
                        <code id="install-ps">{ps_install}</code>
                        <button
                            type="button"
                            class="copy"
                            data-copy="#install-ps"
                            aria-label=COPY_LABEL.of(lang)
                        >
                            {COPY.of(lang)}
                        </button>
                    </div>
                    <div class="install">
                        <span class="install-tag">{INSTALL_PKG.of(lang)}</span>
                        <code id="install-home">"aevia add <owner>/<name>"</code>
                        <button
                            type="button"
                            class="copy"
                            data-copy="#install-home"
                            aria-label=COPY_LABEL.of(lang)
                        >
                            {COPY.of(lang)}
                        </button>
                    </div>
                </div>
                <div class="actions">
                    <a class="btn" href="/book">{READ_BOOK.of(lang)}</a>
                    <a class="btn btn-ghost" href="/playground">{PLAYGROUND_CTA.of(lang)}</a>
                    <a class="btn btn-ghost" href="/crates">{BROWSE.of(lang)}</a>
                    <a class="btn btn-ghost" href="/docs">{READ_DOCS.of(lang)}</a>
                    <a class="btn btn-ghost" href="/cli">{CLI_GUIDE.of(lang)}</a>
                </div>
            </section>
            <div class="hero-grid">
                <div class="hero-code-wrap">
                    <pre class="code"><code class="language-aevia" id="hero-snippet">{SNIPPET}</code></pre>
                    <div class="hero-code-actions">
                        <a
                            class="btn btn-ghost small"
                            href="/playground"
                            data-open-playground="#hero-snippet"
                        >
                            {OPEN_IN_PLAYGROUND.of(lang)}
                        </a>
                    </div>
                </div>
                <div class="stats">
                    <div class="stat">
                        <span class="stat-value">{packages}</span>
                        <span class="stat-label">{STAT_PACKAGES.of(lang)}</span>
                    </div>
                    <div class="stat">
                        <span class="stat-value">{versions}</span>
                        <span class="stat-label">{STAT_VERSIONS.of(lang)}</span>
                    </div>
                    <div class="stat">
                        <span class="stat-value">{downloads}</span>
                        <span class="stat-label">{STAT_DOWNLOADS.of(lang)}</span>
                    </div>
                    <div class="stat">
                        <span class="stat-value">{publishers}</span>
                        <span class="stat-label">{STAT_PUBLISHERS.of(lang)}</span>
                    </div>
                </div>
            </div>
            <section>
                <h2>{RECENT.of(lang)}</h2>
                <div class="cards">{cards}</div>
            </section>
            <div class="cols">
                <section class="col">
                    <h2>{IDENTITIES_TITLE.of(lang)}</h2>
                    <p>{IDENTITIES_BODY.of(lang)}</p>
                </section>
                <section class="col">
                    <h2>{SIGNATURE_TITLE.of(lang)}</h2>
                    <p>{SIGNATURE_BODY.of(lang)}</p>
                </section>
                <section class="col">
                    <h2>{DOCS_TITLE.of(lang)}</h2>
                    <p>{DOCS_BODY.of(lang)}</p>
                </section>
            </div>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> SiteStats {
        SiteStats {
            packages: 1204,
            versions: 3821,
            downloads: 45678,
            publishers: 92,
        }
    }

    #[test]
    fn the_front_page_shows_the_install_line_and_the_counts() {
        let html = home(Lang::En, &stats(), &[], "https://aevia.apich.org", None);
        assert!(
            html.contains("curl -fsSL 'https://aevia.apich.org/install.sh' | sh"),
            "the Unix install one-liner is present"
        );
        assert!(
            html.contains("irm 'https://aevia.apich.org/install.ps1'"),
            "the PowerShell install one-liner is present"
        );
        assert!(html.contains("SHA-256"));
        assert!(
            html.contains("aevia add &lt;owner&gt;/&lt;name&gt;"),
            "the install line is present and escaped"
        );
        assert!(html.contains("1,204"), "package count");
        assert!(html.contains("3,821"), "version count");
        assert!(html.contains("45,678"), "download count");
        assert!(html.contains("92"), "publisher count");
        assert!(
            html.contains("fall_time"),
            "the language snippet is present"
        );
        assert!(html.contains("href=\"/login\""), "signed out");
    }

    #[test]
    fn the_chinese_front_page_is_chinese() {
        let html = home(Lang::Zh, &stats(), &[], "https://aevia.apich.org", None);
        assert!(html.contains("为 Aevia 语言提供带签名的包"), "headline");
        assert!(html.contains("最近发布"), "recent section");
        assert!(html.contains("lang=\"zh-CN\""), "document language");
        assert!(
            html.contains("aevia add &lt;owner&gt;/&lt;name&gt;"),
            "the command stays untranslated"
        );
    }

    #[test]
    fn the_front_page_lists_at_most_six_crates() {
        let items: Vec<CrateCard> = (0..9)
            .map(|index| {
                CrateCard {
                    id: format!("apich/pkg{index}").parse().expect("valid identity"),
                    description: None,
                    version: "0.1.0".to_string(),
                    updated_at: "2026-11-01T10:00:00Z".to_string(),
                    downloads: index,
                    has_docs: false,
                }
            })
            .collect();
        let html = home(Lang::En, &stats(), &items, "https://aevia.apich.org", None);
        assert_eq!(html.matches("class=\"card\"").count(), 6);
        assert!(html.contains("apich/pkg5"));
        assert!(!html.contains("apich/pkg6"));
    }
}
