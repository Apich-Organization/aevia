//! HTTP handlers for FIDO2 / WebAuthn passkey registration and sign-in.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::response::Response;
use chrono::Utc;
use rand::Rng as _;
use serde::Deserialize;
use serde::Serialize;

use aevia_registry_db::repo;

use crate::auth::webauthn;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::PageError;
use crate::error::PageResult;
use crate::http;
use crate::state::AppState;
use crate::state::safe_next;

const CHALLENGE_MINUTES: i64 = 5;

const fn reg_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-aevia_webauthn_reg"
    } else {
        "aevia_webauthn_reg"
    }
}

const fn auth_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-aevia_webauthn_auth"
    } else {
        "aevia_webauthn_auth"
    }
}

fn challenge_cookie_header(
    name: &str,
    value: Option<&str>,
    secure: bool,
) -> HeaderValue {
    let max_age = if value.is_some() {
        CHALLENGE_MINUTES * 60
    } else {
        0
    };
    let val = value.unwrap_or_default();
    let suffix = if secure { "; Secure" } else { "" };
    let raw = format!("{name}={val}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{suffix}");
    HeaderValue::from_str(&raw).unwrap_or_else(|_| HeaderValue::from_static(""))
}

fn random_challenge_b64() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    webauthn::encode_b64url(&bytes)
}

/// Request body for `POST /auth/passkey/start`.
#[derive(Deserialize)]
pub struct LoginStartRequest {
    /// Post-login redirect path.
    pub next: Option<String>,
}

/// Response body for `POST /account/passkeys/start`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreationOptions {
    /// Base64url challenge.
    pub challenge: String,
    /// Relying party metadata.
    pub rp: RpEntity,
    /// User metadata.
    pub user: UserEntity,
    /// Supported COSE algorithms.
    pub pub_key_cred_params: Vec<PubKeyCredParam>,
    /// Timeout in milliseconds.
    pub timeout: u64,
    /// Attestation preference (`none`).
    pub attestation: &'static str,
    /// Existing credentials to exclude.
    pub exclude_credentials: Vec<CredentialDescriptor>,
    /// Authenticator selection criteria.
    pub authenticator_selection: AuthenticatorSelection,
}

/// Relying party descriptor.
#[derive(Serialize)]
pub struct RpEntity {
    /// Hostname.
    pub id: String,
    /// Display name.
    pub name: String,
}

/// WebAuthn user entity.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserEntity {
    /// Base64url user handle.
    pub id: String,
    /// Account handle.
    pub name: String,
    /// Display name.
    pub display_name: String,
}

/// Supported public key algorithm parameter.
#[derive(Serialize)]
pub struct PubKeyCredParam {
    /// Always `"public-key"`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// COSE algorithm id.
    pub alg: i32,
}

/// Existing credential descriptor.
#[derive(Serialize)]
pub struct CredentialDescriptor {
    /// Always `"public-key"`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// Base64url credential id.
    pub id: String,
}

/// Authenticator selection hints.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticatorSelection {
    /// Prefer discoverable resident keys so passwordless login works.
    pub resident_key: &'static str,
    /// Require resident key when possible.
    pub require_resident_key: bool,
    /// User verification preference.
    pub user_verification: &'static str,
}

/// Request body for `POST /account/passkeys/finish`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterFinishRequest {
    /// Base64url rawId.
    pub raw_id: String,
    /// Base64url clientDataJSON.
    #[serde(rename = "clientDataJSON", alias = "clientDataJson")]
    pub client_data_json: String,
    /// Base64url attestationObject.
    pub attestation_object: String,
    /// Reported transports.
    #[serde(default)]
    pub transports: Vec<String>,
    /// Optional user-chosen label.
    pub label: Option<String>,
}

/// Response body for `POST /auth/passkey/start`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestOptions {
    /// Base64url challenge.
    pub challenge: String,
    /// Relying party ID.
    pub rp_id: String,
    /// Timeout in milliseconds.
    pub timeout: u64,
    /// User verification preference.
    pub user_verification: &'static str,
}

/// Request body for `POST /auth/passkey/finish`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginFinishRequest {
    /// Base64url rawId.
    pub raw_id: String,
    /// Base64url clientDataJSON.
    #[serde(rename = "clientDataJSON", alias = "clientDataJson")]
    pub client_data_json: String,
    /// Base64url authenticatorData.
    pub authenticator_data: String,
    /// Base64url signature.
    pub signature: String,
}

