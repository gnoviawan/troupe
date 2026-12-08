//! The host refuses a ledgered `/ws` request that carries no `commandId`
//! (`invalid_command_id`), so a ledgered kind must go through `State::command`,
//! never `State::call`. The ledger table is the host's own source.

use std::fs;
use std::path::Path;

use troupe_protocol::ws::WsRequestType;

const LEDGER: &str = include_str!("../../../../../src-tauri/src/web/command_ledger/class.rs");

/// The wire names the host classes as `create` or `command`: the ledgered ones.
fn ledgered() -> Vec<&'static str> {
    let flat: String = LEDGER.split_whitespace().collect();
    flat.split("(\"")
        .skip(1)
        .filter_map(|row| row.split_once("\","))
        .filter(|(_, class)| {
            class.starts_with("CommandClass::create(")
                || class.starts_with("CommandClass::command(")
        })
        .map(|(name, _)| name)
        .filter_map(|name| {
            WsRequestType::ALL
                .iter()
                .map(|k| k.as_str())
                .find(|wire| *wire == name)
        })
        .collect()
}

#[test]
fn the_ledger_table_parses() {
    let kinds = ledgered();
    assert!(kinds.contains(&"install_acp_agent"));
    assert!(kinds.contains(&"respond_permission"));
    assert!(
        !kinds.contains(&"set_catalog_opt_in"),
        "idempotent requests are not ledgered"
    );
}

#[test]
fn ledgered_requests_are_sent_as_commands() {
    let ledgered = ledgered();
    let variants: Vec<String> = WsRequestType::ALL
        .iter()
        .filter(|k| ledgered.contains(&k.as_str()))
        .map(|k| format!(".call(WsRequestType::{k:?},"))
        .collect();
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut offenders = Vec::new();
    while let Some(dir) = dirs.pop() {
        for path in fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()) {
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let name = path.to_string_lossy().into_owned();
            if !name.ends_with(".rs") || name.ends_with("tests.rs") {
                continue;
            }
            let flat: String = fs::read_to_string(&path)
                .unwrap()
                .split_whitespace()
                .collect();
            offenders.extend(
                variants
                    .iter()
                    .filter(|v| flat.contains(v.as_str()))
                    .map(|v| format!("{name}: {v}")),
            );
        }
    }
    assert!(
        offenders.is_empty(),
        "ledgered kinds sent without a commandId: {offenders:?}"
    );
}
