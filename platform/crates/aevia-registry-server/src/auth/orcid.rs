//! ORCID sign-in.
//!
//! ORCID is the identifier a researcher already has, so a registry for a
//! scientific language should accept it as a first-class identity rather than
//! forcing everyone through a code host. The flow is plain OAuth 2.0 with the
//! `/authenticate` scope, which yields an iD and a name and nothing else.

use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::response::Response;
use serde::Deserialize;
use std::fmt::Write as _;

use aevia_registry_db::models::LinkOutcome;
use aevia_registry_db::repo;

use crate::auth::Provider;
use crate::error::PageError;
use crate::state::AppState;
use crate::state::safe_next;

/// The query of `/auth/orcid/start`.
#[derive(Deserialize)]
pub struct StartParams {
    /// Where to go after signing in.
    pub next: Option<String>,
}

/// The query of `/auth/orcid/callback`.
#[derive(Deserialize)]
pub struct CallbackParams {
    /// The authorisation code.
    pub code: Option<String>,
    /// The state we issued.
    pub state: Option<String>,
    /// The provider's error, when the user declined.
    pub error: Option<String>,
    /// The provider's error description.
    pub error_description: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    orcid: Option<String>,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct PersonRecord {
    name: Option<PersonName>,
}

#[derive(Deserialize)]
struct PersonName {
    #[serde(rename = "given-names")]
    given: Option<Value>,
    #[serde(rename = "family-name")]
    family: Option<Value>,
}

#[derive(Deserialize)]
struct Value {
    value: Option<String>,
}

/// `GET /auth/orcid/start`
///
/// # Errors
///
/// `403` when no ORCID client is configured.
pub async fn start(
    State(state): State<AppState>,
    Query(params): Query<StartParams>,
) -> Result<Response, PageError> {
    let next = safe_next(params.next.as_deref());
    begin_oauth(&state, &next, None).await
}

/// `POST /auth/orcid/link`
///
/// Initiates an ORCID OAuth flow to bind or replace an ORCID iD for the currently signed-in publisher.
///
/// # Errors
///
/// `403` when no ORCID client is configured or the viewer is not signed in.
pub async fn link_start(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, PageError> {
    let Some((_, publisher)) = state.current(&headers).await else {
        return Err(PageError::forbidden("Sign in before linking an ORCID iD."));
    };
    begin_oauth(&state, "/account", Some(publisher.id)).await
}

async fn begin_oauth(
    state: &AppState,
    next: &str,
    link_publisher_id: Option<i64>,
) -> Result<Response, PageError> {
    let Some(orcid) = state.config.orcid.as_ref() else {
        return Err(PageError::forbidden(
            "ORCID sign-in is not configured on this registry. Set AEVIA_ORCID_CLIENT_ID and \
             AEVIA_ORCID_CLIENT_SECRET.",
        ));
    };
    let state_token = super::issue_state(state, Provider::Orcid, next, link_publisher_id).await?;
    let redirect_uri = state.config.url("/auth/orcid/callback");
    let target = format!(
        "{}/oauth/authorize?client_id={}&response_type=code&scope=/authenticate&redirect_uri={}&state={}",
        orcid.base,
        urlencode(&orcid.client_id),
        urlencode(&redirect_uri),
        state_token,
    );
    let mut response = Redirect::temporary(&target).into_response();
    super::set_state_cookie(&mut response, state, Provider::Orcid, Some(&state_token));
    Ok(response)
}

/// `GET /auth/orcid/callback`
///
/// # Errors
///
/// `400` when the state is unknown or the provider refused, `502` when ORCID
/// cannot be reached, `E_DB` when the publisher cannot be recorded.
pub async fn callback(
    State(state): State<AppState>,
    Query(params): Query<CallbackParams>,
    headers: HeaderMap,
) -> Result<Response, PageError> {
    let Some(orcid) = state.config.orcid.as_ref() else {
        return Err(PageError::forbidden("ORCID sign-in is not configured"));
    };
    if let Some(error) = params.error {
        return Err(PageError::forbidden(format!(
            "ORCID refused the sign-in: {}",
            params.error_description.unwrap_or(error)
        )));
    }
    let (Some(code), Some(state_token)) = (params.code, params.state) else {
        return Err(PageError::forbidden(
            "the sign-in callback is missing its code or state",
        ));
    };
    let (next, link_publisher_id) =
        super::take_state(&state, Provider::Orcid, &state_token, &headers).await?;

    let redirect_uri = state.config.url("/auth/orcid/callback");
    let token: TokenResponse = state
        .http
        .post(format!("{}/oauth/token", orcid.base))
        .header(axum::http::header::ACCEPT, "application/json")
        .form(&[
            ("client_id", orcid.client_id.as_str()),
            ("client_secret", orcid.client_secret.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
        ])
        .send()
        .await
        .map_err(|error| PageError::internal(format!("cannot reach ORCID: {error}")))?
        .json()
        .await
        .map_err(|error| {
            PageError::internal(format!("ORCID's token reply is not JSON: {error}"))
        })?;
    let Some(access_token) = token.access_token else {
        return Err(PageError::forbidden(format!(
            "ORCID refused the token exchange: {}",
            token
                .error_description
                .unwrap_or_else(|| "no reason given".to_string())
        )));
    };
    let Some(orcid_id) = token.orcid else {
        return Err(PageError::forbidden(
            "ORCID's token reply carries no iD, which means the /authenticate scope was not granted",
        ));
    };
    let handle = aevia_registry_core::name::normalize_owner(&orcid_id);
    if !aevia_registry_core::name::orcid_checksum_ok(&handle) {
        return Err(PageError::forbidden(
            "ORCID returned an invalid researcher identifier.",
        ));
    }
    let display_name = person_name(&state, orcid.base.as_str(), &handle, &access_token).await;
    if let Some(target_publisher_id) = link_publisher_id {
        let Some((_, active_publisher)) = state.current(&headers).await else {
            return Err(PageError::forbidden(
                "Sign in before completing the ORCID iD link.",
            ));
        };
        if active_publisher.id != target_publisher_id {
            return Err(PageError::forbidden(
                "This ORCID link attempt does not belong to the active session.",
            ));
        }
        let outcome = repo::link_orcid_to_publisher(
            &state.pool,
            target_publisher_id,
            &handle,
            display_name.as_deref(),
        )
        .await?;
        let redirect_target = match outcome {
            | LinkOutcome::Conflict => "/account?notice=link_conflict",
            | LinkOutcome::Linked => {
                repo::append_log(
                    &state.pool,
                    "publisher",
                    &format!("{} linked an ORCID iD", active_publisher.handle),
                    serde_json::json!({
                        "publisher": active_publisher.handle,
                        "orcid_id": handle,
                    }),
                )
                .await?;
                "/account?notice=linked_orcid"
            },
        };
        let mut response = Redirect::to(redirect_target).into_response();
        super::set_state_cookie(&mut response, &state, Provider::Orcid, None);
        return Ok(response);
    }
    let publisher = repo::upsert_orcid_publisher(&state.pool, &handle, display_name.as_deref())
        .await?
        .ok_or_else(|| PageError::forbidden("This Aevia namespace is already reserved."))?;
    let mut response = crate::state::sign_in(
        &state,
        publisher.id,
        &next,
        headers
            .get(axum::http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok()),
    )
    .await?;
    super::set_state_cookie(&mut response, &state, Provider::Orcid, None);
    Ok(response)
}

/// Reads the name from the public record, ignoring any failure: a missing name
/// is a cosmetic loss, not a reason to refuse the sign-in.
#[allow(
    clippy::single_call_fn,
    reason = "ORCID identity uses a separate privacy-aware profile lookup"
)]
async fn person_name(
    state: &AppState,
    base: &str,
    orcid_id: &str,
    access_token: &str,
) -> Option<String> {
    let response = state
        .http
        .get(format!("{base}/v3.0/{orcid_id}/person"))
        .header(axum::http::header::ACCEPT, "application/json")
        .header(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {access_token}"),
        )
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let record: PersonRecord = response.json().await.ok()?;
    let name = record.name?;
    let given = name.given.and_then(|value| value.value).unwrap_or_default();
    let family = name
        .family
        .and_then(|value| value.value)
        .unwrap_or_default();
    let joined = format!("{} {}", given.trim(), family.trim());
    let joined = joined.trim();
    if joined.is_empty() {
        None
    } else {
        Some(joined.to_string())
    }
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            | b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            },
            | _ => {
                let _ = write!(out, "%{byte:02X}");
            },
        }
    }
    out
}
