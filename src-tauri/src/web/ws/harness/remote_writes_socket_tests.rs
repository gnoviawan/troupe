//! Turning "Allow full control" off ends the write access of an already-open
//! remote `/ws` socket (#2842 review): capabilities are resolved once per
//! socket, so the host closes it with the 1012 reconnect close and the
//! reconnect is view-only.

use std::net::SocketAddr;

use agent_client_protocol::schema::v1::StopReason;

use super::carrier::Peer;
use super::wire::request;
use super::*;
use crate::acp::manager::FakeTurn;
use crate::web::store::{StorePolicy, WebStore};

fn remote_peer() -> SocketAddr {
    SocketAddr::from(([203, 0, 113, 7], 50_000))
}

fn host() -> Host {
    Host::new(|acp, sessions| {
        acp.install_test_agent_with_turns(
            AgentId(AGENT.to_string()),
            sessions,
            (0..2).map(|_| FakeTurn::Stop(StopReason::EndTurn)).collect(),
            false,
        );
    })
}

fn listeners(host: &Host, dir: &std::path::Path) -> Arc<crate::web::listeners_api::Listeners> {
    let store = Arc::new(WebStore::open(dir.join("remote-writes-store.json"), StorePolicy::default()).unwrap());
    Arc::new(crate::web::listeners_api::Listeners::new(crate::web::listeners_api::ListenerParts {
        acp: Arc::clone(&host.state.acp),
        pty: Arc::clone(&host.state.pty),
        relay: Arc::clone(&host.relay),
        registry: Arc::clone(&host.state.registry),
        acp_catalog: None,
        acp_install: None,
        store,
        state_dir: dir.to_path_buf(),
        // Started without --allow-remote-writes; the owner turns it on live.
        allow_remote_writes: false,
        remote_policy: crate::web::host_policy::RemotePolicy::Unrestricted,
        rune_client: crate::web::assets::rune::RuneClient::Off,
    }))
}

async fn authenticate_remote(host: &Host) -> Peer {
    let mut peer = host.connect_from(remote_peer()).peer;
    let reply = request(&mut peer, "auth", "authenticate", super::wire::authenticate_payload()).await;
    assert_eq!(reply["ok"], true, "remote authenticate refused: {reply}");
    peer
}

async fn write_request(peer: &mut Peer, id: &str) -> Value {
    request(peer, id, "store_migrate_legacy_device", json!({ "legacyToken": "not-a-token" })).await
}

#[tokio::test(start_paused = true)]
async fn turning_allow_full_control_off_closes_a_live_remote_write_socket() {
    crate::web::remote_writes::reset_for_test();
    let dir = tempfile::tempdir().unwrap();
    let host = host();
    let listeners = listeners(&host, dir.path());
    listeners.set_remote_writes(true).await.expect("turn Allow full control on");

    let mut remote = authenticate_remote(&host).await;
    let before = write_request(&mut remote, "write-before").await;
    assert_ne!(before["err"]["code"], json!("forbidden"), "the remote socket holds write while the switch is on: {before}");
    // Step past one watchdog tick so a close inside the window below can only
    // come from the switch, not from the one-second device watchdog.
    remote.read_for(Duration::from_millis(1_100)).await;

    listeners.set_remote_writes(false).await.expect("turn Allow full control off");
    let close = tokio::time::timeout(Duration::from_millis(500), remote.wait_close()).await;
    assert_eq!(
        close.expect("turning the switch off must close the remote write socket at once"),
        Some((1012, "DEVICE_ACCESS_CHANGED".to_string())),
    );

    // The reconnect re-resolves its capabilities under the new value.
    let mut again = authenticate_remote(&host).await;
    let after = write_request(&mut again, "write-after").await;
    assert_eq!(after["err"]["code"], json!("forbidden"), "{after}");
    crate::web::remote_writes::reset_for_test();
}

#[tokio::test(start_paused = true)]
async fn turning_allow_full_control_off_leaves_a_local_socket_open() {
    crate::web::remote_writes::reset_for_test();
    let dir = tempfile::tempdir().unwrap();
    let host = host();
    let listeners = listeners(&host, dir.path());
    listeners.set_remote_writes(true).await.expect("turn Allow full control on");

    let mut local = host.connect().peer;
    let reply = request(&mut local, "auth", "authenticate", super::wire::authenticate_payload()).await;
    assert_eq!(reply["ok"], true, "{reply}");

    listeners.set_remote_writes(false).await.expect("turn Allow full control off");
    local.read_for(Duration::from_millis(1_500)).await;
    let after = write_request(&mut local, "local-write-after").await;
    assert_ne!(after["err"]["code"], json!("forbidden"), "a loopback socket never depended on the switch: {after}");
    crate::web::remote_writes::reset_for_test();
}
