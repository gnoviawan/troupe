//! `SubagentUpdateEvent`: a host wake prompt draws as a folded timeline event with its counts,
//! not as the user's bubble; it opens for a waiting question, answers it, and shows its prompt.

use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::json;

use super::subagent_update::{counts, label};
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


const PROMPT: &str = "[Troupe] 3 sub-agents reported back.";

fn wake_chat() -> Runtime<S> {
    let mut s = S::default();
    let update = json!({ "version": 1, "items": [
        { "kind": "settled", "runId": "r1", "title": "Write the tests", "agentName": "Codex", "state": "completed", "excerpt": "Added 4 tests", "branch": "sub/tests", "diffStat": "+40 -2" },
        { "kind": "settled", "runId": "r2", "title": "Fix the build", "agentName": "Codex", "state": "failed", "error": "tsc failed" },
        { "kind": "question", "runId": "r3", "title": "Pick a name", "agentName": "Claude", "questionId": "q-1", "question": "Which name?", "options": ["Alpha", "Beta"] },
    ] });
    let messages = vec![
        serde_json::from_value(json!({ "id": "m0", "role": "user", "streaming": false, "timestamp": 0.0, "seq": 0.0,
            "blocks": [{ "type": "text", "text": "Run three sub-agents." }] })).unwrap(),
        serde_json::from_value(json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "Started them." }] })).unwrap(),
        serde_json::from_value(json!({ "id": "wake", "role": "user", "streaming": false, "timestamp": 2.0, "seq": 2.0,
            "blocks": [{ "type": "text", "text": PROMPT, "_meta": { "troupe.dev/subagentUpdate": update } }] })).unwrap(),
    ];
    s.acp.messages.insert("c1".into(), messages);
    let mut rt = Runtime::new(s, view, (800.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<S>, key: &str) {
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn present(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

#[test]
fn the_pill_counts_each_kind() {
    let update = model::acp::subagent_update::parse(&[json!({ "type": "text", "text": "x", "_meta": { "troupe.dev/subagentUpdate": { "version": 1, "items": [
        { "kind": "settled", "runId": "a", "title": "t", "agentName": "n", "state": "completed" },
        { "kind": "settled", "runId": "b", "title": "t", "agentName": "n", "state": "cancelled" },
        { "kind": "message", "runId": "c", "title": "t", "agentName": "n", "text": "hi" },
    ] } } })])
    .expect("update");
    assert_eq!(counts(&update.items), [1, 0, 1, 0, 1]);
    assert_eq!(label(1), "1 sub-agent update");
    assert_eq!(label(3), "3 sub-agent updates");
}

#[test]
fn a_wake_prompt_is_a_folded_event_not_a_bubble() {
    let mut rt = wake_chat();
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "3 sub-agent updates"), "the pill: {shown:?}");
    assert!(!shown.iter().any(|t| t.contains(PROMPT)), "the prompt is not a bubble");
    assert!(!present(&rt, "subagent-update-body-wake"), "folded with no question waiting");

    press(&mut rt, "subagent-update-toggle-wake");
    let shown = texts(&rt);
    for want in ["Write the tests", "Done", "sub/tests", "+40 -2", "Added 4 tests", "Fix the build", "Failed", "tsc failed", "Pick a name", "Asks", "Which name?", "Answered", "Show prompt"] {
        assert!(shown.iter().any(|t| t == want), "{want} shows once open: {shown:?}");
    }
    assert!(!shown.iter().any(|t| t == "Alpha"), "an answered question has no buttons");

    press(&mut rt, "subagent-update-prompt-toggle-wake");
    assert!(texts(&rt).iter().any(|t| t == PROMPT), "Show prompt reveals the prompt text");
    assert!(texts(&rt).iter().any(|t| t == "Hide prompt"));

    press(&mut rt, "subagent-update-toggle-wake");
    assert!(!present(&rt, "subagent-update-body-wake"), "a second press folds it");
}

#[test]
fn a_waiting_question_opens_the_event_and_its_buttons_answer_it() {
    let mut rt = wake_chat();
    rt.update_if(|s, _| {
        let pending = serde_json::from_value(json!({ "questionId": "q-1", "agentId": "a1", "sessionId": "c1", "question": "Which name?", "options": ["Alpha", "Beta"] })).unwrap();
        s.acp.pending_questions.insert("q-1".into(), pending);
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "subagent-update-body-wake"), "a waiting question opens the event");
    assert!(texts(&rt).iter().any(|t| t == "Beta"));
    press(&mut rt, "subagent-update-wake-2-answer-Beta");
    assert!(rt.state.stepped.iter().any(|e| e.starts_with("AnswerQuestion(\"q-1\", [\"Beta\"])")), "{:?}", rt.state.stepped);
}

#[test]
fn a_hand_fold_wins_over_the_waiting_question() {
    let reader = Reader::default();
    assert!(!reader.is_update_open("m", false));
    assert!(reader.is_update_open("m", true), "opens for a waiting question");
    assert!(reader.is_update_open("m", false), "and stays open once answered");
    let mut reader = reader;
    reader.toggle_update("m", true);
    assert!(!reader.is_update_open("m", true), "the reader's fold wins");
}

/// "S16 Subagent Update In Chat": a 22 point chip in the middle of a 32 point row.
#[test]
fn the_chip_is_22_points_high_in_the_middle_of_its_rule() {
    let rt = wake_chat();
    let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (row, chip) = (rect("subagent-update-toggle-wake"), rect("subagent-update-chip-wake"));
    assert_eq!((row[3], chip[3]), (32.0, 22.0));
    assert!(((chip[0] + chip[2] / 2.0) - (row[0] + row[2] / 2.0)).abs() < 1.0, "centred: {row:?} {chip:?}");
}

#[test]
fn a_long_branch_gives_way_to_the_diff_stat_in_a_narrow_pane() {
    let mut rt = Runtime::new(std::mem::take(&mut wake_chat().state), view, (360.0, 900.0), Env::new(true, 1.0));
    rt.update_if(|s, _| {
        let text = json!([{ "type": "text", "text": PROMPT, "_meta": { "troupe.dev/subagentUpdate": { "version": 1, "items": [
            { "kind": "settled", "runId": "r1", "title": "t", "agentName": "Codex", "state": "completed", "branch": "troupe/a-long-branch-name-for-the-check", "diffStat": "12 files changed, +40 -2" },
        ] } } }]);
        s.acp.messages.get_mut("c1").unwrap()[2].blocks = serde_json::from_value(text).unwrap();
        true
    });
    settle(&mut rt);
    press(&mut rt, "subagent-update-toggle-wake");
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("subagent-update-wake-0")).expect("the row").rect;
    let stat = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("12 files changed, +40 -2")).expect("the stat").rect;
    assert!(stat[0] + stat[2] <= row[0] + row[2] - 10.0 + 0.5, "inside the row's padding: {stat:?} {row:?}");
}

