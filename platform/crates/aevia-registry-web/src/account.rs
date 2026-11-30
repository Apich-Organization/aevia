//! The account page and the device-activation page.
//!
//! Both are about the same object — the publisher's signing keys — from two
//! sides. The account page is where keys are bound and revoked; the activation
//! page is where a command-line login is confirmed. They live together because
//! a reader debugging a publish will move between them, and the vocabulary
//! (kind, fingerprint, label) has to match.

use aevia_registry_core::Lang;
use aevia_registry_core::vm::AccountPage;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::AnyView;
use leptos::prelude::*;

use crate::Msg;
use crate::crates::card_in;
use crate::date_only;
use crate::layout;
use crate::layout::avatar;
use crate::thousands;

// Page chrome.
const TITLE: Msg = Msg::new("account", "账户");
const LEDE: Msg = Msg::new(
    "Your identity, signing keys and packages.",
    "你的身份、签名密钥和包。",
);

// The viewer line.
const PACKAGE_SUFFIX: Msg = Msg::new("packages", "个包");
const KEY_SUFFIX: Msg = Msg::new("keys", "个密钥");

// Signing keys.
const SIGNING_KEYS: Msg = Msg::new("signing keys", "签名密钥");
const KIND: Msg = Msg::new("kind", "类型");
const FINGERPRINT: Msg = Msg::new("fingerprint", "指纹");
const LABEL: Msg = Msg::new("label", "标签");
const BOUND: Msg = Msg::new("bound", "绑定于");
const STATE: Msg = Msg::new("state", "状态");
const NO_KEYS: Msg = Msg::new(
    "No signing keys are bound. Publishing requires one.",
    "尚未绑定签名密钥。发布必须先绑定一个。",
);
const REVOKED: Msg = Msg::new("revoked", "已吊销");
const REVOKE: Msg = Msg::new("revoke", "吊销");

// Adding a key.
const ADD_KEY: Msg = Msg::new("add a signing key", "添加签名密钥");
const ADD_KEY_NOTE: Msg = Msg::new(
    "Paste an ASCII-armoured OpenPGP (GPG) public key or an OpenSSH `ssh-ed25519` public key line. \
     The registry validates that the key can verify signatures before binding it.",
    "粘贴 ASCII 装甲格式的 OpenPGP（GPG）公钥或 OpenSSH `ssh-ed25519` 公钥行。注册中心会在绑定前校验该密钥能否验证签名。",
);
const KEY_PREFERENCE_WARNING: Msg = Msg::new(
    "Warning: SSH (`ssh-ed25519`) keys are accepted for registering and signing releases, \
     but OpenPGP (GPG) keys are preferred. We recommend using an OpenPGP key backed by a hardware \
     key (such as a YubiKey or OpenPGP smartcard).",
    "警告：注册中心支持使用 SSH（`ssh-ed25519`）密钥绑定账户并签署发布，但更推荐优先使用 OpenPGP（GPG）密钥；\
     为获得更强的发布安全性，建议使用由硬件密钥（如 YubiKey 或 OpenPGP 智能卡）保护的 OpenPGP 密钥。",
);
const SSH_BADGE_NOTE: Msg = Msg::new("GPG recommended", "建议改用 GPG");
const PUBLIC_KEY: Msg = Msg::new("public key", "公钥");
const LABEL_PLACEHOLDER: Msg = Msg::new("laptop, CI, offline", "笔记本、CI、离线");
const BIND_KEY: Msg = Msg::new("bind key", "绑定密钥");

// The viewer's own packages.
const YOUR_PACKAGES: Msg = Msg::new("your packages", "你的包");
const NO_PACKAGES: Msg = Msg::new("No packages yet. Publish with ", "还没有包。使用 ");
const NO_PACKAGES_END: Msg = Msg::new(".", " 发布。");

