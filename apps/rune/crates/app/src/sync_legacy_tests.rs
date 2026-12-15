//! `store_migrate_legacy_device` (`runLegacyPartitionMigration`, `web-persistence-api.ts`): a
//! browser with the host's token asks the host to copy the device keys it saved under its
//! claimed id to the id a signed authenticate gives it, before it reads any.

use client::ws::{AuthenticatedReply, Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{AuthDevice, DeviceAccess, DeviceApproval, WsRequestType};

use crate::State;
use crate::sync::Pending;

const KEY: &str = "projects/p-a/command-history";

fn config(token: Option<&str>) -> client::Config {
    client::Config {
        base_url: "http://host".into(),
        token: token.map(str::to_owned),
        device_id: "claimed".into(),
        client_instance_id: "tab".into(),
        seed: 1,
        host_local: None,
        device: None,
        expected_host_id: None,
    }
}

fn signed(access: DeviceAccess, approval: DeviceApproval) -> AuthenticatedReply {
    AuthenticatedReply {
        device: Some(AuthDevice { id: "host-dev".into(), approval, access }),
        ..Default::default()
    }
}

/// A fresh link under the claimed id that read the history before its socket authenticated.
fn early_read(token: Option<&str>) -> State {
    let mut s = State::default();
    s.first_run.config = Some(config(token));
    s.session.device_id = "claimed".into();
    s.begin();
    let key = s.device_key(KEY);
    s.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::ReadHistory("p-a".into()));
    s.session.sync.sent.clear();
    s
}

/// The keys of the store reads sent since the last clear.
fn read_keys(s: &State) -> Vec<String> {
    calls(s, WsRequestType::StoreRead).iter().map(|(_, p)| p["key"].as_str().unwrap().to_owned()).collect()
}

fn calls(s: &State, want: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind, payload, .. } if *kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_signed_device_with_the_token_copies_its_old_keys_before_it_reads_under_the_new_id() {
    let mut s = early_read(Some("host-token"));
    s.apply(Output::Authenticated(signed(DeviceAccess::FullControl, DeviceApproval::Approved)));
    let migrate = calls(&s, WsRequestType::StoreMigrateLegacyDevice);
    assert_eq!(migrate.len(), 1, "the copy is asked once");
    assert_eq!(migrate[0].1, json!({ "legacyToken": "host-token" }));
    assert!(calls(&s, WsRequestType::StoreRead).is_empty(), "the read waits for the copy");
    // A read asked while the copy runs waits too.
    let key = s.device_key("workspace/p-a");
    s.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::ReadLayout);
    assert!(calls(&s, WsRequestType::StoreRead).is_empty());

    s.apply(Output::Reply {
        call: migrate[0].0,
        result: Ok(Some(json!({ "done": true, "alreadyDone": false, "copied": 1, "skipped": 0 }))),
    });
    let keys = read_keys(&s);
    for want in ["device/host-dev/projects/p-a/command-history", "device/host-dev/workspace/p-a"] {
        assert!(keys.iter().any(|k| k == want), "{want} goes under the host's id once the copy is answered: {keys:?}");
    }
    assert!(keys.iter().all(|k| k.starts_with("device/host-dev/")), "{keys:?}");
}

#[test]
fn a_refused_copy_still_lets_the_reads_go() {
    let mut s = early_read(Some("host-token"));
    s.apply(Output::Authenticated(signed(DeviceAccess::FullControl, DeviceApproval::Approved)));
    let call = calls(&s, WsRequestType::StoreMigrateLegacyDevice)[0].0;
    s.apply(Output::Reply {
        call,
        result: Err(troupe_protocol::ws::WsError {
            code: "STORE_NO_LEGACY_DEVICE".into(),
            message: "no recorded legacy store partition".into(),
            details: None
        }),
    });
    let keys = read_keys(&s);
    assert!(keys.iter().any(|k| k == "device/host-dev/projects/p-a/command-history"), "{keys:?}");
}

#[test]
fn no_token_a_view_only_device_or_a_pending_one_asks_for_no_copy() {
    for (token, access, approval) in [
        (None, DeviceAccess::FullControl, DeviceApproval::Approved),
        (Some("host-token"), DeviceAccess::ViewOnly, DeviceApproval::Approved),
        (Some("host-token"), DeviceAccess::FullControl, DeviceApproval::Pending),
    ] {
        let mut s = early_read(token);
        s.apply(Output::Authenticated(signed(access, approval)));
        assert!(calls(&s, WsRequestType::StoreMigrateLegacyDevice).is_empty());
        let keys = read_keys(&s);
        assert!(keys.iter().any(|k| k == "device/host-dev/projects/p-a/command-history"), "the read goes at once: {keys:?}");
    }
}
