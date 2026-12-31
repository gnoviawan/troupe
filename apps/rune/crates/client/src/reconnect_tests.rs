//! The `/ws` machine through loss, gap and replay, with no network: the test
//! plays the host by feeding frames and reading what the machine sends.

use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsWatchName};

use crate::cursor::Cursor;
use crate::link::Status;
use crate::machine::{Config, Effect, Event, Machine, SocketEvent};
use crate::ws::{Command, Output, WsClient};

pub(crate) fn config() -> Config {
    Config {
        base_url: "http://127.0.0.1:8190".into(),
        token: Some("t0ken".into()),
        device_id: "dev-1".into(),
        client_instance_id: "tab-1".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: None,
    }
}

pub(crate) struct Host {
    pub(crate) client: WsClient,
    now: f64,
    socket: Option<Attempt>,
    pub(crate) sent: Vec<Value>,
}

impl Host {
    pub(crate) fn new() -> Self {
        Self {
            client: WsClient::new(config()),
            now: 0.0,
            socket: None,
            sent: Vec::new(),
        }
    }

    fn step(&mut self, event: Event<Command>) -> Vec<Output> {
        let mut out = Vec::new();
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, url } => {
                    assert_eq!(url, "ws://127.0.0.1:8190/ws");
                    self.socket = Some(socket);
                }
                Effect::Send { socket, text } => {
                    assert_eq!(Some(socket), self.socket, "sent on the current socket");
                    self.sent.push(serde_json::from_str(&text).unwrap());
                }
                Effect::Close { .. } | Effect::Sign { .. } | Effect::WakeAt(_) => {}
                Effect::Output(o) => out.push(o),
            }
        }
        out
    }

    pub(crate) fn command(&mut self, command: Command) -> Vec<Output> {
        self.step(Event::Command(command))
    }

    pub(crate) fn frame(&mut self, frame: Value) -> Vec<Output> {
        let socket = self.socket.unwrap();
        self.step(Event::Socket(SocketEvent::Text(socket, frame.to_string())))
    }

    /// The last request of `kind` the machine sent.
    pub(crate) fn request(&self, kind: &str) -> Value {
        self.sent
            .iter()
            .rev()
            .find(|r| r["type"] == kind)
            .cloned()
            .unwrap_or_else(|| panic!("no {kind} sent"))
    }

    pub(crate) fn requests(&self, kind: &str) -> Vec<Value> {
        self.sent
            .iter()
            .filter(|r| r["type"] == kind)
            .cloned()
            .collect()
    }

    pub(crate) fn reply(&mut self, kind: &str, payload: Value) -> Vec<Output> {
        let id = self.request(kind)["id"].clone();
        self.frame(json!({ "id": id, "ok": true, "payload": payload }))
    }

    fn refuse(&mut self, kind: &str, code: &str) -> Vec<Output> {
        let id = self.request(kind)["id"].clone();
        self.frame(json!({ "id": id, "ok": false, "err": { "code": code, "message": code } }))
    }

    /// Open the socket and authenticate.
    pub(crate) fn connect(&mut self) -> Vec<Output> {
        let mut out = self.step(Event::Start);
        out.extend(self.step(Event::Socket(SocketEvent::Opened(self.socket.unwrap()))));
        out.extend(self.reply(
            "authenticate",
            json!({ "historyMode": "server", "protocolVersion": 7 }),
        ));
        out
    }

    /// The live socket dies; the backoff runs out and a new one authenticates.
    pub(crate) fn reconnect(&mut self) -> Vec<Output> {
        let socket = self.socket.unwrap();
        let mut out = self.step(Event::Socket(SocketEvent::Closed {
            socket,
            code: Some(1006),
        }));
        self.now += 10.0;
        out.extend(self.step(Event::Tick));
        assert_ne!(self.socket, Some(socket), "a new socket opened");
        out.extend(self.step(Event::Socket(SocketEvent::Opened(self.socket.unwrap()))));
        out.extend(self.reply("authenticate", json!({ "historyMode": "server" })));
        out
    }

    pub(crate) fn follow(&mut self) {
        self.connect();
        self.command(Command::Subscribe {
            session_id: "s1".into(),
            cursor: Cursor::default(),
        });
        self.frame(batch(&[1, 2, 3]));
        self.reply("subscribe", subscribed(3));
    }
}

pub(crate) fn chunk(seq: u64) -> Value {
    json!({ "sid": "s1", "seq": seq, "type": "message_chunk", "payload": { "content": { "type": "text", "text": format!("w{seq} ") } } })
}

fn batch(seqs: &[u64]) -> Value {
    json!({ "type": "events", "events": seqs.iter().map(|s| chunk(*s)).collect::<Vec<_>>() })
}

fn subscribed(head: u64) -> Value {
    json!({ "sessionId": "s1", "replayed": head, "logEpoch": "e1", "headSeq": head })
}

