//! Folding rail sections (`rail-section-header.test.tsx`, `QuickChatsGroup.test.tsx` and
//! `ProjectSidebar.test.tsx` cover React).

use client::ws::Output;
use model::sidebar_layout::Op;
use model::sidebar_layout::ops::FoldTarget;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;
use crate::tests::{chats_state, chats_state_with, present, runtime_with, shared_layout_state, tap};

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.5);
    rt.frame(1.0);
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn focus(rt: &mut Runtime<State>, key: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.focus_when_shown(&key, false));
    rt.frame(0.016);
    rt.frame(0.032);
}

fn activity(s: &mut State, sessions: Value) {
    s.apply(Output::WatchState { watch: WsWatchName::ChatActivity, scope: String::new(), state: json!({ "sessions": sessions }) });
}

fn record(busy: bool, needs_you: bool, project: Option<&str>) -> Value {
    json!({ "busy": busy, "needsYou": needs_you, "unread": false, "turnEnd": null, "projectId": project })
}

fn quick_chat(id: &str) -> Value {
    json!({ "sessionId": id, "agentId": "a", "projectId": "__unassigned__", "kind": "quick", "title": format!("Quick {id}"), "lastActivityAt": 5.0 })
}

#[test]
fn the_projects_header_folds_its_rows_in_the_shared_layout() {
    let mut rt = runtime_with(shared_layout_state(2), (1280.0, 800.0));
    let toggle = element(&rt, "rail-section-toggle-projects");
    assert_eq!(toggle.label.as_deref(), Some("Projects"));
    assert_eq!(toggle.expanded, Some(true));
    assert!(present(&rt, "project-item-p-a"));
    assert!(!present(&rt, "rail-section-count-projects"));

    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(false));
    assert!(!present(&rt, "project-item-p-a"));
    assert!(!present(&rt, "rail-chat-chat-0"));
    assert_eq!(element(&rt, "rail-section-count-projects").text.as_deref(), Some("3"));
    let shown = rt.state.session.sidebar.shown().expect("layout");
    assert_eq!(shown.sections.get("projects").and_then(|e| e.collapsed), Some(true));
    // The `+` and the other headers are not part of the toggle.
    assert!(present(&rt, "rail-add-project"));
    assert!(present(&rt, "rail-section-toggle-quick-chats"));

    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert!(present(&rt, "project-item-p-a"));
    assert!(!present(&rt, "rail-section-count-projects"));
}

#[test]
fn a_fold_before_the_layout_is_read_stays_on_this_device() {
    let mut rt = runtime_with(chats_state(1), (1280.0, 800.0));
    assert!(rt.state.session.sidebar.shown().is_none());
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert!(!present(&rt, "project-item-p-a"));
    assert!(rt.state.rail.folded_sections.contains("projects"));
}

#[test]
fn a_folded_projects_header_keeps_the_agents_waiting_on_the_user() {
    let mut s = shared_layout_state(2);
    activity(&mut s, json!({ "chat-1": record(false, true, Some("p-a")), "chat-0": record(true, false, Some("p-a")) }));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    // Open: the project row shows its own marks, the header none.
    assert!(!present(&rt, "rail-section-needs-you-projects"));

    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert!(!present(&rt, "project-item-p-a"));
    assert_eq!(element(&rt, "rail-section-needs-you-projects").label.as_deref(), Some("1 needs you"));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some("Section activity")));
    // The pill opens the waiting chat's project; it does not unfold the section.
    tap(&mut rt, "rail-section-needs-you-projects");
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-a"));
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(false));
}

