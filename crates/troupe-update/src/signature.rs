//! Minisign verification with the updater key: the key and signature texts are the base64
//! wrapped `minisign.pub` / `.sig` files `tauri signer` writes.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{anyhow, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use minisign_verify::{Error as MinisignError, PublicKey, Signature};

/// Parse the base64-wrapped minisign pubkey text into a verifiable `PublicKey`.
/// `outer_b64` decodes to the `minisign.pub` file text (untrusted comment line
/// + raw pubkey line), which `PublicKey::decode` accepts directly.
pub fn resolve_public_key(outer_b64: &str) -> Result<PublicKey> {
    let decoded = BASE64_STANDARD
        .decode(outer_b64.trim())
        .context("embedded pubkey is not valid base64")?;
    let text =
        std::str::from_utf8(&decoded).context("decoded minisign pubkey text is not UTF-8")?;
    PublicKey::decode(text).context("decoded text is not a valid minisign public key")
}

/// Parse a manifest `signature` value into a minisign `Signature`.
///
/// Release manifests carry the `tauri signer sign` output: the minisign `.sig`
/// text wrapped in base64 (same wrapping as the pubkey, see
/// `resolve_public_key`). Plain minisign text (starts with the
/// `untrusted comment:` line) is accepted as-is. Either way the result still
/// has to pass `PublicKey::verify`, so accepting both forms does not weaken
/// verification.
fn decode_signature(signature_text: &str) -> Result<Signature> {
    let trimmed = signature_text.trim();
    if trimmed.starts_with("untrusted comment:") {
        return Signature::decode(trimmed).context("failed to decode minisign signature");
    }
    let decoded = BASE64_STANDARD
        .decode(trimmed)
        .context("failed to decode minisign signature: not plain minisign text or base64")?;
    let text = std::str::from_utf8(&decoded)
        .context("failed to decode minisign signature: decoded base64 is not UTF-8")?;
    Signature::decode(text).context("failed to decode minisign signature")
}

/// Verify a minisign signature over `binary` using `public_key`.
///
/// `allow_legacy = true` accepts both modern (prehashed `B2`) and legacy (`Ed`)
/// signatures, so the same keypair verifies regardless of which minisign
/// variant the Tauri signer emits. Forging either still requires the private
/// key, so accepting legacy does not weaken against forgery.
pub fn verify_signature(binary: &[u8], signature_text: &str, public_key: &PublicKey) -> Result<()> {
    let signature = decode_signature(signature_text)?;
    public_key
        .verify(binary, &signature, true)
        .map_err(|e| anyhow!("signature verification failed: {e}"))
}

/// Verify a minisign signature over the file at `path`, for an archive too large to keep in
/// memory. A prehashed signature is checked by hashing the file as it streams; a legacy
/// signature has to be checked against the whole file, so only then is it read into memory.
pub fn verify_signature_file(
    path: &Path,
    signature_text: &str,
    public_key: &PublicKey,
) -> Result<()> {
    let signature = decode_signature(signature_text)?;
    match public_key.verify_stream(&signature) {
        Ok(mut verifier) => {
            let mut file = File::open(path).context("cannot read the archive")?;
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = file.read(&mut buf).context("cannot read the archive")?;
                if n == 0 {
                    break;
                }
                verifier.update(&buf[..n]);
            }
            verifier
                .finalize()
                .map_err(|e| anyhow!("signature verification failed: {e}"))
        }
        Err(MinisignError::UnsupportedLegacyMode) => {
            let bytes = std::fs::read(path).context("cannot read the archive")?;
            public_key
                .verify(&bytes, &signature, true)
                .map_err(|e| anyhow!("signature verification failed: {e}"))
        }
        Err(e) => Err(anyhow!("signature verification failed: {e}")),
    }
}
