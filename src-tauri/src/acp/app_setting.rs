//! Reads one app setting. The clients write them, as one record they all
//! share; the host keeps that record and only looks at a few of its keys.

use serde_json::Value;

const KEY: &str = "shared/lww/settings/app";

/// The value of `name` now, or `None` when the user never set it.
pub(crate) fn read(name: &str) -> Option<Value> {
    let host = super::host_mcp::mcp_install::live()?;
    match host.store().peek(KEY) {
        Ok(stored) => value(&stored?, name),
        Err(error) => {
            log::warn!("[acp] the app setting {name} is unreadable: {error}");
            None
        }
    }
}

fn value(stored: &Value, name: &str) -> Option<Value> {
    stored["data"].get(name).cloned()
}

#[cfg(test)]
#[path = "app_setting_tests.rs"]
mod tests;
