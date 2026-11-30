//! Pure-Rust FIDO2 / WebAuthn registration and assertion verification.
//!
//! Supports ES256 (P-256), `EdDSA` (Ed25519), and RS256 (RSA PKCS#1 v1.5)
//! credentials without requiring OpenSSL or any C FFI.
//!
//! # Why the CBOR reader lives here
//!
//! Only two shapes are ever decoded: the `attestationObject` map and a
//! `COSE_Key` map. A general-purpose CBOR crate would add a dependency, an
//! unbounded allocation surface and a second opinion about what a valid
//! encoding is; this reader accepts exactly what CTAP2 permits and rejects
//! everything else — indefinite lengths, duplicate keys and nesting beyond
//! `MAX_CBOR_DEPTH` — while the callers refuse trailing bytes.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rsa::sha2::Sha256 as RsaSha256;
use serde::Deserialize;
use sha2::Digest as _;
use sha2::Sha256;
use subtle::ConstantTimeEq as _;

/// COSE algorithm identifier for ECDSA w/ SHA-256 (P-256).
pub const ALG_ES256: i32 = -7;
/// COSE algorithm identifier for `EdDSA` (Ed25519).
pub const ALG_EDDSA: i32 = -8;
/// COSE algorithm identifier for RSASSA-PKCS1-v1_5 w/ SHA-256.
pub const ALG_RS256: i32 = -257;

const FLAG_UP: u8 = 0x01;
const FLAG_AT: u8 = 0x40;
const MAX_CBOR_DEPTH: usize = 16;
/// Smallest RSA modulus WebAuthn allows for an RS256 credential.
const MIN_RSA_BITS: usize = 2048;
/// Largest RSA modulus `rsa` will accept; anything bigger is not a passkey.
const MAX_RSA_BITS: usize = 8192;

/// Human-readable name for a stored COSE algorithm identifier.
#[must_use]
pub const fn algorithm_name(cose_alg: i32) -> &'static str {
    match cose_alg {
        | ALG_ES256 => "ES256",
        | ALG_EDDSA => "EdDSA",
        | ALG_RS256 => "RS256",
        | _ => "Unknown",
    }
}

/// Verified registration data ready to persist.
#[derive(Debug)]
pub struct VerifiedRegistration {
    /// Raw credential ID bytes.
    pub credential_id: Vec<u8>,
    /// COSE algorithm identifier.
    pub cose_alg: i32,
    /// Raw CBOR-encoded `COSE_Key` map.
    pub public_key_cbor: Vec<u8>,
    /// Initial signature counter reported by the authenticator.
    pub sign_count: i64,
}

/// Verified assertion data returned after authenticating with a passkey.
#[derive(Debug)]
pub struct VerifiedAssertion {
    /// Updated signature counter reported by the authenticator.
    pub sign_count: i64,
}

#[derive(Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
    #[serde(default, rename = "crossOrigin")]
    cross_origin: Option<bool>,
}

/// Decodes a base64url (unpadded) string.
///
/// # Errors
///
/// Returns an error message when the input is not valid base64url.
pub fn decode_b64url(input: &str) -> Result<Vec<u8>, String> {
    URL_SAFE_NO_PAD
        .decode(input.trim_end_matches('='))
        .map_err(|_| "invalid base64url payload".to_string())
}

/// Encodes bytes as unpadded base64url.
#[must_use]
pub fn encode_b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Extracts the RP ID (hostname) from an HTTP(S) origin URL.
///
/// # Errors
///
/// Returns an error if `base_url` has no host.
pub fn rp_id_from_origin(base_url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(base_url).map_err(|_| "invalid base_url".to_string())?;
    parsed
        .host_str()
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| "base_url has no host".to_string())
}