/// The seqs of the session events among `out`.
fn seqs(out: &[Output]) -> Vec<u64> {
    out.iter()
        .filter_map(|o| match o {
            Output::Event(WsEvent {
                sid: Some(_), seq, ..
            }) => Some(*seq),
            _ => None,
        })
        .collect()
}

#[test]
fn replay_that_overtakes_the_subscribe_reply_is_applied_after_it() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Subscribe {
        session_id: "s1".into(),
        cursor: Cursor::default(),
    });
    assert_eq!(
        host.request("subscribe")["payload"],
        json!({ "sessionId": "s1", "lastSeq": 0 })
    );

    assert_eq!(host.frame(batch(&[1, 2, 3])), vec![]);
    let out = host.reply("subscribe", subscribed(3));

    assert!(matches!(&out[0], Output::Subscribed(r) if r.head_seq == 3));
    assert_eq!(seqs(&out), vec![1, 2, 3]);
}

#[test]
fn a_lost_socket_resubscribes_from_the_cursor_and_skips_what_was_shown() {
    let mut host = Host::new();
    host.follow();
    host.frame(batch(&[4]));

    let out = host.reconnect();
    assert!(out.contains(&Output::Status(Status::Live)));
    assert_eq!(
        host.request("subscribe")["payload"],
        json!({ "sessionId": "s1", "lastSeq": 4, "logEpoch": "e1" })
    );

    // The host replays from its own frontier, overlapping what was shown.
    host.frame(batch(&[3, 4, 5, 6]));
    let mut shown = seqs(&host.reply("subscribe", subscribed(6)));
    shown.extend(seqs(&host.frame(batch(&[7]))));
    assert_eq!(shown, vec![5, 6, 7]);
}

#[test]
fn a_skipped_seq_installs_a_snapshot_and_then_applies_what_followed() {
    let mut host = Host::new();
    host.follow();

    assert_eq!(seqs(&host.frame(batch(&[5]))), Vec::<u64>::new());
    assert_eq!(
        host.request("recover_session_snapshot")["payload"],
        json!({ "sessionId": "s1" })
    );
    assert_eq!(seqs(&host.frame(batch(&[6]))), Vec::<u64>::new());

    let snapshot = json!({
        "sessionId": "s1", "watermark": 5, "headSeq": 5, "logEpoch": "e1",
        "events": [chunk(1), chunk(2), chunk(3), chunk(4), chunk(5)]
    });
    let out = host.reply("recover_session_snapshot", snapshot);

    assert!(matches!(&out[0], Output::Snapshot(s) if s.watermark == 5 && s.events.len() == 5));
    assert_eq!(seqs(&out), vec![6]);
    assert_eq!(host.client.cursor("s1").map(|c| c.last_seq), Some(6));
}

#[test]
fn a_gap_frame_installs_a_snapshot() {
    let mut host = Host::new();
    host.follow();

    host.frame(json!({ "type": "gap", "sid": "s1" }));

    assert_eq!(host.requests("recover_session_snapshot").len(), 1);
}

#[test]
fn a_stale_cursor_installs_a_snapshot() {
    let mut host = Host::new();
    host.follow();
    host.reconnect();

    host.refuse("subscribe", "stale");

    assert_eq!(
        host.request("recover_session_snapshot")["payload"],
        json!({ "sessionId": "s1" })
    );
}

#[test]
fn a_new_log_epoch_under_the_cursor_installs_a_snapshot() {
    let mut host = Host::new();
    host.follow();
    host.reconnect();

    let out = host.reply(
        "subscribe",
        json!({ "sessionId": "s1", "replayed": 0, "logEpoch": "e2", "headSeq": 9 }),
    );

    assert_eq!(out, vec![]);
    assert_eq!(host.requests("recover_session_snapshot").len(), 1);
}

#[test]
fn a_ledgered_command_is_resent_with_its_command_id_and_answered_once() {
    let mut host = Host::new();
    host.connect();
    let payload = json!({ "agentId": "a1", "sessionId": "s1", "text": "hi" });
    host.command(Command::Call {
        call: 9,
        kind: troupe_protocol::ws::WsRequestType::SendPrompt,
        payload: payload.clone(),
        ledgered: true,
    });
    let first = host.request("send_prompt");
    assert_eq!(first["command_id"], "tab-1-w7-1");

    let out = host.reconnect();
    assert!(!out.iter().any(|o| matches!(o, Output::Reply { .. })));
    let again = host.request("send_prompt");
    assert_eq!(again["command_id"], "tab-1-w7-1");
    assert_eq!(again["payload"], payload);
    assert_ne!(again["id"], first["id"]);

    let out = host.reply("send_prompt", json!({ "stopReason": "end_turn" }));
    assert_eq!(
        out,
        vec![Output::Reply {
            call: 9,
            result: Ok(Some(json!({ "stopReason": "end_turn" })))
        }]
    );
}

