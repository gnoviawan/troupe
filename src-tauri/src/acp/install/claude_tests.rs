use std::io::Write as _;

use serde_json::json;

use super::*;
use crate::acp::claude_agent::bundled::{platform_packages, standalone_record};

const ADAPTER: &str = if cfg!(windows) {
    "claude-agent-acp.exe"
} else {
    "claude-agent-acp"
};

fn host(node: bool) -> HostCapability {
    HostCapability {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        runtimes: crate::acp::catalog::CatalogRuntimeAvailability {
            node,
            npm: node,
            node_major: node.then_some(22),
            ..Default::default()
        },
    }
}

fn agent(sha256: &str) -> CatalogAgent {
    let platform = host_platform_arch(&host(false));
    CatalogAgent {
        id: "claude-acp".into(),
        name: "Claude Agent".into(),
        version: "0.120.1".into(),
        description: String::new(),
        source: crate::acp::catalog::CatalogSource::Bundled,
        distribution: json!({
            "npx": { "package": "@agentclientprotocol/claude-agent-acp@0.120.1" },
            "binary": { platform: {
                "archive": "https://example.com/claude.zip",
                "cmd": format!("./{ADAPTER}"),
                "sha256": sha256,
            }},
        }),
        runtime_requirements: Vec::new(),
        status: SupportedAcpAgentStatus::InstallRequired,
        platform_targets: Vec::new(),
        installed: None,
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    mark_executable(path);
}

/// An npm run that installs the adapter and an SDK that wants a platform CLI.
struct Npm {
    with_cli: bool,
}

#[async_trait::async_trait]
impl NpmPackageInstaller for Npm {
    async fn install(&self, prefix: &Path, _: &str, _: &str) -> Result<(), String> {
        let modules = prefix.join("node_modules");
        let adapter = modules.join("@agentclientprotocol/claude-agent-acp");
        write(
            &adapter.join("package.json"),
            r#"{"name":"@agentclientprotocol/claude-agent-acp","version":"0.120.1","bin":{"claude-agent-acp":"dist/index.js"}}"#,
        );
        write(&adapter.join("dist/index.js"), "");
        let platform = platform_packages().remove(0);
        let sdk = json!({ "optionalDependencies": { format!("@anthropic-ai/{platform}"): "1" } });
        write(
            &modules.join("@anthropic-ai/claude-agent-sdk/package.json"),
            &sdk.to_string(),
        );
        if self.with_cli {
            let cli = modules
                .join("@anthropic-ai")
                .join(platform)
                .join(cli_file_name());
            write(&cli, "cli");
        }
        Ok(())
    }
}

async fn service(root: &Path, with_cli: bool) -> Arc<AcpInstallService> {
    let catalog = AcpCatalogService::open(root.join("catalog")).await.unwrap();
    AcpInstallService::open_with_npm_installer(
        root.join("installs"),
        catalog,
        Arc::new(Npm { with_cli }),
    )
    .await
    .unwrap()
}

#[test]
fn npm_asks_for_optional_dependencies_and_gets_ten_minutes() {
    assert!(NPM_ARGS.contains(&"--include=optional"));
    assert!(NPM_ARGS.contains(&"--ignore-scripts"));
    assert_eq!(NPM_ARGS.last(), Some(&"--prefix"));
    assert_eq!(NPM_TIMEOUT, Duration::from_secs(600));
}

#[tokio::test]
async fn npm_is_the_default_even_with_a_standalone_build_on_offer() {
    let root = tempfile::tempdir().unwrap();
    let service = service(root.path(), true).await;
    let outcome = service
        .install_claude_agent(&agent(&"a".repeat(64)), &host(true))
        .await
        .unwrap();
    assert_eq!(outcome.command, "node");
}

#[tokio::test]
async fn an_install_without_the_platform_cli_is_not_activated() {
    let root = tempfile::tempdir().unwrap();
    let service = service(root.path(), false).await;
    let previous = service.root().join("claude-acp").join("previous");
    write(&previous, "kept");
    let error = service
        .install_claude_agent(&agent(&"a".repeat(64)), &host(true))
        .await
        .unwrap_err();
    assert_eq!(error.code(), code::INSTALL_FAILED);
    assert!(error.message.contains("Claude Code binary"), "{error}");
    assert!(previous.is_file());
    assert!(service.installed_agents().is_empty());
    let leftovers = fs::read_dir(service.root()).unwrap().count();
    assert_eq!(leftovers, 1, "the staging dir is removed");
}

#[tokio::test]
async fn without_node_and_without_a_build_the_old_refusal_stays() {
    let root = tempfile::tempdir().unwrap();
    let service = service(root.path(), true).await;
    let error = service
        .install_claude_agent(&agent(""), &host(false))
        .await
        .unwrap_err();
    assert_eq!(error.code(), code::NOT_INSTALLABLE);
}

#[test]
fn the_stderr_tail_is_bounded_and_redacted() {
    let stderr = "npm error code E401\n\
        npm error GET https://user:hunter2@registry.example/pkg?sig=abc123\n\
        npm error //registry.example/:_authToken=s3cr3tvalue\n\
        npm error saw npm_abcdefghijklmnopqrstuvwxyz0123\n\
        npm error path /home/alice/.npm/_cacache\n\
        npm error A complete log of this run can be found in: /home/alice/x.log\n";
    let tail = stderr_tail(stderr);
    assert!(tail.contains("npm error code E401"), "{tail}");
    assert!(tail.contains("registry.example/pkg"), "{tail}");
    for hidden in [
        "hunter2",
        "user:",
        "abc123",
        "s3cr3tvalue",
        "abcdefghijklmnop",
        "alice",
    ] {
        assert!(!tail.contains(hidden), "{hidden} in {tail}");
    }
    let long = "npm error something\n".repeat(100);
    assert_eq!(stderr_tail(&long).matches("something").count(), TAIL_LINES);
    assert!(stderr_tail(&"é".repeat(5000)).chars().count() <= TAIL_CHARS);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_or_slow_npm_run_reports_its_stderr() {
    let shell = |script: &str| {
        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", script]);
        command
    };
    let limit = Duration::from_secs(20);
    assert_eq!(run_npm(shell("echo warn >&2"), limit).await, Ok(()));
    let error = run_npm(shell("echo 'npm error code ENOSPC' >&2; exit 3"), limit)
        .await
        .unwrap_err();
    assert!(error.ends_with("npm error code ENOSPC"), "{error}");
    let error = run_npm(
        shell("echo 'npm warn slow' >&2; exec sleep 30"),
        Duration::from_secs(1),
    )
    .await
    .unwrap_err();
    assert!(
        error.contains("timed out") && error.contains("npm warn slow"),
        "{error}"
    );
}

struct Canned(Vec<u8>);

#[async_trait::async_trait]
impl Downloader for Canned {
    async fn download(&self, _: &str, dir: &Path) -> Result<DownloadedArchive, InstallError> {
        let path = dir.join("claude.zip");
        fs::write(&path, &self.0).unwrap();
        Ok(DownloadedArchive {
            path,
            filename: "claude.zip".into(),
            size: self.0.len() as u64,
        })
    }
}

fn archive(names: &[&str]) -> (Arc<dyn Downloader>, String) {
    let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for name in names {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"binary").unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    let digest = hex_encode(&Sha256::digest(&bytes));
    (Arc::new(Canned(bytes)), digest)
}

#[tokio::test]
async fn a_verified_standalone_build_is_installed_and_recorded() {
    let root = tempfile::tempdir().unwrap();
    let service = service(root.path(), true).await;
    let (download, digest) = archive(&[ADAPTER, cli_file_name()]);
    let outcome = service
        .install_claude_standalone(&agent(&digest), &host(false), Some(download), None)
        .await
        .unwrap()
        .unwrap();
    let command = PathBuf::from(&outcome.command);
    assert_eq!(command, service.root().join("claude-acp").join(ADAPTER));
    assert!(outcome.args.is_empty());
    let record = standalone_record(&command).unwrap();
    assert_eq!(record.version, "0.120.1");
    assert_eq!(record.sha256, digest);
    assert_eq!(service.installed_agents()[0].sha256, digest);
}

#[tokio::test]
async fn a_tampered_or_incomplete_standalone_build_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let service = service(root.path(), true).await;
    let (download, _) = archive(&[ADAPTER, cli_file_name()]);
    let error = service
        .install_claude_standalone(&agent(&"0".repeat(64)), &host(false), Some(download), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code(), code::INTEGRITY_MISMATCH);

    let (download, digest) = archive(&[ADAPTER]);
    let error = service
        .install_claude_standalone(&agent(&digest), &host(false), Some(download), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code(), code::INSTALL_FAILED);
    assert!(!service.root().join("claude-acp").exists());
    assert!(service.installed_agents().is_empty());
}
