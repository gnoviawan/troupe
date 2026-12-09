//! End-to-end encrypted relay channel (#2386): ephemeral P-256 ECDH signed by
//! the host's [`HostIdentity`] P-256 ECDSA key, derived with HKDF-SHA256 into
//! directional AES-256-GCM keys with monotonic 64-bit sequence nonces.
//!
//! Matches WebCrypto (`ECDH` P-256 + `ECDSA` P-256 + `HKDF` SHA-256 + `AES-GCM`)
//! byte-for-byte so browser, phone, and Rune clients decrypt directly without
//! extra JS dependencies while the relay sees only opaque ciphertext.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM},
    agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256},
    hkdf::{KeyType, Salt, HKDF_SHA256},
    rand::SystemRandom,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde::{Deserialize, Serialize};

use crate::web::auth::{challenge::valid_spki, identity::HostIdentity};

struct Aes256KeyLen;
impl KeyType for Aes256KeyLen {
    fn len(&self) -> usize {
        32
    }
}

const SPKI_P256_PREFIX: &[u8] = &[
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
    0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

const DIR_CLIENT_TO_HOST: u8 = 1;
const DIR_HOST_TO_CLIENT: u8 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct E2eeClientFrame {
    #[serde(rename = "type")]
    pub kind: String,
    pub ephemeral_spki: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct E2eeEncryptedFrame {
    #[serde(rename = "type")]
    pub kind: String,
    pub seq: u64,
    pub ct: String,
}

pub fn e2ee_hello_transcript(host_id: &str, channel_id: &str, ephemeral_spki: &str) -> String {
    format!("troupe-e2ee-v1\n{host_id}\n{channel_id}\n{ephemeral_spki}")
}

fn encode_p256_spki(uncompressed_point: &[u8]) -> String {
    let mut der = Vec::with_capacity(SPKI_P256_PREFIX.len() + uncompressed_point.len());
    der.extend_from_slice(SPKI_P256_PREFIX);
    der.extend_from_slice(uncompressed_point);
    B64.encode(der)
}

fn decode_p256_spki_raw(spki_b64: &str) -> Result<Vec<u8>, String> {
    valid_spki(spki_b64).map_err(|_| "invalid P-256 ephemeral SPKI".to_string())
}

fn sign_with_host_identity(host: &HostIdentity, transcript: &str) -> Result<String, String> {
    let pkcs8 = B64
        .decode(host.private_pkcs8.as_bytes())
        .map_err(|_| "corrupt host private key".to_string())?;
    let rng = SystemRandom::new();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, &rng)
        .map_err(|_| "cannot load host ECDSA key".to_string())?;
    let sig = pair
        .sign(&rng, transcript.as_bytes())
        .map_err(|_| "host ECDSA sign failed".to_string())?;
    Ok(B64.encode(sig.as_ref()))
}

fn make_nonce(direction: u8, seq: u64) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes[0] = direction;
    bytes[4..12].copy_from_slice(&seq.to_be_bytes());
    Nonce::assume_unique_for_key(bytes)
}

pub struct HostE2eePending {
    channel_id: String,
    secret: EphemeralPrivateKey,
}

pub struct E2eeCipherPair {
    send_dir: u8,
    recv_dir: u8,
    send_seq: u64,
    recv_seq: u64,
    send_cipher: LessSafeKey,
    recv_cipher: LessSafeKey,
}

impl HostE2eePending {
    pub fn start(host: &HostIdentity, channel_id: &str) -> Result<(Self, E2eeHelloFrame), String> {
        let rng = SystemRandom::new();
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &rng)
            .map_err(|_| "ECDH P-256 key generation failed".to_string())?;
        let pub_key = secret
            .compute_public_key()
            .map_err(|_| "ECDH public key derivation failed".to_string())?;
        let eph_spki = encode_p256_spki(pub_key.as_ref());
        let transcript = e2ee_hello_transcript(&host.id, channel_id, &eph_spki);
        let signature = sign_with_host_identity(host, &transcript)?;
        let hello = E2eeHelloFrame {
            kind: "e2ee_hello".into(),
            version: 1,
            host_id: host.id.clone(),
            channel_id: channel_id.to_string(),
            host_public_spki: host.public_spki.clone(),
            ephemeral_spki: eph_spki,
            signature,
        };
        Ok((
            Self {
                channel_id: channel_id.to_string(),
                secret,
            },
            hello,
        ))
    }

    pub fn complete(self, client_frame: &E2eeClientFrame) -> Result<E2eeCipherPair, String> {
        if client_frame.kind != "e2ee_client" {
            return Err("unexpected E2EE handshake frame kind".into());
        }
        let peer_raw = decode_p256_spki_raw(&client_frame.ephemeral_spki)?;
        let peer_pk = UnparsedPublicKey::new(&ECDH_P256, peer_raw);
        let channel_id = self.channel_id;
        agree_ephemeral(self.secret, &peer_pk, |shared| {
            derive_pair(shared, &channel_id, true)
        })
        .map_err(|_| "ECDH key agreement failed".to_string())?
    }
}

