//! `SubagentPanel`: the subagent's work reads like a chat (its task, its messages with the
//! parent's follow-ups and its tool calls between them), with its meta line, workspace and
//! result; Escape closes it, Up and Down step between the chat's subagents, and a nested
//! subagent's panel opens over its parent's and Back returns to it.

use client::ws::Output;
use model::acp::Event;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::tests::{present, tap};

const FIRST: &str = "termul-subagent:child-explore";
const SECOND: &str = "termul-subagent:child-review";

fn chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(Output::Reply {
        call: 8,
        result: Ok(None),
    });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.workspace.step(model::workspace::Event::AddAgentChatTab(
            "chat-1".into(),
            None,
        ));
        true
    });
    rt.frame(0.05);
    step(
        &mut rt,
        json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "map the router" }] }, 19] }),
    );
    rt
}

fn step(rt: &mut Runtime<State>, event: Value) {
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value::<Event>(event.clone()).expect("an event"));
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

fn dispatch(id: &str, title: &str, mut extra: Value, seq: u64) -> Value {
    let parent = extra.as_object_mut().and_then(|e| e.remove("parent"));
    let mut record = json!({
        "id": id.trim_start_matches("termul-subagent:"),
        "rootSessionId": "chat-1",
        "dispatchToolCallId": id,
        "source": "acp-rfd",
        "title": title,
        "background": false,
        "caps": { "stop": "session-cancel", "transcript": "live", "liveProgress": true, "usage": true },
        "activity": "running",
    });
    if let (Some(record), Some(extra)) = (record.as_object_mut(), extra.as_object()) {
        record.extend(extra.clone());
    }
    let mut call = json!({ "toolCallId": id, "title": title, "status": "in_progress", "_meta": { "termul/subagent": record } });
    if let Some(parent) = parent {
        call["_meta"]["claudeCode"] = json!({ "parentToolUseId": parent });
    }
    json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "chat-1", "toolCall": call }, seq] })
}

fn chunk(text: &str, role: &str, sender: Option<&str>, seq: u64) -> Value {
    let mut chunk = json!({ "agentId": "agent-1", "sessionId": "chat-1", "role": role, "parentToolCallId": FIRST, "content": { "type": "text", "text": text } });
    if let Some(sender) = sender {
        chunk["sender"] = json!(sender);
    }
    json!({ "_onMessageChunk": [chunk, seq] })
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn has_text(rt: &Runtime<State>, needle: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(needle))
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.3);
}

fn panel_open(rt: &Runtime<State>) -> Option<String> {
    rt.state
        .chat
        .reader
        .subagent_panel("chat-1")
        .map(str::to_owned)
}

fn working_first() -> Runtime<State> {
    let mut rt = chat();
    let prompt = "Map every route in the router.\nList its handler.\nNote its middleware.\nFlag routes with no tests.";
    let extra = json!({
        "role": "Explore",
        "model": "sonnet",
        "prompt": prompt,
        "usage": { "totalTokens": 12500 },
        "workspace": { "mode": "worktree", "path": "/w/troupe-sub", "branch": "troupe/sub/explore" },
    });
    step(&mut rt, dispatch(FIRST, "Explore the router", extra, 20));
    step(&mut rt, chunk("Found 3 routes.", "agent", None, 21));
    step(
        &mut rt,
        json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "chat-1", "toolCall": {
            "toolCallId": "child-read", "title": "Read src/router.ts", "kind": "read", "status": "completed",
            "_meta": { "claudeCode": { "parentToolUseId": FIRST } },
        } }, 22] }),
    );
    step(
        &mut rt,
        chunk("Check the tests too", "user", Some("Claude"), 23),
    );
    step(&mut rt, chunk("On it.", "agent", None, 24));
    rt
}

