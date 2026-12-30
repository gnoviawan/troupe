//! Ports of `lib/agent-chat-notify.test.ts`, `lib/terminal-idle-notify.test.ts` and the
//! deferred-finish cases of `hooks/use-agent-chat-notification.test.ts`.

use std::collections::BTreeMap;

use serde_json::json;

use super::chat::{self, ChatNotifier, DEFERRED_FINISH_SETTLE, Event, Request, Session, Snapshot, decide};
use super::terminal::{self, IdleState, IdleTracker, MIN_BUSY, QUIET, evaluate, is_viewing, record_output};
use super::{Target, sanitize};

fn session() -> Session {
    Session { project_id: "p1".into(), ..Session::default() }
}

fn with(f: impl FnOnce(&mut Session)) -> Session {
    let mut s = session();
    f(&mut s);
    s
}

fn snap(s1: Session) -> Snapshot {
    Snapshot {
        sessions: BTreeMap::from([("s1".to_owned(), s1)]),
        notify_turn_finished: true,
        notify_needs_you: true,
        ..Snapshot::default()
    }
}

fn finished(id: &str) -> Event {
    Event::TurnFinished { session_id: id.into(), deferred: false }
}

fn req(id: &str) -> Request {
    Request { id: id.into(), session_id: "s1".into() }
}

