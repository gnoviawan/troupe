//! The transcript's "Scroll to latest" button: it appears once the reader scrolls up from the
//! end and takes them back to it. Scrolling up to the first row pages older messages in, and
//! the messages' Edit and Retry reach the app.

use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::json;

use super::{Lenses, Reader, transcript};
use crate::markdown::Hooks;

struct NoIds;

impl model::Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::new()
    }
}

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    /// The events the transcript stepped, by their debug form.
    stepped: Vec<String>,
    edited: Option<(String, String)>,
    retried: usize,
    can_retry: bool,
    /// The chat was launched into a new worktree: its creation card shows.
    worktree: bool,
    /// What the transcript's selection would add, by session.
    selected: Option<(String, super::Selected)>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| {
            s.stepped.push(format!("{e:?}"));
            acp::step(&mut s.acp, e, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        },
        stop_subagent: |_: &mut S, _, _| {},
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, agent_id, _, name, size| {
            crate::agent_icon::fallback_view_or_bot(t, crate::agent_icon::AgentIconInput { agent_id: Some(agent_id), name, ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        session_glyph: |_, t, session_id, size| {
            crate::agent_icon::fallback_view(t, crate::agent_icon::AgentIconInput { agent_id: Some(session_id), ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        edit_message: |s: &mut S, session, typed, _| s.edited = Some((session.to_owned(), typed)),
        can_retry: |s: &S, _| s.can_retry,
        retry: |s: &mut S, _| s.retried += 1,
        worktree_card: |s: &S, _, _| s.worktree.then(|| rune::el().key("worktree-card").w_full().h(28.0)),
        select: |s: &mut S, session, selected| s.selected = selected.map(|x| (session.to_owned(), x)),
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    };
    transcript(theme::tokens("termul", true), s, "c1", lenses, Hooks::default())
}

fn chat(turns: usize) -> Runtime<S> {
    let mut s = S::default();
    let messages = (0..turns * 2)
        .map(|n| {
            let role = if n % 2 == 0 { "user" } else { "agent" };
            serde_json::from_value(json!({
                "id": format!("m{n}"), "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64,
                "blocks": [{ "type": "text", "text": format!("Message {n}, a line of prose long enough to read.") }],
            }))
            .unwrap()
        })
        .collect();
    s.acp.messages.insert("c1".into(), messages);
    let mut rt = Runtime::new(s, view, (800.0, 600.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
}

fn latest_button(rt: &Runtime<S>) -> Option<(f32, f32)> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some("Scroll to latest"))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
}

#[test]
fn scrolling_up_shows_scroll_to_latest_and_pressing_it_returns_to_the_end() {
    let mut rt = chat(30);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(true), "a chat opens at its end");
    assert_eq!(latest_button(&rt), None, "no button at the end");

    for _ in 0..5 {
        rt.wheel(400.0, 300.0, 300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(false));
    let (x, y) = latest_button(&rt).expect("the button shows once scrolled up");

    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(true), "the press scrolls to the end");
    assert_eq!(latest_button(&rt), None, "and the button goes");
}

/// The chat's last agent message, grown by `lines` more lines of streamed prose.
fn stream(rt: &mut Runtime<S>, lines: usize) {
    rt.update_if(move |s, _| {
        let last = s.acp.messages.get_mut("c1").and_then(|m| m.last_mut()).expect("a message");
        let mut text = String::new();
        for n in 0..lines {
            text.push_str(&format!("Streamed line {n}, long enough to take its own row in the transcript.\n\n"));
        }
        *last = serde_json::from_value(json!({
            "id": "m-live", "role": "agent", "streaming": true, "timestamp": 1.0e9, "seq": 1.0e6,
            "blocks": [{ "type": "text", "text": text }],
        }))
        .unwrap();
        true
    });
    settle(rt);
}

#[test]
fn a_stream_keeps_a_reader_at_the_end_pinned() {
    let mut rt = chat(30);
    for lines in [4, 8, 12] {
        stream(&mut rt, lines);
        assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(true), "the end follows the stream ({lines} lines)");
    }
}

/// #2165: a small scroll up while a reply streams lets go of the end at once; the growing
/// reply does not pull the reader back down.
#[test]
fn a_small_scroll_up_during_a_stream_is_not_pulled_back_to_the_end() {
    let mut rt = chat(30);
    stream(&mut rt, 4);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(true));
    rt.wheel(400.0, 300.0, 20.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(false), "20 px up lets go of the end");
    for lines in [8, 12, 16] {
        stream(&mut rt, lines);
        assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(false), "the stream does not pull the reader back ({lines} lines)");
    }
    assert!(latest_button(&rt).is_some(), "Scroll to latest offers the way back");
}

fn older_loads(rt: &Runtime<S>) -> usize {
    rt.state.stepped.iter().filter(|e| e.starts_with("LoadOlderMessages(\"c1\", 50)")).count()
}

fn scroll_to_top(rt: &mut Runtime<S>) {
    for _ in 0..80 {
        rt.wheel(400.0, 300.0, 600.0);
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

#[test]
fn opening_a_chat_at_its_end_loads_nothing_older() {
    let rt = chat(30);
    assert_eq!(older_loads(&rt), 0, "the first paint is no reader intent");
    let short = chat(1);
    assert_eq!(older_loads(&short), 0, "nor is a chat that fits the viewport");
}

/// `c1` opened from the host's newest 50 messages, the ones `role` and `text` give.
fn opened_from_tail(role: fn(usize) -> &'static str, text: impl Fn(usize) -> String) -> Runtime<S> {
    let mut s = S::default();
    let step = |acp: &mut acp::State, event| acp::step(acp, event, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
    let open = serde_json::from_value(json!({ "openHistorySession": ["c1"] })).unwrap();
    let read = step(&mut s.acp, open).into_iter().find(|e| matches!(e, acp::Effect::ReadSessionPayload { .. })).expect("the tail read");
    let messages: Vec<_> = (0..50).map(|n| message_row(&format!("m{n}"), role(n), &text(n), 100 + n)).collect();
    let payload = json!({ "metadata": { "id": "c1", "agentId": "a1", "status": "closed", "lastSeq": 149 }, "messages": messages });
    step(&mut s.acp, acp::Event::SessionPayloadRead(read, Ok(Some(payload))));
    let mut rt = Runtime::new(s, view, (800.0, 600.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn message_row(id: &str, role: &str, text: &str, seq: usize) -> serde_json::Value {
    json!({ "id": id, "role": role, "streaming": false, "timestamp": seq as f64 * 1000.0, "seq": seq, "blocks": [{ "type": "text", "text": text }] })
}

/// One long turn: 50 messages that fold into "Worked" and the final reply.
fn long_turn() -> Runtime<S> {
    opened_from_tail(|n| if n % 2 == 0 { "thought" } else { "agent" }, |n| format!("Step {n}."))
}

#[test]
fn a_cut_history_too_short_to_scroll_pages_older_messages_in() {
    let mut rt = long_turn();
    assert_eq!(older_loads(&rt), 1, "nothing to scroll, so the page before it is asked for");
    rt.update_if(|s, _| {
        let mut older = vec![message_row("ask", "user", "The prompt of the long turn", 40)];
        older.extend((41..101).map(|seq| message_row(&if seq == 100 { "m0".into() } else { format!("s{seq}") }, "agent", "Earlier step.", seq)));
        let page = json!({ "metadata": { "id": "c1", "lastSeq": 100 }, "messages": older, "exhausted": true });
        let read = acp::Effect::ReadSessionPayload { session_id: "c1".into(), read: acp::window::PayloadRead::Older { count: 100 } };
        acp::step(&mut s.acp, acp::Event::SessionPayloadRead(read, Ok(Some(page))), &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        true
    });
    settle(&mut rt);
    let shows_prompt = rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some("The prompt of the long turn"));
    assert!(shows_prompt, "the reader sees the prompt without scrolling");
    assert_eq!(older_loads(&rt), 2, "still short, so it asks again until the start of the chat");
}

#[test]
fn nothing_covers_the_first_message_at_the_start_of_the_chat() {
    let mut rt = opened_from_tail(|n| if n % 2 == 0 { "user" } else { "agent" }, |n| format!("Message {n}."));
    scroll_to_top(&mut rt);
    assert_eq!(older_loads(&rt), 1, "the first row asks for the page before it");
    rt.update_if(|s, _| {
        let page = json!({ "metadata": { "id": "c1", "lastSeq": 100 }, "messages": [message_row("m0", "user", "Message 0.", 100)], "exhausted": true });
        let read = acp::Effect::ReadSessionPayload { session_id: "c1".into(), read: acp::window::PayloadRead::Older { count: 100 } };
        acp::step(&mut s.acp, acp::Event::SessionPayloadRead(read, Ok(Some(page))), &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        true
    });
    settle(&mut rt);
    assert!(rt.state.acp.history_complete("c1"), "nothing older is left to load");
    assert!(rt.state.reader.is_away("c1"), "the reader is up at the start");
    let shown: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    assert!(shown.iter().any(|e| e.text.as_deref() == Some("Message 0.")));
    let pinned: Vec<_> = shown.iter().filter(|e| e.key.as_deref() == Some("older-banner-c1")).collect();
    assert!(pinned.is_empty(), "no line is pinned over the first message");
}

#[test]
fn a_cut_history_loads_by_itself_only_while_nothing_scrolls() {
    let mut seen = [false; 2];
    // The final reply grows until its end pushes the first row partly, then fully, off screen.
    for lines in (2..=24).step_by(2) {
        let reply = (0..lines).map(|n| format!("Line {n} of the reply.")).collect::<Vec<_>>().join("\n\n");
        let mut rt = opened_from_tail(
            |n| if n % 2 == 0 { "thought" } else { "agent" },
            |n| if n == 49 { reply.clone() } else { format!("Step {n}.") },
        );
        let loads = older_loads(&rt);
        rt.wheel(400.0, 300.0, 300.0);
        settle(&mut rt);
        let scrolls = rt.scroll_at_bottom("chat-scroll-c1") == Some(false);
        assert_eq!(loads, usize::from(!scrolls), "{lines} lines, scrolls: {scrolls}");
        seen[usize::from(scrolls)] = true;
    }
    assert_eq!(seen, [true, true], "the replies cover both sides of a full viewport");
}

#[test]
fn a_failed_page_of_a_short_cut_history_waits_for_try_again() {
    let mut rt = long_turn();
    rt.update_if(|s, _| {
        let read = acp::Effect::ReadSessionPayload { session_id: "c1".into(), read: acp::window::PayloadRead::Older { count: 50 } };
        acp::step(&mut s.acp, acp::Event::SessionPayloadRead(read, Err("offline".into())), &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        true
    });
    settle(&mut rt);
    arrive(&mut rt, 200, 1);
    assert_eq!(older_loads(&rt), 1, "a new row does not retry the read");
    assert!(rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some("Try again")));
}

#[test]
fn a_cut_history_that_fills_the_viewport_waits_for_the_reader() {
    let mut rt = opened_from_tail(|n| if n % 2 == 0 { "user" } else { "agent" }, |n| format!("Message {n}, a line of prose long enough to read."));
    assert_eq!(older_loads(&rt), 0, "opening it reads nothing older");
    scroll_to_top(&mut rt);
    assert!(older_loads(&rt) >= 1);
}

/// The top and the bottom of a text that shows.
fn text_span(rt: &Runtime<S>, starts: &str) -> Option<(f32, f32)> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(starts)))
        .map(|e| (e.rect[1], e.rect[1] + e.rect[3]))
}

#[test]
fn the_start_of_the_chat_is_said_over_its_first_message_only() {
    const START: &str = "Start of this chat";
    let words = |n: usize| format!("Message {n}, a line of prose long enough to read.");
    let mut rt = opened_from_tail(|n| if n % 2 == 0 { "user" } else { "agent" }, words);
    scroll_to_top(&mut rt);
    rt.update_if(move |s, _| {
        // The host's page ends at the message it was asked for.
        let first = message_row("m0", "user", &words(0), 100);
        let page = json!({ "metadata": { "id": "c1", "lastSeq": 100 }, "messages": [first], "exhausted": true });
        let read = acp::Effect::ReadSessionPayload { session_id: "c1".into(), read: acp::window::PayloadRead::Older { count: 50 } };
        acp::step(&mut s.acp, acp::Event::SessionPayloadRead(read, Ok(Some(page))), &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        true
    });
    settle(&mut rt);
    assert!(rt.state.acp.history_complete("c1"), "nothing older is left to read");
    let (_, line) = text_span(&rt, START).expect("at the first message the line shows");
    let (message, _) = text_span(&rt, "Message 0,").expect("the first message");
    assert!(line <= message, "it covers no word of the message: {line} and {message}");

    rt.wheel(400.0, 300.0, -400.0);
    settle(&mut rt);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(false), "in the middle of the talk");
    assert_eq!(text_span(&rt, START), None, "the middle of a talk is not its start");

    scroll_to_top(&mut rt);
    assert!(text_span(&rt, START).is_some(), "and back at the first message it shows again");
}

#[test]
fn a_page_in_flight_shows_loading_earlier_messages() {
    let mut rt = chat(4);
    rt.update_if(|s, _| {
        let mut ids = NoIds;
        acp::step(
            &mut s.acp,
            acp::Event::LoadOlderMessages("c1".into(), 50),
            &mut acp::Env { now: 0.0, ids: &mut ids, server_history: true },
        );
        true
    });
    settle(&mut rt);
    let shown = rt.elements().into_iter().any(|element| {
        !element.exiting && element.text.as_deref() == Some("Loading earlier messages")
    });
    assert!(shown, "the transcript shows the spinner line while the page loads");
}

#[test]
fn scrolling_up_to_the_first_row_pages_older_messages_in() {
    let mut rt = chat(30);
    scroll_to_top(&mut rt);
    assert!(older_loads(&rt) >= 1, "reaching the first row asks for the page before it");
}

#[test]
fn a_prepended_page_keeps_the_readers_row_in_place() {
    let mut rt = chat(30);
    scroll_to_top(&mut rt);
    let row_y = |rt: &Runtime<S>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Message 2,")))
            .map(|e| e.rect[1])
    };
    let before = row_y(&rt).expect("the third message shows at the top");
    rt.update_if(|s, _| {
        let older: Vec<acp::types::ChatMessage> = (0..20)
            .map(|n| {
                serde_json::from_value(json!({
                    "id": format!("old{n}"), "role": if n % 2 == 0 { "user" } else { "agent" }, "streaming": false,
                    "timestamp": n as f64, "seq": n as f64 - 100.0,
                    "blocks": [{ "type": "text", "text": format!("Older {n}, a line of prose long enough to read.") }],
                }))
                .unwrap()
            })
            .collect();
        let list = s.acp.messages.get_mut("c1").expect("the chat");
        let mut next = older;
        next.append(list);
        *list = next;
        true
    });
    settle(&mut rt);
    let after = row_y(&rt).expect("the reader's message still shows");
    assert!((after - before).abs() < 2.0, "the page lands above the fold: {before} -> {after}");
}

#[test]
fn returning_to_the_end_drops_the_backfill_allowance() {
    let mut rt = chat(30);
    scroll_to_top(&mut rt);
    let (x, y) = latest_button(&rt).expect("scrolled up");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.stepped.iter().any(|e| e == "ClearSessionBackfill(\"c1\")"));
}

fn pressed(rt: &mut Runtime<S>, label: &str) -> bool {
    let Some((x, y)) = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.label.as_deref() == Some(label))
        .last()
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
    else {
        return false;
    };
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    true
}

#[test]
fn edit_loads_the_users_message_and_retry_resends_the_turn() {
    let mut rt = chat(2);
    assert!(pressed(&mut rt, "Edit"), "the user's message offers Edit");
    let (session, typed) = rt.state.edited.clone().expect("Edit reached the app");
    assert_eq!(session, "c1");
    assert_eq!(typed, "Message 2, a line of prose long enough to read.", "the last user message's text");

    assert!(!pressed(&mut rt, "Retry"), "no Retry while the chat does not offer one");
    rt.update_if(|s, _| {
        s.can_retry = true;
        true
    });
    settle(&mut rt);
    assert!(pressed(&mut rt, "Retry"), "the reply's tail offers Retry");
    assert_eq!(rt.state.retried, 1);
}

#[test]
fn a_finished_thought_run_folds_to_its_line_count_and_opens_on_press() {
    let mut s = S::default();
    let message = |id: &str, role: &str, text: &str, n: f64| -> acp::types::ChatMessage {
        serde_json::from_value(json!({
            "id": id, "role": role, "streaming": false, "timestamp": n * 1000.0, "seq": n,
            "blocks": [{ "type": "text", "text": text }],
        }))
        .unwrap()
    };
    s.acp.messages.insert(
        "c1".into(),
        vec![
            message("u", "user", "Why?", 0.0),
            message("t1", "thought", "Reading the code.\n**Plan**", 1.0),
            message("t2", "thought", "Then answer.", 2.0),
            message("a", "agent", "Because.", 3.0),
        ],
    );
    let mut rt = Runtime::new(s, view, (800.0, 600.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shows = |rt: &Runtime<S>, text: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(text));
    assert!(pressed(&mut rt, "Worked"), "the finished turn folds its steps");
    assert!(pressed(&mut rt, "Thought · 3 lines"), "the run is one group with its line count");
    assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Thinking…"))), "a finished run is not thinking");
    assert!(shows(&rt, "Then answer."), "pressing it opens the thinking");
    assert!(pressed(&mut rt, "Thought · 3 lines"));
    assert!(!shows(&rt, "Then answer."), "and pressing again folds it");
}

#[test]
fn a_worktree_launch_shows_its_card_after_the_first_user_message() {
    let mut rt = chat(2);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("worktree-card")));
    rt.update_if(|s, _| {
        s.worktree = true;
        true
    });
    settle(&mut rt);
    let y = |rt: &Runtime<S>, key: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect[1]);
    let card = y(&rt, "worktree-card").expect("the card row");
    let first = rt.elements().iter().filter(|e| !e.exiting && e.label.as_deref() == Some("Message 0, a line of prose long enough to read.")).map(|e| e.rect[1]).next();
    let second = rt.elements().iter().filter(|e| !e.exiting && e.label.as_deref() == Some("Message 1, a line of prose long enough to read.")).map(|e| e.rect[1]).next();
    if let (Some(first), Some(second)) = (first, second) {
        assert!(first < card && card < second, "between the first user message and the reply");
    }
}

