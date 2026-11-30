//! The stylesheet and the progressive-enhancement script.
//!
//! Both are constants rather than files on disk because the server serves
//! exactly two static assets and neither changes between builds: keeping them
//! in the crate means `cargo test` covers the markup they target, and the
//! deployment is a single binary with no asset directory to mount or forget.
//!
//! The CSS is hand-written and framework-free on purpose. A registry page is a
//! document — headings, tables, a code block — and the design work is in the
//! spacing and the rules, not in a build step.

use std::sync::OnceLock;

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Short content hash of [`SITE_CSS`] for cache-busting `?v=` URLs and `ETag`.
#[must_use]
pub fn site_css_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| fnv1a_hex(SITE_CSS.as_bytes()))
}

/// Short content hash of [`APP_JS`] for cache-busting `?v=` URLs and `ETag`.
#[must_use]
pub fn app_js_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| fnv1a_hex(APP_JS.as_bytes()))
}

/// Official MIT-licensed Mermaid bundle, served as `/static/mermaid.min.js`.
pub const MERMAID_JS: &str = include_str!("../assets/mermaid.min.js");

/// Short content hash of [`MERMAID_JS`] for cache-busting `?v=` URLs and `ETag`.
#[must_use]
pub fn mermaid_js_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| fnv1a_hex(MERMAID_JS.as_bytes()))
}

/// The whole stylesheet, served as `/static/site.css`.
///
/// Light is the default; the dark block only overrides the custom properties,
/// so every rule below is written once against `var(--…)` and both themes stay
/// in step. The palette is deliberately narrow: one accent, one rule colour,
/// one muted tone. Anything that needs a second accent is a design bug.
pub const SITE_CSS: &str = r#":root {
  --bg: #ffffff;
  --bg-soft: #f5f7f6;
  --fg: #111716;
  --muted: #566663;
  --line: #d7dedb;
  --accent: #0f766e;
  --accent-fg: #ffffff;
  --code-bg: #f2f5f4;
  --warn-fg: #8a4b06;
  --warn-bg: #fdf3dd;
  --ok-fg: #0f5132;
  --ok-bg: #e7f6ee;
  --tok-kw: #0f766e;
  --tok-ty: #1d4ed8;
  --tok-num: #b45309;
  --tok-unit: #7c3aed;
  --tok-str: #15803d;
  --tok-cmt: #64748b;
  --tok-attr: #be123c;
  --tok-op: #475569;
  --max-width: 1100px;
  --mono: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  --sans: -apple-system, BlinkMacSystemFont, Segoe UI, Roboto, Helvetica, Arial, sans-serif;
}

:root[data-theme="dark"] {
  --bg: #0b100f;
  --bg-soft: #121917;
  --fg: #e4ece9;
  --muted: #93a4a0;
  --line: #232e2b;
  --accent: #2dd4bf;
  --accent-fg: #052a25;
  --code-bg: #111816;
  --warn-fg: #f6c76a;
  --warn-bg: #241d10;
  --ok-fg: #6ee7b7;
  --ok-bg: #0d281f;
  --tok-kw: #2dd4bf;
  --tok-ty: #93c5fd;
  --tok-num: #fbbf24;
  --tok-unit: #c4b5fd;
  --tok-str: #86efac;
  --tok-cmt: #94a3b8;
  --tok-attr: #fda4af;
  --tok-op: #cbd5e1;
  color-scheme: dark;
}

:root[data-theme="light"] {
  color-scheme: light;
}

@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --bg: #0b100f;
    --bg-soft: #121917;
    --fg: #e4ece9;
    --muted: #93a4a0;
    --line: #232e2b;
    --accent: #2dd4bf;
    --accent-fg: #052a25;
    --code-bg: #111816;
    --warn-fg: #f6c76a;
    --warn-bg: #241d10;
    --ok-fg: #6ee7b7;
    --ok-bg: #0d281f;
    --tok-kw: #2dd4bf;
    --tok-ty: #93c5fd;
    --tok-num: #fbbf24;
    --tok-unit: #c4b5fd;
    --tok-str: #86efac;
    --tok-cmt: #94a3b8;
    --tok-attr: #fda4af;
    --tok-op: #cbd5e1;
  }
}

*,
*::before,
*::after {
  box-sizing: border-box;
}

html {
  color-scheme: light dark;
}

body {
  margin: 0;
  background: var(--bg);
  color: var(--fg);
  font-family: var(--sans);
  font-size: 16px;
  line-height: 1.6;
  -webkit-font-smoothing: antialiased;
}

a {
  color: var(--accent);
  text-decoration: none;
}

a:hover {
  text-decoration: underline;
}

:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

h1,
h2,
h3,
h4 {
  line-height: 1.25;
  letter-spacing: -0.01em;
  margin: 0 0 0.5em;
}

h1 {
  font-size: 2.2rem;
  /* Keeps a two-line Chinese heading from leaving one character alone on the
     second line, which is the most visible way a translated page looks wrong. */
  text-wrap: balance;
}

h2 {
  font-size: 1.25rem;
  margin-top: 2rem;
}

h3 {
  font-size: 1rem;
}

p {
  margin: 0 0 1em;
  max-width: 72ch;
}

ul,
ol {
  padding-left: 1.25rem;
}

code,
pre,
kbd,
samp {
  font-family: var(--mono);
  font-size: 0.875em;
}

pre {
  background: var(--code-bg);
  border: 1px solid var(--line);
  padding: 16px 18px;
  overflow-x: auto;
  line-height: 1.55;
  margin: 0 0 1.25rem;
}

pre code {
  font-size: 0.8125rem;
}

.muted {
  color: var(--muted);
}

.small {
  font-size: 0.8125rem;
}

.skip {
  position: absolute;
  left: -9999px;
  top: 0;
  background: var(--bg);
  padding: 8px 12px;
  z-index: 10;
}

.skip:focus {
  left: 8px;
}

/* Chrome */

.topbar {
  display: flex;
  align-items: center;
  gap: 32px;
  max-width: var(--max-width);
  margin: 0 auto;
  padding: 16px 24px;
  border-bottom: 1px solid var(--line);
}

.wordmark {
  font-family: var(--mono);
  font-size: 1.125rem;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--fg);
}

.wordmark:hover {
  text-decoration: none;
  color: var(--accent);
}

.topnav {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 18px;
  font-size: 0.875rem;
}

.topnav a {
  color: var(--muted);
}

.topnav a:hover,
.topnav a[aria-current="page"] {
  color: var(--fg);
  text-decoration: none;
}

.topbar-right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 0.875rem;
}

.who {
  display: flex;
  align-items: center;
  gap: 10px;
}

.who-handle {
  font-family: var(--mono);
  font-size: 0.8125rem;
}

.avatar {
  width: 20px;
  height: 20px;
  border: 1px solid var(--line);
  vertical-align: middle;
  object-fit: cover;
  background: var(--bg-soft);
}

.avatar-fallback {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-family: var(--mono);
  font-size: 0.6875rem;
  text-transform: uppercase;
  color: var(--muted);
}

main {
  max-width: var(--max-width);
  margin: 0 auto;
  padding: 40px 24px 72px;
}

.footer {
  border-top: 1px solid var(--line);
  font-size: 0.8125rem;
  color: var(--muted);
}

.footer-inner {
  max-width: var(--max-width);
  margin: 0 auto;
  padding: 20px 24px 40px;
  display: flex;
  flex-wrap: wrap;
  gap: 8px 32px;
  align-items: baseline;
}

.footer p {
  margin: 0;
}

.footer nav {
  margin-left: auto;
  display: flex;
  gap: 18px;
}

/* Controls */

.btn {
  display: inline-block;
  padding: 8px 14px;
  border: 1px solid transparent;
  background: var(--accent);
  color: var(--accent-fg);
  font: inherit;
  font-size: 0.875rem;
  cursor: pointer;
}

.btn:hover {
  text-decoration: none;
  filter: brightness(1.08);
}

.btn-ghost {
  background: transparent;
  color: var(--fg);
  border-color: var(--line);
}

.btn-ghost:hover {
  border-color: var(--fg);
}

.btn-warn {
  color: var(--warn-fg);
  border-color: var(--warn-fg);
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: center;
  margin: 18px 0 0;
}

.inline {
  display: inline;
  margin: 0;
}

.linkish {
  background: none;
  border: 0;
  padding: 0;
  font: inherit;
  color: var(--muted);
  cursor: pointer;
}

.linkish:hover {
  color: var(--fg);
  text-decoration: underline;
}

/* Install line */

.install {
  display: flex;
  align-items: stretch;
  gap: 0;
  border: 1px solid var(--line);
  background: var(--code-bg);
  margin: 20px 0;
  max-width: 640px;
}