/// `POST /account/passkeys/start`
///
/// # Errors
///
/// `403` when not signed in, `500` on challenge storage failure.
pub async fn register_start(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(ApiError::forbidden(
            "E_AUTH",
            "Sign in before adding a passkey.",
        ));
    };
    let rp_id = webauthn::rp_id_from_origin(&state.config.base_url).map_err(ApiError::internal)?;
    let challenge = random_challenge_b64();
    let challenge_id = http::random_hex(32);
    let expires_at = Utc::now()
        .checked_add_signed(chrono::Duration::minutes(CHALLENGE_MINUTES))
        .ok_or_else(|| ApiError::internal("cannot calculate challenge expiry"))?;
    repo::create_webauthn_challenge(
        &state.pool,
        &challenge_id,
        "register",
        &challenge,
        Some(publisher.id),
        "/account",
        expires_at,
    )
    .await?;

    let existing = repo::passkeys_for_publisher(&state.pool, publisher.id).await?;
    let exclude_credentials = existing
        .into_iter()
        .map(|pk| {
            CredentialDescriptor {
                kind: "public-key",
                id: webauthn::encode_b64url(&pk.credential_id),
            }
        })
        .collect();

    let display_name = publisher
        .display_name
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| publisher.handle.clone());
    let options = CreationOptions {
        challenge,
        rp: RpEntity {
            id: rp_id,
            name: state.config.registry_name.clone(),
        },
        user: UserEntity {
            id: webauthn::encode_b64url(&publisher.id.to_be_bytes()),
            name: publisher.handle.clone(),
            display_name,
        },
        pub_key_cred_params: vec![
            PubKeyCredParam {
                kind: "public-key",
                alg: webauthn::ALG_ES256,
            },
            PubKeyCredParam {
                kind: "public-key",
                alg: webauthn::ALG_EDDSA,
            },
            PubKeyCredParam {
                kind: "public-key",
                alg: webauthn::ALG_RS256,
            },
        ],
        timeout: 60_000,
        attestation: "none",
        exclude_credentials,
        authenticator_selection: AuthenticatorSelection {
            resident_key: "required",
            require_resident_key: true,
            user_verification: "preferred",
        },
    };
    let secure = http::is_secure(&state.config.base_url);
    let mut response = (StatusCode::OK, Json(options)).into_response();
    response.headers_mut().append(
        header::SET_COOKIE,
        challenge_cookie_header(reg_cookie_name(secure), Some(&challenge_id), secure),
    );
    Ok(response)
}

/// `POST /account/passkeys/finish`
///
/// # Errors
///
/// `400` on invalid attestation or challenge, `403` when not signed in, `409` on duplicate credential.
pub async fn register_finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterFinishRequest>,
) -> ApiResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(ApiError::forbidden(
            "E_AUTH",
            "Sign in before adding a passkey.",
        ));
    };
    let secure = http::is_secure(&state.config.base_url);
    let cookie_name = reg_cookie_name(secure);
    let Some(challenge_id) = http::cookie(&headers, cookie_name) else {
        return Err(ApiError::bad_request(
            "E_CHALLENGE",
            "Missing passkey registration challenge cookie.",
        ));
    };
    let Some(stored) =
        repo::consume_webauthn_challenge(&state.pool, &challenge_id, "register").await?
    else {
        return Err(ApiError::bad_request(
            "E_CHALLENGE",
            "Passkey registration challenge expired or already used.",
        ));
    };
    if stored.publisher_id != Some(publisher.id) {
        return Err(ApiError::forbidden(
            "E_CHALLENGE",
            "Passkey registration challenge does not belong to this session.",
        ));
    }
    let rp_id = webauthn::rp_id_from_origin(&state.config.base_url).map_err(ApiError::internal)?;
    let verified = webauthn::verify_registration(
        &stored.challenge,
        &state.config.base_url,
        &rp_id,
        &body.raw_id,
        &body.client_data_json,
        &body.attestation_object,
    )
    .map_err(|msg| ApiError::bad_request("E_WEBAUTHN", msg))?;

    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(64).collect::<String>());
    let transports: Vec<String> = body
        .transports
        .into_iter()
        .take(8)
        .map(|t| t.chars().take(32).collect())
        .collect();

    repo::add_passkey(
        &state.pool,
        publisher.id,
        &verified.credential_id,
        verified.cose_alg,
        &verified.public_key_cbor,
        verified.sign_count,
        &transports,
        label.as_deref(),
    )
    .await?;
    repo::append_log(
        &state.pool,
        "publisher",
        &format!("{} registered a passkey", publisher.handle),
        serde_json::json!({
            "publisher": publisher.handle,
            "algorithm": webauthn::algorithm_name(verified.cose_alg),
        }),
    )
    .await?;

    let mut response = (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response();
    response.headers_mut().append(
        header::SET_COOKIE,
        challenge_cookie_header(cookie_name, None, secure),
    );
    Ok(response)
}

