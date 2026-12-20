use client::ws::Output;
use rune::Runtime;
use serde_json::json;

use super::{hidden_count, row_shown};
use crate::State;
use crate::tests::{
    chats_state, chats_state_with, confirm_layout_write as confirm, connected, layout_write, present, projects_frame, read_reply,
    runtime_with, shared_layout_runtime, tap, with_shared_layout,
};

/// The seeded state with `n` chats in alpha, `chat-0` the newest.
fn with_chats(n: usize) -> Runtime<State> {
    runtime_with(chats_state(n), (1280.0, 800.0))
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?.label
}

fn listed(rt: &Runtime<State>) -> usize {
    (0..20).filter(|i| present(rt, &format!("rail-chat-chat-{i}"))).count()
}

#[test]
fn a_long_list_shows_five_chats_then_opens_to_all_and_back() {
    let mut rt = with_chats(8);
    assert_eq!(listed(&rt), 5);
    assert_eq!(label(&rt, "rail-show-more-p-a").as_deref(), Some("Show 3 more"));
    tap(&mut rt, "rail-show-more-p-a");
    assert_eq!(listed(&rt), 8);
    assert_eq!(label(&rt, "rail-show-more-p-a").as_deref(), Some("Show less"));
    tap(&mut rt, "rail-show-more-p-a");
    assert_eq!(listed(&rt), 5);
}

#[test]
fn a_short_list_has_no_show_more_row() {
    let rt = with_chats(5);
    assert_eq!(listed(&rt), 5);
    assert!(!present(&rt, "rail-show-more-p-a"));
}

#[test]
fn the_chevron_folds_a_projects_chats_and_the_layout_keeps_it() {
    let mut rt = with_chats(3);
    tap(&mut rt, "project-chats-toggle-p-a");
    assert_eq!(listed(&rt), 0);
    assert_eq!(rt.state.layout.record.chats_hidden_by_project.get("p-a"), Some(&true));
    tap(&mut rt, "project-chats-toggle-p-a");
    assert_eq!(listed(&rt), 3);
    assert!(!rt.state.layout.record.chats_hidden_by_project.contains_key("p-a"));
}

#[test]
fn a_project_without_chats_has_no_chevron() {
    let rt = with_chats(2);
    assert!(present(&rt, "project-chats-toggle-p-a"));
    assert!(!present(&rt, "project-chats-toggle-p-b"));
}

/// A rail whose only chats are `n` quick chats, `q0` the newest.
fn with_quick_chats(n: usize) -> Runtime<State> {
    let chats = (0..n)
        .map(|i| {
            json!({
                "sessionId": format!("q{i}"),
                "projectId": "__unassigned__",
                "kind": "quick",
                "title": format!("Quick {i}"),
                "createdAt": 1000.0 - i as f64,
                "lastActivityAt": 1000.0 - i as f64,
            })
        })
        .collect();
    runtime_with(chats_state_with(0, chats), (1280.0, 800.0))
}

fn quick_listed(rt: &Runtime<State>) -> usize {
    (0..20).filter(|i| present(rt, &format!("rail-chat-q{i}"))).count()
}

/// The newest write of this device's shell layout: the stored envelope.
fn shell_layout_write(s: &State) -> Option<serde_json::Value> {
    use client::ws::Command;
    use troupe_protocol::ws::WsRequestType;
    let key = s.device_key(model::shell_layout::KEY);
    s.session.sync.sent.iter().rev().find_map(|command| match command {
        Command::Call { kind: WsRequestType::StoreWrite, payload, .. }
            if payload["key"].as_str() == Some(key.as_str()) =>
        {
            Some(payload["value"].clone())
        }
        _ => None,
    })
}

