//! Scroll-back through the bands an in-chat switch spliced: a head inside a
//! band pages on from its source's log, and the head of a band continues
//! into the newest page of the band before it.

use serde_json::{Value, json};

use super::{BandRead, SpliceOrigin, splice_origin};
use crate::Ids;
use crate::acp::window::{PayloadRead, Reload};
use crate::acp::{Effect, Env, Event, State, step};

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: false };
    step(state, event, &mut env)
}

fn row(id: &str, role: &str, seq: f64) -> Value {
    json!({
        "id": id, "role": role, "streaming": false, "timestamp": seq, "seq": seq,
        "blocks": [{ "type": "text", "text": format!("text of {id}") }],
    })
}

/// Chat `B`, switched from `A`: its window is `messages`, its separator the
/// splice of `A` at seq 10.
fn switched(messages: Value) -> State {
    serde_json::from_value(json!({
        "sessions": {}, "messages": { "B": messages }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [], "pendingPermissions": {},
        "pendingQuestions": {}, "pendingElicitations": {}, "pendingBrowserConsents": {},
        "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null,
        "preparedSessions": {},
        "agentSwitches": { "B": [{ "id": "switch-splice:A:sw-1", "seq": 10, "newSessionId": "B" }] },
        "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state")
}

fn ids(state: &State) -> Vec<String> {
    state.messages["B"].iter().map(|m| m.id.clone()).collect()
}

/// The one payload read among `effects`, answered with `payload`.
fn answer(state: &mut State, effects: Vec<Effect>, payload: Value) -> Vec<Effect> {
    let read = effects
        .into_iter()
        .find(|e| matches!(e, Effect::ReadSessionPayload { .. } | Effect::ReloadSessionPayload { .. }))
        .expect("a payload read");
    apply(state, Event::SessionPayloadRead(read, Ok(Some(payload))))
}

fn read_of(effects: &[Effect]) -> Option<(&str, bool)> {
    effects.iter().find_map(|e| match e {
        Effect::ReadSessionPayload { session_id, .. } => Some((session_id.as_str(), false)),
        Effect::ReloadSessionPayload { session_id, .. } => Some((session_id.as_str(), true)),
        _ => None,
    })
}

#[test]
fn a_spliced_id_names_its_innermost_source() {
    assert_eq!(splice_origin("m1"), None);
    assert_eq!(
        splice_origin("switch-splice:B:switch-splice:A:m1"),
        Some(SpliceOrigin {
            source_id: "A".into(),
            original_id: "m1".into(),
            prefix: "switch-splice:B:switch-splice:A:".into(),
        })
    );
}

#[test]
fn a_head_inside_a_spliced_band_pages_on_from_its_source_log() {
    let mut state = switched(json!([row("switch-splice:A:a3", "user", 7.0), row("b1", "agent", 20.0)]));
    let fx = apply(&mut state, Event::LoadOlderMessages("B".into(), 2));
    assert_eq!(read_of(&fx), Some(("B", false)), "the chat's own payload first");
    let fx = answer(&mut state, fx, json!({ "messages": [row("b1", "agent", 20.0)] }));
    assert_eq!(read_of(&fx), Some(("A", false)), "then the band's source log");
    match fx.iter().find_map(|e| match e {
        Effect::ReadSessionPayload { read: PayloadRead::OlderBand(band), .. } => Some(&band.band),
        _ => None,
    }) {
        Some(BandRead::Source { origin, fresh: false }) => assert_eq!(origin.original_id, "a3"),
        other => panic!("a source read, got {other:?}"),
    }
    let source = json!({ "messages": [row("a1", "user", 1.0), row("a2", "agent", 2.0), row("a3", "user", 3.0)] });
    answer(&mut state, fx, source);
    assert_eq!(ids(&state), ["switch-splice:A:a1", "switch-splice:A:a2", "switch-splice:A:a3", "b1"]);
    let seqs: Vec<_> = state.messages["B"].iter().map(|m| m.seq).collect();
    assert_eq!(seqs[..2], [Some(5.0), Some(6.0)], "restamped to sit under the head (7 - 3 + n)");
    assert!(!state.book.loading_older.contains("B"), "the load finished");
}

#[test]
fn a_source_log_that_misses_the_head_is_read_fresh_once() {
    let mut state = switched(json!([row("switch-splice:A:a3", "user", 7.0)]));
    let fx = apply(&mut state, Event::LoadOlderMessages("B".into(), 2));
    let fx = answer(&mut state, fx, json!({ "messages": [] }));
    let fx = answer(&mut state, fx, json!({ "messages": [row("a1", "user", 1.0)] }));
    assert_eq!(read_of(&fx), Some(("A", true)), "the cached copy missed: the host's re-read");
    let fx = answer(&mut state, fx, json!({ "messages": [row("a2", "agent", 2.0)] }));
    assert!(read_of(&fx).is_none(), "no third read");
    assert!(fx.iter().any(|e| matches!(e, Effect::Log { .. })), "the miss is logged");
    assert_eq!(ids(&state), ["switch-splice:A:a3"]);
    assert!(!state.book.loading_older.contains("B"));
    assert!(state.older_failed("B"), "the reader gets Try again");
}

#[test]
fn the_head_of_the_chats_own_band_continues_into_the_band_before_it() {
    let mut state = switched(json!([row("b1", "user", 20.0), row("b2", "agent", 21.0)]));
    let fx = apply(&mut state, Event::LoadOlderMessages("B".into(), 2));
    let own = json!({ "messages": [row("b1", "user", 20.0), row("b2", "agent", 21.0)] });
    let fx = answer(&mut state, fx, own);
    assert_eq!(read_of(&fx), Some(("A", true)), "the previous band's source, read fresh");
    assert!(fx.iter().any(|e| matches!(e, Effect::ReloadSessionPayload { read: Reload::OlderBand(_), .. })));
    let source = json!({
        "messages": [row("a1", "user", 1.0), row("a2", "agent", 2.0), row("a3", "user", 3.0)],
        "switches": [{ "id": "sw-1", "seq": 4, "newSessionId": "B" }],
    });
    answer(&mut state, fx, source);
    assert_eq!(ids(&state), ["switch-splice:A:a2", "switch-splice:A:a3", "b1", "b2"], "its newest page");
    let seqs: Vec<_> = state.messages["B"].iter().take(2).map(|m| m.seq).collect();
    assert_eq!(seqs, [Some(8.0), Some(9.0)], "placed so the source's own separator sits on the spliced one");
}

#[test]
fn a_previous_band_the_host_lacks_is_read_from_the_cache_then_stops() {
    let mut state = switched(json!([row("b1", "user", 20.0)]));
    let fx = apply(&mut state, Event::LoadOlderMessages("B".into(), 2));
    let fx = answer(&mut state, fx, json!({ "messages": [row("b1", "user", 20.0)] }));
    let reload = fx.into_iter().find(|e| matches!(e, Effect::ReloadSessionPayload { .. })).expect("a re-read");
    let fx = apply(&mut state, Event::SessionPayloadRead(reload, Ok(None)));
    assert_eq!(read_of(&fx), Some(("A", false)), "the cached copy next");
    let read = fx.into_iter().find(|e| matches!(e, Effect::ReadSessionPayload { .. })).expect("a read");
    let fx = apply(&mut state, Event::SessionPayloadRead(read, Ok(None)));
    assert!(read_of(&fx).is_none());
    assert_eq!(ids(&state), ["b1"]);
    assert!(!state.book.loading_older.contains("B"), "the next scroll-up may try again");
    assert!(state.older_failed("B"), "a chat too short to scroll does not ask on its own again");
    apply(&mut state, Event::LoadOlderMessages("B".into(), 2));
    assert!(!state.older_failed("B"), "Try again starts over");
}

#[test]
fn a_chat_with_no_switch_stops_at_its_head() {
    let mut state = switched(json!([row("b1", "user", 20.0)]));
    state.agent_switches.clear();
    let fx = apply(&mut state, Event::LoadOlderMessages("B".into(), 2));
    let fx = answer(&mut state, fx, json!({ "messages": [row("b1", "user", 20.0)] }));
    assert!(read_of(&fx).is_none(), "nothing older to read");
    assert!(!state.book.loading_older.contains("B"));
}