#[test]
fn the_filter_holds_every_section_open_and_saves_no_fold() {
    let mut rt = runtime_with(shared_layout_state(1), (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert!(!present(&rt, "project-item-p-a"));

    rt.update(|s, _| s.rail.filter = Some(rune::TextEdit::new("")));
    settle(&mut rt);
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(true));
    assert!(present(&rt, "project-item-p-a"));
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert!(rt.state.rail_section_folded("projects"), "the press saved nothing");

    rt.update(|s, _| s.rail.filter = None);
    settle(&mut rt);
    assert!(!present(&rt, "project-item-p-a"));
}

#[test]
fn quick_chats_fold_with_left_and_right_and_keep_their_needs_you() {
    let mut s = chats_state_with(1, vec![quick_chat("q1"), quick_chat("q2")]);
    activity(&mut s, json!({ "q2": record(false, true, None) }));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "rail-chat-q1"));

    focus(&mut rt, "rail-section-toggle-quick-chats");
    press(&mut rt, Key::Left);
    assert!(!present(&rt, "rail-chat-q1"));
    assert_eq!(element(&rt, "rail-section-count-quick-chats").text.as_deref(), Some("2"));
    assert_eq!(element(&rt, "rail-section-needs-you-quick-chats").label.as_deref(), Some("1 needs you"));
    // Left again keeps it folded; Right unfolds it.
    press(&mut rt, Key::Left);
    assert!(!present(&rt, "rail-chat-q1"));
    press(&mut rt, Key::Right);
    assert!(present(&rt, "rail-chat-q1"));
    assert!(!present(&rt, "rail-section-needs-you-quick-chats"));
}

#[test]
fn collapse_all_folds_every_open_section_then_opens_the_ones_it_folded() {
    let mut rt = runtime_with(shared_layout_state(2), (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-quick-chats");
    settle(&mut rt);
    let at = element(&rt, "rail-collapse-sections");
    assert_eq!(at.label.as_deref(), Some("Collapse all sections"));

    tap(&mut rt, "rail-collapse-sections");
    settle(&mut rt);
    assert!(!present(&rt, "project-item-p-a"));
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(false));
    let shown = rt.state.session.sidebar.shown().expect("layout");
    assert_eq!(shown.sections.get("projects").and_then(|e| e.collapsed), Some(true), "on every device");
    let again = element(&rt, "rail-collapse-sections");
    assert_eq!(again.label.as_deref(), Some("Show sections again"));
    assert_eq!(again.rect, at.rect, "the button stays put");
    assert_eq!(again.fill, rt.state.tokens().colors.rail_keycap_fill, "a keycap, not the hover wash");

    tap(&mut rt, "rail-collapse-sections");
    settle(&mut rt);
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(true));
    assert_eq!(element(&rt, "rail-section-toggle-quick-chats").expanded, Some(false), "folded by hand before");
}

#[test]
fn show_sections_again_opens_every_section_after_a_header_press() {
    let mut rt = runtime_with(shared_layout_state(1), (1280.0, 800.0));
    for key in ["rail-section-toggle-quick-chats", "rail-collapse-sections", "rail-section-toggle-projects", "rail-section-toggle-projects", "rail-collapse-sections"] {
        tap(&mut rt, key);
        settle(&mut rt);
    }
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(true));
    assert_eq!(element(&rt, "rail-section-toggle-quick-chats").expanded, Some(true));
}

/// A fold whose save failed, or another device, opens a section with no press on its header.
#[test]
fn collapsing_again_keeps_the_sections_the_first_press_folded() {
    let mut rt = runtime_with(shared_layout_state(1), (1280.0, 800.0));
    tap(&mut rt, "rail-collapse-sections");
    settle(&mut rt);
    rt.update(|s, _| {
        s.sidebar_apply(Op::SetCollapsed { target: FoldTarget::Section, id: "projects".into(), collapsed: false });
    });
    settle(&mut rt);
    for _ in 0..2 {
        tap(&mut rt, "rail-collapse-sections");
        settle(&mut rt);
    }
    assert_eq!(element(&rt, "rail-section-toggle-projects").expanded, Some(true));
    assert_eq!(element(&rt, "rail-section-toggle-quick-chats").expanded, Some(true));
}

