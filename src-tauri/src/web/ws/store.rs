//! `store_*` WS handlers (Issue #613, scoped in #1073): server-side generic
//! key-value store read/write/delete behind the degraded-mode
//! `Option<Arc<WebStore>>`, acting for the connection's authenticated
//! identity (the store enforces the key scopes against its `deviceId`).

use troupe_protocol::ws::{
    StoreDeletePayload, StoreMigrateLegacyDevicePayload, StoreMigrateLegacyDeviceReply,
    StoreReadPayload, StoreWritePayload,
};

use super::*;
use crate::telemetry::catalog::{McpSource, TelemetryEvent};
use crate::web::auth::principal::{DEVICE_PENDING_CODE, DEVICE_PENDING_MESSAGE};
use crate::web::auth::registry::{Access, Approval, DeviceOrigin};
use crate::web::mcp_registry;
use crate::web::store::{
    is_valid_legacy_device_id, unix_ms, Precondition, StoreError, WriteOutcome,
    STORE_VALUE_MAX_BYTES,
};
use crate::web::watch::publish_store;

// --- Issue #613: server-side generic key-value store -------------------------

/// Shared `store_*` key validation (CAP-11): an empty or whitespace-only key
/// is a `VALIDATION_ERROR`; the connection stays open and the store is never
/// touched. Returns the error reply to send, or `None` when the key is valid.
pub(super) fn validate_store_key(id: &str, key: &str) -> Option<WsReply> {
    if key.trim().is_empty() {
        return Some(WsReply::err_with_code(
            id,
            "VALIDATION_ERROR",
            "key must be non-empty",
        ));
    }
    if key.len() > 1024 {
        return Some(WsReply::err_with_code(
            id,
            "VALIDATION_ERROR",
            "key too long",
        ));
    }
    None
}

fn malformed(id: String, request: &str, wants: &str, error: serde_json::Error) -> WsReply {
    WsReply::err_with_code(
        id,
        "VALIDATION_ERROR",
        format!("malformed {request} payload (want {wants}): {error}"),
    )
}

/// The store and the caller's identity, or the error reply when either is
/// missing (degraded store; a request that somehow ran before `authenticate`).
fn store_and_identity(
    id: &str,
    store: Option<&Arc<WebStore>>,
    identity: Option<&ClientIdentity>,
) -> Result<(Arc<WebStore>, ClientIdentity), Box<WsReply>> {
    let Some(store) = store.cloned() else {
        return Err(Box::new(WsReply::err_with_code(
            id,
            "STORE_UNAVAILABLE",
            "server store is unavailable",
        )));
    };
    let Some(identity) = identity.cloned() else {
        return Err(Box::new(WsReply::err(
            id,
            WsErrorCode::Unauthorized,
            "store requests need an authenticated connection",
        )));
    };
    Ok((store, identity))
}

/// Map a store failure to its stable code. `io_code` names an IO failure of
/// the calling operation.
fn store_error_reply(id: String, error: StoreError, io_code: &str) -> WsReply {
    let code = match &error {
        StoreError::Unavailable => "STORE_UNAVAILABLE",
        StoreError::Scope(_) => "STORE_KEY_SCOPE",
        StoreError::BaseRequired => "STORE_BASE_REQUIRED",
        StoreError::CasFailed(_) => "STORE_CAS_FAILED",
        StoreError::PartitionFull { .. } => "STORE_PARTITION_FULL",
        StoreError::Invalid(_) => "VALIDATION_ERROR",
        StoreError::AlreadyClaimed(_) => "STORE_LEGACY_ALREADY_CLAIMED",
        StoreError::Io(io) => {
            tracing::warn!("store operation failed ({io_code}): {io}");
            return WsReply::err_with_code(id, io_code, format!("store operation failed: {error}"));
        }
    };
    WsReply::err_with_code(id, code, error.to_string())
}

/// A request that arrived over the desktop carrier first lets its device take
/// over the pending plugin-store import, so it never sees a store that lacks
/// the keys about to be imported. Other carriers never claim it.
fn claim_for_desktop(
    store: &WebStore,
    identity: &ClientIdentity,
    carrier: Carrier,
    now_ms: u64,
) -> Result<(), StoreError> {
    if carrier == Carrier::Ipc {
        store.claim_desktop_import(identity, now_ms)
    } else {
        Ok(())
    }
}