/// `SelectionContextLayer`: a word double-clicked in a reply is what "Add to context" would
/// add, and a press elsewhere clears it.
#[test]
fn a_selection_in_the_messages_reaches_the_app_as_a_context() {
    let mut rt = chat(1);
    let (x, y) = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Message 1,")))
        .map(|e| (e.rect[0] + 20.0, e.rect[1] + e.rect[3] / 2.0))
        .expect("the reply shows");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    let (session, selected) = rt.state.selected.clone().expect("the selection reached the lens");
    assert_eq!(session, "c1");
    assert!(!selected.dragging);
    assert_eq!(selected.context.language, None, "prose stays prose");
    assert!("Message 1, a line of prose".contains(selected.context.text.as_str()), "{:?}", selected.context.text);
}

#[test]
fn a_selection_inside_one_code_block_keeps_its_language() {
    assert_eq!(crate::markdown::code_language(["chat-rows-c1/r1/md-m1/seg0/#0/code-0~rust/#0"]), Some("rust".into()));
    assert_eq!(crate::markdown::code_language(["a/code-0~ts/x", "a/code-0~ts/y"]), Some("ts".into()));
    assert_eq!(crate::markdown::code_language(["a/code-0~ts/x", "a/code-1~ts/y"]), None, "two blocks");
    assert_eq!(crate::markdown::code_language(["a/code-0~ts/x", "a/p/#1"]), None, "prose too");
    assert_eq!(crate::markdown::code_language(["a/code-2~/x"]), Some(String::new()), "a block with no language");
}