#[test]
fn collapse_all_leaves_the_projects_chat_folds_alone() {
    let mut rt = runtime_with(shared_layout_state(2), (1280.0, 800.0));
    for _ in 0..2 {
        tap(&mut rt, "rail-collapse-sections");
        settle(&mut rt);
        assert!(rt.state.project_chats_expanded("p-a"));
    }
    assert!(present(&rt, "rail-chat-chat-0"));
}

#[test]
fn collapse_all_waits_for_the_filter_and_is_not_on_the_collapsed_rail() {
    let mut rt = runtime_with(shared_layout_state(1), (1280.0, 800.0));
    rt.update(|s, _| s.rail.filter = Some(rune::TextEdit::new("")));
    settle(&mut rt);
    assert!(element(&rt, "rail-collapse-sections").disabled);
    rt.update(|s, _| s.toggle_all_rail_sections());
    assert!(!rt.state.rail_section_folded("projects"));

    rt.state.rail.filter = None;
    rt.state.layout.record.rail_expanded = false;
    rt.invalidate();
    settle(&mut rt);
    assert!(!present(&rt, "rail-collapse-sections"));
}

/// The section headers' chevrons show at rest, and Collapse all keeps to the `+` column at the
/// default width and inside the rail at its 180 px minimum.
#[test]
fn the_fold_controls_show_at_rest_and_fit_the_narrowest_rail() {
    let centre = |e: &rune::ElementInfo| e.rect[0] + e.rect[2] / 2.0;
    let mut rt = runtime_with(shared_layout_state(1), (1280.0, 800.0));
    settle(&mut rt);
    let chevron = element(&rt, "rail-section-toggle-projects-chevron");
    assert!((chevron.opacity - 1.0).abs() < 0.01, "{}", chevron.opacity);
    assert!((centre(&element(&rt, "rail-collapse-sections")) - centre(&element(&rt, "rail-add-project"))).abs() < 1.0);

    let mut s = shared_layout_state(1);
    s.layout.record.rail_width = 180.0;
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    let (shortcuts, all) = (element(&rt, "rail-shortcuts").rect, element(&rt, "rail-collapse-sections").rect);
    assert!(shortcuts[0] + shortcuts[2] <= all[0] && all[0] + all[2] <= 180.0, "{shortcuts:?} {all:?}");
    assert_eq!(all[2], 28.0);
}

#[test]
fn the_collapsed_rail_shows_every_section() {
    let mut rt = runtime_with(chats_state(1), (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    assert!(!present(&rt, "project-item-p-a"));
    rt.state.layout.record.rail_expanded = false;
    rt.invalidate();
    settle(&mut rt);
    assert!(present(&rt, "project-item-p-a"));
    assert!(!present(&rt, "rail-section-toggle-projects"));
}

#[test]
fn a_folded_section_drops_its_rows_from_up_and_down() {
    let mut rt = runtime_with(shared_layout_state(1), (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    let rows = &rt.state.rail.rows;
    assert!(rows.keys().iter().all(|k| !k.starts_with("project-item-") && !k.starts_with("rail-chat-")), "{:?}", rows.keys());
}

/// The app's real poll, as a frame runs it after input (the test runtime has none of its own).
fn poll(rt: &mut Runtime<State>) {
    let now = rt.state.now + 0.1;
    rt.update_if(|s, tx| {
        crate::poll(s, now, tx);
        true
    });
    rt.frame(now);
}

/// Every call about `project` sent from `from` on (its workspace record and terminals),
/// answered empty, then the app's poll.
fn answer_project_reads(rt: &mut Runtime<State>, from: usize, project: &str) {
    let calls: Vec<u64> = rt.state.session.sync.sent[from..]
        .iter()
        .filter_map(|c| match c {
            client::ws::Command::Call { call, payload, .. } if payload.to_string().contains(project) => Some(*call),
            _ => None,
        })
        .collect();
    for call in calls {
        rt.update(move |s, _| s.apply(crate::tests::read_reply(call, Value::Null)));
    }
    poll(rt);
    settle(rt);
}

fn chat_tab_open(s: &State, id: &str) -> bool {
    model::workspace::leaves(s.session.workspace.root())
        .iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .any(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id, .. } if session_id == id))
}

/// QA 2026-12-20: a press on a folded header's pill for a chat in another project opened only
/// that project; a second press opened the chat. One press opens it.
#[test]
fn a_folded_headers_pill_opens_another_projects_waiting_chat_in_one_press() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    let chats = json!([
        { "sessionId": "chat-a", "projectId": "p-a", "title": "Alpha", "lastActivityAt": 2.0 },
        { "sessionId": "chat-b", "projectId": "p-b", "title": "Beta waits", "lastActivityAt": 1.0 }
    ]);
    s.apply(Output::Reply { call: 6, result: Ok(Some(chats)) });
    activity(&mut s, json!({ "chat-b": record(true, true, Some("p-b")) }));
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);

    let from = rt.state.session.sync.sent.len();
    tap(&mut rt, "rail-section-needs-you-projects");
    poll(&mut rt);
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-b"));
    let next = rt.state.session.sync.sent.len();
    answer_project_reads(&mut rt, from, "p-b");
    // A read the first answers started (the record, then its terminals).
    answer_project_reads(&mut rt, next, "p-b");
    assert_eq!(rt.state.session.workspace.project(), Some("p-b"));
    assert!(chat_tab_open(&rt.state, "chat-b"), "the waiting chat opened with its project");
}

