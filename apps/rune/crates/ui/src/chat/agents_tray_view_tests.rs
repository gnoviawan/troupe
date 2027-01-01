//! The agents tray drawn on its own with the chat's lenses (`AgentsTray.tsx`, `TrayRow.tsx`,
//! `AgentsSheet.tsx`): sizes from the Wonder artboards, the rows and their Stop, what a press
//! does, the settled look, and the phone sheet.

use std::rc::Rc;

use model::acp;
use rune::{Cx, El, Env, Runtime, Tx};
use serde_json::{Value, json};

use super::agents_tray::{self, StopAsk};
use super::agents_tray_sheet as sheet;
use super::agents_tray_view::{self as view, Actions};
use super::{Lenses, Reader};

type Object = model::acp::types::Object;

pub(super) struct NoIds;

impl model::Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::new()
    }
}

#[derive(Default)]
pub(super) struct S {
    pub(super) acp: acp::State,
    pub(super) reader: Reader,
    pub(super) open: bool,
    pub(super) sheet: bool,
    stopped: Vec<(String, String)>,
    revealed: Vec<String>,
    opened: Vec<String>,
    ask: Option<StopAsk>,
    still: bool,
}

pub(super) fn lenses() -> Lenses<S> {
    Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| {
            acp::step(&mut s.acp, e, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        },
        stop_subagent: |s: &mut S, session, id| s.stopped.push((session, id)),
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, _, _, _, size| crate::agent_icon::bot(t, size),
        session_glyph: |_, t, _, size| crate::agent_icon::bot(t, size),
        edit_message: |_: &mut S, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_: &mut S, _| {},
        worktree_card: |_, _, _| None,
        select: |_: &mut S, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    }
}

pub(super) fn obj(v: Value) -> Object {
    serde_json::from_value(v).unwrap()
}

pub(super) fn dispatch(id: &str, seq: f64, rec: Value) -> Object {
    let mut record = json!({
        "id": format!("sub-{id}"), "title": format!("Task {id}"), "background": false, "source": "acp-rfd",
        "activity": "running", "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false },
    });
    for (k, v) in rec.as_object().unwrap() {
        record[k] = v.clone();
    }
    obj(json!({ "toolCallId": id, "title": "Task", "status": "in_progress", "seq": seq, "timestamp": seq * 1000.0, "subagent": record }))
}

pub(super) fn settled(id: &str, seq: f64, reason: &str) -> Object {
    dispatch(id, seq, json!({ "activity": "idle", "end": { "reason": reason }, "startedAt": 1_000.0, "endedAt": 62_000.0 }))
}

fn user_message() -> model::acp::types::ChatMessage {
    serde_json::from_value(json!({ "id": "u1", "role": "user", "streaming": false, "timestamp": 1000.0, "seq": 1.0, "blocks": [] })).unwrap()
}

fn acp_with(tools: Vec<Object>, commands: Value, active: bool) -> acp::State {
    let mut s = acp::State::default();
    let session: model::acp::types::Session = serde_json::from_value(json!({ "id": "c1", "agentId": "agent-1", "cwd": "/w", "status": "active", "activeTurn": active, "backgroundCommands": { "agentId": "agent-1", "revision": 1, "commands": commands } })).unwrap();
    s.sessions.insert("c1".into(), session);
    s.messages.insert("c1".into(), vec![user_message()]);
    s.tool_calls.insert("c1".into(), tools);
    s
}

fn actions() -> Actions<S> {
    Actions {
        toggle: Rc::new(|s: &mut S, _: &mut Tx, open| {
            s.open = open;
            s.sheet = true;
        }),
        command: Rc::new(|s: &mut S, _: &mut Tx, id| {
            s.open = false;
            s.revealed.push(id);
        }),
        open: Rc::new(|s: &mut S, _: &mut Tx, id: &str| s.opened.push(id.to_owned())),
    }
}

const PHONE: bool = true;