#[test]
fn a_prompt_with_a_turn_id_is_resent_under_that_id_and_its_receipt_answers() {
    let mut host = Host::new();
    host.connect();
    let payload = json!({ "agentId": "a1", "sessionId": "s1", "turnId": "turn-42", "content": [] });
    host.command(Command::Call {
        call: 5,
        kind: troupe_protocol::ws::WsRequestType::SendPrompt,
        payload,
        ledgered: true,
    });
    assert_eq!(host.request("send_prompt")["command_id"], "turn-42");

    let out = host.reconnect();
    assert!(!out.iter().any(|o| matches!(o, Output::Reply { .. })));
    assert_eq!(host.request("send_prompt")["command_id"], "turn-42");

    let out = host.reply("send_prompt", json!({ "receipt": "in_progress" }));
    assert_eq!(
        out,
        vec![Output::Reply {
            call: 5,
            result: Ok(Some(json!({ "receipt": "in_progress" })))
        }]
    );
}

#[test]
fn an_unledgered_request_on_a_lost_socket_fails_with_closed() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Call {
        call: 3,
        kind: troupe_protocol::ws::WsRequestType::ListPersistedSessions,
        payload: json!({}),
        ledgered: false,
    });

    let out = host.reconnect();

    let failed: Vec<(u64, String)> = out
        .iter()
        .filter_map(|o| match o {
            Output::Reply {
                call,
                result: Err(e),
            } => Some((*call, e.code.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(failed, vec![(3, "closed".to_owned())]);
    assert_eq!(host.requests("list_persisted_sessions").len(), 1);
}

#[test]
fn a_command_the_host_still_runs_is_asked_again_after_a_second() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Call {
        call: 4,
        kind: troupe_protocol::ws::WsRequestType::CreateSession,
        payload: json!({ "agentId": "a1" }),
        ledgered: true,
    });

    assert_eq!(
        host.reply("create_session", json!({ "receipt": "in_progress" })),
        vec![]
    );
    host.now += 1.0;
    host.step(Event::Tick);

    let resends = host.requests("create_session");
    assert_eq!(resends.len(), 2);
    assert_eq!(resends[1]["command_id"], resends[0]["command_id"]);
}

#[test]
fn a_resent_prompt_complete_for_a_seen_turn_is_not_shown_twice() {
    let mut host = Host::new();
    host.follow();
    let done = |seq: u64| json!({ "sid": "s1", "seq": seq, "type": "prompt_complete", "payload": { "turnId": "t1" } });

    let first = host.frame(done(4));
    let second = host.frame(done(5));

    assert_eq!(seqs(&first), vec![4]);
    assert_eq!(seqs(&second), Vec::<u64>::new());
    assert_eq!(seqs(&host.frame(batch(&[6]))), vec![6]);
}

#[test]
fn a_skipped_watch_revision_rewatches_and_a_reconnect_rewatches_every_watch() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Watch {
        watch: WsWatchName::Projects,
        scope: String::new(),
    });
    let frame = |n: u64, body: Value| {
        let mut f = json!({ "type": "watch", "watch": "projects", "scope": "", "revision": { "hostEpoch": "h1", "n": n } });
        f.as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        f
    };

    let state = host.frame(frame(
        1,
        json!({ "reset": true, "state": { "projects": [] } }),
    ));
    assert_eq!(
        state,
        vec![Output::WatchState {
            watch: WsWatchName::Projects,
            scope: String::new(),
            state: json!({ "projects": [] })
        }]
    );
    let delta = host.frame(frame(2, json!({ "delta": { "projects": ["a"] } })));
    assert_eq!(
        delta,
        vec![Output::WatchDelta {
            watch: WsWatchName::Projects,
            scope: String::new(),
            delta: json!({ "projects": ["a"] })
        }]
    );

    assert_eq!(
        host.frame(frame(4, json!({ "delta": { "projects": ["b"] } }))),
        vec![]
    );
    assert_eq!(host.requests("watch").len(), 2);

    host.reconnect();
    assert_eq!(host.requests("watch").len(), 3);
    assert_eq!(
        host.request("watch")["payload"],
        json!({ "watch": "projects", "scope": "" })
    );
}

#[test]
fn a_refused_token_halts_and_never_reconnects() {
    let mut host = Host::new();
    host.step(Event::Start);
    host.step(Event::Socket(SocketEvent::Opened(host.socket.unwrap())));
    assert_eq!(
        host.request("authenticate")["payload"],
        json!({ "token": "t0ken", "protocolVersion": 7, "deviceId": "dev-1", "clientInstanceId": "tab-1" })
    );

    let out = host.refuse("authenticate", "unauthorized");
    assert_eq!(
        out,
        vec![Output::Status(Status::Halted {
            code: "unauthorized".into(),
            message: "unauthorized".into()
        })]
    );

    let before = host.socket;
    host.now += 60.0;
    host.step(Event::Tick);
    assert_eq!(host.socket, before);
}

