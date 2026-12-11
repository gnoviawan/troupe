//! Blocking downloads of a Rune manifest and archive over ureq, for a client with no async
//! runtime. Archives are fetched only from the project's GitHub origin, capped at
//! `MAX_ARCHIVE_BYTES`, and must still pass `archive::verify` before anything is unpacked.

use std::io::Read;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use crate::archive::{Asset, Manifest, MAX_ARCHIVE_BYTES};
use crate::origin::validate_binary_url;

/// The largest manifest read.
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(600)))
        .user_agent("troupe-rune-updater")
        .build()
        .into()
}

/// Reads `url` into memory, at most `cap` bytes, reporting `(received, total)` as it goes.
pub fn get(url: &str, cap: usize, mut progress: impl FnMut(u64, u64)) -> Result<Vec<u8>> {
    let response = agent().get(url).call().context("the download failed")?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    if total > cap as u64 {
        bail!("the download is larger than {cap} bytes");
    }
    let mut reader = response.into_body().into_reader();
    let mut buf = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut chunk)
            .context("the download was cut off")?;
        if n == 0 {
            break;
        }
        if buf.len() + n > cap {
            bail!("the download is larger than {cap} bytes");
        }
        buf.extend_from_slice(&chunk[..n]);
        progress(buf.len() as u64, total);
    }
    Ok(buf)
}

/// Fetches and parses a Rune manifest.
pub fn fetch_manifest(url: &str) -> Result<Manifest> {
    let bytes = get(url, MAX_MANIFEST_BYTES, |_, _| {})?;
    serde_json::from_slice(&bytes).context("rune-nightly.json is not a manifest")
}

/// Downloads `asset` from the project's GitHub origin. The caller verifies it.
pub fn fetch_archive(asset: &Asset, progress: impl FnMut(u64, u64)) -> Result<Vec<u8>> {
    validate_binary_url(&asset.url)?;
    get(&asset.url, MAX_ARCHIVE_BYTES, progress)
}
