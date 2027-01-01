//! The copy of a browser's earlier device keys to the id the host gave its signed device
//! (`store_migrate_legacy_device`); see `State::adopt_host_device_id`, which starts it.

use client::ws::Command;
use serde_json::Value;
use troupe_protocol::ws::{AuthDevice, DeviceAccess, DeviceApproval, WsError};

use crate::State;

impl State {
    /// `runLegacyPartitionMigration`: a browser that signs in with the host's token on a
    /// signed, approved, full-control device asks the host to copy the keys it saved under the
    /// id it claimed (workspace layout, command history, snapshots) to the id the host gave it.
    /// The host does it once and answers again with `alreadyDone`; a device with nothing to
    /// copy gets an error that only ends the wait. The desktop app's own server is skipped
    /// (`hostId === 'local'`).
    pub(crate) fn legacy_migration_token(&self, device: &AuthDevice) -> Option<String> {
        let config = self.first_run.config.as_ref()?;
        if config.host_local.is_some()
            || device.approval != DeviceApproval::Approved
            || device.access != DeviceAccess::FullControl
        {
            return None;
        }
        config.token.clone().filter(|token| !token.is_empty())
    }

    /// The host answered the copy (or refused it): send what waited behind it.
    pub(crate) fn legacy_device_migrated(&mut self, result: Result<Option<Value>, WsError>) {
        match &result {
            Ok(_) => log::info!("[app] earlier device keys copied"),
            Err(e) => log::warn!("[app] the earlier device keys were not copied: {}", e.code),
        }
        for (call, kind, payload, ledgered) in self.session.sync.legacy_migration.take().unwrap_or_default() {
            self.send(Command::Call { call, kind, payload, ledgered });
        }
        self.read_crew_place();
    }
}
