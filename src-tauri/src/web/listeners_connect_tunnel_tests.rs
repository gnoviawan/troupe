#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::acp::AcpManager;
use crate::web::auth::connect_grant::ConnectConfigFile;
use crate::web::listeners_api::ListenerParts;
use crate::web::project_registry::ProjectRegistry;
use crate::web::sink::WsRelaySink;
use crate::web::store::{StorePolicy, WebStore};

const TICK: Duration = Duration::from_millis(50);
const HOSTNAME: &str = "troupe.example.com";

fn provision(dir: &Path, e2ee_only: bool) {
    ConnectConfigFile {
        linked: true,
        connect_url: "https://connect.example.com".into(),
        host_link_token: Some("thl_test".into()),
        managed_hostname: Some(HOSTNAME.into()),
        managed_tunnel_token: Some("tunnel-token".into()),
        e2ee_only,
        ..Default::default()
    }
    .save(dir)
    .unwrap();
}

/// A cloudflared stand-in that records each launch and registers at once.
/// With `first_exits`, the first launch exits a second after registering.
fn fake_cloudflared(dir: &Path, first_exits: bool) -> (String, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let launches = dir.join("launches");
    let script = dir.join("cloudflared-fake");
    let exit_first = if first_exits {
        "if [ \"$(wc -l < \"$LOG\")\" -eq 1 ]; then sleep 1; exit 0; fi\n"
    } else {
        ""
    };
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nLOG='{}'\necho launch >> \"$LOG\"\nprintf '%s\\n' '2026-12-20T00:00:00Z INF Registered tunnel connection connIndex=0'\n{exit_first}exec sleep 1000\n",
            launches.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    (script.to_str().unwrap().to_string(), launches)
}

fn launches(log: &Path) -> usize {
    std::fs::read_to_string(log).map_or(0, |s| s.lines().count())
}

fn listeners(dir: &Path, cloudflared: &str) -> Arc<Listeners> {
    let parts = ListenerParts {
        acp: Arc::new(AcpManager::new(vec![])),
        pty: crate::web::test_pty_manager(),
        relay: Arc::new(WsRelaySink::new()),
        registry: Arc::new(ProjectRegistry::new()),
        acp_catalog: None,
        acp_install: None,
        store: Arc::new(WebStore::open(dir.join("store.json"), StorePolicy::default()).unwrap()),
        state_dir: dir.to_path_buf(),
        allow_remote_writes: false,
        remote_policy: crate::web::host_policy::RemotePolicy::Unrestricted,
        rune_client: crate::web::assets::rune::RuneClient::Off,
    };
    Arc::new(Listeners::with_auth_dir(parts, dir.to_path_buf()).with_cloudflared_for_test(cloudflared))
}

async fn connect_address_live(listeners: &Listeners) -> bool {
    let status = listeners.status().await;
    status.tunnel_running
        && status
            .tunnel
            .is_some_and(|url| url.starts_with(&format!("https://{HOSTNAME}")))
}

async fn wait_until_live(listeners: &Listeners, log: &Path, want_launches: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !(launches(log) == want_launches && connect_address_live(listeners).await) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the Troupe Connect address was not live after {want_launches} launch(es); launches: {}",
            launches(log)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_provisioned_host_brings_its_connect_address_up_without_an_operator_start() {
    let dir = tempfile::tempdir().unwrap();
    provision(dir.path(), false);
    let (binary, log) = fake_cloudflared(dir.path(), false);
    let listeners = listeners(dir.path(), &binary);

    let keeper = spawn(&listeners, TICK);
    wait_until_live(&listeners, &log, 1).await;
    tokio::time::sleep(TICK * 6).await;
    assert_eq!(launches(&log), 1, "a live address is not started again");

    keeper.abort();
    listeners.stop_all().await;
}

#[tokio::test]
async fn cloudflared_exiting_brings_the_connect_address_back() {
    let dir = tempfile::tempdir().unwrap();
    provision(dir.path(), false);
    let (binary, log) = fake_cloudflared(dir.path(), true);
    let listeners = listeners(dir.path(), &binary);

    let keeper = spawn(&listeners, TICK);
    wait_until_live(&listeners, &log, 2).await;

    keeper.abort();
    listeners.stop_all().await;
}

#[tokio::test]
async fn an_operator_stop_keeps_the_connect_address_down_until_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    provision(dir.path(), false);
    let (binary, log) = fake_cloudflared(dir.path(), false);
    let listeners = listeners(dir.path(), &binary);
    let keeper = spawn(&listeners, TICK);
    wait_until_live(&listeners, &log, 1).await;

    listeners.stop_tunnel().await;
    tokio::time::sleep(TICK * 6).await;
    assert_eq!(launches(&log), 1, "a stopped address stays down");
    assert!(!listeners.status().await.tunnel_running);

    listeners.start_tunnel(None).await.unwrap();
    wait_until_live(&listeners, &log, 2).await;

    keeper.abort();
    listeners.stop_all().await;
}

#[tokio::test]
async fn an_end_to_end_encrypted_only_host_never_starts_cloudflared() {
    let dir = tempfile::tempdir().unwrap();
    provision(dir.path(), true);
    let (binary, log) = fake_cloudflared(dir.path(), false);
    let listeners = listeners(dir.path(), &binary);

    let keeper = spawn(&listeners, TICK);
    tokio::time::sleep(TICK * 6).await;
    assert_eq!(launches(&log), 0);
    assert!(!listeners.status().await.tunnel_running);

    keeper.abort();
}

#[test]
fn failed_starts_back_off_to_five_minutes() {
    let secs: Vec<u64> = (1..=6).map(|n| retry_delay(n).as_secs()).collect();
    assert_eq!(secs, vec![15, 30, 60, 120, 300, 300]);
}
