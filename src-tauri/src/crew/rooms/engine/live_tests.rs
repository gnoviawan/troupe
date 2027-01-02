//! What somebody who has the group open reads of an answer while it is
//! written.

use std::collections::BTreeMap;

use super::*;
use crate::acp::client::emit_session_update;
use crate::crew::rooms::live::EVERY;
use crate::web::ws::OutboundReceiver;

/// A client that watches the group.
struct Reader {
    frames: OutboundReceiver,
    /// The words of the turns, by turn.
    live: BTreeMap<String, String>,
    /// All words that ever came.
    seen: String,
    /// How many frames had words, and their bytes on the wire.
    count: usize,
    bytes: usize,
}

impl Reader {
    /// Takes in what was sent.
    fn read(&mut self) {
        while let Ok(frame) = self.frames.try_recv() {
            let Outbound::Watch(frame) = frame else {
                continue;
            };
            if let Some(state) = frame.state_value() {
                self.live.clear();
                self.take(&state["live"]);
            }
            let Some(delta) = frame.delta_value() else {
                continue;
            };
            assert!(delta["entries"].is_array(), "older clients need it");
            if delta.get("live").is_some() {
                self.count += 1;
                self.bytes += serde_json::to_string(&frame).unwrap().len();
                self.take(&delta["live"]);
            }
        }
    }

    fn take(&mut self, live: &Value) {
        for one in live.as_array().unwrap() {
            let text = one["text"].as_str().unwrap();
            let from = one["from"].as_u64().unwrap_or(0);
            let id = one["turnId"].as_str().unwrap().to_string();
            let shown = self.live.entry(id).or_default();
            let before: Vec<u16> = shown.encode_utf16().collect();
            let from = usize::try_from(from).unwrap();
            assert!(from <= before.len(), "a frame is missing");
            *shown = String::from_utf16(&before[..from]).unwrap() + text;
            self.seen.push_str(text);
        }
    }

    fn words(&self, turn: &str) -> &str {
        self.live.get(turn).map_or("", String::as_str)
    }