/// Client-side E2EE initiator matching [`HostE2eePending`] (used by unit tests;
/// Rune has its own transport crate and browser clients run WebCrypto).
#[cfg(test)]
pub fn client_accept_hello(
    hello: &E2eeHelloFrame,
    pinned_host_public_spki: &str,
) -> Result<(E2eeCipherPair, E2eeClientFrame), String> {
    if hello.kind != "e2ee_hello" || hello.version != 1 {
        return Err("unsupported E2EE hello".into());
    }
    if hello.host_public_spki != pinned_host_public_spki {
        return Err("host public key mismatch on relay".into());
    }
    let host_raw = valid_spki(pinned_host_public_spki)
        .map_err(|_| "invalid pinned host SPKI".to_string())?;
    let sig = B64
        .decode(hello.signature.as_bytes())
        .map_err(|_| "invalid hello signature encoding".to_string())?;
    let transcript =
        e2ee_hello_transcript(&hello.host_id, &hello.channel_id, &hello.ephemeral_spki);
    crate::web::auth::challenge::verify_signature(&host_raw, &transcript, &sig)
        .map_err(|_| "host E2EE hello signature invalid".to_string())?;

    let host_eph_raw = decode_p256_spki_raw(&hello.ephemeral_spki)?;
    let host_eph = UnparsedPublicKey::new(&ECDH_P256, host_eph_raw);
    let rng = SystemRandom::new();
    let client_secret = EphemeralPrivateKey::generate(&ECDH_P256, &rng)
        .map_err(|_| "client ECDH generation failed".to_string())?;
    let client_pub = client_secret
        .compute_public_key()
        .map_err(|_| "client ECDH public key failed".to_string())?;
    let client_spki = encode_p256_spki(client_pub.as_ref());
    let pair = agree_ephemeral(client_secret, &host_eph, |shared| {
        derive_pair(shared, &hello.channel_id, false)
    })
    .map_err(|_| "client ECDH key agreement failed".to_string())??;
    Ok((
        pair,
        E2eeClientFrame {
            kind: "e2ee_client".into(),
            ephemeral_spki: client_spki,
        },
    ))
}

fn derive_pair(
    shared_secret: &[u8],
    channel_id: &str,
    is_host: bool,
) -> Result<E2eeCipherPair, String> {
    let prk = Salt::new(HKDF_SHA256, channel_id.as_bytes()).extract(shared_secret);
    let mut c2h_key = [0u8; 32];
    prk.expand(&[b"troupe-e2ee-c2h-v1"], Aes256KeyLen)
        .and_then(|okm| okm.fill(&mut c2h_key))
        .map_err(|_| "hkdf expand c2h failed".to_string())?;
    let mut h2c_key = [0u8; 32];
    prk.expand(&[b"troupe-e2ee-h2c-v1"], Aes256KeyLen)
        .and_then(|okm| okm.fill(&mut h2c_key))
        .map_err(|_| "hkdf expand h2c failed".to_string())?;

    let c2h = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &c2h_key).map_err(|_| "aes init failed".to_string())?,
    );
    let h2c = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &h2c_key).map_err(|_| "aes init failed".to_string())?,
    );

    if is_host {
        Ok(E2eeCipherPair {
            send_dir: DIR_HOST_TO_CLIENT,
            recv_dir: DIR_CLIENT_TO_HOST,
            send_seq: 0,
            recv_seq: 0,
            send_cipher: h2c,
            recv_cipher: c2h,
        })
    } else {
        Ok(E2eeCipherPair {
            send_dir: DIR_CLIENT_TO_HOST,
            recv_dir: DIR_HOST_TO_CLIENT,
            send_seq: 0,
            recv_seq: 0,
            send_cipher: c2h,
            recv_cipher: h2c,
        })
    }
}

impl E2eeCipherPair {
    pub fn seal_text(&mut self, plaintext: &str) -> Result<String, String> {
        let seq = self.send_seq;
        self.send_seq = self
            .send_seq
            .checked_add(1)
            .ok_or_else(|| "E2EE sequence overflow".to_string())?;
        let mut in_out = plaintext.as_bytes().to_vec();
        self.send_cipher
            .seal_in_place_append_tag(make_nonce(self.send_dir, seq), Aad::empty(), &mut in_out)
            .map_err(|_| "E2EE encrypt failed".to_string())?;
        serde_json::to_string(&E2eeEncryptedFrame {
            kind: "e2ee_msg".into(),
            seq,
            ct: B64.encode(in_out),
        })
        .map_err(|e| e.to_string())
    }

    pub fn open_text(&mut self, frame_json: &str) -> Result<String, String> {
        let frame: E2eeEncryptedFrame =
            serde_json::from_str(frame_json).map_err(|_| "invalid E2EE frame JSON".to_string())?;
        if frame.kind != "e2ee_msg" {
            return Err("unexpected E2EE message tag".into());
        }
        if frame.seq != self.recv_seq {
            return Err(format!(
                "out-of-order or replayed E2EE frame (expected {}, got {})",
                self.recv_seq, frame.seq
            ));
        }
        let mut buf = B64
            .decode(frame.ct.as_bytes())
            .map_err(|_| "invalid ciphertext base64url".to_string())?;
        let pt = self
            .recv_cipher
            .open_in_place(
                make_nonce(self.recv_dir, frame.seq),
                Aad::empty(),
                &mut buf,
            )
            .map_err(|_| "E2EE authentication tag failed".to_string())?;
        self.recv_seq += 1;
        String::from_utf8(pt.to_vec()).map_err(|_| "decrypted frame not valid UTF-8".to_string())
    }
}

#[cfg(test)]
#[path = "e2ee_tests.rs"]
mod tests;