#[test]
fn the_quick_chats_chevron_folds_the_section_and_this_device_keeps_it() {
    let mut rt = with_quick_chats(2);
    assert_eq!(quick_listed(&rt), 2);
    assert_eq!(label(&rt, "quick-chats-toggle").as_deref(), Some("Hide Quick chats"));
    tap(&mut rt, "quick-chats-toggle");

    assert_eq!(quick_listed(&rt), 0);
    assert!(rt.state.layout.record.quick_chats_collapsed);
    let written = shell_layout_write(&rt.state).expect("the fold is written to this device's shell layout");
    assert_eq!(written["data"]["quickChatsCollapsed"], json!(true));
    assert_eq!(label(&rt, "quick-chats-toggle").as_deref(), Some("Show Quick chats"));
    assert!(present(&rt, "quick-chats-count"));

    tap(&mut rt, "quick-chats-toggle");
    assert_eq!(quick_listed(&rt), 2);
    assert!(!rt.state.layout.record.quick_chats_collapsed);
    let written = shell_layout_write(&rt.state).expect("the unfold is written to this device's shell layout");
    assert_eq!(written["data"]["quickChatsCollapsed"], json!(false));
    assert!(!present(&rt, "quick-chats-count"));
}

#[test]
fn quick_chats_open_folded_when_this_device_already_folded_them() {
    let mut state = chats_state_with(
        0,
        vec![json!({
            "sessionId": "q0",
            "projectId": "__unassigned__",
            "kind": "quick",
            "title": "Quick 0",
            "lastActivityAt": 1000.0,
        })],
    );
    state.layout.record.quick_chats_collapsed = true;
    let rt = runtime_with(state, (1280.0, 800.0));
    assert_eq!(quick_listed(&rt), 0);
    assert_eq!(label(&rt, "quick-chats-toggle").as_deref(), Some("Show Quick chats"));
    assert!(present(&rt, "quick-chats-count"));
}

#[test]
fn an_empty_quick_chats_section_has_no_chevron_but_keeps_its_plus() {
    let rt = with_quick_chats(0);
    assert!(present(&rt, "rail-new-quick-chat"));
    assert!(!present(&rt, "quick-chats-toggle"));
}

#[test]
fn folding_quick_chats_uses_the_project_chat_fold_motion() {
    let exiting = |rt: &Runtime<State>| {
        rt.elements().iter().any(|e| e.key.as_deref() == Some("quick-chats-collapse") && e.exiting)
    };
    let mut rt = with_quick_chats(2);
    tap(&mut rt, "quick-chats-toggle");
    assert!(exiting(&rt), "the quick chats fade out over the close");

    let mut still = with_quick_chats(2);
    still.set_system_reduced_motion(true);
    still.frame(0.05);
    tap(&mut still, "quick-chats-toggle");
    assert!(!present(&still, "quick-chats-collapse"));
    assert!(!exiting(&still), "nothing moves with reduced motion");
}

#[test]
fn the_open_chat_past_the_limit_stays_listed_and_leaves_the_count() {
    assert!(row_shown(7, Some(7), false));
    assert!(!row_shown(6, Some(7), false));
    assert_eq!(hidden_count(8, Some(7)), 2);
    assert_eq!(hidden_count(8, Some(2)), 3);
    assert_eq!(hidden_count(4, None), 0);
}

#[test]
fn the_fold_opens_over_200_ms_closes_over_150_ms_and_never_moves_with_reduced_motion() {
    assert_eq!(super::fold_motion(false), Some((0.2, 0.15)));
    assert_eq!(super::fold_motion(true), None);
}

#[test]
fn folding_animates_the_list_out_unless_motion_is_reduced() {
    let exiting = |rt: &Runtime<State>| {
        rt.elements().iter().any(|e| e.key.as_deref() == Some("rail-chats-collapse-p-a") && e.exiting)
    };
    let mut rt = with_chats(3);
    assert!(present(&rt, "rail-chats-collapse-p-a"));
    tap(&mut rt, "project-chats-toggle-p-a");
    assert!(exiting(&rt), "the list fades out over the close");
    let mut still = with_chats(3);
    still.set_system_reduced_motion(true);
    still.frame(0.05);
    tap(&mut still, "project-chats-toggle-p-a");
    assert!(!present(&still, "rail-chats-collapse-p-a"));
    assert!(!exiting(&still), "nothing moves with reduced motion");
}