fn message(role: &str, text: &str) -> crate::acp::types::ChatMessage {
    serde_json::from_value(json!({ "id": "m", "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 0 }))
        .expect("a message")
}

#[test]
fn a_derived_title_is_the_first_user_lines_start_cut_at_48() {
    use crate::acp::types::derived_title;
    let long = "x".repeat(60);
    let messages = vec![
        message("agent", "Hello"),
        message("user", &format!("  First line {long}\nsecond line")),
    ];
    let title = derived_title(&messages).expect("a title");
    assert_eq!(title, format!("First line {}", "x".repeat(37)) + "…", "48 characters then an ellipsis");
    assert_eq!(derived_title(&[message("user", "Short\nrest")]).as_deref(), Some("Short"));
    assert_eq!(derived_title(&[message("agent", "no user")]), None);
    assert_eq!(derived_title(&[message("user", "   \n")]), None);
    let mut update = message("user", "not the prompt");
    update.rest.insert("subagentUpdate".into(), json!({}));
    assert_eq!(derived_title(&[update]), None, "a host wake is not the user's prompt");
}

/// Each input and title pair is pinned in `acp-history-persistence.test.ts` against `deriveTitle`.
#[test]
fn a_derived_title_reads_pills_as_the_web_client_does() {
    use crate::acp::types::derived_title;
    let cases = [
        ("run \u{E000}tidy\u{E001}\u{E002}\u{2007}\u{E003} now", "run (tidy) now"),
        ("\u{E006}main.rs\u{1F}/abs/path/main.rs\u{E007} explain this", "(main.rs) explain this"),
        ("\u{E004}compact\u{E005} keep the plan", "/compact keep the plan"),
        ("Compare \u{E008}hello%20world\u{E009} with this", "Compare [Context 1] with this"),
        ("\u{E00C}browser\u{E00D} open the docs", "Browser open the docs"),
        ("\u{E010}Plan notes\u{1F}note-1\u{E011} follow this", "Plan notes follow this"),
        ("\nFix the build\nthen ship", "Fix the build"),
    ];
    for (text, title) in cases {
        assert_eq!(derived_title(&[message("user", text)]).as_deref(), Some(title), "{text:?}");
    }
}

#[test]
fn the_first_snapshot_is_silent() {
    assert!(decide(None, &snap(session())).is_empty());
}

#[test]
fn a_finished_turn_notifies_for_each_notifiable_reason() {
    for reason in ["end_turn", "refusal", "max_tokens", "max_turn_requests"] {
        let prev = snap(with(|s| (s.busy, s.turn_end_seq) = (true, 1)));
        let next = snap(with(|s| (s.turn_end_seq, s.stop_reason) = (2, Some(reason.into()))));
        assert_eq!(decide(Some(&prev), &next), vec![finished("s1")], "{reason}");
    }
}

#[test]
fn a_background_command_defers_the_finished_ping() {
    let prev = snap(with(|s| (s.busy, s.turn_end_seq) = (true, 1)));
    let next = snap(with(|s| {
        (s.turn_end_seq, s.stop_reason, s.background_running) = (2, Some("end_turn".into()), true);
    }));
    assert_eq!(decide(Some(&prev), &next), vec![Event::TurnFinishDeferred { session_id: "s1".into() }]);
}

#[test]
fn a_deferred_finish_settles_only_once_idle_with_no_background_command() {
    let base = |f: fn(&mut Session)| {
        let mut snapshot = snap(with(|s| {
            (s.turn_end_seq, s.stop_reason) = (2, Some("end_turn".into()));
            f(s);
        }));
        snapshot.deferred_finishes.insert("s1".into());
        snapshot
    };
    let waiting = base(|s| s.background_running = true);
    let woke_up = base(|s| s.busy = true);
    let idle = base(|_| {});
    assert!(decide(Some(&waiting), &waiting).is_empty());
    assert!(decide(Some(&waiting), &woke_up).is_empty());
    assert_eq!(decide(Some(&woke_up), &idle), vec![Event::TurnFinished { session_id: "s1".into(), deferred: true }]);
}

#[test]
fn a_cancelled_turn_a_queued_prompt_a_viewed_chat_and_an_ephemeral_session_stay_silent() {
    let prev = snap(with(|s| s.busy = true));
    let cancelled = snap(with(|s| (s.turn_end_seq, s.stop_reason) = (1, Some("cancelled".into()))));
    assert!(decide(Some(&prev), &cancelled).is_empty());

    let queued = snap(with(|s| (s.turn_end_seq, s.stop_reason, s.queue_length) = (1, Some("end_turn".into()), 1)));
    assert!(decide(Some(&prev), &queued).is_empty());

    let mut viewed = snap(with(|s| (s.turn_end_seq, s.stop_reason) = (1, Some("end_turn".into()))));
    viewed.viewing_session_id = Some("s1".into());
    viewed.permissions = vec![req("req-1")];
    assert!(decide(Some(&snap(session())), &viewed).is_empty());

    let prev = snap(with(|s| (s.ephemeral, s.busy) = (true, true)));
    let mut ephemeral = snap(with(|s| (s.ephemeral, s.turn_end_seq, s.stop_reason) = (true, 1, Some("end_turn".into()))));
    ephemeral.permissions = vec![req("req-1")];
    assert!(decide(Some(&prev), &ephemeral).is_empty());

    let mut no_project = snap(with(|s| s.project_id.clear()));
    no_project.permissions = vec![req("req-1")];
    assert!(decide(Some(&snap(session())), &no_project).is_empty());
}

#[test]
fn a_new_permission_and_question_notify_once() {
    let prev = snap(session());
    let mut next = snap(session());
    next.permissions = vec![req("req-1")];
    next.questions = vec![req("q-1")];
    assert_eq!(
        decide(Some(&prev), &next),
        vec![
            Event::NeedsApproval { session_id: "s1".into(), request_id: "req-1".into() },
            Event::HasQuestion { session_id: "s1".into(), question_id: "q-1".into() },
        ]
    );
    assert!(decide(Some(&next), &next).is_empty());
}

#[test]
fn each_setting_silences_only_its_own_group() {
    let prev = snap(with(|s| s.busy = true));
    let done = || {
        let mut next = snap(with(|s| (s.turn_end_seq, s.stop_reason) = (1, Some("end_turn".into()))));
        next.permissions = vec![req("req-1")];
        next
    };
    let mut finished_off = done();
    finished_off.notify_turn_finished = false;
    assert_eq!(decide(Some(&prev), &finished_off), vec![Event::NeedsApproval { session_id: "s1".into(), request_id: "req-1".into() }]);
    let mut needs_off = done();
    needs_off.notify_needs_you = false;
    assert_eq!(decide(Some(&prev), &needs_off), vec![finished("s1")]);
}

fn running(s: &mut Session) {
    s.turn_end_seq = 1;
    s.stop_reason = Some("end_turn".into());
    s.background_running = true;
}

fn ended(s: &mut Session) {
    s.turn_end_seq = 1;
    s.stop_reason = Some("end_turn".into());
}

#[test]
fn the_notifier_sends_one_ping_when_a_live_turn_finishes() {
    let mut n = ChatNotifier::default();
    assert_eq!(n.step(snap(with(|s| s.busy = true)), 0.0).send, vec![]);
    let step = n.step(snap(with(ended)), 1.0);
    assert_eq!(step.send, vec![finished("s1")]);
    assert!(n.step(snap(with(ended)), 2.0).send.is_empty());
}

#[test]
fn a_deferred_finish_waits_for_the_command_to_end_and_the_chat_to_stay_idle() {
    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    let step = n.step(snap(with(running)), 1.0);
    assert_eq!((step.send.len(), step.deferred), (0, vec!["s1".to_owned()]));
    assert!(n.step(snap(with(ended)), 2.0).send.is_empty());
    assert_eq!(n.next_due(), Some(2.0 + DEFERRED_FINISH_SETTLE));
    assert!(n.step(snap(with(ended)), 2.0 + DEFERRED_FINISH_SETTLE - 0.001).send.is_empty());
    assert_eq!(
        n.step(snap(with(ended)), 2.0 + DEFERRED_FINISH_SETTLE).send,
        vec![Event::TurnFinished { session_id: "s1".into(), deferred: true }]
    );
    assert!(n.step(snap(with(ended)), 20.0).send.is_empty());
    assert_eq!(n.next_due(), None);
}

#[test]
fn the_settle_window_restarts_when_the_agent_wakes_up() {
    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    n.step(snap(with(running)), 0.0);
    n.step(snap(with(ended)), 0.0);
    n.step(snap(with(|s| (ended(s), s.busy = true).1)), 4.0);
    n.step(snap(with(ended)), 4.5);
    assert!(n.step(snap(with(ended)), 4.5 + DEFERRED_FINISH_SETTLE - 0.001).send.is_empty());
    assert_eq!(n.step(snap(with(ended)), 4.5 + DEFERRED_FINISH_SETTLE).send.len(), 1);
}

#[test]
fn a_later_cancelled_turn_drops_the_deferred_finish() {
    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    n.step(snap(with(running)), 0.0);
    n.step(snap(with(|s| (s.turn_end_seq, s.stop_reason) = (2, Some("cancelled".into())))), 1.0);
    assert!(n.step(snap(session()), 20.0).send.is_empty());
    assert_eq!(n.next_due(), None);
}

#[test]
fn a_deferred_finish_is_silent_when_the_chat_is_viewed_as_it_settles() {
    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    n.step(snap(with(running)), 0.0);
    n.step(snap(with(ended)), 0.0);
    let mut viewed = snap(with(ended));
    viewed.viewing_session_id = Some("s1".into());
    assert!(n.step(viewed, DEFERRED_FINISH_SETTLE).send.is_empty());
}

#[test]
fn the_snapshot_reads_the_acp_store() {
    let mut acp = crate::acp::State::default();
    let session = json!({
        "id": "s1", "agentId": "a1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null,
        "projectId": "p1",
        "backgroundCommands": { "agentId": "a1", "revision": 1, "commands": [{ "state": "running" }] }
    });
    acp.sessions.insert("s1".into(), serde_json::from_value(session).expect("a session"));
    acp.turn_end_notices.insert("s1".into(), json!({ "seq": 2, "stopReason": "end_turn" }));
    acp.prompt_queues.insert("s1".into(), vec![json!({})]);
    let permission = json!({ "requestId": "r1", "agentId": "a1", "sessionId": "s1", "options": [], "toolCall": null });
    acp.pending_permissions.insert("r1".into(), serde_json::from_value(permission).expect("a permission"));
    let snapshot = chat::snapshot(&acp, None, true, false);
    let s1 = &snapshot.sessions["s1"];
    assert_eq!((s1.project_id.as_str(), s1.turn_end_seq, s1.stop_reason.as_deref()), ("p1", 2, Some("end_turn")));
    assert_eq!((s1.queue_length, s1.background_running, s1.busy, s1.ephemeral), (1, true, false, false));
    assert_eq!(snapshot.permissions, vec![Request { id: "r1".into(), session_id: "s1".into() }]);
    assert!(!snapshot.notify_needs_you);
}

#[test]
fn chat_notices_name_the_project_and_the_chat() {
    let n = chat::notice(&finished("s1"), Some("My Project"), Some("Deploy"));
    assert_eq!((n.title.as_str(), n.body.as_str()), ("My Project", "Deploy — finished"));
    assert_eq!(n.target, Some(Target::Chat("s1".into())));
    let ask = Event::HasQuestion { session_id: "s1".into(), question_id: "q".into() };
    assert_eq!(chat::notice(&ask, None, Some("")).body, "Agent Chat — has a question");
    assert_eq!(chat::notice(&ask, None, None).title, "Troupe");
    let approve = Event::NeedsApproval { session_id: "s1".into(), request_id: "r".into() };
    assert_eq!(chat::notice(&approve, None, Some("x")).body, "x — needs approval");
}

#[test]
fn idle_rules_match_the_terminal_idle_notify_tests() {
    let opts = (QUIET, MIN_BUSY);
    assert!(!evaluate(IdleState::default(), 100.0, opts.0, opts.1).0);
    // Output still arriving.
    let busy = record_output(record_output(IdleState::default(), 0.0), 30.0);
    assert!(!evaluate(busy, 33.0, opts.0, opts.1).0);
    // A short burst then quiet.
    let short = record_output(record_output(IdleState::default(), 0.0), 2.0);
    assert!(!evaluate(short, 60.0, opts.0, opts.1).0);
    // The quiet stretch does not count toward the busy span.
    let almost = record_output(record_output(IdleState::default(), 0.0), MIN_BUSY - 1.0);
    assert!(!evaluate(almost, MIN_BUSY - 1.0 + QUIET + 30.0, opts.0, opts.1).0);
    // A long burst then quiet, once.
    let long = record_output(record_output(IdleState::default(), 0.0), 25.0);
    let (notify, next) = evaluate(long, 25.0 + QUIET, opts.0, opts.1);
    assert!(notify);
    assert!(!evaluate(next, 100.0, opts.0, opts.1).0);
    // Again after a new long burst.
    let again = record_output(record_output(next, 200.0), 230.0);
    assert!(evaluate(again, 230.0 + QUIET, opts.0, opts.1).0);
}

#[test]
fn viewing_needs_the_active_tab_a_focused_window_and_a_shown_app() {
    assert!(is_viewing(Some("t1"), "t1", true, false));
    assert!(!is_viewing(Some("t2"), "t1", true, false));
    assert!(!is_viewing(None, "t1", true, false));
    assert!(!is_viewing(Some("t1"), "t1", false, false));
    assert!(!is_viewing(Some("t1"), "t1", true, true));
}

#[test]
fn the_idle_tracker_fires_one_quiet_timer_per_long_burst() {
    let mut t = IdleTracker::default();
    for at in 0..=25 {
        t.output("t1", f64::from(at), true);
    }
    assert_eq!(t.next_due(), Some(25.0 + QUIET));
    assert!(t.take_quiet(30.0).is_empty());
    assert_eq!(t.take_quiet(25.0 + QUIET), vec!["t1".to_owned()]);
    assert_eq!(t.next_due(), None);
    // A short burst after it does not ping.
    t.output("t1", 100.0, true);
    assert!(t.take_quiet(100.0 + QUIET).is_empty());
    // The setting off drops the tracker; an exit does too.
    t.output("t2", 0.0, true);
    t.output("t2", 25.0, false);
    assert_eq!(t.next_due(), None);
    t.output("t3", 0.0, true);
    t.clear("t3");
    assert!(t.take_quiet(1000.0).is_empty());
}

#[test]
fn terminal_notices_say_done_failed_or_agent_finished() {
    let done = terminal::exit_notice("t1", Some("Proj"), "Terminal 1", Some(0));
    assert_eq!((done.title.as_str(), done.body.as_str()), ("Proj", "Terminal 1 — DONE"));
    assert_eq!(terminal::exit_notice("t1", None, "Terminal 1", Some(2)).body, "Terminal 1 — Failed (exit 2)");
    assert_eq!(terminal::exit_notice("t1", None, "T", None).body, "T — Failed (exit -1)");
    let idle = terminal::idle_notice("t1", None, "Terminal 2");
    assert_eq!((idle.title.as_str(), idle.body.as_str()), ("Troupe", "Terminal 2 — agent finished"));
    assert_eq!(idle.target, Some(Target::Terminal("t1".into())));
}

#[test]
fn sanitize_joins_lines_trims_and_cuts_with_an_ellipsis() {
    assert_eq!(sanitize("  a\r\nb\n\nc  ", 64), "a b c");
    assert_eq!(sanitize("abcdef", 6), "abcdef");
    assert_eq!(sanitize("abcdefg", 6), "abcde…");
    assert_eq!(sanitize("ééééééé", 4), "ééé…");
}

#[test]
fn targets_round_trip() {
    for target in [Target::Chat("s:1".into()), Target::Terminal("t1".into()), Target::Group("shop".into())] {
        assert_eq!(Target::decode(&target.encode()), Some(target));
    }
    assert_eq!(Target::decode("chat:"), None);
    assert_eq!(Target::decode("other:x"), None);
}

#[test]
fn a_newer_finish_supersedes_a_due_deferred_one_and_pings_once() {
    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    n.step(snap(with(running)), 0.0);
    n.step(snap(with(ended)), 0.0);
    let newer = snap(with(|s| (s.turn_end_seq, s.stop_reason) = (2, Some("end_turn".into()))));
    assert_eq!(n.step(newer, DEFERRED_FINISH_SETTLE).send, vec![finished("s1")]);
    assert_eq!(n.next_due(), None);

    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    n.step(snap(with(running)), 0.0);
    n.step(snap(with(ended)), 0.0);
    let cancelled = snap(with(|s| (s.turn_end_seq, s.stop_reason) = (2, Some("cancelled".into()))));
    assert!(n.step(cancelled, DEFERRED_FINISH_SETTLE).send.is_empty(), "the due timer does not fire for a superseded finish");
}

#[test]
fn any_non_idle_stretch_restarts_the_settle_window() {
    let mut n = ChatNotifier::default();
    n.step(snap(session()), 0.0);
    n.step(snap(with(running)), 0.0);
    n.step(snap(with(ended)), 2.0);
    // A background command again, without the agent turning busy.
    n.step(snap(with(running)), 4.0);
    n.step(snap(with(ended)), 6.0);
    assert!(n.step(snap(with(ended)), 7.0).send.is_empty(), "idle for one second only");
    assert_eq!(n.step(snap(with(ended)), 6.0 + DEFERRED_FINISH_SETTLE).send.len(), 1);
}

#[test]
fn a_quiet_terminal_pings_at_its_exact_deadline() {
    let mut t = IdleTracker::default();
    t.output("t1", 0.3, true);
    t.output("t1", 25.3, true);
    let due = t.next_due().expect("a timer");
    assert_eq!(t.take_quiet(due), vec!["t1".to_owned()]);
}

#[test]
fn a_failed_turn_pings_only_where_somebody_waits_for_it() {
    let failed = |tells_failure: bool, reason: &str| {
        let next = snap(with(|s| (s.turn_end_seq, s.stop_reason, s.tells_failure) = (1, Some(reason.into()), tells_failure)));
        decide(Some(&snap(session())), &next)
    };
    for reason in ["error", "timeout", "crashed"] {
        assert_eq!(failed(true, reason), [finished("s1")]);
        assert!(failed(false, reason).is_empty(), "{reason}");
    }
    assert!(failed(true, "cancelled").is_empty());
}
