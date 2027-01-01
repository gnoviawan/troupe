//! End-to-end encrypted relay channel (`RouteKind::Relay`) and DPoP proof
//! signer for the Rune client (`#2386`).
//!
//! Uses only `ring` (`ECDH_P256`, `ECDSA_P256_SHA256_FIXED`, `HKDF_SHA256`,
//! `AES_256_GCM`) already present in `apps/rune/crates/client/Cargo.toml`, and
//! matches `src-tauri/src/remote/e2ee.rs` and
//! `src/renderer/lib/troupe-connect/e2ee-ws.ts` byte-for-byte.

use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey as AgreementPublicKey, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::SystemRandom;
use ring::signature::{
    ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair,
    UnparsedPublicKey as VerifyPublicKey,
};
use serde::{Deserialize, Serialize};

use crate::device::{DeviceAuthError, DeviceKeyRecord};

pub const E2EE_VERSION: u32 = 1;
pub(crate) const DIR_CLIENT_TO_HOST: u8 = 1;
pub(crate) const DIR_HOST_TO_CLIENT: u8 = 2;

/// DER SubjectPublicKeyInfo prefix for an uncompressed P-256 public key (26 + 65 = 91 bytes).
const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
    0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct E2eeHelloFrame {
    #[serde(rename = "type")]
    pub kind: String,
    pub version: u32,
    pub host_id: String,
    pub channel_id: String,
    pub host_public_spki: String,
    pub ephemeral_spki: String,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct E2eeClientFrame {
    #[serde(rename = "type")]
    pub kind: String,
    pub ephemeral_spki: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct E2eeEncryptedFrame {
    #[serde(rename = "type")]
    pub kind: String,
    pub seq: u64,
    pub ct: String,
}

pub(crate) struct Aes256KeyLen;
impl KeyType for Aes256KeyLen {
    fn len(&self) -> usize {
        32
    }
}

#[must_use]
pub fn e2ee_hello_transcript(host_id: &str, channel_id: &str, ephemeral_spki: &str) -> String {
    format!("troupe-e2ee-v1\n{host_id}\n{channel_id}\n{ephemeral_spki}")
}

pub(crate) fn encode_p256_spki(raw_point: &[u8]) -> String {
    let mut der = Vec::with_capacity(P256_SPKI_PREFIX.len() + raw_point.len());
    der.extend_from_slice(&P256_SPKI_PREFIX);
    der.extend_from_slice(raw_point);
    B64.encode(der)
}

pub(crate) fn decode_p256_spki_raw(spki_b64: &str) -> Result<Vec<u8>, String> {
    let der = B64
        .decode(spki_b64)
        .map_err(|_| "invalid base64url SPKI".to_owned())?;
    if der.len() != 91 || !der.starts_with(&P256_SPKI_PREFIX) {
        return Err("expected 91-byte P-256 SubjectPublicKeyInfo".to_owned());
    }
    Ok(der[26..].to_vec())
}

pub(crate) fn make_nonce(direction: u8, seq: u64) -> Nonce {
    let mut nonce = [0u8; 12];
    nonce[0] = direction;
    nonce[4..12].copy_from_slice(&seq.to_be_bytes());
    Nonce::assume_unique_for_key(nonce)
}

pub struct ClientE2eeSession {
    send_key: LessSafeKey,
    recv_key: LessSafeKey,
    send_seq: u64,
    recv_seq: u64,
}

impl ClientE2eeSession {
    pub fn seal_text(&mut self, plaintext: &str) -> Result<String, String> {
        let seq = self.send_seq;
        self.send_seq = self
            .send_seq
            .checked_add(1)
            .ok_or_else(|| "E2EE sequence exhausted".to_owned())?;
        let mut in_out = plaintext.as_bytes().to_vec();
        self.send_key
            .seal_in_place_append_tag(make_nonce(DIR_CLIENT_TO_HOST, seq), Aad::empty(), &mut in_out)
            .map_err(|_| "AES-256-GCM encryption failed".to_owned())?;
        let frame = E2eeEncryptedFrame {
            kind: "e2ee_msg".to_owned(),
            seq,
            ct: B64.encode(in_out),
        };
        serde_json::to_string(&frame).map_err(|e| e.to_string())
    }

    pub fn open_text(&mut self, frame_json: &str) -> Result<String, String> {
        let frame: E2eeEncryptedFrame =
            serde_json::from_str(frame_json).map_err(|_| "invalid E2EE message JSON".to_owned())?;
        if frame.kind != "e2ee_msg" {
            return Err("unexpected E2EE frame type".to_owned());
        }
        if frame.seq != self.recv_seq {
            return Err(format!(
                "out-of-order or replayed E2EE frame (expected {}, got {})",
                self.recv_seq, frame.seq
            ));
        }
        let mut buf = B64
            .decode(&frame.ct)
            .map_err(|_| "invalid base64url ciphertext".to_owned())?;
        let pt = self
            .recv_key
            .open_in_place(make_nonce(DIR_HOST_TO_CLIENT, frame.seq), Aad::empty(), &mut buf)
            .map_err(|_| "E2EE authentication tag verification failed".to_owned())?;
        self.recv_seq += 1;
        String::from_utf8(pt.to_vec()).map_err(|_| "decrypted frame is not valid UTF-8".to_owned())
    }
}

#[derive(Clone)]
pub struct E2eeSessionHandle(Arc<Mutex<ClientE2eeSession>>);

impl E2eeSessionHandle {
    #[must_use]
    pub fn new(session: ClientE2eeSession) -> Self {
        Self(Arc::new(Mutex::new(session)))
    }

    pub fn seal_text(&self, plaintext: &str) -> Result<String, String> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .seal_text(plaintext)
    }

    pub fn open_text(&self, frame_json: &str) -> Result<String, String> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .open_text(frame_json)
    }
}