// Device activation.
const APPROVE: Msg = Msg::new("approve this device", "批准此设备");
const APPROVE_NOTE: Msg = Msg::new(
    "A command-line client is asking to sign in as you. Confirm that the code \
     below is the one shown in the terminal.",
    "一个命令行客户端正在请求以你的身份登录。请确认下方验证码与终端中显示的一致。",
);
const KEY_KIND: Msg = Msg::new("key kind", "密钥类型");
const CANCEL: Msg = Msg::new("cancel", "取消");
const NOTICE_ADDED: Msg = Msg::new(
    "Signing key added to your account.",
    "签名密钥已添加到你的账户。",
);
const NOTICE_REVOKED: Msg = Msg::new("Signing key revoked.", "签名密钥已吊销。");
const NOTICE_BOUND: Msg = Msg::new(
    "Device signing key bound to your account.",
    "设备签名密钥已绑定到你的账户。",
);
const NOTICE_PROFILE_SAVED: Msg = Msg::new("Profile updated.", "个人资料已更新。");
const NOTICE_LINKED_GITHUB: Msg = Msg::new(
    "GitHub account linked to your identity.",
    "GitHub 账户已绑定到你的身份。",
);
const NOTICE_LINKED_ORCID: Msg = Msg::new(
    "ORCID iD linked to your identity.",
    "ORCID iD 已绑定到你的身份。",
);
const NOTICE_UNLINKED_GITHUB: Msg =
    Msg::new("GitHub account unlinked.", "已解除 GitHub 账户绑定。");
const NOTICE_UNLINKED_ORCID: Msg = Msg::new("ORCID iD unlinked.", "已解除 ORCID iD 绑定。");
const NOTICE_LINK_CONFLICT: Msg = Msg::new(
    "That external account is already linked to a different publisher.",
    "该外部账号已绑定到另一个发布者身份。",
);
const NOTICE_PASSKEY_ADDED: Msg = Msg::new(
    "Passkey registered to your account.",
    "通行密钥已绑定到你的账户。",
);
const NOTICE_PASSKEY_REMOVED: Msg = Msg::new("Passkey removed.", "通行密钥已移除。");

// Navigation & profile overview.
const VIEW_PUBLIC_PROFILE: Msg = Msg::new("View public profile", "查看公开主页");
const PROFILE_SECTION: Msg = Msg::new("public profile", "公开资料");
const PROFILE_NOTE: Msg = Msg::new(
    "Shown on your public profile page and package owner overview.",
    "展示在你的公开主页与包发布者概览中。",
);
const DISPLAY_NAME_LABEL: Msg = Msg::new("display name", "显示名称");
const STATUS_LABEL: Msg = Msg::new("status", "当前状态");
const STATUS_PLACEHOLDER: Msg = Msg::new(
    "e.g. Building PDE solvers · Open to collaboration",
    "例如：正在开发 PDE 求解器 · 欢迎科研合作",
);
const BIO_LABEL: Msg = Msg::new("one-sentence bio", "一句话简介");
const BIO_PLACEHOLDER: Msg = Msg::new(
    "e.g. Computational physicist building numerical solvers in Aevia.",
    "例如：使用 Aevia 构建数值求解器的计算物理研究者。",
);
const ABOUT_LABEL: Msg = Msg::new("about (Markdown)", "详细介绍（支持 Markdown）");
const ABOUT_PLACEHOLDER: Msg = Msg::new(
    "Research interests, maintained packages, or background.",
    "研究方向、维护的包或个人背景介绍。",
);
const AFFILIATION_LABEL: Msg = Msg::new("affiliation", "所属机构");
const AFFILIATION_PLACEHOLDER: Msg =
    Msg::new("University, lab, or organisation", "高校、实验室或机构");
const LOCATION_LABEL: Msg = Msg::new("location", "所在地");
const LOCATION_PLACEHOLDER: Msg = Msg::new("City, country, or timezone", "城市、国家或时区");
const EMAIL_LABEL: Msg = Msg::new("public email", "公开联系邮箱");
const WEBSITE_LABEL: Msg = Msg::new("website", "个人主页");
const SOCIAL_LINKS_LABEL: Msg = Msg::new(
    "other links (one per line: Label | https://...)",
    "其他链接（每行一条：标签 | https://...）",
);
const SOCIAL_LINKS_PLACEHOLDER: Msg = Msg::new(
    "Google Scholar | https://scholar.google.com/...\nBlog | https://example.org/blog",
    "Google Scholar | https://scholar.google.com/...\n个人博客 | https://example.org/blog",
);
const SAVE_PROFILE: Msg = Msg::new("save profile", "保存资料");
const ACCOUNT_SECTIONS: Msg = Msg::new("Account sections", "账户导航");
const PASSKEY_DEFAULT: Msg = Msg::new("Passkey", "通行密钥");
const PUBLIC_KEY_PLACEHOLDER: Msg = Msg::new(
    "-----BEGIN PGP PUBLIC KEY BLOCK----- or ssh-ed25519 AAAA...",
    "-----BEGIN PGP PUBLIC KEY BLOCK----- 或 ssh-ed25519 AAAA...",
);