fn menu_key(rt: &mut Runtime<State>, focus: &str, key: rune::KeyEvent) {
    let focus = focus.to_owned();
    rt.update_if(move |_s, tx| {
        tx.focus(focus.clone(), true);
        true
    });
    rt.frame(0.1);
    rt.key(key);
    rt.frame(0.2);
}

#[test]
fn shift_f10_on_a_chat_row_opens_its_menu() {
    let mut rt = with_chats(2);
    let shift = rune::Mods { shift: true, ..rune::Mods::default() };
    menu_key(&mut rt, "rail-chat-chat-1", rune::KeyEvent { key: rune::Key::Function(10), mods: shift });
    assert!(rt.state.overlays.is_open(crate::rail::CHAT_MENU));
    assert_eq!(rt.state.rail.chat.as_deref(), Some("chat-1"));
}

/// React names this control "Open automations" (`RailBody`); the row still reads Automations.
#[test]
fn the_automations_row_uses_the_react_accessible_name() {
    let rt = with_chats(1);
    assert_eq!(label(&rt, "rail-automations").as_deref(), Some("Open automations"));
}

#[test]
fn the_context_menu_key_on_a_project_row_opens_its_menu() {
    let mut rt = with_chats(2);
    menu_key(&mut rt, "project-item-p-b", rune::KeyEvent { key: rune::Key::ContextMenu, mods: rune::Mods::default() });
    assert!(rt.state.overlays.is_open(crate::rail::PROJECT_MENU));
    assert_eq!(rt.state.rail.project.as_deref(), Some("p-b"));
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not on screen")).0
}

fn collapse(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.layout.record.rail_expanded = false);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

/// `RailSectionDivider`: collapsed, the Projects header becomes a 20x1 line centred on the
/// icon column, and the project rows stay at the y the expanded rail gives them (227, as the
/// web client's collapsed rail measures).
#[test]
fn the_collapsed_rail_divides_the_nav_from_the_projects_and_keeps_their_rows_in_place() {
    let mut rt = with_chats(1);
    let expanded = rect(&rt, "project-item-p-a");
    collapse(&mut rt);
    let line = rect(&rt, "rail-section-divider-line");
    assert_eq!([line[0], line[2], line[3]], [18.0, 20.0, 1.0], "20x1, centred on x 28: {line:?}");
    let nav = rect(&rt, "rail-automations");
    let row = rect(&rt, "project-item-p-a");
    assert!(nav[1] + nav[3] < line[1] && line[1] + line[3] < row[1], "between the nav and the projects");
    assert_eq!(row[1], expanded[1], "the rows keep their y");
    assert_eq!(row[1], 227.0);
}

/// Paper 1BU1 (`ProjectIconItem`): the open project is plain on the collapsed rail; only its
/// accessible name says it is the active one.
#[test]
fn the_open_project_is_plain_on_the_collapsed_rail() {
    let mut rt = with_chats(1);
    collapse(&mut rt);
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Project: alpha")))
        .expect("alpha's row");
    assert_eq!(row.label.as_deref(), Some("Project: alpha (active)"));
    assert_eq!(row.fill, rune::Color::TRANSPARENT, "no keycap or wash on the open project");
}

/// The footer keeps one order across collapse: expanded, Settings leads the row; collapsed, it
/// leads the column, and the keyboard shortcuts button stays last.
#[test]
fn the_collapsed_footer_keeps_the_expanded_order() {
    let mut rt = with_chats(1);
    let order = ["rail-settings", "rail-report-bug", "rail-color-themes", "rail-shortcuts"];
    let xs: Vec<f32> = order.iter().map(|k| rect(&rt, k)[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "left to right: settings, bug, themes, shortcuts: {xs:?}");
    collapse(&mut rt);
    let ys: Vec<f32> = order.iter().map(|k| rect(&rt, k)[1]).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "top to bottom in the same order: {ys:?}");
}