#[test]
fn frames_from_a_replaced_socket_are_ignored() {
    let mut host = Host::new();
    host.follow();
    let old = host.socket.unwrap();
    host.reconnect();

    let out = host.step(Event::Socket(SocketEvent::Text(
        old,
        batch(&[4]).to_string(),
    )));

    assert_eq!(out, vec![]);
    assert_eq!(host.client.cursor("s1").map(|c| c.last_seq), Some(3));
}

#[test]
fn a_late_refusal_for_a_replaced_subscribe_leaves_the_new_one_alone() {
    let mut host = Host::new();
    host.connect();
    let subscribe = || Command::Subscribe {
        session_id: "s1".into(),
        cursor: Cursor::default(),
    };
    host.command(subscribe());
    let first = host.request("subscribe")["id"].clone();
    host.command(Command::Unsubscribe {
        session_id: "s1".into(),
    });
    host.command(subscribe());

    let late = host.frame(
        json!({ "id": first, "ok": false, "err": { "code": "not_found", "message": "gone" } }),
    );
    assert_eq!(late, vec![]);

    let out = host.reply("subscribe", subscribed(3));
    assert!(matches!(&out[0], Output::Subscribed(r) if r.head_seq == 3));
    assert_eq!(seqs(&host.frame(batch(&[1, 2, 3, 4]))), vec![1, 2, 3, 4]);
}

fn watch_frame(n: u64, body: Value) -> Value {
    let mut f = json!({ "type": "watch", "watch": "projects", "scope": "", "revision": { "hostEpoch": "h1", "n": n } });
    f.as_object_mut()
        .unwrap()
        .extend(body.as_object().unwrap().clone());
    f
}

fn watch_projects() -> Command {
    Command::Watch {
        watch: WsWatchName::Projects,
        scope: String::new(),
    }
}

#[test]
fn a_late_refusal_for_a_replaced_watch_is_not_reported() {
    let mut host = Host::new();
    host.connect();
    host.command(watch_projects());
    let first = host.request("watch")["id"].clone();
    host.command(Command::Unwatch {
        watch: WsWatchName::Projects,
        scope: String::new(),
    });
    host.command(watch_projects());
    host.frame(watch_frame(
        1,
        json!({ "reset": true, "state": { "projects": [] } }),
    ));

    let late = host.frame(
        json!({ "id": first, "ok": false, "err": { "code": "rate_limited", "message": "busy" } }),
    );
    assert_eq!(late, vec![]);

    let delta = host.frame(watch_frame(2, json!({ "delta": { "projects": ["a"] } })));
    assert_eq!(
        delta,
        vec![Output::WatchDelta {
            watch: WsWatchName::Projects,
            scope: String::new(),
            delta: json!({ "projects": ["a"] })
        }]
    );
}

#[test]
fn a_watch_refused_for_a_passing_reason_is_asked_again_and_a_final_refusal_is_not() {
    let mut host = Host::new();
    host.connect();
    host.command(watch_projects());

    let out = host.refuse("watch", "rate_limited");
    assert!(
        matches!(&out[..], [Output::WatchRefused { error, .. }] if error.code == "rate_limited")
    );
    host.now += 0.5;
    host.step(Event::Tick);
    assert_eq!(
        host.requests("watch").len(),
        1,
        "not before the retry delay"
    );
    host.now += 0.5;
    host.step(Event::Tick);
    assert_eq!(host.requests("watch").len(), 2);

    host.refuse("watch", "unsupported");
    host.now += 60.0;
    host.step(Event::Tick);
    assert_eq!(host.requests("watch").len(), 2);
}

#[test]
fn a_refused_watch_is_asked_for_again_while_it_is_wanted() {
    let mut host = Host::new();
    host.connect();
    host.command(watch_projects());

    let delays = [1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0, 30.0];
    for (asked, delay) in delays.into_iter().enumerate() {
        host.refuse("watch", "CREW_INITIATIVE_FAILED");
        host.now += delay - 0.5;
        host.step(Event::Tick);
        assert_eq!(host.requests("watch").len(), asked + 1, "{delay} s");
        host.now += 0.5;
        host.step(Event::Tick);
        assert_eq!(host.requests("watch").len(), asked + 2, "{delay} s");
    }

    host.refuse("watch", "CREW_INITIATIVE_FAILED");
    host.command(Command::Unwatch {
        watch: WsWatchName::Projects,
        scope: String::new(),
    });
    host.now += 60.0;
    host.step(Event::Tick);
    assert_eq!(host.requests("watch").len(), delays.len() + 1);
}