/// The latest button's accessible name, while it shows.
fn latest_label(rt: &Runtime<S>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref().is_some_and(|l| l.starts_with("Scroll to latest")))
        .and_then(|e| e.label.clone())
}

fn badge_text(rt: &Runtime<S>) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("chat-latest-count-c1")).and_then(|e| e.text.clone())
}

/// `n` more turns arrive at the end of the chat.
fn arrive(rt: &mut Runtime<S>, from: usize, n: usize) {
    rt.update_if(move |s, _| {
        let list = s.acp.messages.get_mut("c1").expect("messages");
        for k in from..from + n * 2 {
            let role = if k % 2 == 0 { "user" } else { "agent" };
            list.push(
                serde_json::from_value(json!({
                    "id": format!("m{k}"), "role": role, "streaming": false, "timestamp": k as f64 * 1000.0, "seq": k as f64,
                    "blocks": [{ "type": "text", "text": format!("Message {k}, a line of prose long enough to read.") }],
                }))
                .unwrap(),
            );
        }
        true
    });
    settle(rt);
}

#[test]
fn scroll_to_latest_counts_the_rows_that_arrived_while_scrolled_up() {
    let mut rt = chat(30);
    // Rows arriving at the end are seen: no count once the reader leaves.
    arrive(&mut rt, 60, 2);
    for _ in 0..5 {
        rt.wheel(400.0, 300.0, 300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(latest_label(&rt).as_deref(), Some("Scroll to latest"), "nothing new yet");
    assert_eq!(badge_text(&rt), None);

    arrive(&mut rt, 64, 2);
    let label = latest_label(&rt).expect("the button shows");
    let new: usize = label.trim_start_matches("Scroll to latest (").trim_end_matches(" new)").parse().expect("a count");
    assert!(new >= 2, "two turns' rows are new: {label}");
    assert_eq!(badge_text(&rt), Some(new.to_string()), "the badge shows the count");

    // Back at the end, everything is seen; leaving again starts from zero.
    let (x, y) = latest_button_any(&rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.scroll_at_bottom("chat-scroll-c1"), Some(true));
    for _ in 0..5 {
        rt.wheel(400.0, 300.0, 300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(latest_label(&rt).as_deref(), Some("Scroll to latest"), "the count resets at the end");
}

fn latest_button_any(rt: &Runtime<S>) -> (f32, f32) {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref().is_some_and(|l| l.starts_with("Scroll to latest")))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
        .expect("the button")
}

#[test]
fn the_count_caps_at_99_plus() {
    assert_eq!(super::latest::badge(5), "5");
    assert_eq!(super::latest::badge(99), "99");
    assert_eq!(super::latest::badge(100), "99+");
    assert_eq!(super::latest::label(0), "Scroll to latest");
    assert_eq!(super::latest::label(3), "Scroll to latest (3 new)");
}

/// How much a fade at the talk's edge covers, in percent, from its top row down: at its left end,
/// in the middle and at its right end.
fn covers(rt: &mut Runtime<S>, fade: &str) -> [Vec<u32>; 3] {
    let pixels = rt.capture_subtree_pixels(fade).expect("the fade paints");
    let (w, h) = pixels.size();
    let rgba = pixels.rgba();
    let alpha = |x: u32, y: u32| u32::from(rgba[((y * w + x) * 4 + 3) as usize]) * 100 / 255;
    [1, w / 2, w - 2].map(|x| (0..h).map(|y| alpha(x, y)).collect())
}

/// The words go under the edge of the talk by and by, over its whole width.
#[test]
fn a_talk_fades_out_towards_its_edges_and_the_same_from_left_to_right() {
    let mut rt = chat(30);
    for (fade, edge, open) in [("chat-fade-top", 0, 23), ("chat-fade-bottom", 23, 0)] {
        let [left, middle, right] = covers(&mut rt, fade);
        assert_eq!(middle.len(), 24, "{fade}");
        assert!(middle[edge] > 90, "{fade} hides what goes out of the talk: {middle:?}");
        assert!(middle[open] < 10, "{fade} ends without a line through the words: {middle:?}");
        for side in [left, right] {
            assert!(side.iter().zip(&middle).all(|(a, b)| a.abs_diff(*b) <= 2), "{fade} is level: {side:?} and {middle:?}");
        }
    }
}
