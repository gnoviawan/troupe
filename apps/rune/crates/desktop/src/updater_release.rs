//! A stable release whose update feed isn't published: GitHub names the newest release, and the
//! user installs it from its page (React's `checkGitHubFallback`).

use model::updater::{Channel, LATEST_RELEASE, RELEASES_PAGE};

use super::{Newer, Source};

/// The largest answer read.
const MAX_RELEASE_BYTES: usize = 4 * 1024 * 1024;

/// Whether GitHub is asked after reading `source` failed with `error`: only on Stable, and only
/// when the server answered. Offline, a second request fails the same way.
pub fn applies(channel: Channel, source: &Source, error: &anyhow::Error) -> bool {
    channel == Channel::Stable && matches!(source, Source::Release(_)) && troupe_update::fetch::is_missing(error)
}

/// The newest release when it is newer than `current`. When GitHub can't tell either, the check
/// fails with the feed's own `error`.
pub fn ask(current: &str, platform: Option<&str>, error: anyhow::Error) -> anyhow::Result<Option<Newer>> {
    log::info!("[updater] the update feed is not published; asking for the newest release");
    let answer = troupe_update::fetch::get(LATEST_RELEASE, MAX_RELEASE_BYTES, |_, _| {});
    match answer.and_then(|bytes| newest(&bytes, current, platform)) {
        Ok(found) => Ok(found.map(|(version, page)| Newer::Manual { version, page })),
        Err(e) => {
            log::warn!("[updater] the newest release is unknown: {}", super::redact(&format!("{e:#}")));
            Err(error)
        }
    }
}

/// The version and page in GitHub's answer, when newer than `current`. With a `platform`, the
/// release must carry Rune's archive for it: another app's installer is no update of this one.
pub fn newest(answer: &[u8], current: &str, platform: Option<&str>) -> anyhow::Result<Option<(String, String)>> {
    use anyhow::Context as _;
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        html_url: String,
        #[serde(default)]
        assets: Vec<File>,
    }
    #[derive(serde::Deserialize)]
    struct File {
        name: String,
    }
    let release: Release = serde_json::from_slice(answer).context("the answer is not a release")?;
    let version = troupe_update::normalize_version(release.tag_name.trim());
    if !troupe_update::is_version(&version) {
        anyhow::bail!("the newest release names no version");
    }
    if !troupe_update::is_newer(&version, current) {
        return Ok(None);
    }
    if let Some(platform) = platform {
        let archive = format!("troupe-rune-{version}-{platform}.");
        if !release.assets.iter().any(|file| file.name.starts_with(&archive)) {
            anyhow::bail!("version {version} has no Rune build for this computer");
        }
    }
    let page = if release.html_url.starts_with(RELEASES_PAGE) { release.html_url } else { RELEASES_PAGE.to_owned() };
    Ok(Some((version, page)))
}

#[cfg(test)]
#[path = "updater_release_tests.rs"]
mod tests;
