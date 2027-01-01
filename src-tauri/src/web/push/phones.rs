//! Which device is a phone.
//!
//! A host knows of a device only what it said when it paired, and that is its
//! name: "Safari on iPhone", "Chrome on Android". An iPad is no phone, and a
//! tablet with Android cannot be told from one.

use super::dispatcher::{device_is_eligible, push_file_exists};
use super::events::{now, Event};
use super::subscriptions::Stored;
use crate::web::auth::principal::RemoteAuth;

const PHONES: [&str; 2] = ["iPhone", "Android"];

/// Whether a push for `event` goes to a phone, which may have asked for some
/// kinds only.
pub(crate) fn gets(event: &Event) -> bool {
    let Some(dir) = event
        .state_dir
        .as_deref()
        .filter(|dir| push_file_exists(dir))
    else {
        return false;
    };
    let Ok(auth) = RemoteAuth::shared(dir.to_path_buf()) else {
        return false;
    };
    let host = auth.host();
    let registry = auth.registry.read();
    let Ok(stored) = Stored::load(&auth.storage_dir, host.generation) else {
        return false;
    };
    let is_phone = |id: &str| {
        let mut devices = registry.devices.iter();
        let device = devices.find(|device| device.id == id);
        device.is_some_and(|device| PHONES.iter().any(|phone| device.name.contains(phone)))
    };
    let subscriptions = stored.active_at(&registry, now());
    subscriptions.iter().any(|one| {
        let excluded = event.excluded_device.as_deref();
        is_phone(&one.device_id)
            && one.wants(event.push_kind())
            && device_is_eligible(
                &registry,
                &host.id,
                host.generation,
                &one.device_id,
                event.kind,
                excluded,
            )
    })
}

#[cfg(test)]
#[path = "phones_tests.rs"]
mod tests;