.install code {
  flex: 1;
  padding: 10px 14px;
  overflow-x: auto;
  white-space: nowrap;
  align-self: center;
  font-size: 0.8125rem;
}

.install .copy {
  border: 0;
  border-left: 1px solid var(--line);
  background: transparent;
  color: var(--muted);
  font: inherit;
  font-size: 0.75rem;
  padding: 0 14px;
  cursor: pointer;
  white-space: nowrap;
}

.install .copy:hover {
  color: var(--fg);
}

/* Hero */

.hero {
  padding-bottom: 8px;
}

.hero h1 {
  font-size: 2.6rem;
  max-width: 22ch;
  margin-bottom: 12px;
}

.lede {
  font-size: 1.0625rem;
  color: var(--muted);
  max-width: 62ch;
}

.hero-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
  gap: 32px;
  align-items: start;
  margin: 32px 0 8px;
}

.stats {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  background: var(--line);
  border: 1px solid var(--line);
  margin: 0;
}

.stat {
  background: var(--bg);
  padding: 16px 18px;
}

.stat-value {
  display: block;
  font-family: var(--mono);
  font-size: 1.375rem;
  line-height: 1.2;
}

.stat-label {
  display: block;
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--muted);
  margin-top: 4px;
}

.cols {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 32px;
  border-top: 1px solid var(--line);
  margin-top: 48px;
  padding-top: 28px;
}

.cols h2 {
  font-size: 1rem;
  margin-top: 0;
}

.cols p {
  font-size: 0.9375rem;
  color: var(--muted);
}

/* Cards */

.cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  gap: 12px;
  margin: 20px 0 8px;
}

.card {
  background: var(--bg);
  border: 1px solid var(--line);
  padding: 16px 18px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.card-title {
  font-size: 0.9375rem;
  margin: 0;
  font-family: var(--mono);
  font-weight: 600;
}

.card-title .owner {
  color: var(--muted);
  font-weight: 400;
}

.card-desc {
  margin: 0;
  font-size: 0.875rem;
  color: var(--muted);
  flex: 1;
}

.card-meta {
  margin: 0;
  font-size: 0.75rem;
  color: var(--muted);
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: baseline;
}

.card-meta code {
  color: var(--fg);
}

/* Page heads and tabs */

.page-head {
  border-bottom: 1px solid var(--line);
  padding-bottom: 20px;
  margin-bottom: 24px;
}

.page-head h1 {
  font-size: 1.75rem;
  margin-bottom: 6px;
}

.page-head p {
  margin: 0;
  color: var(--muted);
}

.tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 18px;
  font-size: 0.875rem;
  margin: 0 0 20px;
  padding: 0;
  list-style: none;
}

.tabs a {
  color: var(--muted);
  padding-bottom: 3px;
  border-bottom: 2px solid transparent;
}

.tabs a:hover {
  color: var(--fg);
  text-decoration: none;
}

.tabs a[aria-current="page"] {
  color: var(--fg);
  border-bottom-color: var(--accent);
}

/* Search */

.search {
  display: flex;
  gap: 0;
  max-width: 560px;
  margin: 16px 0 20px;
}

.search input[type="search"] {
  flex: 1;
  min-width: 0;
  padding: 8px 12px;
  border: 1px solid var(--line);
  border-right: 0;
  background: var(--bg);
  color: var(--fg);
  font: inherit;
  font-size: 0.9375rem;
}

.search button {
  border: 1px solid var(--line);
  background: var(--bg-soft);
  color: var(--fg);
  font: inherit;
  font-size: 0.875rem;
  padding: 0 16px;
  cursor: pointer;
}

.search button:hover {
  border-color: var(--fg);
}

/* Tables */

table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.875rem;
}

caption {
  text-align: left;
  font-size: 0.8125rem;
  color: var(--muted);
  padding-bottom: 8px;
}

th,
td {
  text-align: left;
  padding: 9px 12px 9px 0;
  border-bottom: 1px solid var(--line);
  vertical-align: top;
}

thead th {
  font-size: 0.6875rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--muted);
  font-weight: 600;
  border-bottom: 1px solid var(--line);
  white-space: nowrap;
}

tbody th {
  font-weight: 400;
}

.num {
  text-align: right;
  font-family: var(--mono);
  font-size: 0.8125rem;
  white-space: nowrap;
}

.mono {
  font-family: var(--mono);
  font-size: 0.8125rem;
  word-break: break-all;
}

.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  margin: 0 0 1rem;
}

.chip {
  padding: 0.1rem 0.55rem;
  border: 1px solid var(--line);
  border-radius: 999px;
  font-size: 0.85rem;
  text-decoration: none;
}

.chip:hover {
  text-decoration: underline;
}

.badge {
  display: inline-block;
  font-size: 0.6875rem;
  line-height: 1.6;
  padding: 0 6px;
  border: 1px solid var(--line);
  color: var(--muted);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  white-space: nowrap;
}

.badge-yank {
  color: var(--warn-fg);
  border-color: var(--warn-fg);
  background: var(--warn-bg);
}

.notice-warn {
  margin: 12px 0 16px;
  padding: 10px 14px;
  border: 1px solid var(--warn-fg);
  background: var(--warn-bg);
  color: var(--warn-fg);
  font-size: 0.875rem;
}

/* Pagination */

.pager {
  display: flex;
  gap: 16px;
  align-items: baseline;
  font-size: 0.875rem;
  margin-top: 20px;
}

.pager .spacer {
  margin-left: auto;
}

/* Crate page */

.crate-head h1 {
  font-family: var(--mono);
  font-size: 1.6rem;
  letter-spacing: -0.02em;
  word-break: break-word;
}

.crate-head h1 .owner {
  color: var(--muted);
  font-weight: 400;
}

.crate-body {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 280px;
  gap: 48px;
  align-items: start;
  margin-top: 8px;
}

.crate-main {
  min-width: 0;
}

.section-tabs {
  display: flex;
  gap: 20px;
  font-size: 0.8125rem;
  border-bottom: 1px solid var(--line);
  padding-bottom: 10px;
  margin-bottom: 8px;
}

.section-tabs a {
  color: var(--muted);
}

.section-tabs a:hover {
  color: var(--fg);
  text-decoration: none;
}

.side {
  border-left: 1px solid var(--line);
  padding-left: 24px;
  font-size: 0.875rem;
}

.side h2 {
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--muted);
  margin: 24px 0 8px;
}

.side h2:first-child {
  margin-top: 0;
}

.meta {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  margin: 0;
}

.meta div {
  display: grid;
  grid-template-columns: 92px minmax(0, 1fr);
  gap: 8px;
}

.meta dt {
  color: var(--muted);
  font-size: 0.75rem;
  padding-top: 2px;
}

.meta dd {
  margin: 0;
  word-break: break-word;
}

.owners {
  list-style: none;
  padding: 0;
  margin: 0;
  display: grid;
  gap: 8px;
}

.owners li {
  display: flex;
  align-items: center;
  gap: 8px;
}

/* Rendered README and documentation */

.readme,
.doc-body {
  line-height: 1.7;
  overflow-wrap: break-word;
}

.readme h1,
.doc-body h1 {
  font-size: 1.5rem;
  margin-top: 1.6em;
}

.readme h2,
.doc-body h2 {
  font-size: 1.2rem;
  margin-top: 1.6em;
}

.readme h3,
.doc-body h3 {
  font-size: 1rem;
  margin-top: 1.4em;
}

.readme p,
.doc-body p,
.readme li,
.doc-body li {
  max-width: 72ch;
}

.readme pre,
.doc-body pre {
  max-width: 100%;
}

.readme img,
.doc-body img {
  max-width: 100%;
  height: auto;
}

.readme table,
.doc-body table {
  margin: 1em 0;
}

.readme blockquote,
.doc-body blockquote {
  margin: 1em 0;
  padding-left: 16px;
  border-left: 2px solid var(--line);
  color: var(--muted);
}

/* Documentation */

.meter {
  display: block;
  width: 100%;
  height: 6px;
  accent-color: var(--accent);
  margin: 6px 0 4px;
}

.docs-layout {
  display: grid;
  grid-template-columns: 220px minmax(0, 1fr);
  gap: 40px;
  align-items: start;
}

.docs-side {
  border-right: 1px solid var(--line);
  padding-right: 20px;
  font-size: 0.875rem;
  position: sticky;
  top: 16px;
}

.docs-side h2 {
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--muted);
  margin: 0 0 8px;
}

.docs-side ul {
  list-style: none;
  padding: 0;
  margin: 0 0 20px;
  display: grid;
  gap: 2px;
}