#[test]
fn the_panel_reads_like_a_chat_with_its_follow_ups_and_tool_calls() {
    let mut rt = working_first();
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    assert!(present(&rt, &format!("subagent-panel-{FIRST}")));
    let meta = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&format!("subagent-meta-{FIRST}")))
        .and_then(|e| e.text);
    assert_eq!(
        meta.as_deref(),
        Some("Explore · sonnet · 1 tool · 12.5k tok"),
        "the role, model, tool count and tokens"
    );
    assert!(
        has_text(&rt, "Workspace")
            && has_text(&rt, "/w/troupe-sub")
            && has_text(&rt, "troupe/sub/explore"),
        "{:?}",
        texts(&rt)
    );
    assert!(has_text(&rt, "Found 3 routes."), "the subagent's own text");
    assert!(
        has_text(&rt, "Check the tests too") && has_text(&rt, "Claude"),
        "the parent's follow-up, under its sender"
    );
    assert!(has_text(&rt, "On it."), "the next text after the follow-up");
    assert!(
        present(&rt, "tool-child-read"),
        "its tool call between its messages"
    );
    let steps: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| {
            k.starts_with(&format!("subagent-step-{FIRST}-")) && !k.ends_with("-more")
                || k == "tool-child-read"
        })
        .collect();
    let read = steps
        .iter()
        .position(|k| k == "tool-child-read")
        .expect("the read");
    // Each message is keyed by its own seq (5 for the follow-up), not its place in the list,
    // so retention dropping an earlier message moves no other one's expansion.
    let follow_up = steps
        .iter()
        .position(|k| k == &format!("subagent-step-{FIRST}-s5"))
        .expect("the follow-up, keyed by its seq");
    assert!(
        read < follow_up,
        "the read sits between the first text and the follow-up: {steps:?}"
    );
    assert!(
        !has_text(&rt, "The result shows here when it finishes."),
        "a live transcript needs no note"
    );
}

#[test]
fn a_long_task_clamps_until_show_full_prompt() {
    let mut rt = working_first();
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    let more = format!("subagent-prompt-{FIRST}-more");
    assert!(has_text(&rt, "Show full prompt"));
    tap(&mut rt, &more);
    assert!(has_text(&rt, "Show less"), "the prompt opens in full");
    tap(&mut rt, &more);
    assert!(has_text(&rt, "Show full prompt"));
}

#[test]
fn a_settled_run_shows_its_result_and_diff() {
    let mut rt = chat();
    let extra = json!({
        "activity": "idle",
        "end": { "reason": "completed" },
        "caps": { "stop": null, "transcript": "final", "liveProgress": true, "usage": true },
        "workspace": { "mode": "worktree", "path": "/w/troupe-sub", "branch": "troupe/sub/explore", "diffStat": "3 files changed, +42 -7" },
    });
    let mut call = dispatch(FIRST, "Explore the router", extra, 20);
    call["_onToolCall"][0]["toolCall"]["status"] = json!("completed");
    call["_onToolCall"][0]["toolCall"]["content"] =
        json!([{ "type": "content", "content": { "type": "text", "text": "Mapped 3 routes." } }]);
    step(&mut rt, call);
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    assert!(
        has_text(
            &rt,
            "The agent reports only this subagent's result, not its steps."
        ) || has_text(&rt, "reports only this subagent's result"),
        "{:?}",
        texts(&rt)
    );
    assert!(
        present(&rt, &format!("subagent-result-section-{FIRST}")),
        "the result section"
    );
    assert!(has_text(&rt, "Mapped 3 routes."));
    assert!(present(&rt, "subagent-panel-diff"));
    assert!(
        has_text(&rt, "3 files changed") && has_text(&rt, "+42") && has_text(&rt, "\u{2212}7"),
        "{:?}",
        texts(&rt)
    );
}

#[test]
fn escape_closes_and_up_down_step_between_subagents() {
    let mut rt = working_first();
    step(
        &mut rt,
        dispatch(SECOND, "Review the router", json!({}), 30),
    );
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    assert!(
        has_text(&rt, "Subagent of this chat · 1 of 2"),
        "{:?}",
        texts(&rt)
    );
    tap(&mut rt, &format!("subagent-prompt-{FIRST}-more"));
    key(&mut rt, Key::Down);
    assert_eq!(
        panel_open(&rt).as_deref(),
        Some(FIRST),
        "in the panel's body the arrows stay the body's"
    );
    rt.update_if(|_, tx| {
        tx.focus("subagent-close-chat-1", false);
        true
    });
    rt.frame(0.1);
    key(&mut rt, Key::Down);
    assert_eq!(
        panel_open(&rt).as_deref(),
        Some(SECOND),
        "Down from the panel's chrome opens the next subagent"
    );
    assert!(has_text(&rt, "Subagent of this chat · 2 of 2"));
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
        .unwrap_or_default();
    assert!(
        !focused.starts_with("composer-"),
        "focus stays in the panel after a step, not {focused}"
    );
    key(&mut rt, Key::Down);
    assert_eq!(
        panel_open(&rt).as_deref(),
        Some(SECOND),
        "nothing after the last"
    );
    key(&mut rt, Key::Up);
    assert_eq!(panel_open(&rt).as_deref(), Some(FIRST), "Up steps back");
    // Back keeps one key across siblings, so focus on it survives a step too.
    rt.update_if(|_, tx| {
        tx.focus("subagent-back-chat-1", false);
        true
    });
    rt.frame(0.1);
    key(&mut rt, Key::Down);
    assert_eq!(panel_open(&rt).as_deref(), Some(SECOND));
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(
        focused.as_deref(),
        Some("subagent-back-chat-1"),
        "focus stays on Back"
    );
    key(&mut rt, Key::Escape);
    assert_eq!(panel_open(&rt), None, "Escape closes the panel");
}