fn chats_chevron(rt: &Runtime<State>) -> rune::Pose {
    rt.presented_pose("project-chats-chevron-p-a").expect("the chats chevron is drawn")
}

#[test]
fn an_open_projects_chevron_turns_its_glyph_not_a_layer_the_web_canvas_cannot_draw() {
    let mut rt = with_chats(3);
    // The chevron is mounted at rest; the row's hover group shows it.
    rt.frame(0.016);
    assert_eq!(listed(&rt), 3, "the project's chats are open");
    assert!(!chats_chevron(&rt).moving(), "its chevron rests pointing down");
    assert!(chats_chevron(&rt).rotation().abs() < 1e-6, "by turning its glyph, not a layer");
    crate::turn_motion_tests::assert_no_turned_layer(&rt);
    let (x, y) = rt.find("project-chats-toggle-p-a").expect("the toggle");
    // The pointer on the row lights its hover group, which shows the toggle.
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(chats_chevron(&rt).moving(), "folding turns the chevron back over time");
    crate::turn_motion_tests::assert_no_turned_layer(&rt);
    for _ in 0..30 {
        rt.frame(0.05);
    }
    assert!(!chats_chevron(&rt).moving(), "and it lands");
    assert_eq!(listed(&rt), 0);
}

/// Alpha's chats as the host lists them: (id, title, continues, last activity).
fn with_listed(rows: &[(&str, &str, Option<&str>, f64)]) -> Runtime<State> {
    with_rows(
        rows.iter()
            .map(|(id, title, from, at)| json!({ "sessionId": id, "projectId": "p-a", "title": title, "continuedFrom": from, "createdAt": at, "lastActivityAt": at }))
            .collect(),
    )
}

/// The host's chat list rows as given.
fn with_rows(chats: Vec<serde_json::Value>) -> Runtime<State> {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, serde_json::Value::Null));
    }
    s.apply(projects_frame());
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(chats))) });
    runtime_with(s, (1280.0, 800.0))
}

/// Project p-a's row for `session_id`, as the rail lists it.
fn project_row(rt: &Runtime<State>, session_id: &str) -> model::chats::Chat {
    let project = rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("project p-a");
    rt.state.rail_project_chats(project).into_iter().find(|c| c.session_id == session_id).expect("the row").into_owned()
}

#[test]
fn a_chat_continued_after_an_agent_switch_is_one_row() {
    let rt = with_listed(&[("chat-1", "after switch", Some("chat-0"), 20.0), ("chat-0", "switch test", None, 10.0), ("chat-2", "Other", None, 5.0)]);
    assert!(!present(&rt, "rail-chat-chat-0"), "the switched-from session folds into its continuer");
    assert!(present(&rt, "rail-chat-chat-1"));
    assert!(present(&rt, "rail-chat-chat-2"));
    assert_eq!(listed(&rt), 2);
}

#[test]
fn a_folded_row_takes_the_newest_real_title_of_its_chain() {
    let rt = with_listed(&[("chat-1", "Untitled Chat 2", Some("chat-0"), 20.0), ("chat-0", "switch test", None, 10.0)]);
    assert_eq!(listed(&rt), 1);
    assert!(label(&rt, "rail-chat-chat-1").is_some_and(|l| l.starts_with("switch test")), "{:?}", label(&rt, "rail-chat-chat-1"));
}

#[test]
fn a_live_switch_folds_before_the_host_list_has_the_edge() {
    let mut rt = with_listed(&[("chat-1", "after switch", None, 20.0), ("chat-0", "switch test", None, 10.0)]);
    assert_eq!(listed(&rt), 2);
    rt.update_if(|s, _| {
        let serde_json::Value::Object(row) = json!({ "id": "chat-1", "projectId": "p-a", "continuedFrom": "chat-0" }) else { unreachable!() };
        s.session.chat.acp.session_index.push(row);
        true
    });
    rt.frame(0.016);
    assert!(!present(&rt, "rail-chat-chat-0"));
    assert_eq!(listed(&rt), 1);
}