    /// Reads until the words of `turn` are `wanted`.
    async fn reads(&mut self, turn: &str, wanted: &str) {
        let began = std::time::Instant::now();
        loop {
            self.read();
            if self.words(turn) == wanted {
                return;
            }
            let words = self.words(turn);
            assert!(began.elapsed() < ROUND / 3, "{words:?}, not {wanted:?}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

impl Host {
    fn reader(&self) -> Reader {
        let (out, frames) = outbound_channel(64, 15);
        let state = || self.engine.group_state(GROUP);
        let scope = watch::group_scope(GROUP);
        let watches = self.relay.watches();
        watches
            .subscribe(WatchKind::Crew, &scope, &out, state)
            .unwrap();
        Reader {
            frames,
            live: BTreeMap::new(),
            seen: String::new(),
            count: 0,
            bytes: 0,
        }
    }

    /// The agent of `member` sends the ACP session update `update`.
    fn sends(&self, member: &str, update: &Value) {
        let update = json!({ "sessionId": self.works_in(member), "update": update });
        let update = serde_json::from_value(update).unwrap();
        emit_session_update(self.acp.sinks(), &agent_of(member), update);
    }

    /// Long enough that everything said before was sent.
    async fn ticks(&self) {
        tokio::time::sleep((EVERY * 3).max(Duration::from_secs(1))).await;
    }

    fn live(&self) -> Value {
        self.engine.group_state(GROUP)["live"].clone()
    }
}

fn chunk(kind: &str, text: &str) -> Value {
    json!({ "sessionUpdate": kind, "content": { "type": "text", "text": text } })
}

/// `update` as it comes from a sub-agent inside the member's own agent.
fn from_a_sub_agent(mut update: Value) -> Value {
    update["_meta"] = json!({ "claudeCode": { "parentToolUseId": "helper-call" } });
    update
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_devices_read_the_same_words_until_the_answer_is_there() {
    let host = host_with_history(&["ana"], "ana").await;
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let mut one = host.reader();
    let turn = host.send("What is missing?", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "Two bags ");
    one.reads(&turn.id, "Two bags ").await;

    let mut two = host.reader();
    host.say("ana", "of beans");
    host.say("ana", " are mis");
    one.reads(&turn.id, "Two bags of beans are ").await;
    two.reads(&turn.id, "Two bags of beans are ").await;

    host.say("ana", "sing.");
    release(&mut ends);
    let ended = host.ended(&turn.id).await;
    assert_eq!(
        ended.text.as_deref(),
        Some("Two bags of beans are missing.")
    );
    assert_eq!(host.live(), json!([]), "the entry has them");
}

/// The updates are those an agent sends, so what tells them apart is tested
/// too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_members_own_words_since_its_last_tool_call_show() {
    let host = host_with_history(&["ana"], "ana").await;
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let mut reader = host.reader();
    let turn = host.send("What is missing?", &[]).remove(0);
    host.runs(&turn).await;
    let says = |text: &str| host.sends("ana", &chunk("agent_message_chunk", text));

    host.sends("ana", &chunk("agent_thought_chunk", "Hidden: a thought. "));
    says("I will ");
    let notice = crate::acp::session_trace::id(crate::acp::session_trace::Kind::Warning, "1");
    let notice = crate::acp::session_trace::carrier(&notice, "Hidden: a notice", "", false, false);
    host.sends("ana", &notice);
    says("look. ");
    reader.reads(&turn.id, "I will look. ").await;

    host.sends(
        "ana",
        &json!({
            "sessionUpdate": "tool_call", "toolCallId": "read", "title": "Hidden: orders.csv",
            "kind": "read", "status": "pending", "rawInput": { "path": "Hidden: path" }
        }),
    );
    reader.reads(&turn.id, "").await;
    host.sends(
        "ana",
        &json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "read", "status": "completed",
            "rawOutput": "Hidden: output ",
            "content": [{
                "type": "content", "content": { "type": "text", "text": "Hidden: content " }
            }]
        }),
    );

    says("Two bags ");
    let helper = |kind: &str| from_a_sub_agent(chunk(kind, "Hidden: a helper. "));
    host.sends("ana", &helper("agent_message_chunk"));
    host.sends("ana", &helper("agent_thought_chunk"));
    says("are missing. ");
    reader.reads(&turn.id, "Two bags are missing. ").await;

    // The words stay while the helper works, and while she thinks.
    host.sends(
        "ana",
        &from_a_sub_agent(json!({
            "sessionUpdate": "tool_call", "toolCallId": "its-own", "title": "Hidden: stock.csv"
        })),
    );
    host.sends("ana", &chunk("agent_thought_chunk", "Hidden: a thought. "));
    host.ticks().await;
    reader.reads(&turn.id, "Two bags are missing. ").await;
    says("The rest ");
    reader.reads(&turn.id, "The rest ").await;
    says("is there.");
    release(&mut ends);

    let ended = host.ended(&turn.id).await;
    assert_eq!(ended.text.as_deref(), Some("The rest is there."));
    reader.read();
    assert!(!reader.seen.contains("Hidden"), "{}", reader.seen);
}

#[tokio::test]
async fn nothing_is_left_of_a_turn_that_was_stopped() {
    let host = host(&["ana"], Some("ana"));
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    let mut reader = host.reader();
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "Half of ");
    reader.reads(&turn.id, "Half of ").await;

    assert_eq!(host.engine.stop_turn(&turn.id).unwrap(), 1);
    assert_eq!(host.live(), json!([]));
    host.ticks().await;
    reader.read();
    let count = reader.count;
    // The agent has not heard of it yet.
    let live = host.engine.live();
    live.add(&group_chat_of("ana"), &turn.id, "it is done. ", |id| {
        host.engine.group_of_running(id)
    });
    host.ticks().await;
    reader.read();
    assert_eq!(reader.count, count, "nothing follows the end");
    assert_eq!(host.live(), json!([]));
}

#[tokio::test]
async fn nothing_is_left_of_a_turn_that_failed() {
    let host = host(&["ana"], Some("ana"));
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    let mut reader = host.reader();
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "Half of ");
    reader.reads(&turn.id, "Half of ").await;

    drop(host.begin_move("ana").await);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Failed);
    assert_eq!(host.live(), json!([]));
}

