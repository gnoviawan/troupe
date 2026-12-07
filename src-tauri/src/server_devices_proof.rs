//! Domain-separated, single-use loopback control proofs.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use hmac_sha256::{Hmac, Mac};
use sha2::Sha256;

pub(crate) const CLIENT_NONCE: &str = "x-troupe-control-client-nonce";
pub(crate) const SERVER_NONCE: &str = "x-troupe-control-server-nonce";
pub(crate) const CLIENT_PROOF: &str = "x-troupe-control-client-proof";
type Pending = HashMap<String, (String, Instant)>;
static PENDING: OnceLock<Mutex<Pending>> = OnceLock::new();

pub(crate) fn nonce() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|_| "cannot generate control nonce".to_string())?;
    Ok(encode(bytes))
}

pub(crate) fn valid_nonce(value: &str) -> bool {
    value.len() == 64 && decode(value).is_ok()
}

fn mac(key: &str, domain: &str, first: &str, second: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
    mac.update(format!("{domain}\n{first}\n{second}").as_bytes());
    mac
}

pub(crate) fn proof(key: &str, domain: &str, first: &str, second: &str) -> String {
    encode(mac(key, domain, first, second).finalize().into_bytes())
}

pub(crate) fn verify(key: &str, domain: &str, first: &str, second: &str, proof: &str) -> bool {
    decode(proof).is_ok_and(|bytes| mac(key, domain, first, second).verify_slice(&bytes).is_ok())
}

pub(crate) fn challenge(client: &str) -> Result<String, String> {
    let server = nonce()?;
    let mut pending = PENDING.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    pending.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(30));
    if pending.len() >= 1024 { return Err("too many control challenges".into()); }
    pending.insert(server.clone(), (client.to_string(), Instant::now()));
    Ok(server)
}

pub(crate) fn consume(server: &str, client: &str) -> bool {
    PENDING.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
        .remove(server).is_some_and(|(expected, at)| expected == client && at.elapsed() < Duration::from_secs(30))
}

fn encode(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn decode(value: &str) -> Result<Vec<u8>, ()> {
    if !value.is_ascii() || !value.len().is_multiple_of(2) { return Err(()); }
    (0..value.len()).step_by(2).map(|i| u8::from_str_radix(&value[i..i+2], 16).map_err(|_| ())).collect()
}

#[cfg(test)]
#[path = "server_devices_proof_tests.rs"]
mod tests;