/// Verifies a `navigator.credentials.create(...)` attestation response.
///
/// # Errors
///
/// Returns an error message when any WebAuthn or cryptographic check fails.
pub fn verify_registration(
    expected_challenge: &str,
    expected_origin: &str,
    rp_id: &str,
    raw_id_b64: &str,
    client_data_b64: &str,
    attestation_object_b64: &str,
) -> Result<VerifiedRegistration, String> {
    let raw_id = decode_b64url(raw_id_b64)?;
    if raw_id.is_empty() || raw_id.len() > 1024 {
        return Err("invalid credential id length".to_string());
    }
    let client_data_bytes = decode_b64url(client_data_b64)?;
    verify_client_data(
        &client_data_bytes,
        "webauthn.create",
        expected_challenge,
        expected_origin,
    )?;

    let attestation_bytes = decode_b64url(attestation_object_b64)?;
    let (attestation, consumed) = decode_cbor(&attestation_bytes, 0)?;
    if consumed != attestation_bytes.len() {
        return Err("attestationObject has trailing bytes".to_string());
    }
    let att_map = attestation
        .as_map()
        .ok_or_else(|| "attestationObject must be a CBOR map".to_string())?;
    let auth_data = att_map
        .iter()
        .find_map(|(k, v)| (k.as_text() == Some("authData")).then_some(v))
        .and_then(CborValue::as_bytes)
        .ok_or_else(|| "attestationObject missing authData".to_string())?;

    let (flags, sign_count, rest) = parse_auth_data_header(auth_data, rp_id)?;
    if flags & FLAG_UP == 0 {
        return Err("user presence flag not set".to_string());
    }
    if flags & FLAG_AT == 0 {
        return Err("attested credential data flag not set".to_string());
    }
    // attestedCredentialData: aaguid (16) || credIdLen (2) || credId || credentialPublicKey
    let (_, after_aaguid) = rest
        .split_at_checked(16)
        .ok_or_else(|| "authData truncated in AAGUID".to_string())?;
    let (len_bytes, after_len) = after_aaguid
        .split_at_checked(2)
        .ok_or_else(|| "authData truncated in credentialIdLength".to_string())?;
    let cred_len = usize::from(u16::from_be_bytes([
        *len_bytes.first().ok_or("missing len byte 0")?,
        *len_bytes.get(1).ok_or("missing len byte 1")?,
    ]));
    let (cred_id, cose_and_ext) = after_len
        .split_at_checked(cred_len)
        .ok_or_else(|| "authData truncated in credentialId".to_string())?;
    if cred_id != raw_id.as_slice() {
        return Err("credentialId does not match rawId".to_string());
    }

    let (cose_val, consumed) = decode_cbor(cose_and_ext, 0)?;
    let public_key_cbor = cose_and_ext
        .get(..consumed)
        .ok_or_else(|| "invalid COSE key slice".to_string())?
        .to_vec();
    let cose_alg = validate_cose_key(&cose_val)?;

    Ok(VerifiedRegistration {
        credential_id: raw_id,
        cose_alg,
        public_key_cbor,
        sign_count: i64::from(sign_count),
    })
}

/// Verifies a `navigator.credentials.get(...)` assertion response.
///
/// # Errors
///
/// Returns an error message when any WebAuthn or signature check fails.
#[allow(clippy::too_many_arguments)]
pub fn verify_assertion(
    expected_challenge: &str,
    expected_origin: &str,
    rp_id: &str,
    stored_cose_alg: i32,
    stored_public_key_cbor: &[u8],
    stored_sign_count: i64,
    client_data_b64: &str,
    authenticator_data_b64: &str,
    signature_b64: &str,
) -> Result<VerifiedAssertion, String> {
    let client_data_bytes = decode_b64url(client_data_b64)?;
    verify_client_data(
        &client_data_bytes,
        "webauthn.get",
        expected_challenge,
        expected_origin,
    )?;

    let auth_data = decode_b64url(authenticator_data_b64)?;
    let (flags, new_sign_count, _) = parse_auth_data_header(&auth_data, rp_id)?;
    if flags & FLAG_UP == 0 {
        return Err("user presence flag not set".to_string());
    }
    let new_count = i64::from(new_sign_count);
    if (stored_sign_count > 0 || new_count > 0) && new_count <= stored_sign_count {
        return Err("passkey signature counter did not advance".to_string());
    }

    let signature = decode_b64url(signature_b64)?;
    let client_data_hash = Sha256::digest(&client_data_bytes);
    let mut signed_data = Vec::with_capacity(auth_data.len().saturating_add(32));
    signed_data.extend_from_slice(&auth_data);
    signed_data.extend_from_slice(&client_data_hash);

    let (cose_val, _) = decode_cbor(stored_public_key_cbor, 0)?;
    verify_cose_signature(stored_cose_alg, &cose_val, &signed_data, &signature)?;

    Ok(VerifiedAssertion {
        sign_count: new_count,
    })
}