.docs-side a {
  display: block;
  padding: 3px 6px;
  margin-left: -6px;
  color: var(--muted);
  font-family: var(--mono);
  font-size: 0.8125rem;
  overflow-wrap: anywhere;
}

.docs-side a:hover {
  color: var(--fg);
  text-decoration: none;
}

.docs-side a[aria-current="page"] {
  color: var(--fg);
  background: var(--code-bg);
  border-left: 2px solid var(--accent);
}

.docs-main {
  min-width: 0;
}

.doc-head {
  border-bottom: 1px solid var(--line);
  padding-bottom: 12px;
  margin-bottom: 24px;
}

.doc-head h1 {
  font-family: var(--mono);
  font-size: 1.4rem;
  margin-bottom: 4px;
}

.doc-head p {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--muted);
}

/* Account and log */

.viewer-card {
  display: flex;
  align-items: center;
  gap: 16px;
  border: 1px solid var(--line);
  padding: 18px 20px;
  margin-bottom: 32px;
}

.viewer-card .avatar {
  width: 48px;
  height: 48px;
}

.viewer-name {
  font-size: 1.0625rem;
  margin: 0;
}

.viewer-meta {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--muted);
}

.form-grid {
  display: grid;
  gap: 12px;
  max-width: 560px;
  margin: 16px 0 8px;
}

.form-grid label {
  display: grid;
  gap: 4px;
  font-size: 0.8125rem;
  color: var(--muted);
}

.form-grid textarea,
.form-grid input[type="text"] {
  width: 100%;
  padding: 8px 10px;
  border: 1px solid var(--line);
  background: var(--bg);
  color: var(--fg);
  font-family: var(--mono);
  font-size: 0.8125rem;
}

.log-head {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  gap: 1px;
  background: var(--line);
  border: 1px solid var(--line);
  margin: 20px 0 28px;
}

.log-head div {
  background: var(--bg);
  padding: 14px 16px;
}

.log-head dt {
  font-size: 0.6875rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--muted);
}

.log-head dd {
  margin: 4px 0 0;
  font-family: var(--mono);
  font-size: 0.8125rem;
  word-break: break-all;
}

/* Error and activation */

.error {
  max-width: 640px;
  padding: 24px 0 40px;
}

.error-status {
  font-family: var(--mono);
  font-size: 3rem;
  line-height: 1;
  color: var(--muted);
  margin: 0 0 8px;
}

.error h1 {
  font-family: var(--mono);
  font-size: 1.5rem;
  margin-bottom: 12px;
}

.activate {
  max-width: 640px;
}

.activate .code {
  font-family: var(--mono);
  font-size: 1.6rem;
  letter-spacing: 0.08em;
  padding: 12px 16px;
  border: 1px solid var(--line);
  background: var(--code-bg);
  display: inline-block;
  margin: 8px 0 20px;
}

/* Responsive */

@media (max-width: 860px) {
  .hero-grid,
  .cols,
  .crate-body,
  .docs-layout {
    grid-template-columns: minmax(0, 1fr);
  }

  .crate-body {
    gap: 32px;
  }

  .side,
  .docs-side {
    border-left: 0;
    border-right: 0;
    border-top: 1px solid var(--line);
    padding: 20px 0 0;
    position: static;
  }

  .hero h1 {
    font-size: 2rem;
  }

  .topbar {
    flex-wrap: wrap;
    gap: 16px;
  }
}

@media (max-width: 620px) {
  /* The top bar has four groups — wordmark, nav, language, identity — and at
     this width they cannot share a row without the last one being clipped. The
     nav gets its own row; the rest stay on the first. */
  .topbar {
    gap: 10px 16px;
  }

  .topnav {
    order: 3;
    flex-basis: 100%;
    gap: 14px;
  }

  .langswitch {
    margin-right: 4px;
  }

  .hero h1 {
    max-width: none;
  }

  pre {
    font-size: 0.75rem;
  }

  /* A three-line example that scrolls sideways on a phone is worse than one
     that wraps: the reader is looking at a snippet, not at a file. */
  .hero-grid pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
}

@media (max-width: 560px) {
  main {
    padding: 28px 16px 56px;
  }

  .topbar,
  .footer-inner {
    padding-left: 16px;
    padding-right: 16px;
  }

  .stats {
    grid-template-columns: minmax(0, 1fr);
  }

  .hero h1 {
    font-size: 1.75rem;
  }
}

@media (prefers-reduced-motion: reduce) {
  * {
    transition: none !important;
    animation: none !important;
  }
}
/* ---------------------------------------------------------------- language */

.langswitch {
  display: flex;
  gap: 2px;
  align-items: center;
  margin-right: 12px;
  font-size: 0.75rem;
}

.langswitch .lang {
  padding: 3px 7px;
  border-radius: 3px;
  color: var(--muted);
  text-decoration: none;
}

.langswitch .lang[aria-current="page"] {
  color: var(--fg);
  background: var(--bg-soft);
  font-weight: 600;
}

.langswitch .lang:hover {
  color: var(--accent);
}

/* --------------------------------------------------------------- spec index */

.spec-intro {
  margin: 32px 0 24px;
}

.spec-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.9375rem;
}

.spec-table th {
  text-align: left;
  font-size: 0.75rem;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--muted);
  font-weight: 600;
  border-bottom: 1px solid var(--line);
  padding: 8px 10px;
}

.spec-table td {
  border-bottom: 1px solid var(--line);
  padding: 10px;
  vertical-align: top;
}

.spec-table td.num,
.spec-table .num {
  font-family: var(--mono);
  color: var(--muted);
  white-space: nowrap;
  width: 1%;
}

.spec-table a {
  text-decoration: none;
}

.spec-table a:hover {
  text-decoration: underline;
}

.row-sub {
  display: block;
  color: var(--muted);
  font-size: 0.8125rem;
  margin-top: 2px;
}

/* ----------------------------------------------------------- spec chapters */

.spec-shell {
  display: grid;
  grid-template-columns: 232px minmax(0, 1fr);
  gap: 56px;
  align-items: start;
  margin: 32px 0 64px;
}

.spec-nav {
  position: sticky;
  top: 24px;
  font-size: 0.8125rem;
  max-height: calc(100vh - 48px);
  overflow-y: auto;
  padding-right: 8px;
}

.spec-nav ol {
  list-style: none;
  margin: 12px 0;
  padding: 0;
  border-left: 1px solid var(--line);
}

.spec-nav .spec-link {
  display: flex;
  gap: 8px;
  padding: 5px 10px;
  color: var(--muted);
  text-decoration: none;
  border-left: 2px solid transparent;
  margin-left: -1px;
  line-height: 1.35;
}

.spec-nav .spec-link .num {
  font-family: var(--mono);
  opacity: 0.75;
  min-width: 1.6em;
}

.spec-nav .spec-link:hover {
  color: var(--fg);
}

.spec-nav .spec-link.current {
  color: var(--fg);
  border-left-color: var(--accent);
  background: var(--bg-soft);
  font-weight: 600;
}

.spec-nav .spec-home,
.spec-nav .spec-all {
  display: block;
  padding: 4px 0;
  color: var(--muted);
  text-decoration: none;
}

.spec-nav .spec-home:hover,
.spec-nav .spec-all:hover {
  color: var(--accent);
}

.spec-body {
  min-width: 0;
  max-width: 74ch;
}

.spec-head {
  border-bottom: 1px solid var(--line);
  padding-bottom: 16px;
  margin-bottom: 24px;
}

.spec-head h1 {
  margin: 6px 0 4px;
  font-size: 1.9rem;
  line-height: 1.25;
}

.spec-head .eyebrow {
  margin: 0;
  font-family: var(--mono);
  font-size: 0.75rem;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--muted);
}

.spec-head .subtitle,
.spec-chapter .subtitle {
  margin: 0 0 10px;
  color: var(--muted);
  font-size: 1rem;
}

.spec-head .meta {
  margin: 8px 0 0;
  font-size: 0.8125rem;
  color: var(--muted);
  display: flex;
  gap: 10px;
  align-items: center;
  flex-wrap: wrap;
}

.abstract {
  border-left: 3px solid var(--accent);
  background: var(--bg-soft);
  padding: 14px 18px;
  margin: 0 0 24px;
  font-size: 0.9375rem;
}

.abstract h2 {
  margin: 0 0 6px;
  font-size: 0.75rem;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--muted);
}

.abstract p {
  margin: 0 0 8px;
  line-height: 1.65;
}

.abstract .note {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--muted);
}

.onpage {
  border: 1px solid var(--line);
  padding: 10px 14px;
  margin: 0 0 28px;
  font-size: 0.875rem;
  background: var(--bg-soft);
}

.onpage summary {
  cursor: pointer;
  font-size: 0.75rem;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--muted);
}

