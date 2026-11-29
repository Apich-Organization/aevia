//! The sign-in page.
//!
//! It exists so that the choice of identity provider is the reader's, not the
//! server's. Redirecting `/login` straight at GitHub would quietly demote ORCID
//! researchers to second-class users, and this registry is for a scientific
//! language where an ORCID iD is the more natural identifier.
//!
//! The page also states the model plainly — no password is stored, the provider
//! vouches for the handle — because a sign-in page is where a cautious reader
//! decides whether to trust the site at all.

use aevia_registry_core::Lang;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::*;

use crate::Msg;
use crate::layout;
use crate::query_param;

const TITLE: Msg = Msg::new("sign in", "登录");
const LEDE: Msg = Msg::new(
    "The registry keeps no passwords. Sign in with GitHub, ORCID, or a registered FIDO2 passkey, \
     and link them together on your account page.",
    "注册中心不保存任何密码。可使用 GitHub、ORCID 或已绑定的 FIDO2 通行密钥登录，并在账户页将它们关联到同一身份。",
);
const GITHUB: Msg = Msg::new("Continue with GitHub", "使用 GitHub 登录");
const GITHUB_NOTE: Msg = Msg::new(
    "also enables publishing under an organisation",
    "同时可在组织名下发布",
);
const ORCID: Msg = Msg::new("Continue with ORCID", "使用 ORCID 登录");
const ORCID_NOTE: Msg = Msg::new(
    "for researchers who already have an iD",
    "适合已有 ORCID iD 的研究者",
);
const PASSKEY: Msg = Msg::new("Continue with Passkey", "使用通行密钥登录");
const PASSKEY_NOTE: Msg = Msg::new(
    "passwordless FIDO2 sign-in for accounts with a registered passkey",
    "为已绑定通行密钥的账户提供无密码 FIDO2 登录",
);
const PASSKEY_UNSUPPORTED: Msg = Msg::new(
    "This browser does not support WebAuthn passkeys.",
    "当前浏览器不支持 WebAuthn 通行密钥。",
);
const PASSKEY_CANCELLED: Msg = Msg::new(
    "Passkey sign-in was cancelled or timed out.",
    "通行密钥登录已取消或超时。",
);
const PASSKEY_FAILED: Msg = Msg::new(
    "Passkey sign-in failed. Make sure this passkey is registered to an account.",
    "通行密钥登录失败。请确认该通行密钥已绑定到你的账户。",
);
const NOT_CONFIGURED: Msg = Msg::new("not configured on this registry", "本次部署未配置");
const NOTE: Msg = Msg::new(
    "Signing in creates a publisher identity only. Publishing needs a signing key bound to it: run ",
    "登录只会创建一个发布者身份。发布还需要绑定到它的签名密钥：运行 ",
);
const NOTE_TAIL: Msg = Msg::new(
    " and approve the code it prints.",
    "，并在浏览器里批准它打印出的验证码。",
);

/// Renders `/login`.
///
/// `github` and `orcid` say which providers this deployment has configured; a
/// provider that is not configured is shown as unavailable rather than hidden,
/// so an operator can see at a glance what is missing.
#[must_use]
pub fn login(
    lang: Lang,
    viewer: Option<&Viewer>,
    next: &str,
    github: bool,
    orcid: bool,
) -> String {
    let next_github = format!("/auth/github/start?next={}", query_param(next));
    let next_orcid = format!("/auth/orcid/start?next={}", query_param(next));
    let next_passkey = next.to_string();
    layout::page(
        lang,
        TITLE.of(lang),
        "",
        viewer,
        view! {
            <section class="signin">
                <h1>{TITLE.of(lang)}</h1>
                <p class="lede">{LEDE.of(lang)}</p>
                <div class="provider-list">
                    {if github {
                        view! {
                            <a class="provider" href=next_github>
                                <span class="provider-name">{GITHUB.of(lang)}</span>
                                <span class="provider-note">{GITHUB_NOTE.of(lang)}</span>
                            </a>
                        }
                        .into_any()
                    } else {
                        view! {
                            <span class="provider provider-off">
                                <span class="provider-name">"GitHub"</span>
                                <span class="provider-note">{NOT_CONFIGURED.of(lang)}</span>
                            </span>
                        }
                        .into_any()
                    }}
                    {if orcid {
                        view! {
                            <a class="provider" href=next_orcid>
                                <span class="provider-name">{ORCID.of(lang)}</span>
                                <span class="provider-note">{ORCID_NOTE.of(lang)}</span>
                            </a>
                        }
                        .into_any()
                    } else {
                        view! {
                            <span class="provider provider-off">
                                <span class="provider-name">"ORCID"</span>
                                <span class="provider-note">{NOT_CONFIGURED.of(lang)}</span>
                            </span>
                        }
                        .into_any()
                    }}
                    <button
                        type="button"
                        class="provider provider-btn"
                        data-passkey-login
                        data-next=next_passkey
                        data-unsupported=PASSKEY_UNSUPPORTED.of(lang)
                        data-cancelled=PASSKEY_CANCELLED.of(lang)
                        data-failed=PASSKEY_FAILED.of(lang)
                    >
                        <span class="provider-name">{PASSKEY.of(lang)}</span>
                        <span class="provider-note">{PASSKEY_NOTE.of(lang)}</span>
                    </button>
                </div>
                <p class="passkey-status" id="passkey-login-status" role="alert" hidden></p>
                <p class="note">
                    {NOTE.of(lang)}
                    <code>"aevia login"</code>
                    {NOTE_TAIL.of(lang)}
                </p>
            </section>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_page_offers_github_orcid_and_passkey() {
        let html = login(Lang::En, None, "/account", true, true);
        assert!(html.contains("/auth/github/start"));
        assert!(html.contains("/auth/orcid/start"));
        assert!(html.contains("data-passkey-login"));
        assert!(html.contains("Continue with Passkey"));

        let zh = login(Lang::Zh, None, "/account", true, true);
        assert!(zh.contains("使用通行密钥登录"));
    }
}