fn verify_client_data(
    bytes: &[u8],
    expected_type: &str,
    expected_challenge: &str,
    expected_origin: &str,
) -> Result<(), String> {
    let data: ClientData =
        serde_json::from_slice(bytes).map_err(|_| "invalid clientDataJSON".to_string())?;
    if data.kind != expected_type {
        return Err("unexpected clientDataJSON type".to_string());
    }
    if !bool::from(
        data.challenge
            .as_bytes()
            .ct_eq(expected_challenge.as_bytes()),
    ) {
        return Err("challenge mismatch".to_string());
    }
    if data.cross_origin == Some(true) {
        return Err("cross-origin WebAuthn requests are not permitted".to_string());
    }
    let normalized_expected = url::Url::parse(expected_origin).map_or_else(
        |_| expected_origin.trim_end_matches('/').to_string(),
        |url| url.origin().ascii_serialization(),
    );
    if data.origin != normalized_expected {
        return Err("origin mismatch".to_string());
    }
    Ok(())
}

fn parse_auth_data_header<'a>(
    auth_data: &'a [u8],
    rp_id: &str,
) -> Result<(u8, u32, &'a [u8]), String> {
    let (rp_hash, after_rp) = auth_data
        .split_at_checked(32)
        .ok_or_else(|| "authenticatorData too short".to_string())?;
    let expected_rp_hash = Sha256::digest(rp_id.as_bytes());
    if !bool::from(rp_hash.ct_eq(expected_rp_hash.as_slice())) {
        return Err("rpIdHash mismatch".to_string());
    }
    let (flags_slice, after_flags) = after_rp
        .split_at_checked(1)
        .ok_or_else(|| "authenticatorData missing flags".to_string())?;
    let flags = *flags_slice.first().ok_or("missing flags")?;
    let (count_slice, rest) = after_flags
        .split_at_checked(4)
        .ok_or_else(|| "authenticatorData missing signCount".to_string())?;
    let sign_count = u32::from_be_bytes([
        *count_slice.first().ok_or("missing count 0")?,
        *count_slice.get(1).ok_or("missing count 1")?,
        *count_slice.get(2).ok_or("missing count 2")?,
        *count_slice.get(3).ok_or("missing count 3")?,
    ]);
    Ok((flags, sign_count, rest))
}

#[allow(
    clippy::single_call_fn,
    reason = "isolates COSE_Key validation from attestation parsing"
)]
fn validate_cose_key(cose: &CborValue) -> Result<i32, String> {
    let map = cose
        .as_int_map()
        .ok_or_else(|| "COSE_Key must be an integer-keyed CBOR map".to_string())?;
    let kty = map
        .get(&1)
        .copied()
        .and_then(CborValue::as_i64)
        .ok_or_else(|| "COSE_Key missing kty".to_string())?;
    let alg_i64 = map
        .get(&3)
        .copied()
        .and_then(CborValue::as_i64)
        .ok_or_else(|| "COSE_Key missing alg".to_string())?;
    let alg = i32::try_from(alg_i64).map_err(|_| "COSE_Key alg out of range".to_string())?;

    match (kty, alg) {
        | (2, ALG_ES256) => {
            let _ = parse_p256_key(&map)?;
            Ok(ALG_ES256)
        },
        | (1, ALG_EDDSA) => {
            let _ = parse_ed25519_key(&map)?;
            Ok(ALG_EDDSA)
        },
        | (3, ALG_RS256) => {
            let _ = parse_rsa_key(&map)?;
            Ok(ALG_RS256)
        },
        | _ => Err(format!("unsupported passkey algorithm ({alg})")),
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "isolates COSE algorithm signature dispatch"
)]
fn verify_cose_signature(
    alg: i32,
    cose: &CborValue,
    signed_data: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    let map = cose
        .as_int_map()
        .ok_or_else(|| "stored COSE_Key is not a map".to_string())?;
    match alg {
        | ALG_ES256 => {
            let key = parse_p256_key(&map)?;
            let sig = p256::ecdsa::Signature::from_der(signature)
                .map_err(|_| "invalid ES256 signature encoding".to_string())?;
            p256::ecdsa::signature::Verifier::verify(&key, signed_data, &sig)
                .map_err(|_| "ES256 signature verification failed".to_string())
        },
        | ALG_EDDSA => {
            let key = parse_ed25519_key(&map)?;
            let sig = ed25519_dalek::Signature::from_slice(signature)
                .map_err(|_| "invalid Ed25519 signature length".to_string())?;
            ed25519_dalek::Verifier::verify(&key, signed_data, &sig)
                .map_err(|_| "Ed25519 signature verification failed".to_string())
        },
        | ALG_RS256 => {
            let key = parse_rsa_key(&map)?;
            key.pkcs1v15_verify::<RsaSha256>(signed_data, signature)
                .map_err(|_| "RS256 signature verification failed".to_string())
        },
        | _ => Err("unsupported stored COSE algorithm".to_string()),
    }
}