fn task_failed(id: String, code: &str, error: tokio::task::JoinError) -> WsReply {
    tracing::warn!("store task failed: {error}");
    WsReply::err_with_code(id, code, format!("store task failed: {error}"))
}

/// `store_read` → `WebStore::read`. Reply = `{ value: <json | null>,
/// revision, clientInstanceId }` (`revision` 0 = absent). Degrade-mode
/// (`store: None`) returns `STORE_UNAVAILABLE`.
pub(super) async fn handle_store_read(
    id: String,
    payload: &Value,
    store: Option<&Arc<WebStore>>,
    identity: Option<&ClientIdentity>,
    carrier: Carrier,
) -> WsReply {
    let parsed: StoreReadPayload = match serde_json::from_value(payload.clone()) {
        Ok(p) => p,
        Err(e) => return malformed(id, "store_read", "key", e),
    };
    let (store, identity) = match store_and_identity(&id, store, identity) {
        Ok(pair) => pair,
        Err(reply) => return *reply,
    };
    if let Some(reply) = validate_store_key(&id, &parsed.key) {
        return reply;
    }
    let result = tokio::task::spawn_blocking(move || {
        let now_ms = unix_ms();
        claim_for_desktop(&store, &identity, carrier, now_ms)?;
        store.read(&parsed.key, &identity, now_ms)
    })
    .await;
    match result {
        Ok(Ok(stamped)) => WsReply::ok(
            id,
            Some(json!({
                "value": stamped.value,
                "revision": stamped.revision,
                "clientInstanceId": stamped.client_instance_id,
            })),
        ),
        Ok(Err(error)) => store_error_reply(id, error, "STORE_UNAVAILABLE"),
        Err(join_err) => task_failed(id, "STORE_UNAVAILABLE", join_err),
    }
}

/// Clients save the servers they install from the catalog as part of the whole
/// list, so an install is counted here, once the list is stored.
fn write_value(
    store: &WebStore,
    key: &str,
    value: Value,
    precondition: Precondition,
    identity: &ClientIdentity,
    now_ms: u64,
) -> Result<WriteOutcome, StoreError> {
    let is_mcp_list = key == mcp_registry::STORE_KEY;
    let previous = if is_mcp_list { store.peek(key)? } else { None };
    let outcome = store.write(key, value, precondition, identity, now_ms)?;
    if let (true, WriteOutcome::Shared { value, .. }) = (is_mcp_list, &outcome) {
        for _ in 0..mcp_registry::catalog_installs(previous.as_ref(), value) {
            crate::telemetry::record(TelemetryEvent::McpInstalled {
                source: McpSource::Registry,
            });
        }
    }
    Ok(outcome)
}