.onpage ol {
  margin: 10px 0 4px;
  padding-left: 0;
  list-style: none;
  columns: 2;
  column-gap: 32px;
}

.onpage li {
  margin: 3px 0;
  break-inside: avoid;
}

.onpage a {
  color: var(--muted);
  text-decoration: none;
}

.onpage a:hover {
  color: var(--accent);
}

/* ------------------------------------------------------------ spec content */

.prose {
  font-size: 1rem;
  line-height: 1.72;
}

.prose > h2 {
  margin: 40px 0 12px;
  padding-top: 18px;
  border-top: 1px solid var(--line);
  font-size: 1.25rem;
}

.prose > h2:first-child {
  margin-top: 8px;
  border-top: none;
  padding-top: 0;
}

.prose h3 {
  margin: 28px 0 8px;
  font-size: 1.0625rem;
}

.prose h4 {
  margin: 22px 0 6px;
  font-size: 0.9375rem;
}

.prose p,
.prose li {
  margin: 10px 0;
}

.prose ul,
.prose ol {
  padding-left: 22px;
}

.prose blockquote {
  margin: 16px 0;
  padding: 2px 0 2px 16px;
  border-left: 3px solid var(--line);
  color: var(--muted);
}

.prose table {
  border-collapse: collapse;
  width: 100%;
  margin: 18px 0;
  font-size: 0.875rem;
  display: block;
  overflow-x: auto;
}

.prose th,
.prose td {
  border: 1px solid var(--line);
  padding: 7px 10px;
  text-align: left;
  vertical-align: top;
}

.prose th {
  background: var(--bg-soft);
  font-weight: 600;
}

.prose pre {
  background: var(--code-bg);
  padding: 12px 14px;
  overflow-x: auto;
  font-size: 0.8125rem;
  line-height: 1.55;
  border-left: 2px solid var(--line);
}

.prose code {
  font-family: var(--mono);
  font-size: 0.875em;
}

.prose :not(pre) > code {
  background: var(--code-bg);
  padding: 1px 4px;
}

.prose hr {
  border: none;
  border-top: 1px solid var(--line);
  margin: 32px 0;
}

.chapter-nav {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  margin-top: 48px;
  padding-top: 20px;
  border-top: 1px solid var(--line);
}

.chapter-link {
  display: flex;
  flex-direction: column;
  gap: 3px;
  text-decoration: none;
  max-width: 46%;
}

.chapter-link .direction {
  font-size: 0.75rem;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--muted);
}

.chapter-link .title {
  color: var(--accent);
}

.chapter-link.next {
  margin-left: auto;
  text-align: right;
}

.spec-chapter {
  margin: 56px 0 0;
  padding-top: 8px;
}

.spec-chapter > h2 {
  font-size: 1.5rem;
  margin: 0 0 4px;
  padding-top: 24px;
  border-top: 1px solid var(--line);
}

.spec-toc {
  border: 1px solid var(--line);
  padding: 14px 20px;
  margin: 0 0 32px;
}

.spec-toc h2 {
  font-size: 0.75rem;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--muted);
  margin: 0 0 8px;
}

.spec-toc ol {
  margin: 0;
  padding-left: 0;
  list-style: none;
  columns: 2;
  column-gap: 32px;
  font-size: 0.875rem;
}

.spec-toc .num {
  font-family: var(--mono);
  color: var(--muted);
  margin-right: 8px;
}

.spec-toc a {
  text-decoration: none;
}

.spec-toc a:hover {
  text-decoration: underline;
}

.badge-quiet {
  background: var(--bg-soft);
  color: var(--muted);
  border: 1px solid var(--line);
}

.empty-page {
  margin: 64px 0;
  max-width: 60ch;
}

@media (max-width: 900px) {
  .spec-shell {
    grid-template-columns: minmax(0, 1fr);
    gap: 24px;
  }

  .spec-nav {
    position: static;
    max-height: none;
    border-bottom: 1px solid var(--line);
    padding-bottom: 16px;
  }

  .onpage ol,
  .spec-toc ol {
    columns: 1;
  }
}

/* ------------------------------------------------------------- sign in page */

.signin {
  max-width: 62ch;
  margin: 48px 0 64px;
}

.signin h1 {
  margin-bottom: 8px;
}

.provider-list {
  display: grid;
  gap: 10px;
  margin: 28px 0 20px;
}

.provider {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 14px 18px;
  border: 1px solid var(--line);
  text-decoration: none;
  color: var(--fg);
  background: var(--bg);
}

a.provider:hover {
  border-color: var(--accent);
}

.provider-name {
  font-weight: 600;
  font-size: 0.9375rem;
}

.provider-note {
  font-size: 0.8125rem;
  color: var(--muted);
}

/* A provider this deployment has not configured: still listed, so an operator
   can see what is missing, but visibly inert. */
.provider-off {
  background: var(--bg-soft);
  border-style: dashed;
}

.provider-off .provider-name {
  color: var(--muted);
  font-weight: 500;
}

/* The "read it as one page" call to action under the specification index. */
.more {
  margin: 20px 0 28px;
}

/* Stacked toolchain install one-liners on the front page. */
.install-stack {
  display: grid;
  gap: 8px;
  margin: 20px 0;
  max-width: 680px;
}

.install-stack .install {
  margin: 0;
  max-width: none;
}

.install-tag {
  padding: 10px 12px;
  font-size: 0.75rem;
  color: var(--muted);
  border-right: 1px solid var(--line);
  white-space: nowrap;
  align-self: center;
  user-select: none;
}

/* Standard library documentation items. */
.stdlib-items {
  display: grid;
  gap: 20px;
  margin-top: 24px;
}

.stdlib-item {
  border: 1px solid var(--line);
  padding: 16px 18px;
  background: var(--bg);
}

.stdlib-item-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 10px;
}

.stdlib-kind {
  font-size: 0.75rem;
  font-family: var(--mono);
  color: var(--muted);
  border: 1px solid var(--line);
  padding: 1px 6px;
}

.stdlib-sig {
  margin: 0 0 12px;
  padding: 10px 14px;
  background: var(--code-bg);
  border: 1px solid var(--line);
  overflow-x: auto;
}

.stdlib-examples h4 {
  font-size: 0.8125rem;
  color: var(--muted);
  text-transform: uppercase;
  letter-spacing: 0.04em;
  margin: 12px 0 6px;
}

.manual-index {
  max-width: 72ch;
  margin: 0 auto;
}

.manual-toc li {
  margin-block: 0.4rem;
}

.manual-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
  margin-block: 1.5rem;
}

.manual-local-toc ul {
  list-style: none;
  padding-inline-start: 0;
}

.manual-toc-level-3 { margin-inline-start: 1rem; }
.manual-toc-level-4 { margin-inline-start: 2rem; }

.spec-nav a[aria-current="page"] {
  color: var(--accent);
  font-weight: 650;
}

.playground {
  margin-block: 1.25rem;
}

.playground textarea {
  display: block;
  width: 100%;
  min-height: 10em;
  padding: 0.8rem;
  resize: vertical;
  font-family: var(--mono);
  font-size: 0.8125rem;
  line-height: 1.55;
  tab-size: 4;
  background: var(--code-bg);
  color: var(--fg);
  border: 1px solid var(--line);
}

.playground textarea:focus {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.playground-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-top: 0.5rem;
  align-items: center;
}

.playground output {
  display: block;
  margin-top: 0.5rem;
  padding: 0.75rem 0.9rem;
  background: var(--code-bg);
  color: var(--fg);
  border: 1px solid var(--line);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-family: var(--mono);
  font-size: 0.8125rem;
}

.playground output:empty {
  display: none;
}

.code-block-wrap {
  margin: 1.25rem 0;
}

.code-block-wrap > pre {
  margin: 0;
}

.code-block-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
  align-items: center;
  padding: 0.35rem 0.6rem;
  border: 1px solid var(--line);
  border-top: 0;
  background: var(--bg-soft);
}

.code-block-details {
  border: 1px solid var(--line);
  border-top: 0;
  background: var(--code-bg);
}

.code-block-details[hidden] {
  display: none;
}

.code-block-details > summary {
  cursor: pointer;
  padding: 0.35rem 0.75rem;
  font-size: 0.78rem;
  color: var(--muted);
  user-select: none;
}

.code-block-output {
  display: block;
  margin: 0;
  padding: 0.65rem 0.9rem;
  border-top: 1px solid var(--line);
  color: var(--fg);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-family: var(--mono);
  font-size: 0.8125rem;
}

.mermaid-diagram {
  display: block;
  max-width: 100%;
  height: auto;
  margin: 1.25rem auto;
}

.table-wrap {
  overflow-x: auto;
  max-width: 100%;
}