impl std::fmt::Debug for E2eeSessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("E2eeSessionHandle(..)")
    }
}

impl PartialEq for E2eeSessionHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Verifies the host's signed `e2ee_hello` against `pinned_host_public_spki`
/// and returns `(ClientE2eeSession, E2eeClientFrame)`.
pub fn accept_e2ee_hello(
    hello: &E2eeHelloFrame,
    pinned_host_public_spki: &str,
) -> Result<(ClientE2eeSession, E2eeClientFrame), String> {
    if hello.kind != "e2ee_hello" || hello.version != E2EE_VERSION {
        return Err("unsupported E2EE hello frame".to_owned());
    }
    if !pinned_host_public_spki.is_empty() && hello.host_public_spki != pinned_host_public_spki {
        return Err("relay host public key mismatch".to_owned());
    }
    let verify_spki = if pinned_host_public_spki.is_empty() {
        &hello.host_public_spki
    } else {
        pinned_host_public_spki
    };
    let host_raw = decode_p256_spki_raw(verify_spki)?;
    let sig_bytes = B64
        .decode(&hello.signature)
        .map_err(|_| "invalid base64url hello signature".to_owned())?;
    if sig_bytes.len() != 64 {
        return Err("invalid E2EE hello signature length".to_owned());
    }
    let transcript = e2ee_hello_transcript(&hello.host_id, &hello.channel_id, &hello.ephemeral_spki);
    VerifyPublicKey::new(&ECDSA_P256_SHA256_FIXED, &host_raw)
        .verify(transcript.as_bytes(), &sig_bytes)
        .map_err(|_| "relay host E2EE signature verification failed".to_owned())?;

    let peer_eph_raw = decode_p256_spki_raw(&hello.ephemeral_spki)?;
    let rng = SystemRandom::new();
    let client_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng)
        .map_err(|_| "failed to generate client ephemeral P-256 key".to_owned())?;
    let client_pub = client_priv
        .compute_public_key()
        .map_err(|_| "failed to compute client ephemeral P-256 public key".to_owned())?;
    let client_spki = encode_p256_spki(client_pub.as_ref());

    let peer_pub = AgreementPublicKey::new(&ECDH_P256, &peer_eph_raw);
    let shared_secret = agree_ephemeral(client_priv, &peer_pub, |secret| secret.to_vec())
        .map_err(|_| "P-256 ECDH key agreement failed".to_owned())?;

    let frame = E2eeClientFrame { kind: "e2ee_client".to_owned(), ephemeral_spki: client_spki };
    Ok((session_from(&shared_secret, &hello.channel_id)?, frame))
}

/// The client's end of a channel, from the secret both ends agreed on.
fn session_from(shared_secret: &[u8], channel_id: &str) -> Result<ClientE2eeSession, String> {
    let prk = Salt::new(HKDF_SHA256, channel_id.as_bytes()).extract(shared_secret);
    let mut c2h_bytes = [0u8; 32];
    prk.expand(&[b"troupe-e2ee-c2h-v1"], Aes256KeyLen)
        .and_then(|okm| okm.fill(&mut c2h_bytes))
        .map_err(|_| "HKDF c2h expand failed".to_owned())?;
    let mut h2c_bytes = [0u8; 32];
    prk.expand(&[b"troupe-e2ee-h2c-v1"], Aes256KeyLen)
        .and_then(|okm| okm.fill(&mut h2c_bytes))
        .map_err(|_| "HKDF h2c expand failed".to_owned())?;

    let send_key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &c2h_bytes).map_err(|_| "AES-GCM key init failed".to_owned())?,
    );
    let recv_key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &h2c_bytes).map_err(|_| "AES-GCM key init failed".to_owned())?,
    );

    Ok(ClientE2eeSession { send_key, recv_key, send_seq: 0, recv_seq: 0 })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectDpopClaims<'a> {
    jti: &'a str,
    htm: String,
    htu: &'a str,
    iat: u64,
    public_spki: &'a str,
}