// Connected identities.
const IDENTITIES_SECTION: Msg = Msg::new("connected identities", "关联身份");
const IDENTITIES_NOTE: Msg = Msg::new(
    "Link both GitHub and ORCID so you can sign in with either provider under the same publisher namespace.",
    "同时绑定 GitHub 与 ORCID 后，你可以使用任一方式登录同一个发布者身份。",
);
const PRIMARY_BADGE: Msg = Msg::new("primary", "主身份");
const CONNECTED_BADGE: Msg = Msg::new("connected", "已绑定");
const NOT_CONNECTED_BADGE: Msg = Msg::new("not connected", "未绑定");
const CONNECT_GITHUB: Msg = Msg::new("Connect GitHub", "绑定 GitHub");
const CONNECT_ORCID: Msg = Msg::new("Connect ORCID", "绑定 ORCID");
const REPLACE: Msg = Msg::new("replace", "更换");
const UNLINK: Msg = Msg::new("unlink", "解绑");
const NOT_CONFIGURED: Msg = Msg::new("not configured", "未配置");

// Passkeys (FIDO2).
const PASSKEYS_SECTION: Msg = Msg::new("passkeys (FIDO2)", "通行密钥（FIDO2）");
const PASSKEYS_NOTE: Msg = Msg::new(
    "Register hardware security keys or platform authenticators (Touch ID, Windows Hello) for passwordless sign-in.",
    "绑定硬件安全密钥或设备生物识别（Touch ID、Windows Hello），用于无密码快速登录。",
);
const NO_PASSKEYS: Msg = Msg::new("No passkeys registered yet.", "尚未绑定通行密钥。");
const ALGORITHM: Msg = Msg::new("algorithm", "算法");
const LAST_USED: Msg = Msg::new("last used", "最近使用");
const NEVER: Msg = Msg::new("never", "从未");
const REMOVE: Msg = Msg::new("remove", "移除");
const PASSKEY_LABEL_PLACEHOLDER: Msg =
    Msg::new("MacBook Touch ID, YubiKey 5", "MacBook Touch ID、YubiKey 5");
const ADD_PASSKEY: Msg = Msg::new("add passkey", "添加通行密钥");
const PASSKEY_UNSUPPORTED: Msg = Msg::new(
    "This browser does not support WebAuthn passkeys.",
    "当前浏览器不支持 WebAuthn 通行密钥。",
);
const PASSKEY_CANCELLED: Msg = Msg::new(
    "Passkey registration was cancelled or timed out.",
    "通行密钥绑定已取消或超时。",
);
const PASSKEY_FAILED: Msg = Msg::new(
    "Could not register passkey. Try again or use a different authenticator.",
    "通行密钥绑定失败，请重试或更换验证器。",
);

/// Renders `/account`.
///
/// The revoke control is a form per key rather than a single form with a
/// select: revocation is destructive and should take one deliberate click on
/// the row that names the key, not a choice made in a dropdown.
#[must_use]
pub fn account(
    lang: Lang,
    page: &AccountPage,
) -> String {
    account_with_notice(lang, page, None)
}

