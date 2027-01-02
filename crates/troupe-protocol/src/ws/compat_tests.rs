//! Mixed-version properties of the `/ws` contract (#3012, P1.1).
//!
//! A phone or a remote Rune client often runs a different Troupe version
//! than the host it talks to. These properties pin the rules that let an
//! older and a newer side keep understanding each other when a fix adds a
//! field or a name.

use proptest::prelude::*;
use serde_json::{json, Value};

use super::{ConnectLinkStatus, DeleteSessionPayload};
use crate::ws;

fn opt<T: std::fmt::Debug + Clone + 'static>(
    inner: impl Strategy<Value = T> + 'static,
) -> impl Strategy<Value = Option<T>> {
    proptest::option::of(inner)
}

fn connect_link_status() -> impl Strategy<Value = ConnectLinkStatus> {
    (
        (
            any::<bool>(),
            ".*",
            ".*",
            ".*",
            any::<bool>(),
            ".*",
            any::<bool>(),
        ),
        (
            opt(any::<u64>()),
            opt(".*"),
            opt(".*"),
            opt(".*"),
            opt(any::<u32>()),
            opt(any::<u32>()),
            opt(".*"),
        ),
        any::<bool>(),
    )
        .prop_map(
            |(
                (
                    linked,
                    connect_url,
                    host_id,
                    display_name,
                    e2ee_only,
                    workspace_root,
                    relay_connected,
                ),
                (
                    github_user_id,
                    github_login,
                    managed_hostname,
                    plan,
                    max_hosts,
                    active_hosts,
                    last_error,
                ),
                link_lost,
            )| ConnectLinkStatus {
                linked,
                connect_url,
                host_id,
                display_name,
                e2ee_only,
                workspace_root,
                relay_connected,
                github_user_id,
                github_login,
                managed_hostname,
                plan,
                max_hosts,
                active_hosts,
                last_error,
                link_lost,
            },
        )
}

proptest! {
    /// Any link status survives a trip through JSON unchanged.
    #[test]
    fn connect_link_status_round_trips(status in connect_link_status()) {
        let wire = serde_json::to_value(&status).unwrap();
        let back: ConnectLinkStatus = serde_json::from_value(wire).unwrap();
        prop_assert_eq!(back, status);
    }

    /// From cffba6c78 (#2987): a host from before `linkLost` existed sends no
    /// such key. A newer client must still read its status, as "not lost".
    #[test]
    fn connect_link_status_from_an_older_host_reads_as_not_lost(status in connect_link_status()) {
        let mut wire = serde_json::to_value(&status).unwrap();
        wire.as_object_mut().unwrap().remove("linkLost");
        let back: ConnectLinkStatus = serde_json::from_value(wire).unwrap();
        prop_assert!(!back.link_lost);
        prop_assert_eq!(back, ConnectLinkStatus { link_lost: false, ..status });
    }

    /// Any `delete_session` payload survives a trip through JSON unchanged.
    #[test]
    fn delete_session_payload_round_trips(session_id in ".*", only_if_empty in any::<bool>()) {
        let payload = DeleteSessionPayload { session_id, only_if_empty };
        let wire = serde_json::to_value(&payload).unwrap();
        let back: DeleteSessionPayload = serde_json::from_value(wire).unwrap();
        prop_assert_eq!(back, payload);
    }

    /// From f19ff59df (#2664): `DeleteSessionPayload` denies unknown fields,
    /// so a host from before `onlyIfEmpty` rejects any request that carries
    /// it. A plain delete from a newer client must stay byte-for-byte the
    /// old shape, so older hosts keep accepting it.
    #[test]
    fn plain_delete_session_keeps_the_old_wire_shape(session_id in ".*") {
        let payload = DeleteSessionPayload { session_id: session_id.clone(), only_if_empty: false };
        prop_assert_eq!(serde_json::to_value(&payload).unwrap(), json!({ "sessionId": session_id }));
    }

    /// The reverse direction of f19ff59df: a request from an older client
    /// (no `onlyIfEmpty`) is a plain delete, never an empty-only one.
    #[test]
    fn delete_session_from_an_older_client_is_a_plain_delete(session_id in ".*") {
        let wire: Value = json!({ "sessionId": session_id });
        let back: DeleteSessionPayload = serde_json::from_value(wire).unwrap();
        prop_assert!(!back.only_if_empty);
    }
}

