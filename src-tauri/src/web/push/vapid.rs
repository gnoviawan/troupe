use std::{fs, io::{Read, Write}, path::Path, time::{SystemTime, UNIX_EPOCH}};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::{ecdsa::{signature::Signer, Signature, SigningKey}, pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey}, elliptic_curve::Generate};
use serde::{Deserialize, Serialize};
use super::Error;

#[derive(Debug)]
pub enum PersistenceError { UnsafeFile, Corrupt, UnknownVersion }
impl std::fmt::Display for PersistenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "VAPID persistence: {self:?}") }
}
impl std::error::Error for PersistenceError {}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored { version: u32, #[serde(default)] public_spki: String, private_pkcs8: String, subject: String }

pub struct VapidKey { key: SigningKey, subject: String }

impl VapidKey {
    pub fn public_key(&self) -> String {
        B64.encode(self.key.verifying_key().to_sec1_point(false).as_bytes())
    }

    pub fn load_or_create(state: &Path, subject: &str) -> Result<Self, Error> {
        let contact = reqwest::Url::parse(subject)?;
        if !matches!(contact.scheme(), "mailto" | "https") { return Err("invalid VAPID subject".into()); }
        let dir = crate::web::auth::persistence::remote(state)
            .map_err(|_| PersistenceError::UnsafeFile)?;
        let path = dir.join("vapid.json");
        if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            let key = SigningKey::generate();
            let stored = Stored { version: 1, public_spki: B64.encode(key.verifying_key().to_public_key_der()?.as_bytes()), private_pkcs8: B64.encode(key.to_pkcs8_der()?.as_bytes()), subject: subject.into() };
            let temp = dir.join(format!(".vapid-{}.tmp", B64.encode(key.verifying_key().to_sec1_point(false).as_bytes())));
            let mut file = crate::web::auth::persistence::create(&temp)?;
            let result = (|| -> Result<(), Error> {
                file.write_all(&serde_json::to_vec(&stored)?)?;
                file.sync_all()?;
                match fs::hard_link(&temp, &path) {
                    Ok(()) => {},
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
                    Err(e) => return Err(e.into()),
                }
                tracing::info!("created host VAPID key");
                #[cfg(unix)]
                fs::File::open(&dir)?.sync_all()?;
                Ok(())
            })();
            let _ = fs::remove_file(temp);
            result?;
        }
        let file = crate::web::auth::persistence::open_private(&path)
            .map_err(|_| PersistenceError::UnsafeFile)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() { return Err(PersistenceError::UnsafeFile.into()); }
        #[cfg(unix)] {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            if metadata.permissions().mode() & 0o777 != 0o600 || metadata.uid() != unsafe { libc::geteuid() } {
                return Err(PersistenceError::UnsafeFile.into());
            }
        }
        const MAX: u64 = 16 * 1024;
        if metadata.len() > MAX { return Err(PersistenceError::Corrupt.into()); }
        let mut bytes = Vec::new();
        file.take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX { return Err(PersistenceError::Corrupt.into()); }
        let stored: Stored = serde_json::from_slice(&bytes).map_err(|_| PersistenceError::Corrupt)?;
        if stored.version != 1 { return Err(PersistenceError::UnknownVersion.into()); }
        let key = SigningKey::from_pkcs8_der(&B64.decode(stored.private_pkcs8).map_err(|_| PersistenceError::Corrupt)?).map_err(|_| PersistenceError::Corrupt)?;
        if stored.public_spki != B64.encode(key.verifying_key().to_public_key_der()?.as_bytes()) {
            return Err(PersistenceError::Corrupt.into());
        }
        Ok(Self { key, subject: stored.subject })
    }

    pub fn authorization(&self, endpoint: &reqwest::Url) -> Result<String, Error> {
        let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let claims = B64.encode(serde_json::to_vec(&serde_json::json!({"aud": endpoint.origin().unicode_serialization(), "exp": now + 3600, "sub": self.subject}))?);
        let input = format!("{header}.{claims}");
        let signature: Signature = self.key.sign(input.as_bytes());
        Ok(format!("vapid t={input}.{}, k={}", B64.encode(signature.to_bytes()), self.public_key()))
    }
}
