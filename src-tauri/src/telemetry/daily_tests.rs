use std::path::Path;

use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

use super::agent_usage::AgentUsage;
use super::chat_opens::ChatOpens;
use super::daily::{self, DailyTotals};
use super::state::Choice;
use super::tests::{noticed, open_without_off_switch};
use super::ConsentChange;

const INSTALL_ID: &str = "6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11";

/// The file names that hosts already have on disk.
const FILES: [&str; 2] = ["agent_usage.json", "chat_opens.json"];

/// The events of `stored`, a file that an earlier run left in `file`.
fn events_of<T: DailyTotals>(file: &str, stored: &Value) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    noticed(dir.path());
    std::fs::write(dir.path().join(file), stored.to_string()).unwrap();
    assert_eq!(
        &serde_json::to_value(daily::load::<T>(dir.path())).unwrap(),
        stored,
        "the file keeps its form"
    );

    let telemetry = open_without_off_switch(dir.path());
    telemetry.state.lock().install_id = serde_json::from_value(json!(INSTALL_ID)).unwrap();
    telemetry.queue_daily_totals(Utc.with_ymd_and_hms(2026, 12, 22, 9, 0, 0).unwrap());
    let queue = std::mem::take(&mut telemetry.pending.lock().queue);
    queue.iter().map(|queued| queued.to_wire()).collect()
}

/// A new name or form here loses the unsent days of every host that updates.
/// A new event ID counts a repeated send twice.
#[test]
fn the_stored_agent_usage_and_its_event_id_stay_the_same() {
    let stored = json!({
        "install_id": INSTALL_ID,
        "days": [{
            "day": 20808,
            "usage": {
                "agent": "claude-acp",
                "model": "claude-opus-5-5",
                "turns": 2,
                "tokens": { "input": 100, "output": 40, "cache": 1_150, "thought": 7 },
            },
        }],
    });
    assert_eq!(
        events_of::<AgentUsage>("agent_usage.json", &stored),
        [json!({
            "event": "agent_usage_daily",
            "uuid": "f6b89ba9-c6f1-4c0f-ab65-ad8a8abbecaa",
            "distinct_id": INSTALL_ID,
            "timestamp": "2026-12-21T12:00:00.000Z",
            "properties": {
                "agent": "claude-acp",
                "model": "claude-opus-5-5",
                "turns": 2,
                "tokens_reported": true,
                "input_tokens": 100,
                "output_tokens": 40,
                "cache_tokens": 1_150,
                "thought_tokens": 7,
            },
        })]
    );
}

#[test]
fn the_stored_chat_opens_and_their_event_ids_stay_the_same() {
    let row = |client: &str, program: Value| {
        json!({
            "day": 20808,
            "usage": { "client": client, "program": program, "opens": [1, 2, 3, 4, 5, 6, 7, 8] },
        })
    };
    let stored = json!({
        "install_id": INSTALL_ID,
        "days": [
            row("rune-desktop", json!({ "version": "0.0.9", "os": "macos", "surface": "desktop" })),
            row("rune-web", json!({ "version": null, "os": null, "surface": null })),
        ],
    });
    let event = |uuid: &str, program: Value| {
        let mut properties = json!({
            "opens_0_100ms": 1,
            "opens_100_200ms": 2,
            "opens_200_400ms": 3,
            "opens_400_700ms": 4,
            "opens_700_1000ms": 5,
            "opens_1000_2000ms": 6,
            "opens_2000_5000ms": 7,
            "opens_5000ms_up": 8,
        });
        for (key, value) in program.as_object().unwrap() {
            properties[key] = value.clone();
        }
        json!({
            "event": "chat_opens_daily",
            "uuid": uuid,
            "distinct_id": INSTALL_ID,
            "timestamp": "2026-12-21T12:00:00.000Z",
            "properties": properties,
        })
    };
    assert_eq!(
        events_of::<ChatOpens>("chat_opens.json", &stored),
        [
            event(
                "aba19f57-7dac-406b-b81c-2f6f1f25286a",
                json!({ "client": "rune-desktop", "version": "0.0.9", "os": "macos", "surface": "desktop" })
            ),
            event(
                "236eb2c1-b71d-4dd1-97ef-f5e1fabaea2e",
                json!({ "client": "rune-web" })
            ),
        ]
    );
}

fn with_damaged_files(dir: &Path) {
    noticed(dir);
    for file in FILES {
        std::fs::write(dir.join(file), b"{\"days\":[{").unwrap();
    }
}

#[test]
fn an_opt_out_or_a_reset_id_deletes_a_file_that_cannot_be_read() {
    let opt_out = ConsentChange {
        usage: Some(Choice::Denied),
        ..ConsentChange::default()
    };
    let reset = ConsentChange {
        reset_install_id: Some(true),
        ..ConsentChange::default()
    };
    for change in [opt_out, reset] {
        let dir = tempfile::tempdir().unwrap();
        with_damaged_files(dir.path());
        let telemetry = open_without_off_switch(dir.path());
        telemetry.update(&change).unwrap();
        for file in FILES {
            assert!(!dir.path().join(file).exists(), "{file} after {change:?}");
        }
    }
}