#[test]
fn a_folded_rows_chat_reference_names_the_rows_title() {
    let rt = with_listed(&[("chat-1", "Untitled Chat", Some("chat-0"), 20.0), ("chat-0", "switch test", None, 10.0)]);
    let reference = crate::rail_menus::chat_reference(&rt.state, &project_row(&rt, "chat-1"));
    assert!(reference.starts_with("Troupe chat: switch test\nChat ID: chat-1\n"), "{reference}");
}

#[test]
fn a_folded_rows_delete_confirm_names_the_rows_title() {
    let mut rt = with_listed(&[("chat-1", "Untitled Chat", Some("chat-0"), 20.0), ("chat-0", "switch test", None, 10.0)]);
    let (x, y) = rt.find("rail-chat-chat-1").expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.032);
    rt.frame(0.048);
    let delete = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .find(|e| e.label.as_deref() == Some("Delete chat") || e.text.as_deref() == Some("Delete chat"))
        .and_then(|e| e.key)
        .expect("Delete chat");
    tap(&mut rt, &delete);
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "Delete “switch test”? This action cannot be undone."), "{texts:?}");
}

#[test]
fn a_folded_row_of_chats_never_opened_here_stacks_each_members_agents() {
    let rt = with_rows(vec![
        json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "after", "continuedFrom": "chat-0", "agents": ["second"], "createdAt": 20.0, "lastActivityAt": 20.0 }),
        json!({ "sessionId": "chat-0", "projectId": "p-a", "title": "before", "agents": ["first"], "createdAt": 10.0, "lastActivityAt": 10.0 }),
    ]);
    let row = project_row(&rt, "chat-1");
    assert_eq!(rt.state.row_agents(&row), ["first", "second"]);
}

#[test]
fn a_folded_row_keeps_the_conversations_started_by() {
    let rt = with_rows(vec![
        json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "after", "continuedFrom": "chat-0", "createdAt": 20.0, "lastActivityAt": 20.0 }),
        json!({ "sessionId": "chat-0", "projectId": "p-a", "title": "before", "startedBy": "chat-p", "createdAt": 10.0, "lastActivityAt": 10.0 }),
        json!({ "sessionId": "chat-p", "projectId": "p-a", "title": "Parent", "createdAt": 5.0, "lastActivityAt": 5.0 }),
    ]);
    let row = project_row(&rt, "chat-1");
    assert_eq!(crate::rail_live_view::chat_facts(&rt.state, &row).started_by.as_deref(), Some("Started by Parent"));
}

/// The pointer over chat and project rows is drawn, not stored (`hover_group`), as React's
/// `group-hover` is CSS: a row shows its actions without the view being built again.
#[test]
fn hovering_rail_rows_shows_their_actions_without_a_commit() {
    let mut rt = with_chats(2);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.0);
    let opacity = |rt: &Runtime<State>, row: &str, key: &str| -> f32 {
        let elements = rt.elements();
        let row = elements.iter().find(|e| e.key.as_deref() == Some(row) && !e.exiting).expect("the row");
        elements.iter().find(|e| e.path.starts_with(&row.path) && e.key.as_deref() == Some(key) && !e.exiting).expect(key).opacity
    };
    assert_eq!(opacity(&rt, "rail-chat-chat-0", "rail-chat-trail"), 1.0, "at rest the row shows its age");
    let before = rune::commit_generation();
    let (x, y) = rt.find("rail-chat-chat-0").expect("the chat row");
    rt.pointer_move(x, y);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    assert_eq!(opacity(&rt, "rail-chat-chat-0", "rail-chat-trail"), 0.0, "hovered, the age gives way");
    let elements = rt.elements();
    let row = elements.iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-0") && !e.exiting).expect("the chat row");
    let more = elements.iter().find(|e| e.path.starts_with(&row.path) && e.key.as_deref() == Some("more") && !e.exiting).expect("More actions");
    let glyph = elements.iter().find(|e| e.path.starts_with(&more.path) && e.role == "icon" && !e.exiting).expect("the More glyph");
    assert_eq!(glyph.opacity, 1.0, "to the row's More actions");
    let (x, y) = rt.find("project-item-p-a").expect("the project row");
    rt.pointer_move(x, y);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    assert_eq!(opacity(&rt, "project-item-p-a", "project-more-p-a"), 1.0, "the hovered project shows its More actions");
    assert_eq!(rune::commit_generation(), before, "and moving over the rail built no view");
    assert_eq!(rt.state.rail.focused_chat, None);
}