fn parse_p256_key(map: &BTreeMap<i64, &CborValue>) -> Result<p256::ecdsa::VerifyingKey, String> {
    let crv = map
        .get(&-1)
        .copied()
        .and_then(CborValue::as_i64)
        .ok_or_else(|| "P-256 key missing crv".to_string())?;
    if crv != 1 {
        return Err("unsupported EC curve".to_string());
    }
    let x = map
        .get(&-2)
        .copied()
        .and_then(CborValue::as_bytes)
        .ok_or_else(|| "P-256 key missing x".to_string())?;
    let y = map
        .get(&-3)
        .copied()
        .and_then(CborValue::as_bytes)
        .ok_or_else(|| "P-256 key missing y".to_string())?;
    if x.len() != 32 || y.len() != 32 {
        return Err("P-256 coordinates must be 32 bytes".to_string());
    }
    let mut uncompressed = [0u8; 65];
    uncompressed[0] = 0x04;
    if let Some(dst_x) = uncompressed.get_mut(1..33) {
        dst_x.copy_from_slice(x);
    }
    if let Some(dst_y) = uncompressed.get_mut(33..65) {
        dst_y.copy_from_slice(y);
    }
    p256::ecdsa::VerifyingKey::from_sec1_bytes(&uncompressed)
        .map_err(|_| "invalid P-256 public key".to_string())
}

fn parse_ed25519_key(
    map: &BTreeMap<i64, &CborValue>
) -> Result<ed25519_dalek::VerifyingKey, String> {
    let crv = map
        .get(&-1)
        .copied()
        .and_then(CborValue::as_i64)
        .ok_or_else(|| "Ed25519 key missing crv".to_string())?;
    if crv != 6 {
        return Err("unsupported OKP curve".to_string());
    }
    let x = map
        .get(&-2)
        .copied()
        .and_then(CborValue::as_bytes)
        .ok_or_else(|| "Ed25519 key missing x".to_string())?;
    let bytes: [u8; 32] = x
        .try_into()
        .map_err(|_| "Ed25519 public key must be 32 bytes".to_string())?;
    ed25519_dalek::VerifyingKey::from_bytes(&bytes)
        .map_err(|_| "invalid Ed25519 public key".to_string())
}

fn parse_rsa_key(map: &BTreeMap<i64, &CborValue>) -> Result<rsa::PublicKey, String> {
    let n_bytes = map
        .get(&-1)
        .copied()
        .and_then(CborValue::as_bytes)
        .ok_or_else(|| "RSA key missing n".to_string())?;
    let e_bytes = map
        .get(&-2)
        .copied()
        .and_then(CborValue::as_bytes)
        .ok_or_else(|| "RSA key missing e".to_string())?;
    let n = rsa::BoxedUint::from_be_slice_vartime(n_bytes);
    let e = rsa::BoxedUint::from_be_slice_vartime(e_bytes);
    // The size limit is the WebAuthn requirement: RS256 passkeys must be at
    // least 2048 bits, and `rsa` refuses anything outside the range itself.
    rsa::PublicKey::new_with_size_limits(n, e, MIN_RSA_BITS..=MAX_RSA_BITS)
        .map_err(|_| "invalid RSA public key".to_string())
}

// --------------------------------------------------------------- minimal CBOR

#[derive(Debug, PartialEq, Eq)]
enum CborValue {
    Unsigned(u64),
    Negative(i64),
    Bytes(Vec<u8>),
    Text(String),
    Array,
    Map(Vec<(Self, Self)>),
    Simple,
}

impl CborValue {
    fn as_i64(&self) -> Option<i64> {
        match self {
            | Self::Unsigned(v) => i64::try_from(*v).ok(),
            | Self::Negative(v) => Some(*v),
            | _ => None,
        }
    }

    const fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            | Self::Bytes(b) => Some(b.as_slice()),
            | _ => None,
        }
    }

    const fn as_text(&self) -> Option<&str> {
        match self {
            | Self::Text(s) => Some(s.as_str()),
            | _ => None,
        }
    }

    const fn as_map(&self) -> Option<&[(Self, Self)]> {
        match self {
            | Self::Map(entries) => Some(entries.as_slice()),
            | _ => None,
        }
    }

    fn as_int_map(&self) -> Option<BTreeMap<i64, &Self>> {
        let entries = self.as_map()?;
        let mut out = BTreeMap::new();
        for (k, v) in entries {
            if let Some(key) = k.as_i64() {
                out.insert(key, v);
            }
        }
        Some(out)
    }
}