.notice-ok {
  background: var(--ok-bg);
  color: var(--ok-fg);
  border-left: 3px solid var(--accent);
  padding: 10px 14px;
  margin: 0 0 20px;
  font-size: 0.875rem;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

.theme-toggle {
  padding: 4px 8px;
  font-size: 0.875rem;
  line-height: 1.2;
}

.manual-search {
  max-width: 420px;
  margin-bottom: 1.25rem;
}

.hero-code-wrap {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.hero-code-wrap pre {
  margin: 0;
}

.hero-code-actions {
  display: flex;
  justify-content: flex-end;
}

/* Syntax highlighting tokens */
.tok-kw { color: var(--tok-kw); font-weight: 600; }
.tok-ty { color: var(--tok-ty); }
.tok-num { color: var(--tok-num); }
.tok-unit { color: var(--tok-unit); }
.tok-str { color: var(--tok-str); }
.tok-cmt { color: var(--tok-cmt); font-style: italic; }
.tok-attr { color: var(--tok-attr); }
.tok-op { color: var(--tok-op); }

/* Rust-Playground-style workspace (/playground) */

.pg-shell {
  border: 1px solid var(--line);
  background: var(--bg);
}

.pg-toolbar {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--bg-soft);
}

.pg-toolbar-group {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.pg-toolbar select {
  padding: 7px 10px;
  border: 1px solid var(--line);
  background: var(--bg);
  color: var(--fg);
  font: inherit;
  font-size: 0.875rem;
}

.pg-workspace {
  display: grid;
  grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
  min-height: 460px;
}

.pg-editor-pane {
  display: flex;
  border-right: 1px solid var(--line);
  background: var(--code-bg);
  min-height: 460px;
  max-height: 72vh;
  overflow: hidden;
}

.pg-gutter {
  padding: 14px 10px calc(14px + 1.55em) 12px;
  overflow: hidden;
  text-align: right;
  font-family: var(--mono);
  font-size: 0.8125rem;
  line-height: 1.55;
  color: var(--muted);
  user-select: none;
  border-right: 1px solid var(--line);
  white-space: pre;
}

.pg-editor-wrap {
  position: relative;
  flex: 1;
  min-width: 0;
}

.pg-highlight,
.pg-textarea {
  margin: 0;
  padding: 14px;
  font-family: var(--mono);
  font-size: 0.8125rem;
  line-height: 1.55;
  tab-size: 4;
  white-space: pre;
  border: 0;
  background: transparent;
}

.pg-highlight {
  position: absolute;
  inset: 0;
  pointer-events: none;
  overflow: scroll;
  scrollbar-color: transparent transparent;
}

.pg-textarea {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  resize: none;
  color: transparent;
  caret-color: var(--fg);
  overflow: scroll;
}

.pg-textarea:focus-visible {
  outline: 2px solid var(--fg);
  outline-offset: -2px;
}

.pg-textarea::selection {
  background: rgba(15, 118, 110, 0.25);
}

.pg-output-pane {
  display: flex;
  flex-direction: column;
  background: var(--bg);
  min-width: 0;
}

.pg-output-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 10px 14px;
  border-bottom: 1px solid var(--line);
  background: var(--bg-soft);
}

.pg-output-head h2 {
  margin: 0;
  font-size: 0.875rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--muted);
}

.pg-output-meta {
  display: flex;
  align-items: center;
  gap: 8px;
}

.pg-output-body {
  padding: 14px;
  flex: 1;
  overflow: auto;
}

.pg-stream {
  margin-bottom: 14px;
}

.pg-stream-title {
  margin: 0 0 6px;
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--muted);
}

.pg-stream pre {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.pg-stream-err pre {
  border-color: var(--warn-fg);
  color: var(--warn-fg);
  background: var(--warn-bg);
}

@media (max-width: 860px) {
  .pg-workspace {
    grid-template-columns: minmax(0, 1fr);
  }
  .pg-editor-pane {
    border-right: 0;
    border-bottom: 1px solid var(--line);
    min-height: 320px;
  }
}

/* Profiles, connected identities & passkeys */

.profile-header {
  display: flex;
  gap: 20px;
  align-items: flex-start;
  padding-bottom: 20px;
  border-bottom: 1px solid var(--line);
  margin-bottom: 24px;
}

.avatar-lg {
  width: 64px;
  height: 64px;
  font-size: 1.5rem;
  flex-shrink: 0;
}

.profile-summary {
  flex: 1;
  min-width: 0;
}

.profile-title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.profile-title-row h1 {
  margin: 0;
  font-size: 1.75rem;
}

.profile-handle {
  margin: 4px 0 8px;
}

.profile-bio {
  margin: 8px 0 12px;
  font-size: 1rem;
}

.identity-links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
}

.identity-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border: 1px solid var(--line);
  background: var(--bg-soft);
  font-size: 0.8125rem;
  color: var(--fg);
}

.identity-pill-k {
  color: var(--muted);
  font-size: 0.75rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.profile-stats {
  margin-bottom: 28px;
}

.owner-overview {
  margin-bottom: 10px;
}

.owner-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.owner-bio {
  margin: 4px 0 0 26px;
}

.account-nav {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 18px;
  margin-top: 12px;
  font-size: 0.875rem;
}

.viewer-info {
  flex: 1;
  min-width: 0;
}

.viewer-profile-btn {
  margin-left: auto;
}

.identity-list {
  display: grid;
  gap: 12px;
  max-width: 640px;
}

.identity-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 12px 14px;
  border: 1px solid var(--line);
  background: var(--bg-soft);
}

.badge-ok {
  background: var(--ok-bg);
  color: var(--ok-fg);
  border-color: transparent;
}

.provider-btn {
  text-align: left;
  font: inherit;
  cursor: pointer;
  background: var(--bg);
  color: var(--fg);
  width: 100%;
}

.passkey-form {
  margin-top: 16px;
}

.profile-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.status-pill {
  display: inline-block;
  margin-left: 8px;
  padding: 2px 8px;
  font-size: 0.75rem;
  border: 1px solid var(--line);
  background: var(--bg-soft);
  color: var(--fg);
}

.social-links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
}

.profile-about {
  margin-bottom: 24px;
}

.passkey-status {
  color: var(--warn-fg);
  background: var(--warn-bg);
  padding: 8px 12px;
  border: 1px solid var(--line);
  font-size: 0.875rem;
}

@media print {
  .topbar, .footer, .skip { display: none; }
  .manual-combined { max-width: none; }
  .manual-combined pre { white-space: pre-wrap; }
}

"#;