#[test]
fn a_nested_subagent_opens_over_its_parent_and_back_returns() {
    let mut rt = working_first();
    let nested = "termul-subagent:child-nested";
    step(
        &mut rt,
        dispatch(nested, "Read the tests", json!({ "parent": FIRST }), 25),
    );
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    assert!(
        present(&rt, &format!("subagent-row-{nested}")),
        "the nested subagent shows as a row in its parent's work"
    );
    tap(&mut rt, &format!("subagent-row-{nested}"));
    assert!(
        present(&rt, &format!("subagent-panel-{nested}")),
        "its panel opens over the parent's"
    );
    assert_eq!(rt.state.chat.reader.subagent_stack("chat-1"), [FIRST]);
    tap(&mut rt, "subagent-back-chat-1");
    assert_eq!(
        panel_open(&rt).as_deref(),
        Some(FIRST),
        "Back returns to the parent"
    );
    tap(&mut rt, "subagent-back-chat-1");
    assert_eq!(
        panel_open(&rt),
        None,
        "Back from the first closes the panel"
    );
}

#[test]
fn previous_and_next_walk_only_the_group_the_row_sat_in() {
    let mut rt = working_first();
    step(
        &mut rt,
        dispatch(SECOND, "Review the router", json!({}), 30),
    );
    // The agent's own narration ends the group (`TurnSteps` splits at narration).
    step(
        &mut rt,
        json!({ "_onMessageChunk": [{ "agentId": "agent-1", "sessionId": "chat-1", "role": "agent", "content": { "type": "text", "text": "Now the docs." } }, 40] }),
    );
    let later = "termul-subagent:child-docs";
    step(&mut rt, dispatch(later, "Read the docs", json!({}), 41));
    tap(&mut rt, &format!("subagent-row-{SECOND}"));
    assert!(
        has_text(&rt, "Subagent of this chat · 2 of 2"),
        "a subagent past the narration is not a sibling: {:?}",
        texts(&rt)
    );
    tap(&mut rt, &format!("subagent-row-{later}"));
    assert!(
        has_text(&rt, "Subagent of this chat") && !has_text(&rt, " of 2"),
        "a lone row has no place to step: {:?}",
        texts(&rt)
    );
    key(&mut rt, Key::Up);
    assert_eq!(
        panel_open(&rt).as_deref(),
        Some(later),
        "nothing to step to"
    );
}

/// The status pill lists nested subagents too: opened from there, with no panel under it, a
/// nested one still shows, under its root dispatch's turn.
#[test]
fn a_nested_subagent_opened_from_the_pill_shows() {
    let mut rt = working_first();
    let nested = "termul-subagent:child-nested";
    step(
        &mut rt,
        dispatch(nested, "Read the tests", json!({ "parent": FIRST }), 25),
    );
    rt.update_if(|s, _| {
        s.chat
            .reader
            .open_subagent("chat-1", nested, &[FIRST.to_owned(), nested.to_owned()]);
        true
    });
    rt.frame(0.1);
    assert!(
        present(&rt, &format!("subagent-panel-{nested}")),
        "the nested subagent's panel shows"
    );
}