#[test]
fn a_new_link_asks_for_a_refused_watch_once_and_forgets_the_old_retry() {
    let mut host = Host::new();
    host.connect();
    host.command(watch_projects());
    for delay in [1.0, 2.0, 4.0, 8.0] {
        host.refuse("watch", "rate_limited");
        host.now += delay;
        host.step(Event::Tick);
    }
    host.refuse("watch", "rate_limited");
    let old_due = host.now + 16.0;
    assert_eq!(host.requests("watch").len(), 5);

    host.reconnect();
    assert!(host.now < old_due);
    assert_eq!(host.requests("watch").len(), 6);
    host.now = old_due;
    host.step(Event::Tick);
    assert_eq!(host.requests("watch").len(), 6);
}

#[test]
fn an_authenticate_reply_after_the_handshake_budget_is_not_reported() {
    let mut host = Host::new();
    host.step(Event::Start);
    host.step(Event::Socket(SocketEvent::Opened(host.socket.unwrap())));
    host.now = crate::link::HANDSHAKE_S + 1.0;

    let out = host.reply("authenticate", json!({ "historyMode": "server" }));

    assert!(
        !out.iter().any(|o| matches!(o, Output::Authenticated(_))),
        "{out:?}"
    );
}

#[test]
fn a_turn_the_snapshot_completed_is_not_completed_again() {
    let mut host = Host::new();
    host.follow();
    host.frame(batch(&[5]));
    let done = |seq: u64| json!({ "sid": "s1", "seq": seq, "type": "prompt_complete", "payload": { "turnId": "t1" } });
    let snapshot = json!({
        "sessionId": "s1", "watermark": 5, "headSeq": 5, "logEpoch": "e1",
        "events": [chunk(1), chunk(2), chunk(3), done(4), chunk(5)]
    });
    host.reply("recover_session_snapshot", snapshot);

    assert_eq!(seqs(&host.frame(done(6))), Vec::<u64>::new());
}

#[test]
fn a_call_handle_already_in_use_is_refused_and_the_first_call_kept() {
    let mut host = Host::new();
    host.connect();
    let call = |text: &str| Command::Call {
        call: 5,
        kind: troupe_protocol::ws::WsRequestType::ListPersistedSessions,
        payload: json!({ "text": text }),
        ledgered: false,
    };
    host.command(call("first"));

    let out = host.command(call("second"));

    assert!(
        matches!(&out[..], [Output::Reply { call: 5, result: Err(e) }] if e.code == "duplicate_call"),
        "{out:?}"
    );
    assert_eq!(host.requests("list_persisted_sessions").len(), 1);
    assert_eq!(
        host.reply("list_persisted_sessions", json!({ "sessions": [] })),
        vec![Output::Reply {
            call: 5,
            result: Ok(Some(json!({ "sessions": [] })))
        }]
    );
}

#[test]
fn raw_call_forwards_type_replies_and_fails_with_closed_on_drop() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::RawCall {
        call: 11,
        kind: "browser_tab_open".into(),
        payload: json!({ "projectId": "p1", "url": "http://127.0.0.1:8199/" }),
        command_id: None,
    });
    assert_eq!(
        host.request("browser_tab_open")["payload"],
        json!({ "projectId": "p1", "url": "http://127.0.0.1:8199/" })
    );
    assert!(host.request("browser_tab_open").get("command_id").is_none(), "an unledgered raw call carries no id");
    assert_eq!(
        host.reply("browser_tab_open", json!({ "tabId": "tab-1" })),
        vec![Output::Reply {
            call: 11,
            result: Ok(Some(json!({ "tabId": "tab-1" })))
        }]
    );

    host.command(Command::RawCall {
        call: 12,
        kind: "browser_tab_navigate".into(),
        payload: json!({ "tabId": "tab-1", "url": "https://example.com/" }),
        command_id: None,
    });
    let out = host.reconnect();
    assert!(out.iter().any(|o| matches!(
        o,
        Output::Reply {
            call: 12,
            result: Err(e)
        } if e.code == "closed"
    )));
}

#[test]
fn a_refused_raw_call_settles_with_the_details_the_host_sent() {
    let mut host = Host::new();
    host.connect();
    for (call, details) in [(21, json!({ "issues": [{ "message": "no time" }] })), (22, json!({ "currentRevision": 5 }))] {
        host.command(Command::RawCall {
            call,
            kind: "crew_routine_save".into(),
            payload: json!({ "memberId": "mia" }),
            command_id: Some(format!("save-{call}")),
        });
        let id = host.request("crew_routine_save")["id"].clone();
        let out = host.frame(json!({
            "id": id, "ok": false, "err": { "code": "VALIDATION_ERROR", "message": "no time", "details": &details }
        }));
        assert!(
            matches!(&out[..], [Output::Reply { call: settled, result: Err(e) }]
                if *settled == call && e.code == "VALIDATION_ERROR" && e.message == "no time" && e.details.as_ref() == Some(&details)),
            "{out:?}"
        );
    }
}