/// A needs-you quick chat is mid-turn too: the folded header shows the spinner with its pill,
/// as React's does.
#[test]
fn a_folded_quick_chats_header_spins_for_a_chat_waiting_mid_turn() {
    let mut s = chats_state_with(1, vec![quick_chat("q1")]);
    activity(&mut s, json!({ "q1": record(true, true, None) }));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-quick-chats");
    settle(&mut rt);
    assert!(present(&rt, "rail-section-needs-you-quick-chats"));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some("Section activity")), "the spinner shows");
}

/// The folded Projects header at a rail width (`rail-section-header.test.tsx` lays React's out
/// by hand): the toggle, the count, the spinner, the pill and the first header button (the
/// filter).
struct Folded {
    toggle: rune::ElementInfo,
    count: rune::ElementInfo,
    spinner: rune::ElementInfo,
    pill: rune::ElementInfo,
    first_button: rune::ElementInfo,
}

fn folded_header_at(width: f64) -> Folded {
    let mut s = shared_layout_state(2);
    activity(&mut s, json!({ "chat-1": record(false, true, Some("p-a")), "chat-0": record(true, false, Some("p-a")) }));
    s.layout.record.rail_width = width;
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "rail-section-toggle-projects");
    settle(&mut rt);
    let spinner = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some("Section activity"))
        .expect("the spinner");
    Folded {
        toggle: element(&rt, "rail-section-toggle-projects"),
        count: element(&rt, "rail-section-count-projects"),
        spinner,
        pill: element(&rt, "rail-section-needs-you-projects"),
        first_button: element(&rt, crate::rail_filter::FILTER_TOGGLE),
    }
}