/// Keyboard focus on a row reveals what the pointer reveals, as React's
/// `group-focus-within` does: the "More actions" button and the pop-out replace the trail.
#[test]
fn a_focused_chat_row_shows_its_more_actions() {
    let mut rt = with_chats(2);
    rt.update_if(|_s, tx| {
        tx.focus("rail-chat-chat-1", true);
        true
    });
    rt.frame(0.1);
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rt.state.rail.focused_chat.as_deref(), Some("chat-1"));
    let elements = rt.elements();
    let row = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("rail-chat-chat-1") && !e.exiting)
        .expect("the chat row");
    let more = elements
        .iter()
        .find(|e| e.path.starts_with(&row.path) && e.key.as_deref() == Some("more") && !e.exiting)
        .expect("the More actions button");
    let glyph_opacity = |more: &rune::ElementInfo| {
        elements.iter().find(|e| e.path.starts_with(&more.path) && e.role == "icon" && !e.exiting).expect("the More glyph").opacity
    };
    assert_eq!(glyph_opacity(more), 1.0, "the focused row shows its More actions button");
    assert!(more.focusable, "the More actions button is in the Tab order like React's button");
    let other = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("rail-chat-chat-0") && !e.exiting)
        .expect("the other chat row");
    let hidden = elements
        .iter()
        .find(|e| e.path.starts_with(&other.path) && e.key.as_deref() == Some("more") && !e.exiting)
        .expect("the other row's More actions button");
    assert_eq!(glyph_opacity(hidden), 0.0, "a row with neither hover nor focus hides its More actions");
}

/// The project row's chevron and "More actions"/settings show with keyboard focus too, and
/// the row keeps its "New chat" action.
#[test]
fn a_focused_project_row_shows_its_chats_toggle_and_actions() {
    let mut rt = with_chats(2);
    rt.update_if(|_s, tx| {
        tx.focus("project-item-p-a", true);
        true
    });
    rt.frame(0.1);
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rt.state.rail.focused_project.as_deref(), Some("p-a"));
    let elements = rt.elements();
    let toggle = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("project-chats-toggle-p-a") && !e.exiting)
        .expect("the chats toggle");
    assert_eq!(toggle.opacity, 1.0, "the focused row shows its chats toggle");
    let more = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("project-more-p-a") && !e.exiting)
        .expect("the project's More actions button");
    assert_eq!(more.opacity, 1.0, "the focused row shows its More actions button");
    let plus = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("rail-new-chat-in-p-a") && !e.exiting)
        .expect("the project's New chat action");
    assert_eq!(plus.opacity, 1.0, "and its New chat action");
}

/// Shift+Tab from a chat row lands on the row above's "More actions" and stays there: the
/// focus reveals the row's actions without moving the button, so focus is not handed back to
/// the row.
#[test]
fn shift_tab_from_the_next_row_lands_on_and_stays_on_more_actions() {
    let mut rt = with_chats(2);
    rt.update_if(|_s, tx| {
        tx.focus("rail-chat-chat-1", true);
        true
    });
    rt.frame(0.1);
    rt.settle_all();
    rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { shift: true, ..rune::Mods::default() } });
    for _ in 0..6 {
        rt.frame(0.05);
    }
    rt.settle_all();
    rt.frame(0.0);
    let focused_more = |rt: &Runtime<State>| -> bool {
        let elements = rt.elements();
        let row = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("rail-chat-chat-0") && !e.exiting)
            .expect("the chat row above");
        elements.iter().any(|e| e.focused && e.key.as_deref() == Some("more") && e.path.starts_with(&row.path))
    };
    assert!(focused_more(&rt), "Shift+Tab lands on the row above's More actions");
    assert_eq!(rt.state.rail.focused_chat.as_deref(), Some("chat-0"), "and reveals that row's actions");
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(focused_more(&rt), "focus stays on More actions once the row reveals it");
}

