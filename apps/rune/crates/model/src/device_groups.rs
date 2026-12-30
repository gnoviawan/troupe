//! Remote access → Devices in groups (build contract 2026-12-18, data shape 3; React
//! `groupDevices`): the devices in use, the ones not seen in 30 days, the ones still on an old
//! access link (the server token), and a count of the removed ones. The page draws each group as
//! one row instead of one row per device. `src/shared/remote-access/device-groups-vectors.json`
//! holds the cases both clients replay.

use troupe_protocol::ws::{DeviceApproval, DevicePublic};

use crate::device_trust::is_compat_device;

/// A device not seen for longer than this is stale (30 days).
pub const STALE_AFTER_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// The device list split the way Remote access → Devices shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceGroups {
    /// Devices waiting for you (to join or to make changes) whatever their age, and the others
    /// seen in the last 30 days, this device first, then the most recently seen.
    pub active: Vec<DevicePublic>,
    /// Not seen in 30 days, never this device or one waiting for you, so Remove all only revokes
    /// devices History can restore; the most recently seen first.
    pub stale: Vec<DevicePublic>,
    /// Devices on an old access link, whatever their age, the most recently seen first.
    pub legacy: Vec<DevicePublic>,
    /// Revoked or denied devices; History lists them.
    pub removed_count: usize,
}

/// Asking to join, or to make changes: its request shows whatever its age.
fn waits_for_you(device: &DevicePublic) -> bool {
    device.approval == DeviceApproval::Pending || device.changes_requested
}

/// Split `devices` into [`DeviceGroups`] at `now_ms`. Devices seen at the same time keep their
/// input order.
#[must_use]
pub fn group_devices(devices: &[DevicePublic], now_ms: u64, this_device_id: Option<&str>) -> DeviceGroups {
    let is_this = |device: &DevicePublic| this_device_id == Some(device.id.as_str());
    let mut groups = DeviceGroups::default();
    for device in devices {
        if device.revoked || device.approval == DeviceApproval::Rejected {
            groups.removed_count += 1;
        } else if is_compat_device(device) || device.requires_token_rotation {
            groups.legacy.push(device.clone());
        } else if !is_this(device) && !waits_for_you(device) && now_ms.saturating_sub(device.last_seen) > STALE_AFTER_MS {
            groups.stale.push(device.clone());
        } else {
            groups.active.push(device.clone());
        }
    }
    let newest_first = |a: &DevicePublic, b: &DevicePublic| b.last_seen.cmp(&a.last_seen);
    groups.legacy.sort_by(newest_first);
    groups.stale.sort_by(newest_first);
    groups.active.sort_by(|a, b| is_this(b).cmp(&is_this(a)).then_with(|| newest_first(a, b)));
    groups
}

#[cfg(test)]
#[path = "device_groups_tests.rs"]
mod tests;