/// `store_write` → `WebStore::write` (atomic replace). Reply = `{ revision }`
/// for a device key, `{ value, revision, merged }` for a shared key.
pub(super) async fn handle_store_write(
    id: String,
    payload: &Value,
    store: Option<&Arc<WebStore>>,
    identity: Option<&ClientIdentity>,
    carrier: Carrier,
    relay: &Arc<WsRelaySink>,
) -> WsReply {
    let parsed: StoreWritePayload = match serde_json::from_value(payload.clone()) {
        Ok(p) => p,
        Err(e) => return malformed(id, "store_write", "key + value", e),
    };
    let (store, identity) = match store_and_identity(&id, store, identity) {
        Ok(pair) => pair,
        Err(reply) => return *reply,
    };
    if let Some(reply) = validate_store_key(&id, &parsed.key) {
        return reply;
    }
    // CAP-11: reject an oversized value before it reaches the store — the
    // on-disk file stays untouched. Measured on the serialized JSON bytes.
    let value_len = match serde_json::to_vec(&parsed.value) {
        Ok(bytes) => bytes.len(),
        Err(e) => {
            return WsReply::err_with_code(
                id,
                "VALIDATION_ERROR",
                format!("unserializable store value: {e}"),
            )
        }
    };
    if value_len > STORE_VALUE_MAX_BYTES {
        return WsReply::err_with_code(
            id,
            "STORE_VALUE_TOO_LARGE",
            format!("value is {value_len} bytes (max {STORE_VALUE_MAX_BYTES})"),
        );
    }
    let precondition = Precondition {
        base_revision: parsed.base_revision,
        expected: parsed.expected,
        command_id: parsed.command_id,
    };
    let watched = (store.clone(), parsed.key.clone(), identity.clone());
    let result = tokio::task::spawn_blocking(move || {
        let now_ms = unix_ms();
        claim_for_desktop(&store, &identity, carrier, now_ms)?;
        write_value(&store, &parsed.key, parsed.value, precondition, &identity, now_ms)
    })
    .await;
    match result {
        Ok(Ok(WriteOutcome::Device { revision })) => {
            publish_store(relay, &watched.0, &watched.1, &watched.2);
            WsReply::ok(id, Some(json!({ "revision": revision })))
        }
        Ok(Ok(WriteOutcome::Shared {
            value,
            revision,
            merged,
        })) => {
            publish_store(relay, &watched.0, &watched.1, &watched.2);
            WsReply::ok(
                id,
                Some(json!({ "value": value, "revision": revision, "merged": merged })),
            )
        }
        Ok(Err(error)) => store_error_reply(id, error, "STORE_WRITE_FAILED"),
        Err(join_err) => task_failed(id, "STORE_WRITE_FAILED", join_err),
    }
}

/// `store_delete` → `WebStore::delete`. Reply = `{ existed: bool }`.
pub(super) async fn handle_store_delete(
    id: String,
    payload: &Value,
    store: Option<&Arc<WebStore>>,
    identity: Option<&ClientIdentity>,
    carrier: Carrier,
    relay: &Arc<WsRelaySink>,
) -> WsReply {
    let parsed: StoreDeletePayload = match serde_json::from_value(payload.clone()) {
        Ok(p) => p,
        Err(e) => return malformed(id, "store_delete", "key", e),
    };
    let (store, identity) = match store_and_identity(&id, store, identity) {
        Ok(pair) => pair,
        Err(reply) => return *reply,
    };
    if let Some(reply) = validate_store_key(&id, &parsed.key) {
        return reply;
    }
    let precondition = Precondition {
        base_revision: parsed.base_revision,
        expected: parsed.expected,
        command_id: parsed.command_id,
    };
    let watched = (store.clone(), parsed.key.clone(), identity.clone());
    let result = tokio::task::spawn_blocking(move || {
        let now_ms = unix_ms();
        claim_for_desktop(&store, &identity, carrier, now_ms)?;
        store.delete(&parsed.key, precondition, &identity, now_ms)
    })
    .await;
    match result {
        Ok(Ok(existed)) => {
            if existed {
                publish_store(relay, &watched.0, &watched.1, &watched.2);
            }
            WsReply::ok(id, Some(json!({ "existed": existed })))
        }
        Ok(Err(error)) => store_error_reply(id, error, "STORE_DELETE_FAILED"),
        Err(join_err) => task_failed(id, "STORE_DELETE_FAILED", join_err),
    }
}