#[test]
fn a_raw_call_with_a_command_id_is_ledgered_and_resent_with_it() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::RawCall {
        call: 13,
        kind: "crew_member_memory_remove".into(),
        payload: json!({ "memberId": "mia", "noteId": "note-1" }),
        command_id: Some("mem-remove-1".into()),
    });
    let first = host.request("crew_member_memory_remove");
    assert_eq!(first["command_id"], json!("mem-remove-1"));
    assert_eq!(first["payload"], json!({ "memberId": "mia", "noteId": "note-1" }));

    let out = host.reconnect();
    assert!(
        !out.iter().any(|o| matches!(o, Output::Reply { call: 13, .. })),
        "the ledgered raw command is retried rather than failed closed"
    );
    let sent = host.requests("crew_member_memory_remove");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["command_id"], json!("mem-remove-1"));
    assert_ne!(sent[0]["id"], sent[1]["id"], "the retry is a new frame carrying the same command id");
    assert_eq!(
        host.reply("crew_member_memory_remove", json!({ "notes": [], "file": "MEMORY.md", "truncated": false })),
        vec![Output::Reply {
            call: 13,
            result: Ok(Some(json!({ "notes": [], "file": "MEMORY.md", "truncated": false })))
        }]
    );
}

#[test]
fn raw_events_emit_standalone_and_inside_session_batches_without_breaking_cursor() {
    let mut host = Host::new();
    host.follow();

    let standalone = host.frame(json!({
        "type": "browser_stop_changed",
        "payload": { "sessionId": "s1", "stopped": true }
    }));
    assert_eq!(
        standalone,
        vec![Output::RawEvent {
            sid: None,
            seq: 0,
            kind: "browser_stop_changed".into(),
            payload: json!({ "sessionId": "s1", "stopped": true })
        }]
    );

    let mixed = host.frame(json!({
        "type": "events",
        "events": [
            { "sid": "s1", "seq": 4, "type": "browser_agent_tab", "payload": { "action": "opened", "tabId": "t1" } },
            chunk(5)
        ]
    }));
    assert!(mixed.iter().any(|o| matches!(
        o,
        Output::RawEvent { sid: Some(sid), seq: 4, kind, .. }
            if sid == "s1" && kind == "browser_agent_tab"
    )));
    assert_eq!(seqs(&mixed), vec![5]);
    assert_eq!(host.client.cursor("s1").map(|c| c.last_seq), Some(5));
}

fn raw(seq: u64) -> Value {
    json!({ "sid": "s1", "seq": seq, "type": "browser_agent_tab", "payload": { "action": "opened", "tabId": format!("t{seq}") } })
}

