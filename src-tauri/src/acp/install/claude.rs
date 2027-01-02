//! The Claude Agent ACP parts of the installer: the npm run, the check of the
//! Claude CLI it brought, and the verified standalone fallback.

use std::io::Read as _;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
#[cfg(not(test))]
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncReadExt as _;

use super::*;
use crate::acp::catalog::claude::standalone_target;
use crate::acp::claude_agent::bundled::{
    cli_file_name, npm_cli, npm_expects_cli, StandaloneRecord, STANDALONE_RECORD,
};
use crate::acp::manager::stderr_ring::redact_line;

/// The platform CLI is a download of well over 100 MB.
pub(super) const NPM_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// `--include=optional` wins over an `omit=optional` in the user's npmrc,
/// which would leave out the platform CLI.
pub(super) const NPM_ARGS: [&str; 7] = [
    "install",
    "--ignore-scripts",
    "--include=optional",
    "--no-audit",
    "--no-fund",
    "--save-exact",
    "--prefix",
];
const STDERR_KEPT: usize = 16 * 1024;
const TAIL_LINES: usize = 8;
const TAIL_CHARS: usize = 1200;

/// Run npm to its end. A failure carries the redacted end of its stderr.
pub(super) async fn run_npm(
    mut command: tokio::process::Command,
    timeout: Duration,
) -> Result<(), String> {
    command
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|_| "could not start npm for Claude ACP installation".to_string())?;
    let kept = Arc::new(Mutex::new(Vec::<u8>::new()));
    let reader = child.stderr.take().map(|mut stderr| {
        let kept = Arc::clone(&kept);
        tokio_util::task::AbortOnDropHandle::new(tokio::spawn(async move {
            let mut buffer = [0u8; 4096];
            while let Ok(read @ 1..) = stderr.read(&mut buffer).await {
                let mut kept = kept.lock();
                kept.extend_from_slice(&buffer[..read]);
                let extra = kept.len().saturating_sub(STDERR_KEPT);
                kept.drain(..extra);
            }
        }))
    });
    let outcome = tokio::time::timeout(timeout, child.wait()).await;
    if outcome.is_err() {
        let _ = child.start_kill();
    }
    if let Some(reader) = reader {
        // A descendant may hold the pipe open after npm is gone.
        let _ = tokio::time::timeout(Duration::from_secs(2), reader).await;
    }
    let failure = match outcome {
        Ok(Ok(status)) if status.success() => return Ok(()),
        Ok(Ok(status)) => format!("npm exited with status {status} while installing Claude ACP"),
        Ok(Err(_)) => "npm failed while installing Claude ACP".to_string(),
        Err(_) => "npm timed out while installing Claude ACP".to_string(),
    };
    let tail = stderr_tail(&String::from_utf8_lossy(&kept.lock()));
    Err(if tail.is_empty() {
        failure
    } else {
        format!("{failure}: {tail}")
    })
}

static URL_USERINFO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)([a-z][a-z0-9+.-]*://)[^/\s@]+@").expect("valid pattern"));
static URL_QUERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)([a-z][a-z0-9+.-]*://[^\s?#]*)[?#]\S*").expect("valid pattern")
});
static NPM_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(_auth(?:token)?|_password|npm_config_[a-z_]*(?:auth|token|pass)[a-z_]*)(\s*[=:]\s*)\S+|npm_[A-Za-z0-9]{20,}")
        .expect("valid pattern")
});
static HOME_DIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:/home/|/Users/|[a-z]:\\Users\\)[^/\\\s']+").expect("valid pattern")
});
static ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("valid pattern"));

/// The last lines of npm's stderr on one line, without credentials, URL
/// queries or the user's home directory.
pub(super) fn stderr_tail(stderr: &str) -> String {
    let text = ANSI.replace_all(stderr, "");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        // The pointer to npm's own log says nothing about the failure.
        .filter(|line| !line.contains("A complete log of this run"))
        .collect();
    let tail = lines[lines.len().saturating_sub(TAIL_LINES)..]
        .iter()
        .map(|line| {
            let line = URL_USERINFO.replace_all(line, "${1}[redacted]@");
            let line = URL_QUERY.replace_all(&line, "${1}?[redacted]");
            let line = NPM_SECRET.replace_all(&line, "${1}${2}[redacted]");
            let line = HOME_DIR.replace_all(&line, "~");
            redact_line(&line)
        })
        .collect::<Vec<_>>()
        .join(" | ");
    let skip = tail.chars().count().saturating_sub(TAIL_CHARS);
    tail.chars().skip(skip).collect()
}