/// QA 2026-12-20 (React): folded with count, spinner and pill, the title truncated; then at the
/// 180 px minimum the pill dropped out, hiding an agent waiting on the user. The pill never gives
/// way: the count goes first, then the spinner, each whole, and only then is the title cut.
#[test]
fn a_folded_headers_pill_stays_and_the_count_spinner_then_title_give_way() {
    let wide = folded_header_at(248.0);
    let line = |e: &rune::ElementInfo| e.rect[1] + e.rect[3] / 2.0;
    let mid = line(&wide.toggle);
    // A mark that does not fit wraps below the clipped line instead of showing cut.
    let shown = |e: &rune::ElementInfo| (line(e) - mid).abs() < 4.0;
    // The default rail shows them all, clear of the header's buttons.
    for e in [&wide.count, &wide.spinner, &wide.pill] {
        assert!(shown(e), "{:?} {:?} toggle {:?}", e.key, e.rect, wide.toggle.rect);
    }
    assert!(wide.pill.rect[0] + wide.pill.rect[2] <= wide.first_button.rect[0], "pill {:?} button {:?}", wide.pill.rect, wide.first_button.rect);

    let mut saw = [false; 4];
    for width in (180..=248).rev().step_by(2) {
        let f = folded_header_at(f64::from(width));
        let at = format!("at {width}: toggle {:?} count {:?} spinner {:?} pill {:?}", f.toggle.rect, f.count.rect, f.spinner.rect, f.pill.rect);
        // The pill always shows whole, clear of the header's buttons.
        assert!(shown(&f.pill), "the pill shows {at}");
        assert!((f.pill.rect[2] - wide.pill.rect[2]).abs() < 0.01, "the pill is whole {at}");
        assert!(f.pill.rect[0] + f.pill.rect[2] <= f.first_button.rect[0], "the pill clears the buttons {at}");
        assert!(f.toggle.rect[0] + f.toggle.rect[2] <= f.first_button.rect[0], "the title clears the buttons {at}");
        let cut = f.toggle.rect[2] < wide.toggle.rect[2] - 0.01;
        // The order they give way in: the count, then the spinner, then the title.
        if shown(&f.count) {
            assert!(shown(&f.spinner) && !cut, "the count goes first {at}");
        }
        if shown(&f.spinner) {
            assert!(!cut, "the spinner goes before the title is cut {at}");
        }
        saw[usize::from(shown(&f.count)) + usize::from(shown(&f.spinner)) + usize::from(!cut)] = true;
        if width == 180 {
            assert!(cut && f.toggle.rect[2] > 0.0, "the 180 px rail cuts the title {at}");
        }
    }
    // Every step showed up: all, no count, no spinner, and a cut title.
    assert_eq!(saw, [true; 4], "states seen (shown marks + whole title)");
}

/// A quick chat shows over the panes, which keep their own chat open under it: the rail marks
/// the one on screen, on the keycap a project's chat gets, and only that one.
#[test]
fn the_open_quick_chat_is_marked_as_a_projects_open_chat_is() {
    let mut s = crate::tests::showing_alpha();
    let project = json!({ "sessionId": "chat-0", "agentId": "a", "projectId": "p-a", "title": "Greeting", "lastActivityAt": 5.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([project, quick_chat("q1"), quick_chat("q2")]))) });
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.install_new_chat("chat-0", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-0".into(), None));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    let c = &rt.state.tokens().colors;
    settle(&mut rt);
    let fill = |rt: &Runtime<State>, id: &str| element(rt, &format!("rail-chat-{id}")).fill;
    let marked = fill(&rt, "chat-0");
    assert_eq!(marked, c.rail_keycap_fill);

    for id in ["q1", "q2"] {
        rt.update_if(|s, _| {
            s.open_chat(id);
            true
        });
        settle(&mut rt);
        for row in ["chat-0", "q1", "q2"] {
            assert_eq!(fill(&rt, row) == marked, row == id, "{row} while {id} is open");
        }
    }
    // Its launcher shows no chat.
    rt.update_if(|s, _| {
        s.open_new_quick_chat("test");
        true
    });
    settle(&mut rt);
    assert!(["chat-0", "q1", "q2"].iter().all(|row| fill(&rt, row) != marked));

    // A row with its actions out and no pointer on it is washed whole, not only under them.
    focus(&mut rt, "rail-chat-q1");
    settle(&mut rt);
    assert_eq!(fill(&rt, "q1"), c.row_hover);

    rt.update_if(|s, _| {
        s.open_chat("chat-0");
        true
    });
    settle(&mut rt);
    assert_eq!(fill(&rt, "chat-0"), marked, "back in the pane");
}