/// `RailChatIcon` is an `AgentGlyph`: an agent with no icon wears the lucide `Bot`, not a
/// letter tile ("C", "A" or "?"), as React's `AgentGlyph` does.
#[test]
fn a_chat_row_with_no_agent_icon_wears_bot_not_a_letter() {
    let rt = with_chats(2);
    let elements = rt.elements();
    let row = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("rail-chat-chat-0") && !e.exiting)
        .expect("the chat row");
    let under_row: Vec<_> = elements.iter().filter(|e| e.path.starts_with(&row.path) && e.path != row.path).collect();
    let letters: Vec<String> = under_row.iter().filter_map(|e| e.text.clone()).filter(|t| t.chars().count() == 1).collect();
    assert!(letters.is_empty(), "no letter badge in the chat row: {letters:?}");
    let title = under_row.iter().find(|e| e.key.as_deref() == Some("rail-chat-title")).expect("the title");
    // The 12 px `Bot` sits in the 14 px glyph box left of the title (`RailChatIcon`).
    let glyphs: Vec<[f32; 4]> = under_row
        .iter()
        .filter(|e| e.role == "icon" && !e.exiting && e.rect[0] + e.rect[2] <= title.rect[0])
        .map(|e| e.rect)
        .collect();
    assert_eq!(glyphs.len(), 1, "one glyph left of the title: {glyphs:?}");
    assert_eq!([glyphs[0][2], glyphs[0][3]], [12.0, 12.0], "the 12 px Bot glyph: {glyphs:?}");
}

#[test]
fn focus_mode_shows_only_the_open_projects_chats_and_a_folded_row_counts_them() {
    let beta = json!({ "sessionId": "chat-b", "projectId": "p-b", "title": "Beta chat", "lastActivityAt": 2000.0 });
    let mut rt = shared_layout_runtime(chats_state_with(3, vec![beta]));
    assert!(rt.state.session.sidebar.shown().is_some_and(|l| l.focus_mode));
    assert_eq!(listed(&rt), 3, "alpha is the open project");
    assert!(!present(&rt, "rail-chat-chat-b"), "beta is not open: its chat is hidden");
    tap(&mut rt, "project-item-p-b");
    assert!(present(&rt, "rail-chat-chat-b"), "beta is open now: its chat shows");
    assert_eq!(listed(&rt), 0, "alpha's chats hide when it is no longer open");
    tap(&mut rt, "project-item-p-a");
    assert!(!present(&rt, "rail-chat-chat-b"));
    assert_eq!(listed(&rt), 3);
    assert!(!present(&rt, "project-chats-count-p-a"));
    tap(&mut rt, "project-chats-toggle-p-a");
    assert_eq!(listed(&rt), 0, "shown at once, before the host confirms");
    assert_eq!(label(&rt, "project-chats-count-p-a"), None);
    assert!(present(&rt, "project-chats-count-p-a"));
    let (_, value) = layout_write(&rt.state).expect("the fold is written");
    assert_eq!(value["data"]["projects"]["p-a"]["collapsed"], json!(true));
    assert!(rt.state.layout.record.chats_hidden_by_project.is_empty(), "the device fold is not used");
    confirm(&mut rt);
    assert_eq!(listed(&rt), 0);
}