/// Refuse a staged npm install that lacks the Claude CLI for this platform.
pub(super) fn verify_npm_cli(staging: &Path) -> Result<(), InstallError> {
    if npm_cli(staging).is_some() {
        return Ok(());
    }
    if !npm_expects_cli(staging) {
        log::info!("[acp-install] this Claude ACP version ships no platform CLI");
        return Ok(());
    }
    log::error!("[acp-install] the staged Claude ACP install has no Claude CLI for this platform");
    Err(InstallError::new(
        code::INSTALL_FAILED,
        "npm installed Claude Agent ACP without the Claude Code binary for this platform. Check that optional dependencies can be downloaded, then retry.",
    ))
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Hands on only an archive with the expected digest.
struct VerifyingDownloader {
    inner: Arc<dyn Downloader>,
    sha256: String,
}

#[async_trait::async_trait]
impl Downloader for VerifyingDownloader {
    async fn download(
        &self,
        url: &str,
        target_dir: &Path,
    ) -> Result<DownloadedArchive, InstallError> {
        let archive = self.inner.download(url, target_dir).await?;
        let path = archive.path.clone();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&path))
            .await
            .map_err(io::Error::other)
            .and_then(|digest| digest)
            .map_err(|error| {
                InstallError::new(code::INSTALL_FAILED, format!("hash archive: {error}"))
            })?;
        if actual != self.sha256 {
            return Err(InstallError::new(
                code::INTEGRITY_MISMATCH,
                "the Claude Agent ACP download does not match its sha256",
            ));
        }
        Ok(archive)
    }
}

/// Checks the extracted pair of executables and records the verified install
/// inside the staged tree, so the record is activated with it.
struct RecordingExtractor {
    inner: Arc<dyn Extractor>,
    record: StandaloneRecord,
}

#[async_trait::async_trait]
impl Extractor for RecordingExtractor {
    async fn extract(&self, archive_path: &Path, dest: &Path) -> Result<(), InstallError> {
        self.inner.extract(archive_path, dest).await?;
        for name in [self.record.command.as_str(), cli_file_name()] {
            let path = dest.join(name);
            if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
                return Err(InstallError::new(
                    code::INSTALL_FAILED,
                    format!("the Claude Agent ACP archive has no {name}"),
                ));
            }
            mark_executable(&path);
        }
        let record = dest.join(STANDALONE_RECORD);
        let _ = fs::remove_file(&record);
        serde_json::to_vec(&self.record)
            .map_err(io::Error::other)
            .and_then(|bytes| fs::write(&record, bytes))
            .map_err(|error| {
                InstallError::new(code::INSTALL_FAILED, format!("record install: {error}"))
            })
    }
}

impl AcpInstallService {
    /// Install the standalone executable through the binary installer.
    /// `None` when the catalog offers no verifiable build for this host.
    pub(super) async fn install_claude_standalone(
        self: &Arc<Self>,
        agent: &CatalogAgent,
        host: &HostCapability,
        downloader: Option<Arc<dyn Downloader>>,
        extractor: Option<Arc<dyn Extractor>>,
    ) -> Option<Result<InstallOutcome, InstallError>> {
        let platform = host_platform_arch(host);
        let found = standalone_target(&agent.distribution, &platform)?;
        log::info!(
            "[acp-install] no usable Node.js or npm; installing standalone Claude ACP version={} target={}",
            agent.version,
            found.key
        );
        let mut target = found.target.clone();
        target.insert("sha256".to_string(), found.sha256.clone().into());
        let mut standalone = agent.clone();
        standalone.distribution = serde_json::json!({ "binary": { platform: target } });
        let downloader = VerifyingDownloader {
            inner: downloader.unwrap_or_else(|| Arc::new(HttpDownloader)),
            sha256: found.sha256.clone(),
        };
        let extractor = RecordingExtractor {
            inner: extractor.unwrap_or_else(|| Arc::new(ArchiveExtractor)),
            record: StandaloneRecord {
                version: agent.version.clone(),
                command: found.command,
                sha256: found.sha256,
            },
        };
        Some(
            self.install(
                &standalone,
                host,
                Some(Arc::new(downloader)),
                Some(Arc::new(extractor)),
            )
            .await,
        )
    }
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