fn decode_cbor(
    input: &[u8],
    depth: usize,
) -> Result<(CborValue, usize), String> {
    if depth > MAX_CBOR_DEPTH {
        return Err("CBOR nesting limit exceeded".to_string());
    }
    let first = *input
        .first()
        .ok_or_else(|| "unexpected end of CBOR".to_string())?;
    let major = first >> 5;
    let info = first & 0x1f;
    let (arg, header_len) = read_cbor_arg(input, info)?;
    let mut offset = header_len;
    let tail = input
        .get(offset..)
        .ok_or_else(|| "CBOR offset out of bounds".to_string())?;

    match major {
        | 0 => Ok((CborValue::Unsigned(arg), offset)),
        | 1 => {
            let val = i64::try_from(arg)
                .ok()
                .and_then(|v| (-1_i64).checked_sub(v))
                .ok_or_else(|| "CBOR negative integer overflow".to_string())?;
            Ok((CborValue::Negative(val), offset))
        },
        | 2 => {
            let len = usize::try_from(arg).map_err(|_| "CBOR bytes too large".to_string())?;
            let (slice, _) = tail
                .split_at_checked(len)
                .ok_or_else(|| "CBOR bytes truncated".to_string())?;
            offset = offset
                .checked_add(len)
                .ok_or_else(|| "CBOR offset overflow".to_string())?;
            Ok((CborValue::Bytes(slice.to_vec()), offset))
        },
        | 3 => {
            let len = usize::try_from(arg).map_err(|_| "CBOR text too large".to_string())?;
            let (slice, _) = tail
                .split_at_checked(len)
                .ok_or_else(|| "CBOR text truncated".to_string())?;
            let text = std::str::from_utf8(slice)
                .map_err(|_| "CBOR text is not UTF-8".to_string())?
                .to_string();
            offset = offset
                .checked_add(len)
                .ok_or_else(|| "CBOR offset overflow".to_string())?;
            Ok((CborValue::Text(text), offset))
        },
        | 4 => {
            let count = usize::try_from(arg).map_err(|_| "CBOR array too large".to_string())?;
            for _ in 0..count {
                let slice = input
                    .get(offset..)
                    .ok_or_else(|| "CBOR array truncated".to_string())?;
                let (_, used) = decode_cbor(slice, depth.saturating_add(1))?;
                offset = offset
                    .checked_add(used)
                    .ok_or_else(|| "CBOR offset overflow".to_string())?;
            }
            Ok((CborValue::Array, offset))
        },
        | 5 => {
            let count = usize::try_from(arg).map_err(|_| "CBOR map too large".to_string())?;
            let mut entries: Vec<(CborValue, CborValue)> = Vec::with_capacity(count.min(64));
            for _ in 0..count {
                let slice_k = input
                    .get(offset..)
                    .ok_or_else(|| "CBOR map key truncated".to_string())?;
                let (k, used_k) = decode_cbor(slice_k, depth.saturating_add(1))?;
                offset = offset
                    .checked_add(used_k)
                    .ok_or_else(|| "CBOR offset overflow".to_string())?;
                let slice_v = input
                    .get(offset..)
                    .ok_or_else(|| "CBOR map value truncated".to_string())?;
                let (v, used_v) = decode_cbor(slice_v, depth.saturating_add(1))?;
                offset = offset
                    .checked_add(used_v)
                    .ok_or_else(|| "CBOR offset overflow".to_string())?;
                // A repeated key lets the sender show one value to a validator
                // and another to whatever consumes the map afterwards. The
                // whole point of parsing here is that only one reading exists.
                if entries.iter().any(|(existing, _)| existing == &k) {
                    return Err("duplicate CBOR map key".to_string());
                }
                entries.push((k, v));
            }
            Ok((CborValue::Map(entries), offset))
        },
        | 6 => {
            // Semantic tag: unwrap inner value.
            let slice = input
                .get(offset..)
                .ok_or_else(|| "CBOR tag truncated".to_string())?;
            let (inner, used) = decode_cbor(slice, depth.saturating_add(1))?;
            offset = offset
                .checked_add(used)
                .ok_or_else(|| "CBOR offset overflow".to_string())?;
            Ok((inner, offset))
        },
        | 7 => Ok((CborValue::Simple, offset)),
        | _ => Err("invalid CBOR major type".to_string()),
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "isolates CBOR additional-information integer decoding"
)]
fn read_cbor_arg(
    input: &[u8],
    info: u8,
) -> Result<(u64, usize), String> {
    match info {
        | 0..=23 => Ok((u64::from(info), 1)),
        | 24 => {
            let b = *input
                .get(1)
                .ok_or_else(|| "truncated 1-byte CBOR arg".to_string())?;
            Ok((u64::from(b), 2))
        },
        | 25 => {
            let s = input
                .get(1..3)
                .ok_or_else(|| "truncated 2-byte CBOR arg".to_string())?;
            Ok((
                u64::from(u16::from_be_bytes([
                    *s.first().ok_or("missing")?,
                    *s.get(1).ok_or("missing")?,
                ])),
                3,
            ))
        },
        | 26 => {
            let s = input
                .get(1..5)
                .ok_or_else(|| "truncated 4-byte CBOR arg".to_string())?;
            Ok((
                u64::from(u32::from_be_bytes([
                    *s.first().ok_or("missing")?,
                    *s.get(1).ok_or("missing")?,
                    *s.get(2).ok_or("missing")?,
                    *s.get(3).ok_or("missing")?,
                ])),
                5,
            ))
        },
        | 27 => {
            let s = input
                .get(1..9)
                .ok_or_else(|| "truncated 8-byte CBOR arg".to_string())?;
            let arr: [u8; 8] = s.try_into().map_err(|_| "invalid 8-byte arg".to_string())?;
            Ok((u64::from_be_bytes(arr), 9))
        },
        | _ => Err("indefinite-length CBOR is not supported".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer as _;
    use p256::ecdsa::SigningKey;

    fn cbor_uint(v: u64) -> Vec<u8> {
        if v < 24 {
            vec![v as u8]
        } else if v <= u64::from(u8::MAX) {
            vec![24, v as u8]
        } else if v <= u64::from(u16::MAX) {
            let mut out = vec![25];
            out.extend_from_slice(&(v as u16).to_be_bytes());
            out
        } else {
            let mut out = vec![26];
            out.extend_from_slice(&(v as u32).to_be_bytes());
            out
        }
    }

    fn cbor_nint(v: i64) -> Vec<u8> {
        let mag = (-1 - v) as u64;
        let mut out = cbor_uint(mag);
        out[0] |= 0x20;
        out
    }

    fn cbor_bytes(b: &[u8]) -> Vec<u8> {
        let mut out = cbor_uint(b.len() as u64);
        out[0] |= 0x40;
        out.extend_from_slice(b);
        out
    }

    fn cbor_text(s: &str) -> Vec<u8> {
        let mut out = cbor_uint(s.len() as u64);
        out[0] |= 0x60;
        out.extend_from_slice(s.as_bytes());
        out
    }

    fn build_es256_cose(key: &SigningKey) -> Vec<u8> {
        let point = key.verifying_key().to_sec1_point(false);
        let x = point.x().unwrap();
        let y = point.y().unwrap();
        let mut out = vec![0xA5]; // map(5)
        out.extend(cbor_uint(1));
        out.extend(cbor_uint(2)); // kty: EC2
        out.extend(cbor_uint(3));
        out.extend(cbor_nint(-7)); // alg: ES256
        out.extend(cbor_nint(-1));
        out.extend(cbor_uint(1)); // crv: P-256
        out.extend(cbor_nint(-2));
        out.extend(cbor_bytes(x.as_slice()));
        out.extend(cbor_nint(-3));
        out.extend(cbor_bytes(y.as_slice()));
        out
    }

    fn build_eddsa_cose(key: &ed25519_dalek::SigningKey) -> Vec<u8> {
        let pub_bytes = key.verifying_key().to_bytes();
        let mut out = vec![0xA4]; // map(4)
        out.extend(cbor_uint(1));
        out.extend(cbor_uint(1)); // kty: OKP
        out.extend(cbor_uint(3));
        out.extend(cbor_nint(-8)); // alg: EdDSA
        out.extend(cbor_nint(-1));
        out.extend(cbor_uint(6)); // crv: Ed25519
        out.extend(cbor_nint(-2));
        out.extend(cbor_bytes(&pub_bytes));
        out
    }

    fn build_attestation(
        rp_id: &str,
        cred_id: &[u8],
        cose_key: &[u8],
        sign_count: u32,
    ) -> String {
        let mut auth_data = Vec::new();
        auth_data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        auth_data.push(FLAG_UP | FLAG_AT);
        auth_data.extend_from_slice(&sign_count.to_be_bytes());
        auth_data.extend_from_slice(&[0u8; 16]); // aaguid
        auth_data.extend_from_slice(&(cred_id.len() as u16).to_be_bytes());
        auth_data.extend_from_slice(cred_id);
        auth_data.extend_from_slice(cose_key);

        let mut att = vec![0xA1]; // map(1)
        att.extend(cbor_text("authData"));
        att.extend(cbor_bytes(&auth_data));
        encode_b64url(&att)
    }

    /// An `attestationObject` carrying only `authData`, with no COSE key.
    fn attestation_of(auth_data: &[u8]) -> Vec<u8> {
        let mut att = vec![0xA1]; // map(1)
        att.extend(cbor_text("authData"));
        att.extend(cbor_bytes(auth_data));
        att
    }

    #[test]
    fn a_repeated_map_key_is_refused() {
        // Two readings of the same map is how a signature ends up covering
        // something other than what was validated.
        let mut att = vec![0xA2]; // map(2)
        att.extend(cbor_text("authData"));
        att.extend(cbor_bytes(b"first"));
        att.extend(cbor_text("authData"));
        att.extend(cbor_bytes(b"second"));
        let error = decode_cbor(&att, 0).expect_err("duplicate key refused");
        assert!(error.contains("duplicate"), "{error}");
    }

    #[test]
    fn nesting_beyond_the_limit_is_refused() {
        let mut nested = vec![0x81; MAX_CBOR_DEPTH.saturating_add(2)]; // array(1)
        nested.push(0x00);
        let error = decode_cbor(&nested, 0).expect_err("depth refused");
        assert!(error.contains("nesting"), "{error}");
    }

    #[test]
    fn a_truncated_map_is_refused() {
        let mut att = attestation_of(b"auth-data-bytes");
        att.pop();
        assert!(decode_cbor(&att, 0).is_err());
    }

    #[test]
    fn an_attestation_object_must_consume_its_whole_payload() {
        let origin = "https://aevia.apich.org";
        let rp_id = rp_id_from_origin(origin).unwrap();
        let client_data = serde_json::json!({
            "type": "webauthn.create",
            "challenge": "challenge",
            "origin": origin
        })
        .to_string();
        let mut raw = attestation_of(&[0u8; 37]);
        raw.push(0x00);
        let error = verify_registration(
            "challenge",
            origin,
            &rp_id,
            &encode_b64url(b"cred"),
            &encode_b64url(client_data.as_bytes()),
            &encode_b64url(&raw),
        )
        .expect_err("trailing bytes refused");
        assert!(error.contains("trailing"), "{error}");
    }

    #[test]
    fn an_rsa_passkey_below_2048_bits_is_refused() {
        let modulus = CborValue::Bytes(vec![0xFFu8; 128]);
        let exponent = CborValue::Bytes(vec![0x01, 0x00, 0x01]);
        let mut map = BTreeMap::new();
        map.insert(-1, &modulus);
        map.insert(-2, &exponent);
        assert!(parse_rsa_key(&map).is_err());
    }

    #[test]
    fn an_attestation_object_that_is_not_a_map_is_refused() {
        let origin = "https://aevia.apich.org";
        let rp_id = rp_id_from_origin(origin).unwrap();
        let client_data = serde_json::json!({
            "type": "webauthn.create",
            "challenge": "challenge",
            "origin": origin
        })
        .to_string();
        let error = verify_registration(
            "challenge",
            origin,
            &rp_id,
            &encode_b64url(b"cred"),
            &encode_b64url(client_data.as_bytes()),
            &encode_b64url(&[0x01]),
        )
        .expect_err("a bare integer is not an attestation object");
        assert!(error.contains("CBOR map"), "{error}");
    }

    #[test]
    fn es256_registration_and_assertion_roundtrip() {
        let signing = SigningKey::from_slice(&[7u8; 32]).unwrap();
        let cose = build_es256_cose(&signing);
        let cred_id = b"cred-es256-123";
        let challenge = "test-challenge-xyz";
        let origin = "https://aevia.apich.org";
        let rp_id = rp_id_from_origin(origin).unwrap();

        let reg_client = serde_json::json!({
            "type": "webauthn.create",
            "challenge": challenge,
            "origin": origin
        })
        .to_string();
        let att_b64 = build_attestation(&rp_id, cred_id, &cose, 1);
        let reg = verify_registration(
            challenge,
            origin,
            &rp_id,
            &encode_b64url(cred_id),
            &encode_b64url(reg_client.as_bytes()),
            &att_b64,
        )
        .unwrap();
        assert_eq!(reg.cose_alg, ALG_ES256);
        assert_eq!(reg.sign_count, 1);

        let auth_client = serde_json::json!({
            "type": "webauthn.get",
            "challenge": "login-chal",
            "origin": origin
        })
        .to_string();
        let mut auth_data = Vec::new();
        auth_data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        auth_data.push(FLAG_UP);
        auth_data.extend_from_slice(&2u32.to_be_bytes());

        let mut signed = auth_data.clone();
        signed.extend_from_slice(&Sha256::digest(auth_client.as_bytes()));
        let sig: p256::ecdsa::Signature = signing.sign(&signed);
        let sig_der = sig.to_der();

        let assertion = verify_assertion(
            "login-chal",
            origin,
            &rp_id,
            reg.cose_alg,
            &reg.public_key_cbor,
            reg.sign_count,
            &encode_b64url(auth_client.as_bytes()),
            &encode_b64url(&auth_data),
            &encode_b64url(sig_der.as_bytes()),
        )
        .unwrap();
        assert_eq!(assertion.sign_count, 2);

        // Replaying with non-advancing sign_count fails.
        assert!(
            verify_assertion(
                "login-chal",
                origin,
                &rp_id,
                reg.cose_alg,
                &reg.public_key_cbor,
                2,
                &encode_b64url(auth_client.as_bytes()),
                &encode_b64url(&auth_data),
                &encode_b64url(sig_der.as_bytes()),
            )
            .is_err()
        );
    }

    #[test]
    fn ed25519_registration_and_assertion_roundtrip() {
        let signing = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
        let cose = build_eddsa_cose(&signing);
        let cred_id = b"cred-ed25519-456";
        let challenge = "ed-chal";
        let origin = "http://127.0.0.1:8080";
        let rp_id = rp_id_from_origin(origin).unwrap();
        assert_eq!(rp_id, "127.0.0.1");

        let reg_client = serde_json::json!({
            "type": "webauthn.create",
            "challenge": challenge,
            "origin": origin
        })
        .to_string();
        let att_b64 = build_attestation(&rp_id, cred_id, &cose, 0);
        let reg = verify_registration(
            challenge,
            origin,
            &rp_id,
            &encode_b64url(cred_id),
            &encode_b64url(reg_client.as_bytes()),
            &att_b64,
        )
        .unwrap();
        assert_eq!(reg.cose_alg, ALG_EDDSA);

        let auth_client = serde_json::json!({
            "type": "webauthn.get",
            "challenge": "ed-login",
            "origin": origin
        })
        .to_string();
        let mut auth_data = Vec::new();
        auth_data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        auth_data.push(FLAG_UP);
        auth_data.extend_from_slice(&0u32.to_be_bytes());
        let mut signed = auth_data.clone();
        signed.extend_from_slice(&Sha256::digest(auth_client.as_bytes()));
        let sig = signing.sign(&signed);

        let assertion = verify_assertion(
            "ed-login",
            origin,
            &rp_id,
            reg.cose_alg,
            &reg.public_key_cbor,
            0,
            &encode_b64url(auth_client.as_bytes()),
            &encode_b64url(&auth_data),
            &encode_b64url(&sig.to_bytes()),
        )
        .unwrap();
        assert_eq!(assertion.sign_count, 0);

        // Wrong origin is rejected.
        assert!(
            verify_assertion(
                "ed-login",
                "https://evil.example",
                &rp_id,
                reg.cose_alg,
                &reg.public_key_cbor,
                0,
                &encode_b64url(auth_client.as_bytes()),
                &encode_b64url(&auth_data),
                &encode_b64url(&sig.to_bytes()),
            )
            .is_err()
        );

        // Trailing slash on expected_origin is normalized.
        let origin_with_slash = format!("{origin}/");
        let normalized = verify_assertion(
            "ed-login",
            &origin_with_slash,
            &rp_id,
            reg.cose_alg,
            &reg.public_key_cbor,
            0,
            &encode_b64url(auth_client.as_bytes()),
            &encode_b64url(&auth_data),
            &encode_b64url(&sig.to_bytes()),
        );
        assert!(normalized.is_ok());

        // crossOrigin: true is rejected.
        let cross_origin_client = serde_json::json!({
            "type": "webauthn.get",
            "challenge": "ed-login",
            "origin": origin,
            "crossOrigin": true
        })
        .to_string();
        assert!(
            verify_assertion(
                "ed-login",
                origin,
                &rp_id,
                reg.cose_alg,
                &reg.public_key_cbor,
                0,
                &encode_b64url(cross_origin_client.as_bytes()),
                &encode_b64url(&auth_data),
                &encode_b64url(&sig.to_bytes()),
            )
            .is_err()
        );
    }
}
