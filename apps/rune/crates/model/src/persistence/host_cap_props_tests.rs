//! What Rune cuts down to the limit of a stored value fits it on the host. The host refuses a
//! larger one, and then the terminals, snapshots or command history are silently never saved again.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::{stored, terminal_layout};
use crate::snapshots::{self, trim};
use crate::terminal::history::{Entry, History, STORE_VALUE_MAX_BYTES};

/// The size of `data` as the host counts it: what came over the wire, read and written again.
fn host_bytes(data: &Value) -> usize {
    let request = json!({ "key": "k", "value": stored(data.clone()) }).to_string();
    let read: Value = serde_json::from_str(&request).expect("the host reads it");
    serde_json::to_vec(&read["value"]).expect("and writes it").len()
}

/// Text as terminals print it: each of these takes another number of bytes than characters, or
/// more once it is escaped.
fn text(most: usize) -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec!["a", "ls -la", "\u{1b}[0m", "\"", "\\", "\n", "\r\n", "\t", "\u{0}", "\u{7f}", "\u{e9}", "\u{2028}", "\u{6f22}", "\u{1f600}"]);
    prop::collection::vec(piece, 0..most).prop_map(|pieces| pieces.concat())
}

fn terminal() -> impl Strategy<Value = Value> {
    (text(3), prop::option::of(prop::collection::vec(text(6), 0..30)), prop::option::of(text(200))).prop_map(|(name, scrollback, transcript)| {
        let mut terminal = json!({ "id": "t", "name": name, "cols": 80, "zoom": 1.5 });
        if let Some(lines) = scrollback {
            terminal["scrollback"] = json!(lines);
        }
        if let Some(text) = transcript {
            terminal["transcript"] = json!(text);
        }
        terminal
    })
}

fn terminals() -> impl Strategy<Value = Vec<Value>> {
    prop::collection::vec(terminal(), 0..4)
}

fn without_output(terminals: &Value) -> Value {
    let mut terminals = terminals.clone();
    for terminal in terminals.as_array_mut().expect("a list") {
        let fields = terminal.as_object_mut().expect("a terminal");
        fields.shift_remove("scrollback");
        fields.shift_remove("transcript");
    }
    terminals
}

proptest! {
    #[test]
    fn a_trimmed_terminal_layout_fits_on_the_host(terminals in terminals(), cap in 100..3000usize) {
        let layout = json!({ "activeTerminalId": null, "terminals": terminals, "updatedAt": "2026-11-19T08:30:00.000Z" });
        let mut bare = layout.clone();
        bare["terminals"] = without_output(&layout["terminals"]);
        let trimmed = terminal_layout::trim(layout.clone(), cap);
        if host_bytes(&layout) <= cap {
            prop_assert_eq!(trimmed, layout, "nothing had to go");
        } else {
            // Names are never cut, so they alone can be too much.
            prop_assert!(host_bytes(&trimmed) <= cap.max(host_bytes(&bare)));
        }
    }

    #[test]
    fn a_trimmed_snapshot_list_fits_on_the_host(snapshots in prop::collection::vec((text(4), terminals()), 1..5), cap in 100..6000usize) {
        let snapshots: Vec<Value> = snapshots.into_iter().enumerate()
            .map(|(at, (name, terminals))| json!({ "id": at.to_string(), "name": name, "terminals": terminals }))
            .collect();
        let list = json!({ "snapshots": snapshots, "updatedAt": "2026-11-19T08:30:00.000Z" });
        let mut least = list.clone();
        least["snapshots"] = json!([snapshots[0]]);
        least["snapshots"][0]["terminals"] = without_output(&snapshots[0]["terminals"]);
        let trimmed = trim::trim(&list, cap);
        prop_assert_eq!(&trimmed.list["snapshots"][0]["id"], "0", "the newest one stays");
        if host_bytes(&list) <= cap {
            prop_assert_eq!(trimmed.list, list, "nothing had to go");
        } else {
            prop_assert!(host_bytes(&trimmed.list) <= cap.max(host_bytes(&least)));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn a_written_command_history_fits_on_the_host_and_wastes_no_room(
        commands in prop::collection::vec((text(8), 1..900usize), 1..90),
    ) {
        let entries: Vec<Entry> = commands.iter().enumerate()
            .map(|(at, (text, times))| Entry {
                command: text.repeat(*times),
                terminal_name: "Terminal \"1\"".into(),
                terminal_id: "t".into(),
                project_id: "p".into(),
                timestamp: 1_790_000_000_000 - at as i64,
                id: format!("c{at}"),
            })
            .collect();
        let history = History { entries: entries.clone() };
        let written = history.write("p").value["data"].clone();
        let kept = written.as_array().expect("a list").len();
        prop_assert_eq!(&written, &json!(entries[..kept]), "the newest ones stay");
        prop_assert!(host_bytes(&written) <= STORE_VALUE_MAX_BYTES);
        if kept < entries.len() {
            prop_assert!(host_bytes(&json!(entries[..=kept])) > STORE_VALUE_MAX_BYTES, "one more would have fitted");
        }
    }
}

/// The time of a snapshot list is put in after the cut. A list that is full to the last byte must
/// still fit with it, and one byte more must cost the oldest snapshot.
#[test]
fn a_full_snapshot_list_still_fits_with_its_time() {
    let snapshot = |id: &str, name: String| json!({ "id": id, "projectId": "p", "name": name, "createdAt": "2026-11-19T08:30:00.000Z", "terminals": [], "activeTerminalId": null });
    let saved = |over: usize| {
        let list = |fill: usize| vec![snapshot("new", "\u{1f600}".into()), snapshot("old", "x".repeat(fill))];
        let as_sent = |snapshots: &[Value]| json!({ "snapshots": snapshots, "updatedAt": snapshots::iso(1_790_000_000_000.0) });
        let room = STORE_VALUE_MAX_BYTES - host_bytes(&as_sent(&list(0)));
        let mut read = list(room + over);
        read.push(snapshot("deleted", String::new()));
        let mut state = snapshots::State::default();
        state.step(snapshots::Event::Load("p".into()));
        let found = json!({ "snapshots": read, "updatedAt": "2026-11-19T09:00:00.000Z" });
        state.step(snapshots::Event::Loaded { project_id: "p".into(), read: snapshots::Read::Found(found.clone()) });
        state.step(snapshots::Event::Delete("deleted".into()));
        let effects = state.step(snapshots::Event::Read { project_id: "p".into(), read: snapshots::Read::Found(found) });
        let record = effects.into_iter().find_map(|effect| match effect {
            snapshots::Effect::WriteSnapshots { record, .. } => Some(record),
            _ => None,
        });
        let kept = record.expect("the list is written")["snapshots"].as_array().expect("a list").clone();
        (kept.len(), host_bytes(&as_sent(&kept)))
    };
    assert_eq!(saved(0), (2, STORE_VALUE_MAX_BYTES));
    let (kept, bytes) = saved(1);
    assert!(kept == 1 && bytes < STORE_VALUE_MAX_BYTES, "{kept} snapshots, {bytes} bytes");
}
