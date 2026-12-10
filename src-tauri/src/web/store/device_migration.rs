//! Atomic one-shot migration of a legacy browser device partition
//! (`device/<legacyDeviceId>/*`) into an enrolled v2 device partition
//! (`device/<v2DeviceId>/*`).
//!
//! Because clients cannot enumerate the host store, the host copies every key
//! under `device/<legacyDeviceId>/` into `device/<v2DeviceId>/` without
//! overwriting any key the v2 partition already holds, and records a durable
//! single-claim marker keyed by `legacyDeviceId` inside
//! `host.migratedDevicePartitions` in the same atomic file write. A second call
//! from the same claiming v2 device is an idempotent no-op (so keys the user
//! later deletes from the v2 partition can never resurrect), while any second
//! v2 device trying to claim the same `legacyDeviceId` is refused.

use super::records::{MigratedDevicePartition, Record};
use super::scope::device_prefix;
use super::{StoreError, WebStore};
use crate::web::ws::{ClientIdentity, MAX_CLIENT_ID_LEN};

/// Outcome of [`WebStore::migrate_legacy_device`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceMigrationOutcome {
    /// `true` when this v2 device already claimed `legacyDeviceId` earlier (no
    /// keys copied, no disk write).
    pub already_done: bool,
    /// Number of legacy keys copied into the v2 partition.
    pub copied: u64,
    /// Number of legacy keys skipped because the v2 partition already held them.
    pub skipped: u64,
    /// Full destination keys (`device/<v2DeviceId>/…`) written by this call, for
    /// watch fan-out.
    pub copied_keys: Vec<String>,
}

/// Validate a legacy device id before scanning its `device/<id>/` prefix.
#[must_use]
pub fn is_valid_legacy_device_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CLIENT_ID_LEN
        && !id.contains('/')
        && !id.chars().any(char::is_control)
}

impl WebStore {
    /// Atomically copy every key under `device/<legacy_device_id>/` into
    /// `device/<identity.device_id>/` without overwriting existing destination
    /// keys, and record a durable single-claim marker keyed by
    /// `legacy_device_id` in one file write.
    pub fn migrate_legacy_device(
        &self,
        legacy_device_id: &str,
        identity: &ClientIdentity,
        now_ms: u64,
    ) -> Result<DeviceMigrationOutcome, StoreError> {
        if !is_valid_legacy_device_id(legacy_device_id) {
            return Err(StoreError::Invalid(format!(
                "legacyDeviceId must be non-empty, at most {MAX_CLIENT_ID_LEN} bytes, and contain no '/' or control characters"
            )));
        }
        let Some(legacy_prefix) = device_prefix(legacy_device_id) else {
            return Err(StoreError::Invalid(
                "legacyDeviceId has no valid device partition".to_string(),
            ));
        };
        let Some(target_prefix) = device_prefix(&identity.device_id) else {
            return Err(StoreError::Scope(
                "authenticated deviceId has no valid device partition".to_string(),
            ));
        };

        self.with_state(|state| {
            self.enter(state, identity, now_ms)?;
            if let Some(claim) = state.host.migrated_device_partitions.get(legacy_device_id) {
                if claim.to_device_id == identity.device_id {
                    return Ok(DeviceMigrationOutcome {
                        already_done: true,
                        copied: 0,
                        skipped: 0,
                        copied_keys: Vec::new(),
                    });
                }
                return Err(StoreError::AlreadyClaimed(
                    "legacy device partition has already been claimed by another device"
                        .to_string(),
                ));
            }

            let mut next = state.clone();
            let mut copied_keys = Vec::new();
            let mut skipped = 0u64;

            if legacy_device_id != identity.device_id {
                let legacy_entries: Vec<(String, Record)> = next
                    .data
                    .range(legacy_prefix.clone()..)
                    .take_while(|(key, _)| key.starts_with(&legacy_prefix))
                    .map(|(key, record)| (key.clone(), record.clone()))
                    .collect();

                for (legacy_key, legacy_record) in legacy_entries {
                    let logical = &legacy_key[legacy_prefix.len()..];
                    if logical.is_empty() {
                        continue;
                    }
                    let target_key = format!("{target_prefix}{logical}");
                    if next.data.contains_key(&target_key) {
                        skipped += 1;
                        continue;
                    }
                    next.data.insert(
                        target_key.clone(),
                        Record {
                            v: legacy_record.v,
                            rev: 1,
                            cid: identity.client_instance_id.clone(),
                            cmd: None,
                            fields: None,
                        },
                    );
                    copied_keys.push(target_key);
                }

                if !copied_keys.is_empty() {
                    let used = next.partition_bytes(&target_prefix);
                    if used as u64 > self.policy.partition_byte_budget {
                        return Err(StoreError::PartitionFull {
                            used,
                            budget: self.policy.partition_byte_budget,
                        });
                    }
                }
            }

            next.host.migrated_device_partitions.insert(
                legacy_device_id.to_string(),
                MigratedDevicePartition {
                    to_device_id: identity.device_id.clone(),
                    at_ms: now_ms,
                },
            );
            next.persist(&self.path, &self.extra, now_ms)?;
            *state = next;

            Ok(DeviceMigrationOutcome {
                already_done: false,
                copied: copied_keys.len() as u64,
                skipped,
                copied_keys,
            })
        })
    }
}