/// Trimming the chat's tool calls can drop an old sibling: Previous and the count skip it.
#[test]
fn a_sibling_the_chat_no_longer_holds_is_skipped() {
    let mut rt = working_first();
    step(
        &mut rt,
        dispatch(SECOND, "Review the router", json!({}), 30),
    );
    tap(&mut rt, &format!("subagent-row-{SECOND}"));
    assert!(has_text(&rt, "Subagent of this chat · 2 of 2"));
    rt.update_if(|s, _| {
        let calls = s.chat.acp.tool_calls.get_mut("chat-1").expect("calls");
        calls.retain(|c| c.get("toolCallId").and_then(Value::as_str) != Some(FIRST));
        true
    });
    rt.frame(0.1);
    assert!(present(&rt, &format!("subagent-panel-{SECOND}")));
    assert!(
        !has_text(&rt, " of 2"),
        "the dropped sibling is not counted: {:?}",
        texts(&rt)
    );
}

/// Trimming dropped the root dispatch but kept a plain tool between it and a nested subagent:
/// opened from the status pill, the nested panel still shows, on the turn the pill gives it.
#[test]
fn a_nested_subagent_whose_ancestors_were_trimmed_still_shows() {
    let mut rt = working_first();
    let nested = "termul-subagent:child-nested";
    step(
        &mut rt,
        dispatch(nested, "Read the tests", json!({ "parent": "mid" }), 25),
    );
    rt.update_if(|s, _| {
        let calls = s.chat.acp.tool_calls.get_mut("chat-1").expect("calls");
        calls.retain(|c| c.get("toolCallId").and_then(Value::as_str) != Some(FIRST));
        let mid = json!({ "toolCallId": "mid", "title": "Read", "status": "completed", "parentToolCallId": FIRST });
        calls.insert(0, serde_json::from_value(mid).expect("a call"));
        s.chat.reader.open_subagent("chat-1", nested, &[nested.to_owned()]);
        true
    });
    rt.frame(0.1);
    assert!(
        present(&rt, &format!("subagent-panel-{nested}")),
        "the nested subagent's panel shows"
    );
}

/// Back skips a parent panel the chat no longer holds (the tool-call window dropped it) and
/// lands on the nearest one it still has, or closes when none is left.
#[test]
fn back_skips_parents_the_chat_no_longer_holds() {
    let mut r = ui::chat::Reader::default();
    r.open_subagent("chat-1", "a", &["a".into()]);
    r.nest_subagent("chat-1", "a");
    r.open_subagent("chat-1", "b", &["b".into()]);
    r.nest_subagent("chat-1", "b");
    r.open_subagent("chat-1", "c", &["c".into()]);
    r.back_subagent("chat-1", |id| id == "a");
    assert_eq!(
        r.subagent_panel("chat-1"),
        Some("a"),
        "the dropped parent b is skipped"
    );
    assert_eq!(
        r.subagent_siblings("chat-1"),
        ["a".to_owned()],
        "with a's own list"
    );
    r.nest_subagent("chat-1", "a");
    r.open_subagent("chat-1", "c", &[]);
    r.back_subagent("chat-1", |_| false);
    assert_eq!(
        r.subagent_panel("chat-1"),
        None,
        "no held parent: the panel closes"
    );
}

/// Tool-call ids are only unique within a session: expanding a prompt in one chat leaves the
/// same-keyed prompt in another chat collapsed.
#[test]
fn a_prompt_expanded_in_one_chat_stays_collapsed_in_another() {
    let mut r = ui::chat::Reader::default();
    r.toggle_subagent_prompt("chat-1", "subagent-prompt-review-1");
    assert!(r.is_subagent_prompt_open("chat-1", "subagent-prompt-review-1"));
    assert!(!r.is_subagent_prompt_open("chat-2", "subagent-prompt-review-1"));
}

/// With a quick chat over the workspace, an unfocused Escape closes the quick chat's panel,
/// not the hidden workspace chat's; any other quick view closes neither.
#[test]
fn escape_closes_the_panel_of_the_chat_on_screen() {
    let mut s = crate::tests::loaded();
    s.chat.reader.open_subagent("chat-1", "a", &[]);
    s.chat.reader.open_subagent("chat-q", "b", &[]);
    s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert!(s.subagent_key(&escape, None));
    assert_eq!(
        s.chat.reader.subagent_panel("chat-q"),
        None,
        "the quick chat's panel closes"
    );
    assert_eq!(
        s.chat.reader.subagent_panel("chat-1"),
        Some("a"),
        "the hidden workspace chat's stays"
    );
    s.new_chat.quick = Some(crate::new_chat::QuickView::Launcher);
    assert!(
        !s.subagent_key(&escape, None),
        "the quick launcher hides the workspace too"
    );
    assert_eq!(s.chat.reader.subagent_panel("chat-1"), Some("a"));
}