/// The rail's names rest in a quiet ink; only what is on screen is in the full one.
#[test]
fn only_the_open_chat_and_its_project_are_in_the_full_ink() {
    let mut s = crate::tests::showing_alpha();
    let chat = |id: &str| json!({ "sessionId": id, "agentId": "a", "projectId": "p-a", "title": format!("Title {id}"), "lastActivityAt": 5.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([chat("chat-0"), chat("chat-1"), quick_chat("q1")]))) });
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.install_new_chat("chat-0", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-0".into(), None));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    settle(&mut rt);
    let t = rt.state.tokens();
    let (full, rest) = (ui::shell::row_ink(t, true), ui::shell::row_ink(t, false));
    assert_eq!(full, rune::Color::WHITE, "pure white on a dark theme");
    let light = theme::tokens("termul", false);
    assert_eq!(ui::shell::row_ink(light, true), light.colors.foreground, "and never on a light one");
    let ink = |rt: &Runtime<State>, row: &str, words: &str| {
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.path.contains(row) && e.text.as_deref() == Some(words));
        found.unwrap_or_else(|| panic!("no {words} in {row}")).text_color.expect("a colour")
    };
    assert_eq!(ink(&rt, "rail-new-chat", "New chat"), t.colors.muted_foreground);
    assert_eq!(ink(&rt, "project-item-p-a", "alpha"), full);
    assert_eq!(ink(&rt, "project-item-p-b", "beta"), rest);
    assert_eq!(ink(&rt, "rail-chat-chat-0", "Title chat-0"), full);
    assert_eq!(ink(&rt, "rail-chat-chat-1", "Title chat-1"), rest);
    assert_eq!(ink(&rt, "rail-chat-q1", "Quick q1"), rest);

    rt.update_if(|s, _| {
        s.open_chat("q1");
        true
    });
    settle(&mut rt);
    assert_eq!(ink(&rt, "rail-chat-q1", "Quick q1"), full);
    assert_eq!(ink(&rt, "rail-chat-chat-0", "Title chat-0"), rest);
    assert_eq!(ink(&rt, "project-item-p-a", "alpha"), rest, "the quick chat covers the project");

    rt.update_if(|s, _| {
        s.open_chat("chat-0");
        true
    });
    settle(&mut rt);
    assert_eq!(ink(&rt, "rail-chat-chat-0", "Title chat-0"), full);
    rt.update_if(|s, _| {
        s.route = crate::Route::Snapshots;
        true
    });
    settle(&mut rt);
    assert_eq!(ink(&rt, "rail-chat-chat-0", "Title chat-0"), rest, "Snapshots shows no chat");
    assert_eq!(ink(&rt, "project-item-p-a", "alpha"), rest);
}

/// A project's chats sit a little in from its name, behind a line down from its icon; a quick chat
/// has no project and stays on the icon column.
#[test]
fn a_projects_chats_are_indented_behind_a_line_from_its_icon() {
    let mut rt = runtime_with(shared_layout_state(2), (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.session.chats.list_mut().push(serde_json::from_value(quick_chat("q1")).expect("a chat"));
        true
    });
    settle(&mut rt);
    let (project, first, last) = (element(&rt, "project-item-p-a").rect, element(&rt, "rail-chat-chat-0").rect, element(&rt, "rail-chat-chat-1").rect);
    let line = element(&rt, "rail-chats-guide-p-a").rect;
    assert_eq!(line[0] + line[2] / 2.0, project[0] + 20.0, "from the middle of the icon");
    assert_eq!(line[2], 1.0);
    assert!(line[1] >= first[1] && line[1] + line[3] <= last[1] + last[3], "beside its chats alone: {line:?}");
    assert!(first[0] > line[0] + line[2], "the row's fill never covers the line");
    assert_eq!(first[0] + first[2], project[0] + project[2], "and ends where the project's row does");
    assert_eq!(element(&rt, "rail-chat-q1").rect[0], project[0], "a quick chat is not indented");

    rt.update_if(|s, _| {
        s.toggle_project_chats("p-a");
        true
    });
    settle(&mut rt);
    settle(&mut rt);
    assert!(!present(&rt, "rail-chats-guide-p-a"), "folded, the line goes with the chats");
}
