//! Property tests for the slash-command list guard, from eeb92153a (#1296) (#3012, P1.2c).
//!
//! A session's command list arrives two ways: in a history payload when the chat opens
//! (`install_commands`) and live as `commands_update` events (`on_commands_update`). Replays
//! and live updates can arrive in any order, so neither path may let an older list replace a
//! newer one of the same log.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::super::State;
use super::super::transcript::CommandsUpdateEvent;
use super::super::types::{LogPoint, Session};

const SESSION: &str = "chat";

fn state() -> State {
    let mut state = State::default();
    let session: Session = serde_json::from_value(json!({
        "id": SESSION, "agentId": "agent-1", "status": "active", "title": null,
        "activeTurn": false, "openTurnId": null, "lastError": null,
    }))
    .expect("a session");
    state.sessions.insert(SESSION.to_string(), session);
    state
}

/// The list a record at `seq` carries, so the installed list names the record it came from.
fn list(seq: u64) -> Vec<Value> {
    vec![json!({ "name": format!("cmd-{seq}") })]
}

/// Deliver the list of the record at `seq` through the history payload (`true`) or live.
fn deliver(state: &mut State, seq: u64, epoch: &str, through_history: bool) {
    let point = Some(LogPoint {
        log_epoch: Some(epoch.to_string()),
        seq,
    });
    if through_history {
        state.install_commands(SESSION, list(seq), point);
    } else {
        state.on_commands_update(
            CommandsUpdateEvent {
                session_id: SESSION.to_string(),
                available_commands: Some(list(seq)),
            },
            point,
        );
    }
}

/// Distinct seqs of one log, each delivered once through either path, in any order.
fn updates() -> impl Strategy<Value = Vec<(u64, bool)>> {
    proptest::collection::btree_set(1u64..40, 1..8)
        .prop_flat_map(|seqs| {
            let n = seqs.len();
            (
                Just(seqs.into_iter().collect::<Vec<_>>()),
                proptest::collection::vec(any::<bool>(), n),
            )
        })
        .prop_map(|(seqs, paths)| seqs.into_iter().zip(paths).collect::<Vec<_>>())
        .prop_shuffle()
}

proptest! {
    /// From eeb92153a (#1296): a list older than the one held is skipped. Within one log,
    /// whatever order the lists arrive in and whichever path brings them, the list of the
    /// newest record is the one installed.
    #[test]
    fn the_newest_records_list_wins_in_any_order(updates in updates()) {
        let mut state = state();
        for (seq, through_history) in &updates {
            deliver(&mut state, *seq, "log-1", *through_history);
        }
        let newest = updates.iter().map(|(seq, _)| *seq).max().unwrap();
        prop_assert_eq!(state.commands.get(SESSION), Some(&list(newest)), "after {:?}", updates);
    }

    /// The guard compares records of one log only. A list from a rewritten log (another
    /// epoch) or one with no record point always installs, whatever was held before.
    #[test]
    fn a_new_log_or_an_unpointed_list_always_installs(
        updates in updates(),
        through_history in any::<bool>(),
        unpointed in any::<bool>(),
    ) {
        let mut state = state();
        for (seq, path) in &updates {
            deliver(&mut state, *seq, "log-1", *path);
        }
        // Seq 0 is older than anything held, so only a new log or no point lets it in.
        if unpointed {
            if through_history {
                state.install_commands(SESSION, list(0), None);
            } else {
                state.on_commands_update(
                    CommandsUpdateEvent { session_id: SESSION.to_string(), available_commands: Some(list(0)) },
                    None,
                );
            }
            prop_assert!(state.commands_seq.get(SESSION).is_none(), "an unpointed list clears the held point");
        } else {
            deliver(&mut state, 0, "log-2", through_history);
        }
        prop_assert_eq!(state.commands.get(SESSION), Some(&list(0)));
    }
}
