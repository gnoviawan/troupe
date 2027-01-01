//! The host puts several events of a chat into one frame when many come at once. The rule: how they
//! are packed makes no difference. If it broke, text would be missing from an answer or stand there
//! twice, for example when one event of a frame is of a kind that this version doesn't know yet.

use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::{Value, json};

use crate::reconnect_tests::{Host, chunk};
use crate::ws::Output;

#[derive(Clone, Debug)]
enum Item {
    /// The chat's next piece of text.
    Text,
    /// The chat's next event, of a kind this client doesn't know.
    Unknown,
    /// The end of a turn. The host can send it again under a new number.
    TurnEnd(u8),
    /// One of the chat's events, again.
    Again(Index),
    /// The chat's next event never comes.
    Lost,
    /// The chat's next event can't be read.
    Unreadable,
    /// Something that is no event at all.
    Junk(u8),
    /// An event of no chat, of a known kind or not.
    Elsewhere(bool),
}

fn item() -> impl Strategy<Value = Item> {
    prop_oneof![
        8 => Just(Item::Text),
        3 => Just(Item::Unknown),
        2 => (0..3u8).prop_map(Item::TurnEnd),
        2 => any::<Index>().prop_map(Item::Again),
        1 => Just(Item::Lost),
        1 => Just(Item::Unreadable),
        2 => (0..5u8).prop_map(Item::Junk),
        2 => any::<bool>().prop_map(Item::Elsewhere),
    ]
}

fn unknown(seq: u64) -> Value {
    json!({ "sid": "s1", "seq": seq, "type": "kind_of_tomorrow", "payload": { "n": seq } })
}

/// The events on the wire, and what of the chat has to be on screen after them. The chat is at 3.
/// An event that never comes ends that list: the client can't know what it was, and reads the chat again.
struct Sent {
    events: Vec<Value>,
    shown: Vec<u64>,
    last: u64,
    /// Whether an event came after a lost one, so that the client has noticed.
    noticed: bool,
}

fn sent(items: &[Item]) -> Sent {
    let mut sent = Sent { events: Vec::new(), shown: Vec::new(), last: 3, noticed: false };
    let (mut lost, mut ended) = (false, Vec::new());
    let mut came = vec![chunk(1), chunk(2), chunk(3)];
    for item in items {
        let next = sent.last + 1;
        let (event, shows) = match item {
            Item::Text => (chunk(next), true),
            Item::Unknown => (unknown(next), true),
            Item::TurnEnd(turn) => {
                let again = ended.contains(turn);
                ended.push(*turn);
                (json!({ "sid": "s1", "seq": next, "type": "prompt_complete", "payload": { "turnId": format!("t{turn}"), "stopReason": "end_turn" } }), !again)
            }
            Item::Again(back) => {
                sent.events.push(back.get(&came).clone());
                continue;
            }
            Item::Lost => {
                sent.last = next;
                lost = true;
                continue;
            }
            Item::Unreadable => {
                sent.events.push(json!({ "sid": "s1", "seq": next, "type": "message_chunk" }));
                sent.last = next;
                lost = true;
                continue;
            }
            Item::Junk(which) => {
                let junk = [json!(5), json!(null), json!([]), json!({ "sid": "s1", "payload": {} }), json!({ "type": 7, "payload": {} })];
                sent.events.push(junk[usize::from(*which)].clone());
                continue;
            }
            Item::Elsewhere(known) => {
                let kind = if *known { "agent_spawned" } else { "news_of_tomorrow" };
                sent.events.push(json!({ "sid": null, "seq": 0, "type": kind, "payload": { "agentId": "a1" } }));
                continue;
            }
        };
        came.push(event.clone());
        sent.events.push(event);
        sent.last = next;
        if lost {
            sent.noticed = true;
        } else if shows {
            sent.shown.push(next);
        }
    }
    sent
}

/// The numbers of the chat's events that reached the screen, known kinds and others.
fn shown(out: &[Output]) -> Vec<u64> {
    let number = |output: &Output| match output {
        Output::Event(event) if event.sid.is_some() => Some(event.seq),
        Output::RawEvent { sid: Some(_), seq, .. } => Some(*seq),
        _ => None,
    };
    out.iter().filter_map(number).collect()
}

fn batch(events: &[Value]) -> Value {
    json!({ "type": "events", "events": events })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// One client gets each event in a frame of its own, the other the same events in frames of any
    /// size. Both show the same, ask the host for the same, and miss nothing the host sent.
    #[test]
    fn how_events_are_packed_makes_no_difference(items in prop::collection::vec(item(), 0..25), cuts in prop::collection::vec(1..8usize, 25)) {
        let sent = sent(&items);
        let (mut alone, mut packed) = (Host::new(), Host::new());
        alone.follow();
        packed.follow();
        let one_by_one: Vec<Output> = sent.events.iter().flat_map(|event| alone.frame(event.clone())).collect();
        let (mut together, mut rest) = (Vec::new(), &sent.events[..]);
        for cut in cuts {
            let (now, later) = rest.split_at(cut.min(rest.len()));
            together.extend(packed.frame(batch(now)));
            rest = later;
        }
        prop_assert!(rest.is_empty(), "every event was packed");
        prop_assert_eq!(&together, &one_by_one, "packed and one by one");
        prop_assert_eq!(shown(&together), &sent.shown[..], "what is on screen");
        let elsewhere = |out: &[Output]| out.iter().filter(|output| matches!(output, Output::Event(event) if event.sid.is_none()) || matches!(output, Output::RawEvent { sid: None, .. })).count();
        prop_assert_eq!(elsewhere(&together), items.iter().filter(|item| matches!(item, Item::Elsewhere(_))).count(), "news of no chat");
        prop_assert_eq!(&packed.sent, &alone.sent, "what the host is asked");
        prop_assert_eq!(packed.client.cursor("s1"), alone.client.cursor("s1"));
        prop_assert_eq!(packed.requests("recover_session_snapshot").len(), usize::from(sent.noticed), "a hole is noticed, once");

        // Where one was lost, the chat is read again, and goes on from there in both.
        if sent.noticed {
            let snapshot = json!({ "sessionId": "s1", "watermark": sent.last, "headSeq": sent.last, "logEpoch": "e1", "events": [] });
            prop_assert_eq!(packed.reply("recover_session_snapshot", snapshot.clone()), alone.reply("recover_session_snapshot", snapshot));
        }
        if sent.noticed || !items.iter().any(|item| matches!(item, Item::Lost | Item::Unreadable)) {
            let (next, after) = (sent.last + 1, sent.last + 2);
            prop_assert_eq!(shown(&packed.frame(batch(&[chunk(next), unknown(after)]))), [next, after], "the chat goes on");
        }
    }
}