/// Renders `/account` with an optional `?key=` confirmation banner.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single-pass SSR view assembling profile, identities, passkeys, keys, and packages"
)]
pub fn account_with_notice(
    lang: Lang,
    page: &AccountPage,
    key_notice: Option<&str>,
) -> String {
    let owner = page.viewer.as_owner();
    let handle = page.viewer.handle.clone();
    let display_name = page
        .viewer
        .display_name
        .clone()
        .unwrap_or_else(|| page.viewer.handle.clone());
    let profile = owner.profile_url();
    let provider = page.viewer.as_owner().provider();

    let key_rows: Vec<AnyView> = page
        .keys
        .iter()
        .map(|key| {
            let kind = key.kind.clone();
            let fingerprint = key.fingerprint.clone();
            let label = key.label.clone().unwrap_or_else(|| "—".to_string());
            let created_at = key.created_at.clone();
            let created = date_only(&key.created_at).to_string();
            let state = if key.revoked {
                view! { <span class="badge badge-yank">{REVOKED.of(lang)}</span> }.into_any()
            } else {
                let id = key.id;
                view! {
                    <form class="inline" method="post" action=format!("/account/keys/{id}/revoke")>
                        <button type="submit" class="btn btn-ghost btn-warn">
                            {REVOKE.of(lang)}
                        </button>
                    </form>
                }
                .into_any()
            };
            view! {
                <tr>
                    <th scope="row">
                        {kind.clone()}
                        {(kind == "ssh").then(|| view! {
                            " "
                            <span class="badge badge-yank">{SSH_BADGE_NOTE.of(lang)}</span>
                        })}
                    </th>
                    <td>
                        <code class="mono">{fingerprint}</code>
                    </td>
                    <td>{label}</td>
                    <td>
                        <time datetime=created_at>{created}</time>
                    </td>
                    <td>{state}</td>
                </tr>
            }
            .into_any()
        })
        .collect();

    let key_table = if page.keys.is_empty() {
        view! {
            <p class="muted">{NO_KEYS.of(lang)}</p>
        }
        .into_any()
    } else {
        view! {
            <table>
                <thead>
                    <tr>
                        <th scope="col">{KIND.of(lang)}</th>
                        <th scope="col">{FINGERPRINT.of(lang)}</th>
                        <th scope="col">{LABEL.of(lang)}</th>
                        <th scope="col">{BOUND.of(lang)}</th>
                        <th scope="col">{STATE.of(lang)}</th>
                    </tr>
                </thead>
                <tbody>{key_rows}</tbody>
            </table>
        }
        .into_any()
    };

    let packages: Vec<AnyView> = page
        .packages
        .iter()
        .map(|item| card_in(lang, item, &format!("/crates/{}", item.id.to_path())))
        .collect();

    let package_section = if page.packages.is_empty() {
        view! {
            <p class="muted">
                {NO_PACKAGES.of(lang)}
                <code>"aevia publish"</code>
                {NO_PACKAGES_END.of(lang)}
            </p>
        }
        .into_any()
    } else {
        view! { <div class="cards">{packages}</div> }.into_any()
    };

    let key_count = thousands(i64::try_from(page.keys.len()).unwrap_or(i64::MAX));
    let package_count = thousands(i64::try_from(page.packages.len()).unwrap_or(i64::MAX));
    let counts = format!(
        " · {provider} · {package_count} {} · {key_count} {}",
        PACKAGE_SUFFIX.of(lang),
        KEY_SUFFIX.of(lang)
    );

    let banner = match key_notice {
        | Some("added") => Some((false, NOTICE_ADDED.of(lang))),
        | Some("revoked") => Some((false, NOTICE_REVOKED.of(lang))),
        | Some("bound") => Some((false, NOTICE_BOUND.of(lang))),
        | Some("profile_saved") => Some((false, NOTICE_PROFILE_SAVED.of(lang))),
        | Some("linked_github") => Some((false, NOTICE_LINKED_GITHUB.of(lang))),
        | Some("linked_orcid") => Some((false, NOTICE_LINKED_ORCID.of(lang))),
        | Some("unlinked_github") => Some((false, NOTICE_UNLINKED_GITHUB.of(lang))),
        | Some("unlinked_orcid") => Some((false, NOTICE_UNLINKED_ORCID.of(lang))),
        | Some("link_conflict") => Some((true, NOTICE_LINK_CONFLICT.of(lang))),
        | Some("passkey_added") => Some((false, NOTICE_PASSKEY_ADDED.of(lang))),
        | Some("passkey_removed") => Some((false, NOTICE_PASSKEY_REMOVED.of(lang))),
        | _ => None,
    }
    .map(|(warn, msg)| {
        let cls = if warn {
            "notice-warn"
        } else {
            "notice-ok"
        };
        view! { <p class=cls role="status">{msg}</p> }
    });

    let github_row = {
        let is_primary = page.viewer.kind == "github";
        let linked = page.identities.github_login.clone();
        let can_unlink = page.identities.can_unlink_github;
        let configured = page.identities.github_configured;
        let badge = if linked.is_some() {
            if is_primary {
                view! { <span class="badge">{PRIMARY_BADGE.of(lang)}</span> }.into_any()
            } else {
                view! { <span class="badge badge-ok">{CONNECTED_BADGE.of(lang)}</span> }.into_any()
            }
        } else {
            view! { <span class="badge">{NOT_CONNECTED_BADGE.of(lang)}</span> }.into_any()
        };
        let detail = linked.as_ref().map_or_else(
            || view! { <span class="muted">{NOT_CONNECTED_BADGE.of(lang)}</span> }.into_any(),
            |login| {
                let url = format!("https://github.com/{login}");
                let label = format!("@{login}");
                view! { <a href=url rel="noreferrer"><code>{label}</code></a> }.into_any()
            },
        );
        let action = if linked.is_some() {
            let replace_form = configured.then(|| {
                view! {
                    <form class="inline" method="post" action="/auth/github/link">
                        <button type="submit" class="btn btn-ghost">{REPLACE.of(lang)}</button>
                    </form>
                }
            });
            let unlink_form = can_unlink.then(|| {
                view! {
                    <form class="inline" method="post" action="/account/identities/github/unlink">
                        <button type="submit" class="btn btn-ghost btn-warn">{UNLINK.of(lang)}</button>
                    </form>
                }
            });
            if replace_form.is_some() || unlink_form.is_some() {
                view! {
                    <div class="row-actions">
                        {replace_form}
                        {unlink_form}
                    </div>
                }
                .into_any()
            } else {
                view! { <span class="muted small">"—"</span> }.into_any()
            }
        } else if configured {
            view! {
                <form class="inline" method="post" action="/auth/github/link">
                    <button type="submit" class="btn btn-ghost">{CONNECT_GITHUB.of(lang)}</button>
                </form>
            }
            .into_any()
        } else {
            view! { <span class="muted small">{NOT_CONFIGURED.of(lang)}</span> }.into_any()
        };
        view! {
            <div class="identity-row">
                <div>
                    <strong>"GitHub"</strong>
                    " "
                    {badge}
                    <div class="small">{detail}</div>
                </div>
                <div>{action}</div>
            </div>
        }
    };

    let orcid_row = {
        let is_primary = page.viewer.kind == "orcid";
        let linked = page.identities.orcid_id.clone();
        let can_unlink = page.identities.can_unlink_orcid;
        let configured = page.identities.orcid_configured;
        let badge = if linked.is_some() {
            if is_primary {
                view! { <span class="badge">{PRIMARY_BADGE.of(lang)}</span> }.into_any()
            } else {
                view! { <span class="badge badge-ok">{CONNECTED_BADGE.of(lang)}</span> }.into_any()
            }
        } else {
            view! { <span class="badge">{NOT_CONNECTED_BADGE.of(lang)}</span> }.into_any()
        };
        let detail = linked.as_ref().map_or_else(
            || view! { <span class="muted">{NOT_CONNECTED_BADGE.of(lang)}</span> }.into_any(),
            |id| {
                let url = format!("https://orcid.org/{id}");
                let label = id.clone();
                view! { <a href=url rel="noreferrer"><code>{label}</code></a> }.into_any()
            },
        );
        let action = if linked.is_some() {
            let replace_form = configured.then(|| {
                view! {
                    <form class="inline" method="post" action="/auth/orcid/link">
                        <button type="submit" class="btn btn-ghost">{REPLACE.of(lang)}</button>
                    </form>
                }
            });
            let unlink_form = can_unlink.then(|| {
                view! {
                    <form class="inline" method="post" action="/account/identities/orcid/unlink">
                        <button type="submit" class="btn btn-ghost btn-warn">{UNLINK.of(lang)}</button>
                    </form>
                }
            });
            if replace_form.is_some() || unlink_form.is_some() {
                view! {
                    <div class="row-actions">
                        {replace_form}
                        {unlink_form}
                    </div>
                }
                .into_any()
            } else {
                view! { <span class="muted small">"—"</span> }.into_any()
            }
        } else if configured {
            view! {
                <form class="inline" method="post" action="/auth/orcid/link">
                    <button type="submit" class="btn btn-ghost">{CONNECT_ORCID.of(lang)}</button>
                </form>
            }
            .into_any()
        } else {
            view! { <span class="muted small">{NOT_CONFIGURED.of(lang)}</span> }.into_any()
        };
        view! {
            <div class="identity-row">
                <div>
                    <strong>"ORCID"</strong>
                    " "
                    {badge}
                    <div class="small">{detail}</div>
                </div>
                <div>{action}</div>
            </div>
        }
    };

    let passkey_rows: Vec<AnyView> = page
        .passkeys
        .iter()
        .map(|pk| {
            let id = pk.id;
            let label = pk
                .label
                .clone()
                .unwrap_or_else(|| PASSKEY_DEFAULT.of(lang).to_string());
            let algorithm = pk.algorithm.clone();
            let created_at = pk.created_at.clone();
            let created = date_only(&pk.created_at).to_string();
            let last_used = pk.last_used_at.as_ref().map_or_else(
                || view! { <span class="muted">{NEVER.of(lang)}</span> }.into_any(),
                |ts| {
                    let date = date_only(ts).to_string();
                    view! { <time datetime=ts.clone()>{date}</time> }.into_any()
                },
            );
            view! {
                <tr>
                    <th scope="row">{label}</th>
                    <td><code>{algorithm}</code></td>
                    <td><time datetime=created_at>{created}</time></td>
                    <td>{last_used}</td>
                    <td>
                        <form class="inline" method="post" action=format!("/account/passkeys/{id}/delete")>
                            <button type="submit" class="btn btn-ghost btn-warn">{REMOVE.of(lang)}</button>
                        </form>
                    </td>
                </tr>
            }
            .into_any()
        })
        .collect();

    let passkey_table = if page.passkeys.is_empty() {
        view! { <p class="muted">{NO_PASSKEYS.of(lang)}</p> }.into_any()
    } else {
        view! {
            <table>
                <thead>
                    <tr>
                        <th scope="col">{LABEL.of(lang)}</th>
                        <th scope="col">{ALGORITHM.of(lang)}</th>
                        <th scope="col">{BOUND.of(lang)}</th>
                        <th scope="col">{LAST_USED.of(lang)}</th>
                        <th scope="col">{STATE.of(lang)}</th>
                    </tr>
                </thead>
                <tbody>{passkey_rows}</tbody>
            </table>
        }
        .into_any()
    };

    let profile_display_name = page.viewer.display_name.clone().unwrap_or_default();
    let profile_status = page.profile_status.clone().unwrap_or_default();
    let profile_bio = page.profile_bio.clone().unwrap_or_default();
    let profile_about = page.profile_about.clone().unwrap_or_default();
    let profile_affiliation = page.profile_affiliation.clone().unwrap_or_default();
    let profile_location = page.profile_location.clone().unwrap_or_default();
    let profile_public_email = page.profile_public_email.clone().unwrap_or_default();
    let profile_website = page.profile_website.clone().unwrap_or_default();
    let profile_social_links = page
        .profile_social_links
        .iter()
        .map(|link| format!("{} | {}", link.label, link.url))
        .collect::<Vec<_>>()
        .join("\n");
    let public_profile_href = profile.clone();

    layout::page(
        lang,
        TITLE.of(lang),
        "/account",
        Some(&page.viewer),
        view! {
            <section class="page-head">
                <h1>{TITLE.of(lang)}</h1>
                <p>{LEDE.of(lang)}</p>
                <nav class="account-nav" aria-label=ACCOUNT_SECTIONS.of(lang)>
                    <a href="#profile">{PROFILE_SECTION.of(lang)}</a>
                    <a href="#identities">{IDENTITIES_SECTION.of(lang)}</a>
                    <a href="#passkeys">{PASSKEYS_SECTION.of(lang)}</a>
                    <a href="#keys">{SIGNING_KEYS.of(lang)}</a>
                    <a href="#packages">{YOUR_PACKAGES.of(lang)}</a>
                </nav>
            </section>
            {banner}
            <div class="viewer-card">
                {avatar(&owner)}
                <div class="viewer-info">
                    <p class="viewer-name">{display_name}</p>
                    <p class="viewer-meta">
                        <a href=profile>{handle}</a>
                        {counts}
                    </p>
                </div>
                <a class="btn btn-ghost small viewer-profile-btn" href=public_profile_href>
                    {VIEW_PUBLIC_PROFILE.of(lang)}
                </a>
            </div>
            <section id="profile">
                <h2>{PROFILE_SECTION.of(lang)}</h2>
                <p class="muted">{PROFILE_NOTE.of(lang)}</p>
                <form class="form-grid" method="post" action="/account/profile">
                    <label>
                        {DISPLAY_NAME_LABEL.of(lang)}
                        <input type="text" name="display_name" maxlength="80" value=profile_display_name/>
                    </label>
                    <label>
                        {STATUS_LABEL.of(lang)}
                        <input
                            type="text"
                            name="status_text"
                            maxlength="100"
                            value=profile_status
                            placeholder=STATUS_PLACEHOLDER.of(lang)
                        />
                    </label>
                    <label>
                        {BIO_LABEL.of(lang)}
                        <input
                            type="text"
                            name="bio"
                            maxlength="200"
                            value=profile_bio
                            placeholder=BIO_PLACEHOLDER.of(lang)
                        />
                    </label>
                    <label>
                        {ABOUT_LABEL.of(lang)}
                        <textarea
                            name="about"
                            rows="5"
                            maxlength="2000"
                            placeholder=ABOUT_PLACEHOLDER.of(lang)
                        >{profile_about}</textarea>
                    </label>
                    <label>
                        {AFFILIATION_LABEL.of(lang)}
                        <input
                            type="text"
                            name="affiliation"
                            maxlength="120"
                            value=profile_affiliation
                            placeholder=AFFILIATION_PLACEHOLDER.of(lang)
                        />
                    </label>
                    <label>
                        {LOCATION_LABEL.of(lang)}
                        <input
                            type="text"
                            name="location"
                            maxlength="100"
                            value=profile_location
                            placeholder=LOCATION_PLACEHOLDER.of(lang)
                        />
                    </label>
                    <label>
                        {EMAIL_LABEL.of(lang)}
                        <input
                            type="email"
                            name="public_email"
                            maxlength="120"
                            value=profile_public_email
                            placeholder="name@example.org"
                        />
                    </label>
                    <label>
                        {WEBSITE_LABEL.of(lang)}
                        <input
                            type="url"
                            name="website"
                            maxlength="200"
                            value=profile_website
                            placeholder="https://example.org"
                        />
                    </label>
                    <label>
                        {SOCIAL_LINKS_LABEL.of(lang)}
                        <textarea
                            name="social_links_text"
                            rows="4"
                            maxlength="2000"
                            placeholder=SOCIAL_LINKS_PLACEHOLDER.of(lang)
                        >{profile_social_links}</textarea>
                    </label>
                    <div>
                        <button type="submit" class="btn">{SAVE_PROFILE.of(lang)}</button>
                    </div>
                </form>
            </section>
            <section id="identities">
                <h2>{IDENTITIES_SECTION.of(lang)}</h2>
                <p class="muted">{IDENTITIES_NOTE.of(lang)}</p>
                <div class="identity-list">
                    {github_row}
                    {orcid_row}
                </div>
            </section>
            <section id="passkeys">
                <h2>{PASSKEYS_SECTION.of(lang)}</h2>
                <p class="muted">{PASSKEYS_NOTE.of(lang)}</p>
                {passkey_table}
                <form
                    class="form-grid passkey-form"
                    data-passkey-register-form
                    data-unsupported=PASSKEY_UNSUPPORTED.of(lang)
                    data-cancelled=PASSKEY_CANCELLED.of(lang)
                    data-failed=PASSKEY_FAILED.of(lang)
                >
                    <label>
                        {LABEL.of(lang)}
                        <input
                            type="text"
                            name="label"
                            maxlength="64"
                            placeholder=PASSKEY_LABEL_PLACEHOLDER.of(lang)
                        />
                    </label>
                    <div>
                        <button type="submit" class="btn">{ADD_PASSKEY.of(lang)}</button>
                    </div>
                    <p class="passkey-status" id="passkey-register-status" role="alert" hidden></p>
                </form>
            </section>
            <section id="keys">
                <h2>{SIGNING_KEYS.of(lang)}</h2>
                {key_table}
            </section>
            <section>
                <h2>{ADD_KEY.of(lang)}</h2>
                <p class="muted">{ADD_KEY_NOTE.of(lang)}</p>
                <p class="notice-warn" role="note">{KEY_PREFERENCE_WARNING.of(lang)}</p>
                <form class="form-grid" method="post" action="/account/keys">
                    <label>
                        {PUBLIC_KEY.of(lang)}
                        <textarea
                            name="armored"
                            rows="8"
                            placeholder=PUBLIC_KEY_PLACEHOLDER.of(lang)
                            required
                        ></textarea>
                    </label>
                    <label>
                        {LABEL.of(lang)}
                        <input
                            type="text"
                            name="label"
                            placeholder=LABEL_PLACEHOLDER.of(lang)
                        />
                    </label>
                    <div>
                        <button type="submit" class="btn">{BIND_KEY.of(lang)}</button>
                    </div>
                </form>
            </section>
            <section id="packages">
                <h2>{YOUR_PACKAGES.of(lang)}</h2>
                {package_section}
            </section>
        },
    )
}

