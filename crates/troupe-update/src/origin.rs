//! The project origins a downloaded binary or archive may come from.

use anyhow::{bail, Result};

/// Allowed origins for downloaded server binaries. Mirrors the desktop's
/// `releaseUrlAssetName` validator: a manifest `url` outside the project's
/// GitHub repo is rejected so a compromised manifest can't redirect the server
/// at an attacker-controlled binary (the signature check would still catch a
/// forged binary, but rejecting the origin is defense-in-depth). Both repo
/// names are listed so this build keeps updating once the repo is renamed to
/// `gnoviawan/troupe`; 0.4.x servers accept only the `termul` prefix, so
/// manifests keep emitting it until they are gone.
const ALLOWED_BINARY_URL_PREFIXES: [&str; 2] = [
    "https://github.com/gnoviawan/termul/",
    "https://github.com/gnoviawan/troupe/",
];

/// Reject a server-binary download URL outside the project's GitHub origin.
/// The prefix is matched against the parsed URL, whose path has `..` and
/// `%2e%2e` segments resolved, so a dot segment cannot climb out of the repo.
pub fn validate_binary_url(url: &str) -> Result<()> {
    let url = url.trim();
    let normalized = url::Url::parse(url).map(String::from).unwrap_or_default();
    if !ALLOWED_BINARY_URL_PREFIXES
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
    {
        bail!(
            "server binary url {url} is outside the allowed origins {}",
            ALLOWED_BINARY_URL_PREFIXES.join(", ")
        );
    }
    Ok(())
}