/// The script served as a separate asset.
///
/// Progressive enhancement for clipboard copy, theme toggle, syntax
/// highlighting, interactive book examples, `/playground`, and instant filters.
pub const APP_JS: &str = r###"(function () {
  "use strict";

  var isZh = (document.documentElement.lang || "").toLowerCase().indexOf("zh") === 0;
  var i18n = {
    copy: isZh ? "复制" : "Copy",
    copied: isZh ? "已复制" : "copied",
    copyFail: isZh ? "请按 Ctrl+C" : "press ctrl+c",
    download: isZh ? "下载 .aev" : "Download .aev",
    run: isZh ? "运行" : "Run",
    output: isZh ? "输出" : "Output",
    openPg: isZh ? "在演练场中打开" : "Open in Playground",
    shared: isZh ? "链接已复制" : "link copied",
    diagramAlt: isZh ? "图表" : "Diagram"
  };

  function downloadAev(source, filename) {
    var blob = new Blob([source], { type: "text/plain;charset=utf-8" });
    var a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = filename || "main.aev";
    a.click();
    URL.revokeObjectURL(a.href);
  }

  function flash(button, text) {
    var original = button.getAttribute("data-label");
    if (original === null) {
      original = button.textContent;
      button.setAttribute("data-label", original);
    }
    button.textContent = text;
    window.setTimeout(function () {
      button.textContent = original;
    }, 1200);
  }

  function copyText(text, button, okText) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(function () {
        if (button) { flash(button, okText || i18n.copied); }
      }, function () {
        if (button) { flash(button, i18n.copyFail); }
      });
    } else if (button) {
      flash(button, i18n.copyFail);
    }
  }

  // Theme toggle (auto -> light -> dark -> auto)
  var themeBtn = document.getElementById("theme-toggle");
  function applyTheme(mode) {
    var root = document.documentElement;
    if (mode === "light" || mode === "dark") {
      root.setAttribute("data-theme", mode);
    } else {
      root.removeAttribute("data-theme");
      mode = "auto";
    }
    if (themeBtn) {
      var icon = mode === "light" ? "☀" : mode === "dark" ? "☾" : "◐";
      var label = themeBtn.getAttribute("data-label-" + mode) || mode;
      themeBtn.textContent = icon;
      themeBtn.setAttribute("title", label);
      themeBtn.setAttribute("aria-label", label);
    }
    if (typeof renderMermaidDiagrams === "function") {
      renderMermaidDiagrams();
    }
  }
  try {
    applyTheme(localStorage.getItem("aevia_theme") || "auto");
  } catch (_) {
    applyTheme("auto");
  }
  if (themeBtn) {
    themeBtn.addEventListener("click", function () {
      var cur = document.documentElement.getAttribute("data-theme") || "auto";
      var next = cur === "auto" ? "light" : cur === "light" ? "dark" : "auto";
      try {
        if (next === "auto") { localStorage.removeItem("aevia_theme"); }
        else { localStorage.setItem("aevia_theme", next); }
      } catch (_) {}
      applyTheme(next);
    });
  }

  // Base64url UTF-8 helpers for #code= sharing
  function encodeCode(str) {
    var bytes = new TextEncoder().encode(str);
    var bin = "";
    for (var i = 0; i < bytes.length; i += 1) { bin += String.fromCharCode(bytes[i]); }
    return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }
  function decodeCode(b64) {
    var norm = b64.replace(/-/g, "+").replace(/_/g, "/");
    while (norm.length % 4) { norm += "="; }
    var bin = atob(norm);
    var bytes = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i += 1) { bytes[i] = bin.charCodeAt(i); }
    return new TextDecoder().decode(bytes);
  }

  function playgroundLink(source) {
    return "/playground?lang=" + (isZh ? "zh" : "en") + "#code=" + encodeCode(source);
  }

  // Lightweight CSP-safe Aevia syntax highlighter using DOM nodes
  var KW_RE = /^(fn|let|type|class|instance|if|then|else|match|use|pub|mod|do|return|for|while|in|where|with|as|true|false)$/;
  var TY_RE = /^(Real|Int|Bool|String|Result|Option|Vec|Matrix|Ok|Err|Some|None)$/;
  var UNIT_RE = /^(m|s|kg|rad|Hz|N|J|W|V|A|K|mol|km|cm|mm|ms|us|ns|g|mg)$/;
  var TOKEN_RE = /##[^\n]*|\/\/[^\n]*|"(?:\\.|[^"\\])*"|@[A-Za-z_][A-Za-z0-9_]*|\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b|->|=>|::|\.\.|==|!=|<=|>=|[=+\-*/^<>|]/g;

  function highlightAevia(el, source) {
    var frag = document.createDocumentFragment();
    var last = 0;
    TOKEN_RE.lastIndex = 0;
    var m;
    while ((m = TOKEN_RE.exec(source)) !== null) {
      if (m.index > last) {
        frag.appendChild(document.createTextNode(source.slice(last, m.index)));
      }
      var tok = m[0];
      var cls = null;
      if (tok.indexOf("##") === 0 || tok.indexOf("//") === 0) { cls = "tok-cmt"; }
      else if (tok.charAt(0) === '"') { cls = "tok-str"; }
      else if (tok.charAt(0) === "@") { cls = "tok-attr"; }
      else if (/^\d/.test(tok)) { cls = "tok-num"; }
      else if (KW_RE.test(tok)) { cls = "tok-kw"; }
      else if (TY_RE.test(tok)) { cls = "tok-ty"; }
      else if (UNIT_RE.test(tok) && last > 0 && /\s/.test(source.charAt(m.index - 1))) { cls = "tok-unit"; }
      else if (/^[=+\-*/^<>|.:!]/.test(tok)) { cls = "tok-op"; }

      if (cls) {
        var span = document.createElement("span");
        span.className = cls;
        span.textContent = tok;
        frag.appendChild(span);
      } else {
        frag.appendChild(document.createTextNode(tok));
      }
      last = TOKEN_RE.lastIndex;
    }
    if (last < source.length) {
      frag.appendChild(document.createTextNode(source.slice(last)));
    }
    el.textContent = "";
    el.appendChild(frag);
  }

  document.querySelectorAll("code.language-aevia").forEach(function (el) {
    if (el.id !== "pg-highlight") {
      highlightAevia(el, el.textContent || "");
    }
  });

  // Clipboard copy & Open-in-Playground delegation
  document.addEventListener("click", function (event) {
    var node = event.target;
    if (!(node instanceof Element)) { return; }

    var openBtn = node.closest("[data-open-playground]");
    if (openBtn) {
      var targetSel = openBtn.getAttribute("data-open-playground");
      var srcEl = targetSel ? document.querySelector(targetSel) : null;
      if (srcEl) {
        event.preventDefault();
        window.location.href = playgroundLink(srcEl.textContent || "");
      }
      return;
    }

    var button = node.closest("[data-copy]");
    if (!button) { return; }
    var selector = button.getAttribute("data-copy");
    var source = selector ? document.querySelector(selector) : null;
    if (!source) { return; }
    copyText(source.textContent || "", button, i18n.copied);
  });

  // Full /playground workspace
  var pgRoot = document.getElementById("pg-root");
  if (pgRoot) {
    var pgEditor = document.getElementById("pg-editor");
    var pgHighlight = document.getElementById("pg-highlight");
    var pgGutter = document.getElementById("pg-gutter");
    var pgExamples = document.getElementById("pg-examples");
    var pgStatus = document.getElementById("pg-status");
    var pgDuration = document.getElementById("pg-duration");
    var pgEmpty = document.getElementById("pg-empty");
    var pgStdoutWrap = document.getElementById("pg-stdout-wrap");
    var pgStdout = document.getElementById("pg-stdout");
    var pgStderrWrap = document.getElementById("pg-stderr-wrap");
    var pgStderr = document.getElementById("pg-stderr");
    var pgEnabled = pgRoot.dataset.enabled === "true";

    var requestPending = false;

    function syncScroll() {
      pgHighlight.parentElement.scrollTop = pgEditor.scrollTop;
      pgHighlight.parentElement.scrollLeft = pgEditor.scrollLeft;
      pgGutter.scrollTop = pgEditor.scrollTop;
    }
    pgEditor.addEventListener("scroll", syncScroll);

    function syncEditor() {
      var val = pgEditor.value;
      var lines = val.split("\n").length;
      var nums = [];
      for (var i = 1; i <= lines; i += 1) { nums.push(String(i)); }
      pgGutter.textContent = nums.join("\n");
      highlightAevia(pgHighlight, val + (val.endsWith("\n") ? " " : ""));
      syncScroll();
    }

    // Load #code=... if present
    if (window.location.hash.indexOf("#code=") === 0) {
      try {
        pgEditor.value = decodeCode(window.location.hash.slice(6));
      } catch (_) {}
    }
    syncEditor();

    pgEditor.addEventListener("input", syncEditor);
    pgEditor.addEventListener("keydown", function (e) {
      if (e.key === "Tab") {
        e.preventDefault();
        var s = pgEditor.selectionStart;
        var end = pgEditor.selectionEnd;
        pgEditor.value = pgEditor.value.slice(0, s) + "    " + pgEditor.value.slice(end);
        pgEditor.selectionStart = pgEditor.selectionEnd = s + 4;
        syncEditor();
      } else if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && pgEnabled) {
        e.preventDefault();
        runPlayground("run");
      }
    });

    if (pgExamples) {
      pgExamples.addEventListener("change", function () {
        var opt = pgExamples.options[pgExamples.selectedIndex];
        if (opt && opt.dataset.code) {
          pgEditor.value = opt.dataset.code;
          syncEditor();
        }
      });
    }

    var shareBtn = document.getElementById("pg-share");
    if (shareBtn) {
      shareBtn.addEventListener("click", function () {
        var path = playgroundLink(pgEditor.value);
        var url = window.location.origin + path;
        window.history.replaceState(null, "", path);
        copyText(url, shareBtn, pgRoot.dataset.msgShared || i18n.shared);
      });
    }

    var copyBtn = document.getElementById("pg-copy");
    if (copyBtn) {
      copyBtn.addEventListener("click", function () {
        copyText(pgEditor.value, copyBtn, pgRoot.dataset.msgCopied || i18n.copied);
      });
    }

    var resetBtn = document.getElementById("pg-reset");
    if (resetBtn && pgExamples) {
      resetBtn.addEventListener("click", function () {
        pgExamples.selectedIndex = 0;
        var opt = pgExamples.options[0];
        if (opt && opt.dataset.code) {
          pgEditor.value = opt.dataset.code;
          syncEditor();
        }
      });
    }

    var dlBtn = document.getElementById("pg-download");
    if (dlBtn) {
      dlBtn.addEventListener("click", function () {
        downloadAev(pgEditor.value, "main.aev");
      });
    }

    function setOutput(statusText, badgeClass, durationMs, stdout, stderr) {
      pgStatus.textContent = statusText;
      pgStatus.className = "badge " + badgeClass;
      pgDuration.textContent = typeof durationMs === "number" ? durationMs + " ms" : "";
      pgEmpty.hidden = Boolean(stdout || stderr);
      pgStdoutWrap.hidden = !stdout;
      pgStdout.textContent = stdout || "";
      pgStderrWrap.hidden = !stderr;
      pgStderr.textContent = stderr || "";
      if (!stdout && !stderr) {
        pgEmpty.hidden = false;
        pgEmpty.textContent = pgRoot.dataset.msgEmpty;
      }
    }

    async function runPlayground(mode) {
      if (!pgEnabled || requestPending) { return; }
      var source = pgEditor.value;
      if (!source.trim() || new TextEncoder().encode(source).length > 16384) {
        setOutput(pgRoot.dataset.statusError, "badge-yank", null, "", pgRoot.dataset.msgInput);
        return;
      }
      requestPending = true;
      var modeBtns = pgRoot.querySelectorAll("[data-pg-mode]");
      modeBtns.forEach(function (b) { b.disabled = true; });
      pgStatus.textContent = pgRoot.dataset.statusRunning;
      pgStatus.className = "badge badge-quiet";
      pgDuration.textContent = "";
      try {
        var reply = await fetch(pgRoot.dataset.endpoint, {
          method: "POST",
          credentials: "omit",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ source: source, mode: mode })
        });
        if (!reply.ok) {
          var errMsg = reply.status === 429 ? pgRoot.dataset.msgBusy
            : reply.status === 413 || reply.status === 400 ? pgRoot.dataset.msgInput
            : pgRoot.dataset.msgUnavailable;
          setOutput(pgRoot.dataset.statusError, "badge-yank", null, "", errMsg);
          return;
        }
        var res = await reply.json();
        if (mode === "format" && typeof res.formatted === "string") {
          if (pgEditor.value !== source) {
            setOutput(pgRoot.dataset.statusReady, "badge-quiet", res.duration_ms, "", "");
            pgEmpty.textContent = pgRoot.dataset.msgEdited;
            return;
          }
          pgEditor.value = res.formatted;
          syncEditor();
        }
        var label = res.status === "success" ? pgRoot.dataset.statusOk
          : res.status === "timeout" ? pgRoot.dataset.statusTimeout
          : res.status === "output_limit" ? pgRoot.dataset.statusLimit
          : pgRoot.dataset.statusError;
        var cls = res.status === "success" ? "" : "badge-yank";
        setOutput(label, cls, res.duration_ms, res.stdout, res.stderr);
      } catch (_) {
        setOutput(pgRoot.dataset.statusError, "badge-yank", null, "", pgRoot.dataset.msgUnavailable);
      } finally {
        requestPending = false;
        modeBtns.forEach(function (b) { b.disabled = false; });
      }
    }

    pgRoot.querySelectorAll("[data-pg-mode]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        runPlayground(btn.getAttribute("data-pg-mode") || "run");
      });
    });
  }

  async function executeAeviaInline(container, source, button, output, onStart) {
    if (!source.trim() || new TextEncoder().encode(source).length > 16384) {
      if (onStart) { onStart(); }
      output.textContent = container.dataset.input || "";
      return;
    }
    if (onStart) { onStart(); }
    button.disabled = true;
    output.textContent = container.dataset.running || "";
    try {
      var reply = await fetch(container.dataset.playground, {
        method: "POST",
        credentials: "omit",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ source: source, mode: "run" })
      });
      if (!reply.ok) {
        output.textContent = reply.status === 429 ? container.dataset.busy
          : reply.status === 413 || reply.status === 400 ? container.dataset.input
          : container.dataset.unavailable;
        return;
      }
      var result = await reply.json();
      var messages = [result.stdout, result.stderr];
      if (result.status === "timeout") {
        messages.push(container.dataset.timeout);
      } else if (result.status === "output_limit") {
        messages.push(container.dataset.limit);
      } else if (result.status !== "success") {
        messages.push(container.dataset.failed);
      }
      output.textContent = messages.filter(Boolean).join("\n") || container.dataset.empty;
    } catch (_) {
      output.textContent = container.dataset.unavailable || "";
    } finally {
      button.disabled = false;
    }
  }

  // Inline Book & Spec interactive examples (aevia,run)
  document.querySelectorAll("[data-playground]").forEach(function (playground) {
    playground.querySelectorAll("pre > code.interactive-example").forEach(function (code) {
      var box = document.createElement("div");
      box.className = "playground";
      var editor = document.createElement("textarea");
      editor.setAttribute("aria-label", playground.dataset.label);
      editor.setAttribute("spellcheck", "false");
      editor.value = code.textContent;
      editor.rows = Math.min(28, Math.max(6, editor.value.split("\n").length));
      var actions = document.createElement("div");
      actions.className = "playground-actions";
      var button = document.createElement("button");
      button.className = "btn";
      button.type = "button";
      button.textContent = playground.dataset.run;
      var copyBtn = document.createElement("button");
      copyBtn.className = "btn btn-ghost small";
      copyBtn.type = "button";
      copyBtn.textContent = i18n.copy;
      copyBtn.addEventListener("click", function () {
        copyText(editor.value, copyBtn, i18n.copied);
      });
      var dlBtn = document.createElement("button");
      dlBtn.className = "btn btn-ghost small";
      dlBtn.type = "button";
      dlBtn.textContent = i18n.download;
      dlBtn.addEventListener("click", function () {
        downloadAev(editor.value, "example.aev");
      });
      var openLink = document.createElement("a");
      openLink.className = "btn btn-ghost small";
      openLink.href = playgroundLink(editor.value);
      openLink.textContent = i18n.openPg;
      editor.addEventListener("input", function () {
        openLink.href = playgroundLink(editor.value);
      });
      actions.append(button, copyBtn, dlBtn, openLink);
      var output = document.createElement("output");
      output.setAttribute("aria-live", "polite");
      box.append(editor, actions, output);
      code.parentElement.replaceWith(box);

      button.addEventListener("click", function () {
        executeAeviaInline(playground, editor.value, button, output, null);
      });
    });
  });

  // Action bars for all remaining Aevia code blocks in .prose (/book/* & /spec/*)
  document.querySelectorAll(".prose pre > code.language-aevia").forEach(function (code) {
    if (code.id === "pg-highlight" || code.closest(".playground")) { return; }
    var pre = code.parentElement;
    if (!pre || !pre.parentNode) { return; }
    var proseRoot = code.closest(".prose");
    var source = code.textContent || "";

    var wrap = document.createElement("div");
    wrap.className = "code-block-wrap";
    pre.parentNode.insertBefore(wrap, pre);
    wrap.appendChild(pre);

    var actions = document.createElement("div");
    actions.className = "code-block-actions";

    var copyBtn = document.createElement("button");
    copyBtn.className = "btn btn-ghost small";
    copyBtn.type = "button";
    copyBtn.textContent = i18n.copy;
    copyBtn.addEventListener("click", function () {
      copyText(source, copyBtn, i18n.copied);
    });

    var dlBtn = document.createElement("button");
    dlBtn.className = "btn btn-ghost small";
    dlBtn.type = "button";
    dlBtn.textContent = i18n.download;
    dlBtn.addEventListener("click", function () {
      downloadAev(source, "example.aev");
    });

    var openLink = document.createElement("a");
    openLink.className = "btn btn-ghost small";
    openLink.href = playgroundLink(source);
    openLink.textContent = i18n.openPg;

    var canRun = proseRoot &&
      proseRoot.hasAttribute("data-playground") &&
      !code.classList.contains("no-run") &&
      !code.classList.contains("ignore") &&
      !code.classList.contains("no_run") &&
      !code.classList.contains("compile_fail");

    if (canRun) {
      var runBtn = document.createElement("button");
      runBtn.className = "btn small";
      runBtn.type = "button";
      runBtn.textContent = proseRoot.dataset.run || i18n.run;

      var details = document.createElement("details");
      details.className = "code-block-details";
      details.hidden = true;
      var summary = document.createElement("summary");
      summary.textContent = i18n.output;
      var output = document.createElement("output");
      output.className = "code-block-output";
      output.setAttribute("aria-live", "polite");
      details.append(summary, output);

      runBtn.addEventListener("click", function () {
        executeAeviaInline(proseRoot, source, runBtn, output, function () {
          details.hidden = false;
          details.open = true;
        });
      });

      actions.append(runBtn, copyBtn, dlBtn, openLink);
      wrap.append(actions, details);
    } else {
      actions.append(copyBtn, dlBtn, openLink);
      wrap.appendChild(actions);
    }
  });

  // Strict-CSP Mermaid diagram rendering via data:image/svg+xml
  var mermaidNodes = document.querySelectorAll("pre > code.language-mermaid");
  var mermaidSrc = document.body ? document.body.getAttribute("data-mermaid-src") : null;
  var mermaidItems = [];
  var mermaidGen = 0;

  function currentIsDark() {
    var t = document.documentElement.getAttribute("data-theme");
    if (t === "dark") { return true; }
    if (t === "light") { return false; }
    return Boolean(window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches);
  }

  async function renderMermaidDiagrams() {
    if (!window.mermaid || mermaidItems.length === 0) { return; }
    mermaidGen += 1;
    var gen = mermaidGen;
    window.mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      theme: currentIsDark() ? "dark" : "default"
    });
    for (var i = 0; i < mermaidItems.length; i += 1) {
      var item = mermaidItems[i];
      try {
        var out = await window.mermaid.render("aevia-mermaid-" + i + "-" + gen, item.src);
        if (out && out.svg) {
          item.img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(out.svg);
          if (!item.img.parentNode && item.pre.parentNode) {
            item.pre.parentNode.replaceChild(item.img, item.pre);
          }
        }
      } catch (_) {}
    }
  }

  if (mermaidNodes.length > 0 && mermaidSrc) {
    mermaidNodes.forEach(function (code) {
      var pre = code.parentElement;
      if (!pre) { return; }
      var img = document.createElement("img");
      img.className = "mermaid-diagram";
      img.alt = i18n.diagramAlt;
      mermaidItems.push({ src: code.textContent || "", pre: pre, img: img });
    });
    var mermaidScript = document.createElement("script");
    mermaidScript.src = mermaidSrc;
    mermaidScript.async = true;
    mermaidScript.addEventListener("load", function () {
      renderMermaidDiagrams();
    });
    document.head.appendChild(mermaidScript);
    if (window.matchMedia) {
      window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", function () {
        if (!document.documentElement.getAttribute("data-theme")) {
          renderMermaidDiagrams();
        }
      });
    }
  }

  // Instant chapter / table filter for /book and /spec
  document.querySelectorAll("[data-filter-list]").forEach(function (listInput) {
    var listEl = document.querySelector(listInput.getAttribute("data-filter-list"));
    if (!listEl) { return; }
    var items = Array.prototype.slice.call(listEl.children);
    listInput.addEventListener("input", function () {
      var q = listInput.value.trim().toLowerCase();
      items.forEach(function (item) {
        var text = (item.textContent || "").toLowerCase();
        item.hidden = q !== "" && text.indexOf(q) === -1;
      });
    });
  });

  // Passkey (FIDO2 / WebAuthn) helpers
  function b64urlToBytes(str) {
    var pad = str.replace(/-/g, "+").replace(/_/g, "/");
    while (pad.length % 4 !== 0) { pad += "="; }
    var bin = atob(pad);
    var bytes = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i += 1) { bytes[i] = bin.charCodeAt(i); }
    return bytes;
  }

  function bytesToB64url(buf) {
    var bytes = new Uint8Array(buf);
    var bin = "";
    for (var i = 0; i < bytes.length; i += 1) { bin += String.fromCharCode(bytes[i]); }
    return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }

  function showPasskeyStatus(el, msg) {
    if (!el) { return; }
    el.textContent = msg;
    el.hidden = !msg;
  }

  var passkeyLoginBtn = document.querySelector("[data-passkey-login]");
  if (passkeyLoginBtn) {
    var loginStatus = document.getElementById("passkey-login-status");
    passkeyLoginBtn.addEventListener("click", async function () {
      if (!window.PublicKeyCredential || !navigator.credentials) {
        showPasskeyStatus(loginStatus, passkeyLoginBtn.dataset.unsupported || "");
        return;
      }
      showPasskeyStatus(loginStatus, "");
      passkeyLoginBtn.disabled = true;
      try {
        var startRes = await fetch("/auth/passkey/start", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ next: passkeyLoginBtn.dataset.next || "/" })
        });
        if (!startRes.ok) {
          showPasskeyStatus(loginStatus, passkeyLoginBtn.dataset.failed || "");
          return;
        }
        var opts = await startRes.json();
        opts.challenge = b64urlToBytes(opts.challenge);
        var cred = await navigator.credentials.get({ publicKey: opts });
        if (!cred) {
          showPasskeyStatus(loginStatus, passkeyLoginBtn.dataset.cancelled || "");
          return;
        }
        var finishRes = await fetch("/auth/passkey/finish", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            rawId: bytesToB64url(cred.rawId),
            clientDataJSON: bytesToB64url(cred.response.clientDataJSON),
            authenticatorData: bytesToB64url(cred.response.authenticatorData),
            signature: bytesToB64url(cred.response.signature)
          })
        });
        if (!finishRes.ok) {
          showPasskeyStatus(loginStatus, passkeyLoginBtn.dataset.failed || "");
          return;
        }
        var data = await finishRes.json();
        window.location.assign(data.redirect || "/");
      } catch (err) {
        var msg = (err && err.name === "NotAllowedError")
          ? passkeyLoginBtn.dataset.cancelled
          : passkeyLoginBtn.dataset.failed;
        showPasskeyStatus(loginStatus, msg || "");
      } finally {
        passkeyLoginBtn.disabled = false;
      }
    });
  }

  var passkeyRegForm = document.querySelector("[data-passkey-register-form]");
  if (passkeyRegForm) {
    var regStatus = document.getElementById("passkey-register-status");
    passkeyRegForm.addEventListener("submit", async function (ev) {
      ev.preventDefault();
      if (!window.PublicKeyCredential || !navigator.credentials) {
        showPasskeyStatus(regStatus, passkeyRegForm.dataset.unsupported || "");
        return;
      }
      showPasskeyStatus(regStatus, "");
      var submitBtn = passkeyRegForm.querySelector("button[type='submit']");
      var labelInput = passkeyRegForm.querySelector("input[name='label']");
      if (submitBtn) { submitBtn.disabled = true; }
      try {
        var startRes = await fetch("/account/passkeys/start", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: "{}"
        });
        if (!startRes.ok) {
          showPasskeyStatus(regStatus, passkeyRegForm.dataset.failed || "");
          return;
        }
        var opts = await startRes.json();
        opts.challenge = b64urlToBytes(opts.challenge);
        opts.user.id = b64urlToBytes(opts.user.id);
        if (Array.isArray(opts.excludeCredentials)) {
          opts.excludeCredentials = opts.excludeCredentials.map(function (c) {
            return { type: c.type, id: b64urlToBytes(c.id) };
          });
        }
        var cred = await navigator.credentials.create({ publicKey: opts });
        if (!cred) {
          showPasskeyStatus(regStatus, passkeyRegForm.dataset.cancelled || "");
          return;
        }
        var transports = (cred.response && typeof cred.response.getTransports === "function")
          ? cred.response.getTransports()
          : [];
        var finishRes = await fetch("/account/passkeys/finish", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            rawId: bytesToB64url(cred.rawId),
            clientDataJSON: bytesToB64url(cred.response.clientDataJSON),
            attestationObject: bytesToB64url(cred.response.attestationObject),
            transports: transports,
            label: labelInput ? labelInput.value : ""
          })
        });
        if (!finishRes.ok) {
          showPasskeyStatus(regStatus, passkeyRegForm.dataset.failed || "");
          return;
        }
        window.location.assign("/account?notice=passkey_added#passkeys");
      } catch (err) {
        var msg = (err && err.name === "NotAllowedError")
          ? passkeyRegForm.dataset.cancelled
          : passkeyRegForm.dataset.failed;
        showPasskeyStatus(regStatus, msg || "");
      } finally {
        if (submitBtn) { submitBtn.disabled = false; }
      }
    });
  }

  // Crate table filter
  var input = document.querySelector("[data-filter]");
  var table = input ? document.querySelector(input.getAttribute("data-filter")) : null;
  if (!input || !table) {
    return;
  }

  var rows = Array.prototype.slice.call(table.querySelectorAll("tbody tr[data-name]"));
  var empty = document.getElementById("crate-filter-empty");

  function apply() {
    var query = input.value.trim().toLowerCase();
    var shown = 0;
    rows.forEach(function (row) {
      var haystack = (row.getAttribute("data-name") || "").toLowerCase();
      var hit = query === "" || haystack.indexOf(query) !== -1;
      row.hidden = !hit;
      if (hit) {
        shown += 1;
      }
    });
    if (empty) {
      empty.hidden = shown !== 0 || query === "";
    }
  }

  input.addEventListener("input", apply);
})();
"###;