/// On the phone the panel joins the back stack, so system Back (the browser's back button
/// pops the top overlay) closes it; the docked desktop panel stays off the stack.
#[test]
fn back_closes_the_phone_panel() {
    for phone in [true, false] {
        let mut s = crate::tests::showing_alpha();
        s.apply(Output::Reply {
            call: 7,
            result: Ok(None),
        });
        s.apply(Output::Reply {
            call: 8,
            result: Ok(None),
        });
        s.install_new_chat("chat-1", "agent-1");
        s.workspace.step(model::workspace::Event::AddAgentChatTab(
            "chat-1".into(),
            None,
        ));
        s.chat.motion.observe_phone(phone);
        s.chat.reader.open_subagent("chat-1", "a", &[]);
        s.sync_subagent_sheet();
        assert_eq!(
            s.overlays
                .is_open(crate::subagent_panel_view::SUBAGENT_SHEET),
            phone,
            "on the back stack only on the phone ({phone})"
        );
        if phone {
            assert!(s.close_top(), "Back pops the top overlay");
            assert_eq!(
                s.chat.reader.subagent_panel("chat-1"),
                None,
                "and the panel closes"
            );
            s.chat.reader.open_subagent("chat-1", "a", &[]);
            s.sync_subagent_sheet();
            s.chat.reader.close_subagent("chat-1");
            s.sync_subagent_sheet();
            assert!(
                !s.overlays
                    .is_open(crate::subagent_panel_view::SUBAGENT_SHEET),
                "closed by its own button: off the stack"
            );
        }
    }
}

/// A prompt clamps by the lines it wraps to in the panel, not by its length: one that is short
/// in characters but wraps past three lines at the panel's width offers Show full prompt.
#[test]
fn a_prompt_that_wraps_past_three_lines_clamps() {
    let mut rt = chat();
    let prompt = "Map every route in the router, list each handler with its file and line, note which ones read the session, and flag any that skip the auth guard so we can fix them.";
    assert!(
        prompt.chars().count() < 240 && prompt.lines().count() == 1,
        "short by the old heuristic"
    );
    step(
        &mut rt,
        dispatch(FIRST, "Map the routes", json!({ "prompt": prompt }), 20),
    );
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    rt.frame(0.4);
    rt.frame(0.5);
    assert!(
        rt.state.chat.reader.subagent_prompt_width().is_some(),
        "the panel reported its width"
    );
    assert!(
        has_text(&rt, "Show full prompt"),
        "the wrapped prompt clamps: {:?}",
        texts(&rt)
    );
}

#[test]
fn a_plan_call_is_no_step_but_still_counts_as_a_tool() {
    let mut rt = working_first();
    step(
        &mut rt,
        json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "chat-1", "toolCall": {
            "toolCallId": "child-plan", "title": "TodoWrite", "status": "completed",
            "_meta": { "claudeCode": { "parentToolUseId": FIRST, "toolName": "TodoWrite" } },
        } }, 25] }),
    );
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    assert!(
        present(&rt, "tool-child-read"),
        "an ordinary call is a step"
    );
    assert!(
        !present(&rt, "tool-child-plan"),
        "`buildTimeline` drops a plan call: the plan lives in the plan panel"
    );
    let meta = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&format!("subagent-meta-{FIRST}")))
        .and_then(|e| e.text);
    assert_eq!(
        meta.as_deref(),
        Some("Explore · sonnet · 2 tools · 12.5k tok"),
        "`subagentToolCount` counts every child call"
    );
}

#[test]
fn the_header_actions_are_44px_touch_slots() {
    let mut rt = working_first();
    tap(&mut rt, &format!("subagent-row-{FIRST}"));
    for key in ["subagent-back-chat-1", "subagent-close-chat-1"] {
        let rect = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("no {key}"))
            .rect;
        assert_eq!(
            (rect[2], rect[3]),
            (44.0, 44.0),
            "{key}: React's IconActionButton default slot"
        );
    }
}