#[test]
fn show_more_is_kept_in_the_shared_layout() {
    let mut rt = with_shared_layout(8);
    tap(&mut rt, "rail-show-more-p-a");
    assert_eq!(listed(&rt), 8);
    let (_, value) = layout_write(&rt.state).expect("Show more is written");
    assert_eq!(value["data"]["sections"]["project:p-a"], json!({ "showAll": true }));
    assert!(rt.state.rail.shown_all.is_empty());
}

#[test]
fn the_fold_menu_collapses_all_expands_all_and_turns_focus_mode_off() {
    let mut rt = with_shared_layout(3);
    tap(&mut rt, "rail-fold-menu");
    assert!(rt.state.overlays.is_open(crate::rail::FOLD_MENU));
    tap_text(&mut rt, "Collapse all");
    assert_eq!(listed(&rt), 0);
    confirm(&mut rt);
    tap(&mut rt, "rail-fold-menu");
    tap_text(&mut rt, "Expand all");
    assert_eq!(listed(&rt), 3);
    confirm(&mut rt);
    tap(&mut rt, "rail-fold-menu");
    tap_text(&mut rt, "Focus mode");
    let (_, value) = layout_write(&rt.state).expect("focus mode is written");
    assert_eq!(value["data"]["focusMode"], json!(false));
}

#[test]
fn without_the_shared_layout_the_fold_menu_is_not_offered() {
    let rt = with_chats(3);
    assert!(!present(&rt, "rail-fold-menu"));
}


/// Presses the menu item labelled `label`.
fn tap_text(rt: &mut Runtime<State>, label: &str) {
    let el = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(label) && !e.exiting)
        .unwrap_or_else(|| panic!("no element labelled {label}"));
    let key = el.key.unwrap_or_else(|| panic!("{label} has no key"));
    tap(rt, &key);
}

#[test]
fn a_fold_made_while_the_link_settles_again_is_kept_and_written_once_it_has() {
    let mut rt = with_shared_layout(3);
    // A new link: the record held from the last one stays shown until the watch reads it again.
    rt.state.sidebar_begin();
    tap(&mut rt, "project-chats-toggle-p-a");
    assert_eq!(listed(&rt), 0, "the fold shows at once");
    assert!(rt.state.layout.record.chats_hidden_by_project.is_empty(), "not a device fold");
    let before = layout_write(&rt.state).map(|(call, _)| call);
    let held = rt.state.session.sidebar.layout.clone().expect("the record held");
    let value = json!({ "_version": 1, "data": held });
    rt.state.apply(Output::WatchState {
        watch: troupe_protocol::ws::WsWatchName::Store,
        scope: crate::sidebar_sync::KEY.into(),
        state: json!({ "exists": true, "value": value }),
    });
    let (call, value) = layout_write(&rt.state).expect("the fold is written once settled");
    assert_ne!(Some(call), before);
    assert_eq!(value["data"]["projects"]["p-a"]["collapsed"], json!(true));
}

#[test]
fn quick_chats_show_more_leaves_a_quick_chats_projects_shared_show_more_alone() {
    let mut rt = with_shared_layout(3);
    let s = &mut rt.state;
    assert!(s.session.sidebar.shown().is_some(), "the shared layout is read");
    assert!(!s.chats_shown_all("quick-chats"));
    // Quick chats' Show more (its list key is `quick-chats` too) stays on this device, and the
    // shared Show more of a project whose id is `quick-chats` is left as it is.
    s.rail.shown_all.insert("quick-chats".to_owned());
    assert!(!s.chats_shown_all("quick-chats"), "the project's list is untouched");
    s.toggle_chats_shown_all("quick-chats");
    assert!(s.chats_shown_all("quick-chats"));
    assert!(s.rail.shown_all.contains("quick-chats"), "Quick chats' own Show more is untouched");
    let (_, value) = layout_write(s).expect("the project's Show more is written");
    assert_eq!(value["data"]["sections"]["project:quick-chats"]["showAll"], json!(true));
    assert!(value["data"]["sections"].get("quick-chats").is_none());
}
