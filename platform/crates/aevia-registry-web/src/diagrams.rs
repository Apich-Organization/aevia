//! Shared by the static exporter, registry downloads and the standalone CLI.
//! Only the two bundled scripts are trusted. Markdown never supplies script text.
const LIBRARY: &str = include_str!("../assets/mermaid.min.js");
const RENDER: &str = include_str!("../assets/offline-mermaid.js");

/// Add scripts only to pages with diagram fences. Keep the CSP hashes in sync
/// with these assets via the bilingual manual check.
#[allow(
    clippy::single_call_fn,
    reason = "the CLI and registry each call this shared renderer from one HTML generator"
)]
pub fn embed(document: &mut String) {
    if !document.contains("class=\"language-mermaid\"") {
        return;
    }
    let Some(end) = document.rfind("</body>") else {
        return;
    };
    let closing = document.split_off(end);
    document.push_str("<script>");
    document.push_str(LIBRARY);
    document.push_str("</script><script>");
    document.push_str(RENDER);
    document.push_str("</script>");
    document.push_str(&closing);
}
