use super::Error;
use aes_gcm::{aead::{Aead, KeyInit}, Aes128Gcm, Nonce};
use p256::{elliptic_curve::{Generate, sec1::ToSec1Point}, PublicKey, SecretKey};

pub fn encrypt(payload: &[u8], public_key: &[u8], auth: &[u8]) -> Result<Vec<u8>, Error> {
    let mut salt = [0; 16];
    getrandom::getrandom(&mut salt)?;
    encrypt_with(payload, public_key, auth, salt, &SecretKey::generate())
}

pub(super) fn encrypt_with(payload: &[u8], public_key: &[u8], auth: &[u8], salt: [u8; 16], secret: &SecretKey) -> Result<Vec<u8>, Error> {
    if payload.len() > 3072 || auth.len() != 16 {
        return Err("invalid push payload or authentication secret length".into());
    }
    let public = PublicKey::from_sec1_bytes(public_key)?;
    let sender = secret.public_key().to_sec1_point(false);
    let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), public.as_affine());
    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(public.to_sec1_point(false).as_bytes());
    info.extend_from_slice(sender.as_bytes());
    let mut ikm = [0; 32];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(auth), shared.raw_secret_bytes()).expand(&info, &mut ikm).map_err(|_| "push HKDF failed")?;
    let hk = hkdf::Hkdf::<sha2::Sha256>::new(Some(&salt), &ikm);
    let mut key = [0; 16];
    let mut nonce = [0; 12];
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut key).map_err(|_| "push HKDF failed")?;
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce).map_err(|_| "push HKDF failed")?;
    let mut record = payload.to_vec();
    record.push(2);
    let ciphertext = Aes128Gcm::new_from_slice(&key).map_err(|_| "push key failed")?.encrypt(&Nonce::from(nonce), record.as_slice()).map_err(|_| "push encryption failed")?;
    let mut body = salt.to_vec();
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65);
    body.extend_from_slice(sender.as_bytes());
    body.extend_from_slice(&ciphertext);
    Ok(body)
}