/// Every session event among `out`, typed or raw, as (seq, is raw).
fn shown(out: &[Output]) -> Vec<(u64, bool)> {
    out.iter()
        .filter_map(|o| match o {
            Output::Event(event) if event.sid.is_some() => Some((event.seq, false)),
            Output::RawEvent { sid: Some(_), seq, .. } => Some((*seq, true)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_raw_event_that_overtakes_the_subscribe_reply_waits_for_its_turn() {
    let mut host = Host::new();
    host.follow();
    host.reconnect();

    let early = host.frame(json!({ "type": "events", "events": [chunk(4), raw(5), chunk(6)] }));
    assert_eq!(early, vec![], "nothing is shown past an event that is still held");
    assert_eq!(host.frame(raw(7)), vec![], "a live one overtakes the reply too");
    assert_eq!(host.client.cursor("s1").map(|c| c.last_seq), Some(3));

    let out = host.reply("subscribe", subscribed(6));
    assert_eq!(shown(&out), [(4, false), (5, true), (6, false), (7, true)]);
    assert_eq!(shown(&host.frame(chunk(8))), [(8, false)]);
    assert!(host.requests("recover_session_snapshot").is_empty(), "the raw event at 7 left no hole");
}

#[test]
fn a_dropped_socket_during_a_subscribe_replays_from_before_a_raw_event() {
    let mut host = Host::new();
    host.follow();
    host.reconnect();
    host.frame(json!({ "type": "events", "events": [chunk(4), raw(5)] }));

    host.reconnect();
    assert_eq!(host.request("subscribe")["payload"]["lastSeq"], 3);
    host.frame(json!({ "type": "events", "events": [chunk(4), raw(5)] }));
    assert_eq!(shown(&host.reply("subscribe", subscribed(5))), [(4, false), (5, true)], "each one once");
}

/// A raw event the host keeps out of its log, so no snapshot has it.
fn unlogged(seq: u64) -> Value {
    json!({ "sid": "s1", "seq": seq, "type": "browser_stop_changed", "payload": { "sessionId": "s1", "stopped": true } })
}

fn snapshot(epoch: &str, watermark: u64, events: Vec<Value>) -> Value {
    json!({ "sessionId": "s1", "watermark": watermark, "headSeq": watermark, "logEpoch": epoch, "events": events })
}

/// The seqs of the events the snapshot among `out` installs, and where it stands in `out`.
fn installed(out: &[Output]) -> (usize, Vec<u64>) {
    let found = out.iter().enumerate().find_map(|(at, o)| match o {
        Output::Snapshot(s) => Some((at, s.events.iter().map(|e| e.seq).collect())),
        _ => None,
    });
    found.expect("a snapshot")
}

#[test]
fn a_snapshot_with_events_of_an_unknown_type_keeps_the_chat_and_shows_the_missed_ones() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Subscribe { session_id: "s1".into(), cursor: Cursor::default() });
    host.frame(json!({ "type": "events", "events": [chunk(1), raw(2), chunk(3)] }));
    assert_eq!(shown(&host.reply("subscribe", subscribed(3))), [(1, false), (2, true), (3, false)]);

    // 4 is lost. The host logs the tab at 5, and not the stop at 6.
    assert_eq!(host.frame(raw(5)), vec![], "seq 4 is missing");
    assert_eq!(host.frame(unlogged(6)), vec![], "the snapshot is on its way");
    assert_eq!(host.frame(raw(8)), vec![]);
    assert_eq!(host.client.cursor("s1").map(|c| c.last_seq), Some(3));

    let log = vec![chunk(1), raw(2), chunk(3), raw(4), raw(5), chunk(7)];
    let out = host.reply("recover_session_snapshot", snapshot("e1", 7, log));
    assert_eq!(shown(&out), [(4, true), (5, true), (6, true), (8, true)], "each missed one once, and 2 not again");
    assert_eq!(installed(&out), (3, vec![1, 3, 7]), "what the snapshot covers comes before it");
    assert_eq!(host.client.cursor("s1").map(|c| c.last_seq), Some(8));
    assert_eq!(shown(&host.frame(chunk(9))), [(9, false)], "the chat is still followed");
}

#[test]
fn the_raw_events_of_a_log_that_was_not_followed_are_history() {
    let mut host = Host::new();
    host.follow();
    host.reconnect();
    assert_eq!(host.frame(raw(3)), vec![], "live on the new log, and held");
    host.refuse("subscribe", "stale");

    let out = host.reply("recover_session_snapshot", snapshot("e2", 3, vec![chunk(1), raw(2), raw(3)]));
    assert_eq!(shown(&out), [(3, true)], "only what arrived live, though the old log got as far as 3");
    assert_eq!(installed(&out).1, [1]);
}

#[test]
fn an_unreadable_event_in_a_snapshot_costs_only_itself() {
    let mut host = Host::new();
    host.follow();
    host.frame(batch(&[5]));

    let mut broken = chunk(4);
    broken["seq"] = json!("four");
    let log = vec![chunk(1), chunk(2), chunk(3), broken, json!({ "seq": 4 }), chunk(5)];
    let out = host.reply("recover_session_snapshot", snapshot("e1", 5, log));
    assert_eq!(installed(&out).1, [1, 2, 3, 5]);
    assert_eq!(shown(&host.frame(chunk(6))), [(6, false)]);
}

#[test]
fn each_authenticate_reads_the_host_local_credential_again() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    let mut host = Host::new();
    host.client = WsClient::new(Config {
        expected_host_id: None,
        host_local: Some(crate::machine::HostLocalCredential::new(move || {
            let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
            Some(format!("credential-{n}"))
        })),
        device: None,
        ..config()
    });
    host.connect();
    assert_eq!(host.request("authenticate")["payload"]["hostLocalToken"], "credential-1");
    host.reconnect();
    assert_eq!(
        host.request("authenticate")["payload"]["hostLocalToken"],
        "credential-2",
        "a restarted server writes a new credential; the reconnect reads it"
    );
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

/// The types of the frames sent since `from`.
fn sent_types(host: &Host, from: usize) -> Vec<String> {
    host.sent[from..].iter().map(|f| f["type"].as_str().unwrap_or_default().to_owned()).collect()
}

#[test]
fn a_hidden_page_keeps_the_background_ceiling_after_every_frame_it_sends() {
    let mut host = Host::new();
    host.connect();

    let mark = host.sent.len();
    host.command(Command::Visibility { hidden: true });
    assert_eq!(sent_types(&host, mark), ["background"]);
    assert_eq!(host.sent.last().unwrap(), &json!({ "type": "background" }));

    // The keepalive ping is a normal frame, which ends the host's background ceiling.
    host.now = 20.0;
    host.frame(json!({ "type": "heartbeat" }));
    host.now = crate::link::PING_EVERY_S + 0.5;
    let mark = host.sent.len();
    host.step(Event::Tick);
    assert_eq!(sent_types(&host, mark), ["ping", "background"]);

    let mark = host.sent.len();
    host.command(Command::Call {
        call: 1,
        kind: troupe_protocol::ws::WsRequestType::ListPersistedSessions,
        payload: json!({}),
        ledgered: false,
    });
    assert_eq!(sent_types(&host, mark), ["list_persisted_sessions", "background"]);

    let mark = host.sent.len();
    host.command(Command::Visibility { hidden: false });
    assert_eq!(sent_types(&host, mark), ["foreground", "ping"]);

    host.now = 50.0;
    host.frame(json!({ "type": "heartbeat" }));
    host.now = 2.0 * crate::link::PING_EVERY_S + 1.0;
    let mark = host.sent.len();
    host.step(Event::Tick);
    assert_eq!(sent_types(&host, mark), ["ping"]);
}

/// The React client's `shared/cas` write (`web-persistence-api.ts`): `store_write` with
/// `{ key, value, expected, commandId }` in the payload. The host's store reads the id only
/// from there, so an envelope id alone is refused with `VALIDATION_ERROR`.
#[test]
fn a_shared_cas_write_carries_its_command_id_in_the_payload_as_react_sends_it() {
    let mut host = Host::new();
    host.connect();
    let value = json!({ "_version": 1, "data": { "v": 2 } });
    let expected = json!({ "_version": 1, "data": { "v": 1 } });
    host.command(Command::Call {
        call: 4,
        kind: troupe_protocol::ws::WsRequestType::StoreWrite,
        payload: json!({ "key": "shared/cas/sidebar/layout", "value": value, "expected": expected }),
        ledgered: true,
    });
    let first = host.request("store_write");
    let id = first["command_id"].as_str().expect("ledgered").to_owned();
    assert_eq!(
        first["payload"],
        json!({ "key": "shared/cas/sidebar/layout", "value": value, "expected": expected, "commandId": id })
    );

    // A resend after a dropped socket is the same write: the same id, in the payload too.
    host.reconnect();
    let again = host.request("store_write");
    assert_ne!(again["id"], first["id"]);
    assert_eq!(again["payload"], first["payload"]);

    // A device key carries none, as React sends it.
    host.command(Command::Call {
        call: 5,
        kind: troupe_protocol::ws::WsRequestType::StoreWrite,
        payload: json!({ "key": "device/dev-1/x", "value": value }),
        ledgered: true,
    });
    assert_eq!(host.request("store_write")["payload"], json!({ "key": "device/dev-1/x", "value": value }));
}

/// A usage check opens a real account and can take minutes. The host gives it 180 s, so the client must not
/// report a failure, or ask for a second check, before the host answers.
#[test]
fn a_usage_check_waits_for_the_host_as_long_as_the_host_works_on_it() {
    let mut host = Host::new();
    host.connect();
    host.command(Command::Call {
        call: 9,
        kind: troupe_protocol::ws::WsRequestType::CheckAntigravityUsage,
        payload: json!({ "accountId": "personal" }),
        ledgered: true,
    });
    for _ in 0..19 {
        host.now += 10.0;
        let mut out = host.frame(json!({ "type": "heartbeat" }));
        out.extend(host.step(Event::Tick));
        assert!(!out.iter().any(|o| matches!(o, Output::Reply { .. })), "no answer of its own at {} s: {out:?}", host.now);
    }
    assert_eq!(host.requests("check_antigravity_usage").len(), 1, "one check, not a second one while the first runs");
    let out = host.reply("check_antigravity_usage", json!({ "status": "ok" }));
    assert_eq!(out, vec![Output::Reply { call: 9, result: Ok(Some(json!({ "status": "ok" }))) }], "the late answer still counts");
}

/// The app asks for its chats as soon as it starts. Before the host has let the client in, the question would be refused
/// and the list would look empty, so it waits for the handshake.
#[test]
fn the_chat_list_is_asked_for_only_after_the_host_let_the_client_in() {
    let mut host = Host::new();
    host.command(Command::Call {
        call: 1,
        kind: troupe_protocol::ws::WsRequestType::ListPersistedSessions,
        payload: json!({}),
        ledgered: false,
    });
    host.step(Event::Start);
    assert!(host.sent.is_empty(), "no socket yet: {:?}", host.sent);
    host.step(Event::Socket(SocketEvent::Opened(host.socket.unwrap())));
    host.step(Event::Tick);
    assert_eq!(host.requests("authenticate").len(), 1);
    assert_eq!(host.sent.len(), 1, "only the handshake goes out: {:?}", host.sent);
    host.reply("authenticate", json!({ "historyMode": "server", "protocolVersion": 7 }));
    assert_eq!(host.requests("list_persisted_sessions").len(), 1, "then the list is asked for");
    let out = host.reply("list_persisted_sessions", json!([]));
    assert_eq!(out, vec![Output::Reply { call: 1, result: Ok(Some(json!([]))) }]);
}