/// Renders `/activate?code=…`.
///
/// The confirmation is a POST carrying the same code the page was opened with,
/// so that approving a device is an explicit action by the signed-in viewer and
/// not a side effect of following a link someone else sent them.
#[must_use]
pub fn activate(
    lang: Lang,
    user_code: &str,
    viewer: Option<&Viewer>,
    key_kind: &str,
    fingerprint: &str,
) -> String {
    let ssh_warning = (key_kind == "ssh").then(|| {
        view! {
            <p class="notice-warn" role="note">{KEY_PREFERENCE_WARNING.of(lang)}</p>
        }
    });
    layout::page(
        lang,
        APPROVE.of(lang),
        "/account",
        viewer,
        view! {
            <section class="activate">
                <h1>{APPROVE.of(lang)}</h1>
                <p>{APPROVE_NOTE.of(lang)}</p>
                {ssh_warning}
                <p class="code">{user_code.to_string()}</p>
                <dl class="meta">
                    <div>
                        <dt>{KEY_KIND.of(lang)}</dt>
                        <dd>{key_kind.to_string()}</dd>
                    </div>
                    <div>
                        <dt>{FINGERPRINT.of(lang)}</dt>
                        <dd class="mono">{fingerprint.to_string()}</dd>
                    </div>
                </dl>
                <form class="actions" method="post" action="/activate">
                    <input type="hidden" name="user_code" value=user_code.to_string()/>
                    <button type="submit" class="btn">{APPROVE.of(lang)}</button>
                    <a class="btn btn-ghost" href="/">{CANCEL.of(lang)}</a>
                </form>
            </section>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aevia_registry_core::vm::KeyView;
    use aevia_registry_core::vm::LinkedIdentitiesView;
    use aevia_registry_core::vm::PasskeyView;

    fn account_page() -> AccountPage {
        AccountPage {
            viewer: Viewer {
                handle: "apich".to_string(),
                kind: "github".to_string(),
                display_name: Some("Apich".to_string()),
                avatar_url: None,
            },
            profile_status: Some("Building solvers".to_string()),
            profile_bio: Some("Scientific computing publisher.".to_string()),
            profile_about: None,
            profile_affiliation: None,
            profile_location: None,
            profile_public_email: None,
            profile_website: None,
            profile_social_links: Vec::new(),
            identities: LinkedIdentitiesView {
                github_configured: true,
                orcid_configured: true,
                github_login: Some("apich".to_string()),
                can_unlink_github: false,
                orcid_id: None,
                can_unlink_orcid: false,
            },
            passkeys: vec![PasskeyView {
                id: 3,
                label: Some("YubiKey".to_string()),
                algorithm: "ES256".to_string(),
                created_at: "2026-01-05T00:00:00Z".to_string(),
                last_used_at: None,
            }],
            keys: vec![KeyView {
                id: 7,
                kind: "openpgp".to_string(),
                fingerprint: "0123456789ABCDEF".to_string(),
                label: Some("laptop".to_string()),
                created_at: "2026-01-02T00:00:00Z".to_string(),
                revoked: false,
            }],
            packages: Vec::new(),
        }
    }

    #[test]
    fn an_account_page_names_the_key_and_offers_revocation() {
        let html = account(Lang::En, &account_page());
        assert!(html.contains("/account/keys/7/revoke"));
        assert!(html.contains("0123456789ABCDEF"));
        assert!(html.contains("laptop"));
        assert!(html.contains("No packages yet."));
    }

    #[test]
    fn an_account_page_renders_in_chinese() {
        let html = account(Lang::Zh, &account_page());
        assert!(html.contains(r#"<html lang="zh-CN">"#));
        assert!(html.contains("签名密钥"));
        assert!(html.contains("还没有包。"));
    }

    #[test]
    fn an_activation_page_carries_the_code_into_the_form() {
        let html = activate(Lang::En, "ABCD-1234", None, "openpgp", "0123456789ABCDEF");
        assert!(html.contains("ABCD-1234"));
        assert!(html.contains("name=\"user_code\" value=\"ABCD-1234\""));
        assert!(html.contains("openpgp"));
        assert!(!html.contains("notice-warn"));

        let ssh_html = activate(Lang::En, "WXYZ-5678", None, "ssh", "SHA256:example");
        assert!(ssh_html.contains("notice-warn"));
        assert!(ssh_html.contains("hardware"));
    }

    #[test]
    fn an_account_page_surfaces_ssh_key_and_pgp_hardware_warning() {
        let mut page = account_page();
        page.keys.push(KeyView {
            id: 8,
            kind: "ssh".to_string(),
            fingerprint: "SHA256:example".to_string(),
            label: Some("ssh key".to_string()),
            created_at: "2026-01-03T00:00:00Z".to_string(),
            revoked: false,
        });
        let html = account(Lang::En, &page);
        assert!(html.contains("notice-warn"));
        assert!(html.contains("GPG recommended"));
        assert!(html.contains("ssh-ed25519"));
    }

    #[test]
    fn an_account_page_renders_profile_identities_and_passkeys() {
        let html = account(Lang::En, &account_page());
        assert!(html.contains("action=\"/account/profile\""));
        assert!(html.contains("Scientific computing publisher."));
        assert!(html.contains("method=\"post\" action=\"/auth/orcid/link\""));
        assert!(html.contains("data-passkey-register-form"));
        assert!(html.contains("YubiKey"));
        assert!(html.contains("ES256"));
    }
}