/// A strict request with only what it must have, read and written again.
fn plain<T: serde::Serialize + serde::de::DeserializeOwned>(fields: Value) -> (&'static str, Value, Value) {
    let name = std::any::type_name::<T>().rsplit("::").next().unwrap();
    let request: T = serde_json::from_value(fields.clone())
        .unwrap_or_else(|error| panic!("{name}: an older client does not send this: {error}"));
    (name, serde_json::to_value(request).unwrap(), fields)
}

/// A host refuses a strict request that has a field it doesn't know, or lacks one it needs. So a
/// new option stays off the wire at its default, or no action of that kind would work with a host
/// that has not been updated yet.
///
/// Fails after a change here: give the new field a default and leave it out when it has that. Only
/// a new kind of request gets a new row.
#[test]
fn a_strict_request_at_its_defaults_has_only_its_first_fields() {
    let requests = [
        plain::<ws::DeleteSessionPayload>(json!({ "sessionId": "s" })),
        plain::<ws::RecordAgentSwitchPayload>(
            json!({ "sessionId": "s", "fromConfigId": "a", "toConfigId": "b", "newSessionId": "t", "summaryText": "x" }),
        ),
        plain::<ws::ChatReadMark>(json!({ "sessionId": "s", "seq": 1 })),
        plain::<ws::SteerPromptPayload>(json!({ "agentId": "a", "sessionId": "s" })),
        plain::<ws::ForkSessionPayload>(json!({ "agentId": "a", "sessionId": "s" })),
        plain::<ws::StoreReadPayload>(json!({ "key": "k" })),
        plain::<ws::StoreWritePayload>(json!({ "key": "k", "value": null })),
        plain::<ws::StoreDeletePayload>(json!({ "key": "k" })),
        plain::<ws::StoreMigrateLegacyDevicePayload>(json!({ "legacyToken": "t" })),
        plain::<ws::AddProjectPayload>(json!({ "id": "p", "name": "n", "path": "/p", "color": "blue" })),
        plain::<ws::UpdateProjectPayload>(json!({ "projectId": "p" })),
        plain::<ws::RemoveProjectPayload>(json!({ "projectId": "p" })),
        plain::<ws::PairingCreatePayload>(json!({ "access": "view-only" })),
        plain::<ws::DevicesListPayload>(json!({})),
        plain::<ws::DevicesRevokePayload>(json!({ "deviceId": "d" })),
        plain::<ws::DevicesApprovePayload>(json!({ "deviceId": "d", "approvalCode": "1", "access": "view-only" })),
        plain::<ws::DevicesSetAccessPayload>(json!({ "deviceId": "d", "access": "view-only" })),
        plain::<ws::DeviceSetCanApprovePayload>(json!({ "deviceId": "d", "canApprove": true })),
        plain::<ws::DevicesRequestChangesPayload>(json!({})),
        plain::<ws::DevicesRejectPayload>(json!({ "deviceId": "d" })),
        plain::<ws::DevicesRestorePayload>(json!({ "deviceId": "d" })),
        plain::<ws::DevicesForgetPayload>(json!({ "deviceId": "d" })),
    ];
    let mut tested = Vec::new();
    for (name, written, fields) in requests {
        assert_eq!(written, fields, "{name}");
        tested.push(name.to_owned());
    }
    let schema = crate::schema::protocol_schema();
    let types = schema["$defs"].as_object().unwrap().iter();
    let mut strict: Vec<String> =
        types.filter(|(_, schema)| schema["additionalProperties"] == json!(false)).map(|(name, _)| name.clone()).collect();
    tested.sort_unstable();
    strict.sort_unstable();
    assert_eq!(tested, strict, "every strict request has a row");
}