fn element(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The chat holds the runs `r1` and `r3` of the wake's three.
fn wake_chat_holding_runs() -> Runtime<S> {
    let mut rt = wake_chat();
    rt.update_if(|s, _| {
        let run = |id: &str| serde_json::from_value(json!({ "toolCallId": format!("termul-subagent:{id}"), "status": "completed", "seq": 1.0, "timestamp": 1.0, "subagent": { "id": id, "title": id, "activity": "idle" } })).unwrap();
        s.acp.tool_calls.insert("c1".into(), vec![run("r1"), run("r3")]);
        s.acp.pending_questions.insert("q-1".into(), serde_json::from_value(json!({ "questionId": "q-1", "agentId": "a", "sessionId": "c1", "question": "Which name?", "options": ["Alpha", "Beta"] })).unwrap());
        true
    });
    settle(&mut rt);
    rt
}

#[test]
fn a_row_the_chat_holds_the_run_of_is_a_button_that_opens_it() {
    let mut rt = wake_chat_holding_runs();
    let row = element(&rt, "subagent-update-wake-0-open");
    assert_eq!((Some(row.role), row.label.as_deref()), (Some("button"), Some("Write the tests, Done")));
    assert!(row.rect[3] >= 44.0, "a full touch target: {:?}", row.rect);
    assert!(!present(&rt, "subagent-update-wake-1-open"), "r2 is not held: no button");
    press(&mut rt, "subagent-update-wake-1");
    assert_eq!(rt.state.reader.subagent_panel("c1"), None, "and a press on it does nothing");
    rt.update_if(|_, tx| {
        tx.focus("subagent-update-wake-0-open", true);
        true
    });
    rt.frame(0.1);
    assert!(element(&rt, "subagent-update-wake-0-open").focused, "it takes focus");
    rt.key(rune::KeyEvent { key: rune::Key::Text(" ".into()), mods: rune::Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.reader.subagent_panel("c1"), Some("termul-subagent:r1"), "Space opens it");
    assert_eq!(rt.state.reader.subagent_siblings("c1"), ["termul-subagent:r1", "termul-subagent:r3"], "Next walks the event's runs");
    assert_eq!(rt.state.reader.subagent_opener("c1"), Some("subagent-update-wake-0-open"));
}

#[test]
fn an_answer_is_no_part_of_the_rows_button() {
    let mut rt = wake_chat_holding_runs();
    let (row, answer) = (element(&rt, "subagent-update-wake-2-open").rect, element(&rt, "subagent-update-wake-2-answer-Alpha").rect);
    assert!(answer[1] >= row[1] + row[3], "under the button: {answer:?} {row:?}");
    press(&mut rt, "subagent-update-wake-2-answer-Alpha");
    assert!(rt.state.stepped.iter().any(|e| e.contains("AnswerQuestion")), "{:?}", rt.state.stepped);
    assert_eq!(rt.state.reader.subagent_panel("c1"), None, "answering opens nothing");
    press(&mut rt, "subagent-update-prompt-toggle-wake");
    assert!(texts(&rt).iter().any(|t| t == PROMPT), "Show prompt still works");
}