/// The new agent writes the whole answer again, in the same entry.
#[tokio::test]
async fn after_a_move_to_another_account_the_words_start_over() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let mut reader = host.reader();
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "Half of ");
    reader.reads(&turn.id, "Half of ").await;

    let moving = host.begin_move("ana").await;
    host.goes_on("ana", "claude-limit-1").await;
    drop(moving);
    host.say("ana", "All of it ");
    reader.reads(&turn.id, "All of it ").await;
    ends.pop_front();
    release(&mut ends);
    host.ended(&turn.id).await;
    assert_eq!(host.live(), json!([]));
}

#[tokio::test]
async fn late_work_is_read_in_its_own_entry() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let mut reader = host.reader();
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "My helper looks. ");
    release(&mut ends);
    host.ended(&turn.id).await;

    host.goes_on("ana", "subagent-wake-1").await;
    host.say("ana", "All orders ");
    let mut turns = host.because(Cause::Message).into_iter();
    let late = turns.find(|turn| turn.follows.is_some()).unwrap();
    reader.reads(&late.id, "All orders ").await;
    release(&mut ends);
    host.ended(&late.id).await;
    assert_eq!(host.live(), json!([]));
}

#[tokio::test]
async fn what_a_member_says_in_its_own_chat_is_not_for_the_group() {
    let host = host(&["ana"], Some("ana"));
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    let mut reader = host.reader();
    host.own_turn("ana");
    let chat = chat_of("ana");
    host.wait("ana's own turn", || {
        host.engine.sink.running_turn(&chat).is_some()
    })
    .await;
    host.say("ana", "Only for you. ");
    host.ticks().await;
    reader.read();
    assert_eq!((reader.count, reader.seen.as_str()), (0, ""));
}

/// A model writes a few words at a time, 40 times a second here. A phone gets at
/// most one frame per tick, however many teammates write.
#[tokio::test(start_paused = true)]
async fn four_who_write_cost_a_phone_less_than_their_chats_would() {
    const MEMBERS: [&str; 4] = ["ana", "ben", "cleo", "dan"];
    const CHUNK: &str = "Two bags of beans. ";
    let dir = tempfile::tempdir().unwrap();
    let mut crew = CrewStore::open(dir.path());
    crew.open_agents.limit = MEMBERS.len();
    hire(&crew, &MEMBERS, None);
    let host = start(dir, Arc::new(crew), None);
    let mut ends = Vec::new();
    for member in MEMBERS {
        let (turns, end) = holds(1);
        host.agent(member, turns);
        ends.push(end);
    }
    let turns = host.send("Write it all down", &MEMBERS);
    assert_eq!(turns.len(), 4);
    for turn in &turns {
        host.runs(turn).await;
    }
    let mut reader = host.reader();
    let began = tokio::time::Instant::now();
    for _ in 0..800 {
        for member in MEMBERS {
            host.say(member, CHUNK);
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        reader.read();
    }
    host.ticks().await;
    reader.read();
    let whole = CHUNK.repeat(800);
    for turn in &turns {
        assert_eq!(reader.words(&turn.id), whole);
    }

    let ticks = began.elapsed().as_millis() / EVERY.as_millis();
    let count = u128::try_from(reader.count).unwrap();
    assert!(count <= ticks + 1, "{count} frames in {ticks} ticks");
    // In a chat each piece is a frame of its own, with about 200 bytes around it.
    let pieces = 800 * MEMBERS.len();
    let (bytes, chats) = (reader.bytes, pieces * (200 + CHUNK.len()));
    assert!(bytes < chats / 2, "{bytes} bytes, {chats} in the chats");
}

/// She says that she looks, and finds nothing worth a word. Her helper's report
/// was for her alone then.
#[tokio::test]
async fn late_work_that_ends_with_nothing_to_add_goes_from_the_talk() {
    let host = host_with_history(&["ana"], "ana").await;
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let turn = host.send("Check the orders", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "My helper looks. ");
    release(&mut ends);
    host.ended(&turn.id).await;

    host.goes_on("ana", "subagent-wake-1").await;
    host.say("ana", "I read what it found. ");
    let late = host.late().remove(0);
    host.sends(
        "ana",
        &json!({
            "sessionUpdate": "tool_call", "toolCallId": "read", "title": "orders.csv",
            "kind": "read", "status": "pending"
        }),
    );
    host.say("ana", "<pass/>");
    release(&mut ends);
    let late = host.ended(&late.id).await;
    assert_eq!((late.state, late.quiet), (TurnState::Done, true));
    assert_eq!((late.text, late.said_rev), (None, None));
}