fn draw(s: &S, phone: bool) -> El {
    let t = theme::tokens("termul", true);
    let tray = agents_tray::tray(&s.acp, "c1");
    let spec = view::Spec {
        key: "agents-tray-c1".into(),
        session: "c1",
        tray: &tray,
        open: s.open && !phone,
        phone,
        selected: s.reader.subagent_panel("c1"),
        now_ms: 100_000.0,
        still: s.still,
        narrow: false,
    };
    let mut layer = Vec::new();
    let mut root = rune::col().w_full().h_full().justify_end().px(20.0).pb(24.0);
    if let Some(el) = view::tray(t, s, spec, lenses(), &actions()) {
        root = root.child(el);
    }
    root = root.child(rune::el().key("composer").w_full().h(120.0));
    if phone && s.sheet {
        let spec = sheet::Spec { session: "c1", tray: &tray, now_ms: 100_000.0, still: s.still };
        let ask: sheet::OnAsk<S> = Rc::new(|s: &mut S, ask| s.ask = ask);
        let acts = sheet::Actions { row: Rc::new(|s: &mut S, _: &mut Tx| s.sheet = false), command: Rc::new(|_: &mut S, _: &mut Tx, _| {}), ask: ask.clone() };
        layer.push(sheet::body(t, s, &spec, lenses(), &acts));
        sheet::confirm(t, &tray, s.ask.as_ref(), "c1", lenses(), &ask, &mut layer);
    }
    root.children(layer)
}

pub(super) fn view_fn(s: &S, cx: &mut Cx<S>) -> El {
    // The root's pointer look (`pointer_look` in the app): a hand over every pressable, the
    // arrow over a disabled one.
    cx.press_cursor(rune::Cursor::Pointer);
    cx.disabled_cursor(rune::Cursor::Default);
    draw(s, false)
}

pub(super) fn phone_view_fn(s: &S, _cx: &mut Cx<S>) -> El {
    draw(s, PHONE)
}

fn running_chat(open: bool) -> Runtime<S> {
    running_chat_stopping(open, false)
}

