use std::cell::Cell;

use serde_json::json;

use crate::ledger::{Carrier, Ledger, RESEND_WINDOW_MS};
use crate::machine::Config;
use crate::reconnect_tests::config;

thread_local! {
    static WALL_MS: Cell<u64> = const { Cell::new(1_700_000_000_000) };
}

/// The wall clock of a test. It stands still but for [`pass_minutes`].
pub(crate) fn wall_ms() -> u64 {
    WALL_MS.get()
}

pub(crate) fn pass_minutes(minutes: u64) {
    WALL_MS.set(WALL_MS.get() + minutes * 60_000);
}

fn first_command_id(config: &Config, carrier: Carrier) -> String {
    let mut ledger = Ledger::new(config, carrier);
    assert!(ledger.add(1, (), json!({}), true));
    ledger.get(1).unwrap().command_id.clone().unwrap()
}

fn with_id(client_instance_id: &str) -> Config {
    Config {
        client_instance_id: client_instance_id.into(),
        ..config()
    }
}

#[test]
fn due_calls_keep_the_order_the_app_made_them_in() {
    let mut ledger = Ledger::new(&config(), Carrier::Terminal);
    assert!(ledger.add(20, (), json!("first"), true));
    assert!(ledger.add(10, (), json!("second"), true));

    assert_eq!(ledger.due(0.0), vec![20, 10]);
}

#[test]
fn command_ids_are_safe_for_the_host_and_bounded() {
    let id = first_command_id(&with_id(&"é.".repeat(200)), Carrier::Ws);

    assert!(id.len() <= 128, "{id}");
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "{id}"
    );
}

#[test]
fn distinct_clients_never_share_a_command_id() {
    let ids = [
        first_command_id(&with_id("tab.1"), Carrier::Ws),
        first_command_id(&with_id("tab1"), Carrier::Ws),
        first_command_id(&with_id(&format!("{}x", "a".repeat(96))), Carrier::Ws),
        first_command_id(&with_id(&format!("{}y", "a".repeat(96))), Carrier::Ws),
        first_command_id(&config(), Carrier::Ws),
        first_command_id(&config(), Carrier::Terminal),
        first_command_id(
            &Config {
                seed: 8,
                expected_host_id: None,
                host_local: None,
                device: None,
                ..config()
            },
            Carrier::Ws,
        ),
    ];

    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
}

/// The number after `name = ` in a source file of the host.
fn constant(source: &str, name: &str) -> u64 {
    let value = source.lines().find_map(|line| line.trim().strip_prefix(&format!("pub const {name}: "))?.split_once(" = ")).expect(name).1;
    value.trim_end_matches(';').parse().expect(name)
}

/// Beyond the host's memory the same id runs again, so the window has to end well before.
#[test]
fn the_client_stops_sending_again_before_the_host_forgets() {
    let retention = constant(include_str!("../../../../../src-tauri/src/web/config.rs"), "DEFAULT_RECEIPT_RETENTION_SECS");
    let factor = constant(include_str!("../../../../../src-tauri/src/web/command_ledger.rs"), "BARE_HORIZON_FACTOR");
    assert!(RESEND_WINDOW_MS + 5 * 60_000 <= retention * factor * 1000, "the host remembers a command for {} s", retention * factor);
}

#[test]
fn a_clock_that_is_set_back_gives_nothing_up() {
    let mut ledger = Ledger::new(&config(), Carrier::Terminal);
    assert!(ledger.add(1, (), json!({}), true));
    ledger.mark_sent(1, "t1".into());
    assert!(ledger.down().is_empty());
    WALL_MS.set(WALL_MS.get() - 24 * 60 * 60_000);
    assert!(ledger.lapsed(|()| true).is_empty());
    assert_eq!(ledger.due(0.0), [1]);
}