fn normalize_dpop_htu(url_or_path: &str) -> &str {
    let after_scheme = url_or_path
        .strip_prefix("https://")
        .or_else(|| url_or_path.strip_prefix("http://"));
    if let Some(rest) = after_scheme {
        let path_start = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let tail = &rest[path_start..];
        if tail.starts_with('/') {
            let end = tail.find(['?', '#']).unwrap_or(tail.len());
            return if end == 0 { "/" } else { &tail[..end] };
        }
        return "/";
    }
    if let Some(end) = url_or_path.find(['?', '#']) {
        let path = &url_or_path[..end];
        if !path.is_empty() {
            return path;
        }
    }
    url_or_path
}

fn encode_dpop_claims_and_transcript(
    record: &DeviceKeyRecord,
    method: &str,
    url_or_path: &str,
    timestamp_ms: u64,
    nonce: &str,
) -> Result<(String, String), DeviceAuthError> {
    let htu = normalize_dpop_htu(url_or_path);
    let claims = ConnectDpopClaims {
        jti: nonce,
        htm: method.to_ascii_uppercase(),
        htu,
        iat: timestamp_ms,
        public_spki: &record.public_spki,
    };
    let claims_bytes =
        serde_json::to_vec(&claims).map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let encoded_claims = B64.encode(claims_bytes);
    let transcript = format!("troupe-connect-dpop-v1\n{encoded_claims}");
    Ok((encoded_claims, transcript))
}

/// Signs the `X-Troupe-Dpop` proof (`{encoded_claims}.{sig}`) for `POST /v1/grants`
/// using the device's P-256 keypair (`troupe-connect-dpop-v1\n{encoded_claims}`).
pub fn sign_connect_dpop_header(
    record: &DeviceKeyRecord,
    method: &str,
    url_or_path: &str,
    timestamp_ms: u64,
    nonce: &str,
) -> Result<String, DeviceAuthError> {
    if record.private_pkcs8 == crate::device::WEBCRYPTO_PRIVATE_KEY {
        return Err(DeviceAuthError::CryptoUnavailable);
    }
    let pkcs8 = B64
        .decode(&record.private_pkcs8)
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let rng = SystemRandom::new();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, &rng)
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let (encoded_claims, transcript) =
        encode_dpop_claims_and_transcript(record, method, url_or_path, timestamp_ms, nonce)?;
    let sig = pair
        .sign(&rng, transcript.as_bytes())
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    if sig.as_ref().len() != 64 {
        return Err(DeviceAuthError::CryptoUnavailable);
    }
    Ok(format!("{encoded_claims}.{}", B64.encode(sig.as_ref())))
}

/// Browser-aware DPoP proof signer supporting non-extractable WebCrypto keys.
#[cfg(target_arch = "wasm32")]
pub async fn sign_connect_dpop_header_browser(
    record: &DeviceKeyRecord,
    method: &str,
    url_or_path: &str,
    timestamp_ms: u64,
    nonce: &str,
) -> Result<String, DeviceAuthError> {
    if record.private_pkcs8 != crate::device::WEBCRYPTO_PRIVATE_KEY {
        return sign_connect_dpop_header(record, method, url_or_path, timestamp_ms, nonce);
    }
    let (encoded_claims, transcript) =
        encode_dpop_claims_and_transcript(record, method, url_or_path, timestamp_ms, nonce)?;
    let promise = crate::browser_device::sign(&record.public_spki, &transcript)
        .ok_or(DeviceAuthError::CryptoUnavailable)?;
    let sig = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .ok()
        .and_then(|value| value.as_string())
        .ok_or(DeviceAuthError::CryptoUnavailable)?;
    let raw = B64
        .decode(&sig)
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    if raw.len() != 64 {
        return Err(DeviceAuthError::CryptoUnavailable);
    }
    Ok(format!("{encoded_claims}.{sig}"))
}

#[cfg(test)]
#[path = "e2ee_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "e2ee_props_tests.rs"]
mod props_tests;