fn running_chat_stopping(open: bool, stopping: bool) -> Runtime<S> {
    // The artboards' tray: three agents working, one done, one failed.
    let tools = vec![
        dispatch("a", 2.0, json!({})),
        dispatch("b", 3.0, json!({ "caps": { "stop": null, "transcript": "none", "liveProgress": false, "usage": false }, "workspace": { "mode": "worktree", "branch": "rune-fold" } })),
        dispatch("w", 4.0, json!({ "activity": "requires_action" })),
        settled("d", 5.0, "completed"),
        settled("f", 6.0, "failed"),
    ];
    let mut s = S { acp: acp_with(tools, json!([]), true), open, ..S::default() };
    if stopping {
        s.reader.set_stopping("sub-a", true);
    }
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

pub(super) fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

pub(super) fn find(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

pub(super) fn tap(rt: &mut Runtime<S>, key: &str) {
    let e = find(rt, key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

pub(super) fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

#[test]
fn collapsed_it_is_a_32_point_strip_on_the_bottom_of_a_38_point_slot() {
    let rt = running_chat(false);
    let slot = find(&rt, "agents-tray-c1").expect("the slot");
    assert_eq!(slot.rect[3], 38.0, "the strip and the 6-point gap");
    let strip = find(&rt, "agents-tray-c1-toggle").expect("the strip");
    assert_eq!(strip.rect[3], 32.0, "40 Agents Tray Collapsed: a 32-point strip");
    assert_eq!(strip.label.as_deref(), Some("3 working · 1 done · 1 failed"));
    assert_eq!(strip.rect[2], slot.rect[2], "as wide as the composer");
    let card = find(&rt, "agents-tray-c1-card").expect("the tray");
    assert_eq!(card.rect[3], 32.0, "a collapsed tray is only its strip");
    assert!((card.rect[1] + card.rect[3] - (slot.rect[1] + slot.rect[3] - 6.0)).abs() < 0.5, "it sits 6 points over the slot's bottom");
    assert!(find(&rt, "subagent-row-a").is_none(), "no rows while collapsed");
    assert!(texts(&rt).iter().any(|t| t == "3 working · 1 done · 1 failed"));
}

#[test]
fn opening_grows_the_tray_upward_and_the_composer_below_never_moves() {
    let mut rt = running_chat(false);
    let composer = find(&rt, "composer").expect("the composer").rect;
    let slot = find(&rt, "agents-tray-c1").expect("the slot").rect;
    tap(&mut rt, "agents-tray-c1-toggle");
    assert!(rt.state.open);
    assert_eq!(find(&rt, "composer").expect("the composer").rect, composer, "the composer does not move");
    let after = find(&rt, "agents-tray-c1").expect("the slot").rect;
    assert_eq!(after, slot, "nor does the slot");
    let card = find(&rt, "agents-tray-c1-card").expect("the tray").rect;
    assert!(card[3] > 200.0 && card[1] < slot[1], "the tray grows up over the chat: {card:?}");
    assert!((card[1] + card[3] - (slot[1] + slot[3] - 6.0)).abs() < 0.5, "its bottom edge stays put");
    let strip = find(&rt, "agents-tray-c1-toggle").expect("the strip");
    assert_eq!(strip.rect[3], 32.0, "the header never moves or grows");
    assert!(texts(&rt).iter().any(|t| t == "Click a row to open it"), "the open strip hints at its rows");
    for id in ["a", "b", "w", "d", "f"] {
        assert!(find(&rt, &format!("subagent-row-{id}")).is_some(), "row {id}");
    }
    assert!(find(&rt, "agents-tray-c1-rows").is_some());
    tap(&mut rt, "agents-tray-c1-toggle");
    assert!(!rt.state.open);
    assert!(find(&rt, "subagent-row-a").is_none(), "the rows leave when it closes");
}

#[test]
fn rows_are_8_radius_with_a_32_point_avatar_and_their_words_say_the_state() {
    let mut rt = running_chat(true);
    let row = find(&rt, "subagent-row-a").expect("the row");
    assert!(row.rect[3] >= 48.0 && row.rect[3] <= 52.0, "py 8 around a 20 point title and a 13 point line: {:?}", row.rect);
    let shown = texts(&rt);
    for want in ["Task a", "Needs input", "Failed", "Task w", "Task f"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    assert!(!shown.iter().any(|t| t == "Working" || t == "Done"), "running and done rows carry no status word: {shown:?}");
    assert!(shown.iter().any(|t| t == "worktree · rune-fold"), "the orchestrated run's workspace chip");
    // The Stop slot is 28 points on every row, so the elapsed times line up.
    let elapsed_right: Vec<f32> = ["a", "b", "w", "d", "f"].iter().map(|id| find(&rt, &format!("subagent-elapsed-{id}")).map_or(0.0, |e| e.rect[0] + e.rect[2])).collect();
    assert!(elapsed_right.windows(2).all(|w| (w[0] - w[1]).abs() < 0.5), "elapsed times line up: {elapsed_right:?}");
    assert!(find(&rt, "subagent-elapsed-d").is_some_and(|e| e.text.as_deref() == Some("1m 01s")), "a settled row shows its total");
    tap(&mut rt, "subagent-row-a");
    assert_eq!(rt.state.reader.subagent_panel("c1"), Some("a"), "a subagent row opens its panel");
    assert!(rt.state.open && rt.state.opened == ["a"], "the tray stays open under the detail, so Back returns to the row");
}

/// A command an agent runs through a heredoc: its newlines and indents are its own.
const HEREDOC: &str = "python3 - <<'EOF'\nedits = [(\"\"\"\n    async fn forbidden_tool(&self) {\n        if self.forbid_tools {\n            self.cancelled().await;\n        }\n    }\n\"\"\")]\nEOF";

/// A chat whose subagent and background command both run [`HEREDOC`].
fn heredoc_chat() -> S {
    let call = obj(json!({ "toolCallId": "k", "parentToolCallId": "a", "title": "Shell", "kind": "execute", "status": "in_progress", "seq": 3.0, "timestamp": 3000.0, "rawInput": { "command": HEREDOC } }));
    let tools = vec![dispatch("a", 2.0, json!({ "title": "Port the\none-shot" })), call, dispatch("b", 4.0, json!({}))];
    let commands = json!([
        { "toolCallId": "k1", "title": "Patch", "command": HEREDOC, "startedAtMs": 0, "state": "running" },
        { "toolCallId": "k2", "title": "", "command": HEREDOC, "startedAtMs": 0, "state": "running" },
    ]);
    S { acp: acp_with(tools, commands, true), open: true, sheet: true, ..S::default() }
}

fn assert_one_line_rows(rt: &Runtime<S>, rows: &[&str], tallest: f32) {
    for key in rows {
        let row = find(rt, key).unwrap_or_else(|| panic!("no {key}")).rect;
        assert!(row[3] <= tallest, "{key} is a title over one line, got {row:?}");
    }
    let broken: Vec<String> = texts(rt).into_iter().filter(|t| t.contains('\n')).collect();
    assert!(broken.is_empty(), "no text of a row breaks its line: {broken:?}");
}

#[test]
fn a_multi_line_command_keeps_every_row_of_the_tray_one_line_tall() {
    let mut rt = Runtime::new(heredoc_chat(), view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    // py 8 twice, a 20 point title, a 2 point gap and a 16 point line.
    assert_one_line_rows(&rt, &["subagent-row-a", "subagent-row-b", "agents-tray-command-k1", "agents-tray-command-k2"], 54.0);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t.starts_with("Running python3 - <<'EOF' edits = [(\"\"\" async fn forbidden_tool(&self) { if")), "newlines and indents read as one space: {shown:?}");
    assert!(shown.iter().any(|t| t == "Port the one-shot"), "the title too: {shown:?}");
}

#[test]
fn a_multi_line_command_keeps_every_row_of_the_phone_sheet_one_line_tall() {
    let mut rt = Runtime::new(heredoc_chat(), phone_view_fn, (390.0, 844.0), Env::new(true, 1.0));
    settle(&mut rt);
    let plain = find(&rt, "agents-sheet-row-b").expect("a plain row").rect[3];
    assert_one_line_rows(&rt, &["agents-sheet-row-a", "agents-sheet-command-k1", "agents-sheet-command-k2"], plain + 1.0);
}

#[test]
fn stop_shows_only_for_session_cancel_and_the_desktop_stops_without_asking() {
    let mut rt = running_chat(true);
    assert!(find(&rt, "agents-tray-stop-a").is_some(), "a running row whose agent can stop");
    assert!(find(&rt, "agents-tray-stop-b").is_none(), "no Stop where caps.stop is not session-cancel");
    assert!(find(&rt, "agents-tray-stop-d").is_none(), "none on a settled row");
    let stop = find(&rt, "agents-tray-stop-a").expect("Stop");
    assert_eq!((stop.rect[2], stop.rect[3]), (28.0, 28.0));
    assert_eq!(stop.label.as_deref(), Some("Stop Task a"));
    tap(&mut rt, "agents-tray-stop-a");
    assert_eq!(rt.state.stopped, [("c1".to_owned(), "sub-a".to_owned())], "no confirm on the desktop");
    assert!(rt.state.reader.subagent_panel("c1").is_none(), "Stop does not open the row");
    rt.update_if(|s, _| {
        s.reader.set_stopping("sub-a", true);
        true
    });
    settle(&mut rt);
    let stop = find(&rt, "agents-tray-stop-a").expect("the pending Stop");
    assert!(!stop.focusable, "a pending stop waits");
    assert!(stop.opacity < 0.7, "at 60 % opacity");
    assert!(texts(&rt).iter().any(|t| t == "Stopping"), "the row says Stopping");
}

#[test]
fn a_stop_the_agent_never_confirms_frees_the_button_after_15_seconds() {
    let _clock = super::subagents::FixedClock::at(1_000_000.0);
    let mut r = Reader::default();
    r.set_stopping("sub-a", true);
    let sent = super::subagents::now_ms();
    assert!(r.is_stopping("sub-a"));
    assert!(!r.expire_stops(sent + 14_999.0), "not yet");
    assert!(r.expire_stops(sent + 15_000.0), "after 15 s");
    assert!(!r.is_stopping("sub-a"));
    assert_eq!(r.stop_due(sent), None);
}

#[test]
fn background_commands_get_their_own_section_and_a_row_reveals_its_card() {
    let commands = json!([
        { "toolCallId": "k1", "title": "Start the dev server", "command": "bun run dev", "startedAtMs": 0, "state": "running" },
        { "toolCallId": "k2", "title": "Typecheck", "command": "bun run typecheck", "startedAtMs": 28_000, "endedAtMs": 100_000, "state": "ended" },
    ]);
    let s = S { acp: acp_with(vec![dispatch("a", 2.0, json!({}))], commands, true), open: true, ..S::default() };
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = texts(&rt);
    for want in ["Subagents", "Background", "· The agent gets each result when the command ends.", "Start the dev server", "bun run dev", "Running", "Ended", "1m 12s"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    let summary = find(&rt, "agents-tray-c1-toggle").and_then(|e| e.label);
    assert_eq!(summary.as_deref(), Some("1 agent working · 1 command running"));
    assert!(find(&rt, "agents-tray-stop-k1").is_none(), "a command has no Stop: killing one does not exist");
    tap(&mut rt, "agents-tray-command-k1");
    assert_eq!(rt.state.revealed, ["k1"], "a command row reveals its tool call card");
    assert!(!rt.state.open, "and the tray collapses as the scroll starts");
}

#[test]
fn the_section_labels_show_only_when_both_lists_exist() {
    let commands = json!([{ "toolCallId": "k1", "title": "Dev", "command": "bun dev", "startedAtMs": 0, "state": "running" }]);
    let s = S { acp: acp_with(vec![], commands, false), open: true, ..S::default() };
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = texts(&rt);
    assert!(!shown.iter().any(|t| t == "Subagents" || t == "Background"), "commands alone: no labels: {shown:?}");
    assert!(shown.iter().any(|t| t == "The agent gets each result when the command ends."), "the note, with no dot: {shown:?}");
    assert_eq!(find(&rt, "agents-tray-c1-toggle").and_then(|e| e.label).as_deref(), Some("1 command running"), "44 Background Only Tray");
}

#[test]
fn settled_the_avatars_dim_to_60_percent_and_the_spinner_goes() {
    let s = S { acp: acp_with(vec![settled("a", 2.0, "completed"), settled("b", 3.0, "cancelled")], json!([]), false), ..S::default() };
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    let stack = find(&rt, "agents-tray-c1-stack").expect("the avatar stack");
    assert!((stack.opacity - 0.6).abs() < 0.01, "43 Settled: avatars at 60 %: {}", stack.opacity);
    assert_eq!(find(&rt, "agents-tray-c1-toggle").and_then(|e| e.label).as_deref(), Some("1 done · 1 stopped"));
    assert!(find(&rt, "agents-tray-c1-spinner").is_none(), "no spinner once nothing runs");
    let live = running_chat(false);
    assert_eq!(find(&live, "agents-tray-c1-stack").expect("the stack").opacity, 1.0, "running: full opacity");
    assert!(find(&live, "agents-tray-c1-spinner").is_some(), "the spinner while anything runs");
}

#[test]
fn the_stack_shows_three_avatars_then_plus_n_then_the_terminal() {
    let commands = json!([{ "toolCallId": "k1", "title": "Dev", "command": "bun dev", "startedAtMs": 0, "state": "running" }]);
    let tools = (0..5).map(|n| dispatch(&format!("t{n}"), 2.0 + f64::from(n), json!({}))).collect();
    let s = S { acp: acp_with(tools, commands, true), ..S::default() };
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = (0..5).filter(|n| find(&rt, &format!("agents-tray-c1-stack-t{n}")).is_some()).count();
    assert_eq!(shown, 3, "three avatars at most");
    for n in 0..3 {
        let avatar = find(&rt, &format!("agents-tray-c1-stack-t{n}")).expect("an avatar");
        assert_eq!((avatar.rect[2], avatar.rect[3]), (16.0, 16.0), "16-point stack avatars");
    }
    let (first, second) = (find(&rt, "agents-tray-c1-stack-t0").unwrap().rect, find(&rt, "agents-tray-c1-stack-t1").unwrap().rect);
    // A 10-point glyph ends 3 points in; the next tile and its 1.5-point ring stay off it.
    assert!(second[0] - 1.5 >= first[0] + 13.0, "no glyph is cut: {first:?} {second:?}");
    let more = find(&rt, "agents-tray-c1-stack-more").expect("then +N");
    assert_eq!(more.rect[3], 16.0, "a 16-point chip");
    assert!(find(&rt, "agents-tray-c1-stack-commands").is_some(), "then the terminal for commands");
}

#[test]
fn a_tray_with_nothing_in_it_is_not_drawn() {
    let s = S { acp: acp_with(vec![], json!([]), false), ..S::default() };
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert!(find(&rt, "agents-tray-c1").is_none());
}

#[test]
fn reduced_motion_lands_the_tray_whole_and_the_spinner_keeps_turning() {
    let mut s = S { acp: acp_with(vec![dispatch("a", 2.0, json!({}))], json!([]), true), ..S::default() };
    s.still = true;
    let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    let spinner = find(&rt, "agents-tray-c1-spinner").expect("the spinner");
    assert!(spinner.opacity == 1.0 && spinner.scale == 1.0, "it shows whole");
    tap(&mut rt, "agents-tray-c1-toggle");
    let card = find(&rt, "agents-tray-c1-card").expect("the tray").rect;
    assert!(card[3] > 60.0, "the rows are there the frame it opens");
    let kinds: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("reveal"))).collect();
    assert!(kinds.iter().all(|e| e.loop_phase.is_none()), "no row travels or fades");
}

// The phone: the strip opens the sheet; Stop asks first.

fn phone_runtime() -> Runtime<S> {
    let commands = json!([{ "toolCallId": "k1", "title": "Start the dev server", "command": "bun run dev", "startedAtMs": 0, "state": "running" }]);
    let tools = vec![dispatch("a", 2.0, json!({ "startedAt": 0.0, "usage": { "toolUses": 14, "totalTokens": 48_200 } })), dispatch("w", 4.0, json!({ "activity": "requires_action" })), settled("d", 5.0, "completed")];
    let s = S { acp: acp_with(tools, commands, true), ..S::default() };
    let mut rt = Runtime::new(s, phone_view_fn, (390.0, 844.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

#[test]
fn on_the_phone_the_strip_opens_the_sheet_with_the_same_sections() {
    let mut rt = phone_runtime();
    assert!(find(&rt, "agents-sheet-row-a").is_none(), "no sheet before the tap");
    tap(&mut rt, "agents-tray-c1-toggle");
    assert!(rt.state.sheet, "the phone's strip opens the sheet, not the rows");
    assert!(find(&rt, "subagent-row-a").is_none(), "no desktop rows on the phone");
    let shown = texts(&rt);
    for want in ["Subagents", "Background", "Task a", "Needs input", "The agent gets each result when the command ends.", "Start the dev server"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    assert!(shown.iter().any(|t| t == "1m 40s · 14 tools · 48.2k tok"), "a running row leads with its elapsed time and its usage: {shown:?}");
    assert!(shown.iter().any(|t| t == "bun run dev · 1m 40s"), "a command's line: {shown:?}");
    let small: Vec<_> = rt.elements().into_iter().filter(|e| e.path.contains("agents-sheet") && e.text.is_some() && e.text_style.as_ref().is_some_and(|s| s.size < 15.0)).map(|e| e.text).collect();
    assert!(small.is_empty(), "the phone's text size: {small:?}");
    let stop = find(&rt, "agents-sheet-stop-a").expect("a running row's Stop");
    assert_eq!((stop.rect[2], stop.rect[3]), (44.0, 44.0), "a 44-point target");
    let visual = find(&rt, "agents-sheet-stop-a-visual").expect("the ring");
    assert_eq!((visual.rect[2], visual.rect[3]), (36.0, 36.0), "P5: a 36-point Stop");
    assert!(find(&rt, "agents-sheet-stop-w").is_some());
    assert!(find(&rt, "agents-sheet-stop-d").is_none(), "none on a settled row");
}

/// The mark on the avatar is decoration, so every row's name says its state, shown as a word or not.
#[test]
fn every_row_names_its_state_for_a_screen_reader() {
    let tools = || vec![dispatch("a", 2.0, json!({})), dispatch("w", 3.0, json!({ "activity": "requires_action" })), settled("d", 4.0, "completed"), settled("f", 5.0, "failed"), settled("s", 6.0, "cancelled")];
    let want = [("a", "Task a, Working"), ("w", "Task w, Needs input"), ("d", "Task d, Done"), ("f", "Task f, Failed"), ("s", "Task s, Stopped")];
    let commands = json!([
        { "toolCallId": "k1", "title": "Dev", "command": "bun dev", "startedAtMs": 0, "state": "running" },
        { "toolCallId": "k2", "title": "Check", "command": "bun check", "startedAtMs": 0, "endedAtMs": 9_000, "state": "ended" },
    ]);
    for (view, size, row, command) in [
        (view_fn as fn(&S, &mut Cx<S>) -> El, (816.0, 900.0), "subagent-row", "agents-tray-command"),
        (phone_view_fn, (390.0, 844.0), "agents-sheet-row", "agents-sheet-command"),
    ] {
        let s = S { acp: acp_with(tools(), commands.clone(), true), ..S::default() };
        let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
        settle(&mut rt);
        tap(&mut rt, "agents-tray-c1-toggle");
        let label = |rt: &Runtime<S>, key: String| find(rt, &key).unwrap_or_else(|| panic!("no {key}")).label;
        for (id, name) in want {
            assert_eq!(label(&rt, format!("{row}-{id}")).as_deref(), Some(name));
        }
        assert_eq!(label(&rt, format!("{command}-k1")).as_deref(), Some("Dev, Running"));
        assert_eq!(label(&rt, format!("{command}-k2")).as_deref(), Some("Check, Ended"));
        rt.update_if(|s, _| {
            s.reader.set_stopping("sub-a", true);
            true
        });
        settle(&mut rt);
        assert_eq!(label(&rt, format!("{row}-a")).as_deref(), Some("Task a, Stopping"));
    }
}

#[test]
fn the_phone_stop_asks_before_it_stops() {
    let mut rt = phone_runtime();
    tap(&mut rt, "agents-tray-c1-toggle");
    tap(&mut rt, "agents-sheet-stop-a");
    assert!(rt.state.stopped.is_empty(), "the tap only asks");
    assert_eq!(rt.state.ask, Some(StopAsk { session: "c1".into(), subagent_id: "sub-a".into() }));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Stop agent?")), "P6");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Its work so far is kept.")));
    tap(&mut rt, "cancel");
    assert_eq!(rt.state.ask, None);
    assert!(rt.state.stopped.is_empty(), "Cancel stops nothing");
    tap(&mut rt, "agents-sheet-stop-a");
    tap(&mut rt, "confirm");
    assert_eq!(rt.state.stopped, [("c1".to_owned(), "sub-a".to_owned())]);
    assert_eq!(rt.state.ask, None);
}

#[test]
fn a_running_rows_detail_line_changes_at_most_every_500ms() {
    let r = Reader::default();
    assert_eq!(r.throttled_detail("a", "Read a.rs", 1_000.0), "Read a.rs", "the first line shows at once");
    assert_eq!(r.throttled_detail("a", "Read b.rs", 1_100.0), "Read a.rs", "a change 100 ms later waits");
    assert_eq!(r.detail_throttle_due(1_100.0), Some(400.0), "for the rest of the window");
    assert_eq!(r.throttled_detail("a", "Read c.rs", 1_300.0), "Read a.rs", "and a newer one replaces the one held back");
    assert_eq!(r.throttled_detail("a", "Read c.rs", 1_500.0), "Read c.rs", "then the newest shows");
    assert_eq!(r.detail_throttle_due(1_500.0), None, "nothing waits any more");
    assert_eq!(r.throttled_detail("a", "Read d.rs", 2_600.0), "Read d.rs", "after a quiet spell a change shows at once");
}

#[test]
fn the_tray_appears_with_a_4_point_rise_and_fades_in_and_reduced_motion_shows_it_whole() {
    let mut s = S { acp: acp_with(vec![], json!([]), false), ..S::default() };
    let mut rt = Runtime::new(std::mem::take(&mut s), view_fn, (816.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert!(find(&rt, "agents-tray-c1").is_none());
    rt.update_if(|s, _| {
        s.acp = acp_with(vec![dispatch("a", 2.0, json!({}))], json!([]), true);
        true
    });
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    let early = find(&rt, "agents-tray-c1").expect("the tray appears");
    assert!(early.opacity < 0.9, "it fades in: {}", early.opacity);
    settle(&mut rt);
    let at_rest = find(&rt, "agents-tray-c1").expect("the tray");
    assert_eq!(at_rest.opacity, 1.0, "and lands whole");

    let mut still = S { acp: acp_with(vec![], json!([]), false), still: true, ..S::default() };
    still.still = true;
    let mut rt = Runtime::new(still, view_fn, (816.0, 700.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    rt.update_if(|s, _| {
        s.acp = acp_with(vec![dispatch("a", 2.0, json!({}))], json!([]), true);
        true
    });
    rt.frame(1.0 / 120.0);
    let whole = find(&rt, "agents-tray-c1").expect("the tray appears at once");
    assert_eq!(whole.opacity, 1.0, "reduced motion: no fade, no travel");
}

/// The fill an element shows with the pointer over `over` (or held down on it).
fn washed(rt: &mut Runtime<S>, over: &str, shows: &str, down: bool) -> Option<rune::Color> {
    let e = find(rt, over).unwrap_or_else(|| panic!("no {over}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_move(x, y);
    if down {
        rt.pointer_down(x, y);
    }
    settle(rt);
    let fill = find(rt, shows).and_then(|e| e.effective_fill);
    // Released away from the control: a press that ends elsewhere does nothing.
    rt.pointer_move(0.0, 0.0);
    if down {
        rt.pointer_up(0.0, 0.0);
    }
    settle(rt);
    fill
}

/// The December 2026 UI audit (S1) on the tray: the header, a row and Stop wash under the
/// pointer and wash deeper while pressed. A row's hover wash is the whole row's (its Stop slot
/// too); the press lands on its open part.
#[test]
fn the_header_a_row_and_stop_answer_the_pointer_and_a_press() {
    let mut rt = running_chat(true);
    for (control, hovered) in [("agents-tray-c1-toggle", "agents-tray-c1-toggle"), ("subagent-row-a", "subagent-row-a-item"), ("agents-tray-stop-a", "agents-tray-stop-a")] {
        let rest = find(&rt, hovered).and_then(|e| e.effective_fill);
        let hover = washed(&mut rt, control, hovered, false);
        let pressed = washed(&mut rt, control, control, true);
        assert!(hover.is_some_and(|h| Some(h) != rest), "{control} washes under the pointer: {rest:?} -> {hover:?}");
        // Pressed it shows the hover wash and the press over it, so it is not what hover alone paints.
        let hover_only = washed(&mut rt, control, control, false);
        assert!(pressed.is_some_and(|p| Some(p) != hover_only), "{control} washes deeper while pressed: {hover_only:?} -> {pressed:?}");
    }
}

#[test]
fn the_header_rows_and_stop_show_the_hand_and_a_stopping_one_the_arrow() {
    let cursor_over = |rt: &mut Runtime<S>, key: &str| {
        rt.pointer_move(0.0, 0.0);
        settle(rt);
        let e = find(rt, key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_move(e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
        settle(rt);
        rt.cursor()
    };
    let mut rt = running_chat(true);
    for key in ["agents-tray-c1-toggle", "subagent-row-a", "agents-tray-stop-a"] {
        assert_eq!(cursor_over(&mut rt, key), rune::Cursor::Pointer, "{key} is a control");
    }
    let mut rt = running_chat_stopping(true, true);
    assert_eq!(cursor_over(&mut rt, "agents-tray-stop-a"), rune::Cursor::Default, "a stop already on its way is disabled");
}

#[test]
fn return_opens_the_tray_its_rows_and_its_commands_as_space_does() {
    let commands = json!([{ "toolCallId": "k1", "title": "Dev", "command": "bun dev", "startedAtMs": 0, "state": "running" }]);
    let focus_and = |rt: &mut Runtime<S>, key: &str, press: rune::Key| {
        for _ in 0..40 {
            rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
            settle(rt);
            if find(rt, key).is_some_and(|e| e.focused) {
                rt.key(rune::KeyEvent { key: press.clone(), mods: rune::Mods::default() });
                settle(rt);
                return;
            }
        }
        panic!("Tab never reaches {key}: {:?}", rt.elements().into_iter().filter(|e| e.focusable).map(|e| e.key).collect::<Vec<_>>());
    };
    for press in [rune::Key::Enter, rune::Key::Text(" ".into())] {
        let s = S { acp: acp_with(vec![dispatch("a", 2.0, json!({}))], commands.clone(), true), ..S::default() };
        let mut rt = Runtime::new(s, view_fn, (816.0, 700.0), Env::new(true, 1.0));
        settle(&mut rt);
        focus_and(&mut rt, "agents-tray-c1-toggle", press.clone());
        assert!(rt.state.open, "{press:?} opens the tray");
        focus_and(&mut rt, "subagent-row-a", press.clone());
        assert_eq!(rt.state.opened, ["a"], "{press:?} opens the agent");
        focus_and(&mut rt, "agents-tray-command-k1", press.clone());
        assert_eq!(rt.state.revealed, ["k1"], "{press:?} shows the command");
    }
}