/// `store_migrate_legacy_device` → `WebStore::migrate_legacy_device`.
///
/// Accepted ONLY on an approved full-control signed v2 device socket that also
/// presents the host's still-valid legacy shared auth token and has a
/// server-recorded `legacy_device_id` bound at legacy-token enrollment. Copies
/// every key under `device/<recordedLegacyDeviceId>/` into
/// `device/<v2DeviceId>/` without overwriting existing v2 keys and records a
/// durable single-claim marker keyed by `recordedLegacyDeviceId` in one atomic
/// write.
pub(super) async fn handle_store_migrate_legacy_device(
    id: String,
    payload: &Value,
    env: &HandlerEnv,
) -> WsReply {
    let parsed: StoreMigrateLegacyDevicePayload = match serde_json::from_value(payload.clone()) {
        Ok(p) => p,
        Err(e) => return malformed(id, "store_migrate_legacy_device", "legacyToken", e),
    };
    let (store, identity) = match store_and_identity(&id, env.store.as_ref(), env.identity.get()) {
        Ok(pair) => pair,
        Err(reply) => return *reply,
    };
    let Some((signed_device_id, access, approval)) =
        env.principal.get().and_then(|principal| principal.signed_device())
    else {
        return WsReply::err_with_code(
            id,
            "AUTH_NOT_A_DEVICE",
            "legacy device store migration requires an approved signed device connection",
        );
    };
    if !matches!(approval, Approval::Approved) {
        return WsReply::err_with_code(id, DEVICE_PENDING_CODE, DEVICE_PENDING_MESSAGE);
    }
    if !matches!(access, Access::FullControl) {
        return WsReply::err(
            id,
            WsErrorCode::Forbidden,
            "legacy device store migration requires full-control device access",
        );
    }
    if signed_device_id != identity.device_id {
        return WsReply::err(
            id,
            WsErrorCode::Forbidden,
            "authenticated device identity mismatch",
        );
    }
    let Some(gate) = env.web_auth.as_deref() else {
        return WsReply::err(
            id,
            WsErrorCode::Unauthorized,
            "legacy shared auth token is not active on this host",
        );
    };
    if !gate.accepts(&parsed.legacy_token) {
        // Boundary log: never log the presented token.
        warn!(
            target: "termul::web::ws",
            request_id = %id,
            device_id = %ClientIdentity::log_label(&identity.device_id),
            "store_migrate_legacy_device refused: invalid or missing legacy auth token"
        );
        return WsReply::err(
            id,
            WsErrorCode::Unauthorized,
            "invalid or missing legacy auth token",
        );
    }
    let Some(remote_auth) = env.remote_auth() else {
        return WsReply::err_with_code(
            id,
            "AUTH_UNAVAILABLE",
            "device registry is unavailable",
        );
    };
    let Some(device) = remote_auth.device(&identity.device_id) else {
        return WsReply::err_with_code(
            id,
            "AUTH_NOT_A_DEVICE",
            "authenticated device was not found in the registry",
        );
    };
    let Some(legacy_device_id) = device.legacy_device_id.filter(|legacy| {
        device.origin == DeviceOrigin::LegacyEnrolled && is_valid_legacy_device_id(legacy)
    }) else {
        warn!(
            target: "termul::web::ws",
            request_id = %id,
            device_id = %ClientIdentity::log_label(&identity.device_id),
            "store_migrate_legacy_device refused: device has no recorded legacy store partition"
        );
        return WsReply::err_with_code(
            id,
            "STORE_NO_LEGACY_DEVICE",
            "this device has no recorded legacy store partition",
        );
    };

    let carrier = env.carrier;
    let legacy_label = ClientIdentity::log_label(&legacy_device_id);
    let target_label = ClientIdentity::log_label(&identity.device_id);
    let store_for_watch = Arc::clone(&store);
    let identity_for_watch = identity.clone();

    let result = tokio::task::spawn_blocking(move || {
        let now_ms = unix_ms();
        claim_for_desktop(&store, &identity, carrier, now_ms)?;
        store.migrate_legacy_device(&legacy_device_id, &identity, now_ms)
    })
    .await;

    match result {
        Ok(Ok(outcome)) => {
            for key in &outcome.copied_keys {
                publish_store(&env.relay, &store_for_watch, key, &identity_for_watch);
            }
            info!(
                target: "termul::web::store",
                from_device_id = %legacy_label,
                to_device_id = %target_label,
                already_done = outcome.already_done,
                copied = outcome.copied,
                skipped = outcome.skipped,
                "legacy device store partition migration completed"
            );
            ok_with_payload(
                id,
                &StoreMigrateLegacyDeviceReply {
                    done: true,
                    already_done: outcome.already_done,
                    copied: outcome.copied,
                    skipped: outcome.skipped,
                },
            )
        }
        Ok(Err(error)) => store_error_reply(id, error, "STORE_WRITE_FAILED"),
        Err(join_err) => task_failed(id, "STORE_WRITE_FAILED", join_err),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