/// `POST /account/passkeys/{id}/delete`
///
/// # Errors
///
/// `403` when not signed in, `404` when the passkey is not owned by the viewer.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> PageResult<Response> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden("Sign in before removing a passkey."));
    };
    if !repo::delete_passkey(&state.pool, publisher.id, id).await? {
        return Err(PageError::not_found("That passkey does not exist."));
    }
    Ok(Redirect::to("/account?notice=passkey_removed").into_response())
}

/// `POST /auth/passkey/start`
///
/// # Errors
///
/// `500` when the challenge cannot be recorded.
pub async fn login_start(
    State(state): State<AppState>,
    Json(body): Json<LoginStartRequest>,
) -> ApiResult<Response> {
    let rp_id = webauthn::rp_id_from_origin(&state.config.base_url).map_err(ApiError::internal)?;
    let challenge = random_challenge_b64();
    let challenge_id = http::random_hex(32);
    let next = safe_next(body.next.as_deref());
    let expires_at = Utc::now()
        .checked_add_signed(chrono::Duration::minutes(CHALLENGE_MINUTES))
        .ok_or_else(|| ApiError::internal("cannot calculate challenge expiry"))?;
    repo::create_webauthn_challenge(
        &state.pool,
        &challenge_id,
        "login",
        &challenge,
        None,
        &next,
        expires_at,
    )
    .await?;

    let options = RequestOptions {
        challenge,
        rp_id,
        timeout: 60_000,
        user_verification: "preferred",
    };
    let secure = http::is_secure(&state.config.base_url);
    let mut response = (StatusCode::OK, Json(options)).into_response();
    response.headers_mut().append(
        header::SET_COOKIE,
        challenge_cookie_header(auth_cookie_name(secure), Some(&challenge_id), secure),
    );
    Ok(response)
}

/// `POST /auth/passkey/finish`
///
/// # Errors
///
/// `400` on invalid challenge/assertion, `403` on unknown credential or signature failure.
pub async fn login_finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LoginFinishRequest>,
) -> ApiResult<Response> {
    let secure = http::is_secure(&state.config.base_url);
    let cookie_name = auth_cookie_name(secure);
    let Some(challenge_id) = http::cookie(&headers, cookie_name) else {
        return Err(ApiError::bad_request(
            "E_CHALLENGE",
            "Missing passkey sign-in challenge cookie.",
        ));
    };
    let Some(stored) =
        repo::consume_webauthn_challenge(&state.pool, &challenge_id, "login").await?
    else {
        return Err(ApiError::bad_request(
            "E_CHALLENGE",
            "Passkey sign-in challenge expired or already used.",
        ));
    };
    let credential_id = webauthn::decode_b64url(&body.raw_id)
        .map_err(|msg| ApiError::bad_request("E_WEBAUTHN", msg))?;
    let Some((passkey, publisher)) =
        repo::passkey_by_credential_id(&state.pool, &credential_id).await?
    else {
        return Err(ApiError::forbidden(
            "E_WEBAUTHN",
            "This passkey is not registered to any account on this registry.",
        ));
    };
    let rp_id = webauthn::rp_id_from_origin(&state.config.base_url).map_err(ApiError::internal)?;
    let verified = webauthn::verify_assertion(
        &stored.challenge,
        &state.config.base_url,
        &rp_id,
        passkey.cose_alg,
        &passkey.public_key_cbor,
        passkey.sign_count,
        &body.client_data_json,
        &body.authenticator_data,
        &body.signature,
    )
    .map_err(|msg| ApiError::forbidden("E_WEBAUTHN", msg))?;

    repo::record_passkey_use(&state.pool, passkey.id, verified.sign_count).await?;
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    let session_cookie =
        crate::state::create_session_cookie(&state, publisher.id, user_agent).await?;
    let redirect = safe_next(Some(&stored.redirect));

    let mut response = (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "redirect": redirect })),
    )
        .into_response();
    response
        .headers_mut()
        .append(header::SET_COOKIE, session_cookie);
    response.headers_mut().append(
        header::SET_COOKIE,
        challenge_cookie_header(cookie_name, None, secure),
    );
    Ok(response)
}
