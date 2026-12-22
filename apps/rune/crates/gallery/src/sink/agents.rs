//! The agents tray with nested subagents, on the desktop above the composer and in the phone's
//! sheet: a run another subagent started sits under it with a guide line, down to the host's limit
//! of four levels, and each parent counts the runs it started.

use std::rc::Rc;

use model::acp;
use rune::{El, Tx, col, row};
use serde_json::{Value, json};
use ui::agent_icon::{AgentIconInput, fallback_view_or_bot};
use ui::chat::agents_tray::tray;
use ui::chat::{Lenses, Reader, agents_tray_sheet as sheet, agents_tray_view as view};

use super::cell;
use crate::{Ctx, State};

const CHAT: &str = "chat";
const NOW: f64 = 1_800_000_000_000.0;

/// The demo's chat and what its tray has open.
pub struct Demo {
    acp: acp::State,
    reader: Reader,
    open: bool,
}

struct NoIds;

impl model::Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::new()
    }
}

/// A run as the host's card leaves it in the chat: `parent` is the run that started it.
fn run(id: &str, title: &str, parent: Option<&str>, agent: &str, secs: f64, state: Value) -> Value {
    let dispatch = |id: &str| format!("termul-subagent:{id}");
    let mut record = json!({
        "id": id, "title": title, "background": true, "source": "orchestrated", "activity": "running",
        "agent": { "agentId": agent, "name": agent }, "startedAt": NOW - secs * 1000.0, "endedAt": NOW,
        "caps": { "stop": "session-cancel", "transcript": "live", "liveProgress": true, "usage": true },
    });
    for (k, v) in state.as_object().into_iter().flatten() {
        record[k] = v.clone();
    }
    json!({ "toolCallId": dispatch(id), "title": title, "status": "in_progress", "seq": 2, "timestamp": 2, "subagent": record, "parentToolCallId": parent.map(dispatch) })
}

impl Default for Demo {
    fn default() -> Demo {
        let used = |tools: u32, tokens: u32| json!({ "toolUses": tools, "totalTokens": tokens });
        let done = |tools: u32, tokens: u32| json!({ "activity": "idle", "end": { "reason": "completed" }, "usage": used(tools, tokens) });
        let runs = [
            run("audit", "Audit composer tests", None, "claude-acp", 161.0, json!({ "usage": used(14, 48_200) })),
            run("review", "Review composer copy", None, "gemini", 183.0, json!({ "activity": "requires_action" })),
            run("flaky", "Find flaky composer tests", Some("audit"), "codex-acp", 115.0, json!({ "usage": used(9, 21_700) })),
            run("parity", "Check parity snapshots", Some("audit"), "claude-acp", 80.0, done(6, 14_900)),
            run("diff", "Diff Linux snapshots", Some("parity"), "gemini", 48.0, json!({ "usage": used(4, 8_100) })),
            run("fonts", "Compare font hinting", Some("diff"), "claude-acp", 12.0, json!({ "usage": used(1, 900) })),
        ];
        let mut acp = acp::State::default();
        let session = json!({ "id": CHAT, "agentId": "claude-acp", "cwd": "/w", "status": "active", "activeTurn": true });
        acp.sessions.extend(serde_json::from_value(session).ok().map(|s| (CHAT.to_owned(), s)));
        acp.tool_calls.insert(CHAT.to_owned(), runs.into_iter().filter_map(|r| serde_json::from_value(r).ok()).collect());
        Demo { acp, reader: Reader::default(), open: true }
    }
}

fn lenses() -> Lenses<State> {
    Lenses {
        acp: |s: &State| &s.agents.acp,
        reader: |s: &State| &s.agents.reader,
        reader_mut: |s: &mut State| &mut s.agents.reader,
        step: |s: &mut State, e| {
            acp::step(&mut s.agents.acp, e, &mut acp::Env { now: NOW, ids: &mut NoIds, server_history: true });
        },
        stop_subagent: |s: &mut State, _, id| s.agents.reader.set_stopping(&id, true),
        open_file: |_, _, _, _| {},
        agent_glyph: |_, t, agent_id, _, name, size| fallback_view_or_bot(t, AgentIconInput { agent_id: Some(agent_id), name, ..AgentIconInput::default() }, size),
        session_glyph: |_, t, _, size| ui::agent_icon::bot(t, size),
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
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

pub fn section(c: &Ctx) -> El {
    let (t, demo) = (c.t, &c.s.agents);
    let tray = tray(&demo.acp, CHAT);
    let spec = view::Spec {
        key: "sink-agents".into(),
        session: CHAT,
        tray: &tray,
        open: demo.open,
        phone: false,
        selected: demo.reader.subagent_panel(CHAT),
        now_ms: NOW,
        still: c.still,
        narrow: false,
    };
    let actions = view::Actions {
        toggle: Rc::new(|s: &mut State, _: &mut Tx, open| s.agents.open = open),
        command: Rc::new(|_: &mut State, _: &mut Tx, _| {}),
        open: Rc::new(|_: &mut State, _: &mut Tx, _: &str| {}),
    };
    // The tray grows up out of its slot, so the cell leaves the open rows their room.
    let desktop = col().w(720.0).max_w_full().h(420.0).justify_end().children(view::tray(t, c.s, spec, lenses(), &actions));
    let spec = sheet::Spec { session: CHAT, tray: &tray, now_ms: NOW, still: c.still };
    let actions = sheet::Actions { row: Rc::new(|_: &mut State, _: &mut Tx| {}), command: Rc::new(|_: &mut State, _: &mut Tx, _| {}), ask: Rc::new(|_: &mut State, _| {}) };
    let phone = col().w(390.0).padding(16.0).radius(14.0).fill(t.colors.popover).child(sheet::body(t, c.s, &spec, lenses(), &actions));
    row().w_full().flex_wrap().gap(32.0).items_start().child(cell(t, "desktop tray", desktop)).child(cell(t, "phone sheet, 390 wide", phone))
}
