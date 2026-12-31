//! Pins and moves of project chats on the shared sidebar layout (`rail-chat-arrange.test.ts`
//! covers the same for React).

use serde_json::json;

use crate::tests::{
    confirm_layout_write, confirm_write, layout_write, present, runtime_with, shared_layout_state, tap, with_chats_runtime,
    with_shared_layout,
};

fn menu_has(rt: &rune::Runtime<crate::State>, label: &str) -> bool {
    rt.elements().into_iter().any(|e| {
        !e.exiting
            && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item"))
            && (e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label))
    })
}

fn order(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    let project = rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("alpha").clone();
    let ix = crate::rail_live::RailIndex::new(&rt.state);
    ix.project_chats(&project).iter().map(|c| c.session_id.clone()).collect()
}

#[test]
fn without_the_shared_layout_chats_keep_activity_order_and_offer_no_arrange() {
    let rt = with_chats_runtime(3);
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2"]);
    assert_eq!(rt.state.chat_arrange("p-a", "chat-1"), None);
}

#[test]
fn the_peek_menu_omits_pin_and_move() {
    let mut rt = with_shared_layout(3);
    let row = rt.state.session.chats.get("chat-0").expect("the chat").clone();
    rt.update(|s, _| s.open_chat_dropdown(&row, false));
    rt.frame(0.016);
    assert!(menu_has(&rt, "Pin"), "an expanded row offers Pin");
    assert!(menu_has(&rt, "Move up"));
    rt.update(|s, _| s.open_chat_dropdown(&row, true));
    rt.frame(0.016);
    assert!(!menu_has(&rt, "Pin"), "a peek row offers no Pin");
    assert!(!menu_has(&rt, "Move up"), "a peek row offers no Move up");
    assert!(menu_has(&rt, "Reload this chat"), "the rest of the menu stays");
}

#[test]
fn pin_moves_and_reset_go_through_the_shared_layout() {
    let mut s = shared_layout_state(3);
    s.pin_chat("p-a", "chat-2", true);
    let (_, value) = layout_write(&s).expect("the pin is written");
    assert!(value["data"]["chats"]["chat-2"]["pinKey"].is_string());
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(order(&rt), ["chat-2", "chat-0", "chat-1"]);
    assert!(present(&rt, "rail-chat-pinned"));
    let arrange = rt.state.chat_arrange("p-a", "chat-2").expect("arrange");
    assert!(arrange.pinned && !arrange.can_move_up && !arrange.can_move_down);
    rt.state.move_chat("p-a", "chat-1", -1);
    confirm_layout_write(&mut rt);
    assert_eq!(order(&rt), ["chat-2", "chat-1", "chat-0"]);
    assert!(rt.state.chat_arrange("p-a", "chat-1").expect("arrange").placed);
    rt.state.reset_chat_position("p-a", "chat-1");
    confirm_layout_write(&mut rt);
    assert_eq!(order(&rt), ["chat-2", "chat-0", "chat-1"]);
    let (_, value) = layout_write(&rt.state).expect("the reset is written");
    assert_eq!(value["data"]["chats"]["chat-1"], json!(null));
}

#[test]
fn alt_up_on_a_focused_chat_row_moves_it() {
    let mut rt = with_shared_layout(3);
    tap(&mut rt, "rail-chat-chat-2");
    rt.key(rune::KeyEvent { key: rune::Key::Up, mods: rune::Mods { alt: true, ..rune::Mods::default() } });
    rt.frame(0.016);
    assert_eq!(order(&rt), ["chat-0", "chat-2", "chat-1"]);
}

/// Press the element keyed `from`, drag to `to` in steps with a frame between each, release.
fn drag_to(rt: &mut rune::Runtime<crate::State>, from: &str, to: (f32, f32)) {
    let (x, y) = rt.find(from).unwrap_or_else(|| panic!("no element keyed {from}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    for step in 1..=8 {
        let k = step as f32 / 8.0;
        rt.pointer_move(x + (to.0 - x) * k, y + (to.1 - y) * k);
        rt.frame(0.016);
    }
    rt.pointer_up(to.0, to.1);
    for _ in 0..3 {
        rt.frame(0.016);
    }
}

fn row_point(rt: &rune::Runtime<crate::State>, key: &str, fy: f32) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).expect("the row");
    let [x, y, w, h] = e.rect;
    (x + w / 2.0, y + h * fy)
}

#[test]
fn dropping_a_dragged_chat_on_another_row_reorders_and_opens_nothing() {
    let mut rt = with_shared_layout(3);
    rt.frame(0.016);
    let below_first = row_point(&rt, "rail-chat-chat-0", 0.8);
    drag_to(&mut rt, "rail-chat-chat-2", below_first);
    assert_eq!(order(&rt), ["chat-0", "chat-2", "chat-1"]);
    assert!(rt.state.rail.drag.drop.is_none(), "the line goes with the drop");
    assert!(rt.state.session.workspace.dragged_chat().is_none());
    let (_, value) = layout_write(&rt.state).expect("the drop is written");
    assert!(value["data"]["chats"]["chat-2"]["orderKey"].is_string());
}

#[test]
fn a_drop_plan_needs_another_row_of_the_project_and_a_change() {
    use crate::rail_arrange::{DropEdge, drop_edge, plan_chat_drop};
    let layout = model::sidebar_layout::Layout::default();
    let chats: Vec<_> = [("a", 3.0), ("b", 2.0), ("c", 1.0)]
        .into_iter()
        .map(|(id, at)| model::sidebar_layout::Chat { id: id.into(), last_activity_at: at })
        .collect();
    assert!(plan_chat_drop(&layout, "p", &chats, "a", "a", DropEdge::After).is_none());
    assert!(plan_chat_drop(&layout, "p", &chats, "a", "gone", DropEdge::After).is_none());
    assert!(plan_chat_drop(&layout, "p", &chats, "a", "b", DropEdge::Before).is_none(), "already there");
    assert_eq!(plan_chat_drop(&layout, "p", &chats, "a", "b", DropEdge::After).map(|ops| ops.len()), Some(1));
    assert_eq!(drop_edge(104.0, [0.0, 100.0, 10.0, 28.0]), DropEdge::Before);
    assert_eq!(drop_edge(120.0, [0.0, 100.0, 10.0, 28.0]), DropEdge::After);
}

#[test]
fn an_archived_chat_leaves_the_list_for_the_shelf_and_comes_back_on_unarchive() {
    let mut s = shared_layout_state(3);
    s.archive_chat("chat-1", true);
    let (_, value) = layout_write(&s).expect("the archive is written");
    assert!(value["data"]["chats"]["chat-1"]["archivedAt"].is_number());
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(order(&rt), ["chat-0", "chat-2"]);
    assert!(present(&rt, "rail-archived-toggle-p-a"), "Archived (1) shows under the list");
    assert!(!present(&rt, "rail-archived-list-p-a"), "shut by default");
    assert!(rt.state.chat_arrange("p-a", "chat-1").expect("arrange").archived);
    tap(&mut rt, "rail-archived-toggle-p-a");
    confirm_layout_write(&mut rt);
    assert!(present(&rt, "rail-archived-list-p-a"));
    assert!(present(&rt, "rail-chat-chat-1"), "the archived row lists in the shelf");
    rt.update_if(|s, _| {
        // This fixture has no workspace, so the view over it holds the chat.
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-1".into()));
        true
    });
    rt.frame(1.0);
    rt.frame(2.0);
    assert_eq!(rt.state.rail_open_chat().as_deref(), Some("chat-1"));
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-1")).expect("the row");
    assert_eq!(row.fill, rt.state.tokens().colors.rail_keycap_fill, "opened, the shelf's row is marked as any other");
    rt.state.archive_chat("chat-1", false);
    confirm_layout_write(&mut rt);
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2"]);
    let project = rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("alpha").clone();
    assert!(crate::rail_live::RailIndex::new(&rt.state).project_archived(&project).is_empty(), "the shelf is empty");
}

fn add_folder(s: &mut crate::State, id: &str, name: &str) {
    s.sidebar_apply(model::sidebar_layout::Op::AddFolder {
        id: id.into(),
        project_id: "p-a".into(),
        name: name.into(),
        color: None,
        before: None,
        after: None,
    });
    confirm_write(s);
}

fn label(rt: &rune::Runtime<crate::State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label)
}

/// A menu's item labelled `label`, among the items of the menu keyed `menu`.
fn menu_item(rt: &rune::Runtime<crate::State>, menu: &str, label: &str) -> String {
    rt.elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with(&format!("{menu}-item")))
        })
        .find(|e| e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label))
        .and_then(|e| e.key)
        .unwrap_or_else(|| panic!("no {label} in {menu}"))
}

#[test]
fn a_folder_row_folds_its_chats_and_a_chat_files_in_and_back_out_to_its_place() {
    let mut s = shared_layout_state(3);
    add_folder(&mut s, "f", "Docs");
    s.file_chat("chat-1", Some("f"));
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(
        order(&rt),
        ["chat-1", "chat-0", "chat-2"],
        "the folder lists above the rest"
    );
    assert_eq!(
        label(&rt, "rail-chat-folder-f").as_deref(),
        Some("Docs, folder, 1 chat")
    );
    let arrange = rt.state.chat_arrange("p-a", "chat-1").expect("arrange");
    assert_eq!(arrange.folder_id.as_deref(), Some("f"));
    assert_eq!(arrange.folders, [("f".to_owned(), "Docs".to_owned())]);
    assert!(
        !arrange.can_move_up && !arrange.can_move_down,
        "alone in its folder"
    );
    tap(&mut rt, "rail-chat-folder-f");
    confirm_layout_write(&mut rt);
    assert!(
        !present(&rt, "rail-chat-chat-1"),
        "a folded folder hides its chats"
    );
    assert!(present(&rt, "rail-chat-chat-0"));
    let (_, value) = layout_write(&rt.state).expect("the fold is written");
    assert_eq!(value["data"]["folders"]["f"]["collapsed"], json!(true));
    rt.update(|s, _| s.file_chat("chat-1", None));
    confirm_layout_write(&mut rt);
    rt.update(|_, _| {});
    rt.frame(0.016);
    assert_eq!(
        order(&rt),
        ["chat-0", "chat-1", "chat-2"],
        "back where it was by activity"
    );
    assert_eq!(
        label(&rt, "rail-chat-folder-f").as_deref(),
        Some("Docs, folder, 0 chats")
    );
}

#[test]
fn a_chat_dropped_on_a_folder_row_is_filed_there() {
    let mut s = shared_layout_state(3);
    add_folder(&mut s, "f", "Docs");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.016);
    let folder = row_point(&rt, "rail-chat-folder-f", 0.5);
    drag_to(&mut rt, "rail-chat-chat-2", folder);
    assert!(rt.state.session.workspace.dragged_chat().is_none());
    let (_, value) = layout_write(&rt.state).expect("the filing is written");
    assert_eq!(value["data"]["chats"]["chat-2"], json!({ "folderId": "f" }));
}

#[test]
fn a_new_folder_from_the_chat_menu_takes_the_chat_and_a_name_then_deletes_back() {
    let mut rt = with_shared_layout(3);
    let row = rt
        .state
        .session
        .chats
        .get("chat-0")
        .expect("the chat")
        .clone();
    rt.update(|s, _| s.open_chat_dropdown(&row, false));
    rt.frame(0.016);
    let move_to = menu_item(&rt, crate::rail::CHAT_MENU, "Move to folder");
    tap(&mut rt, &move_to);
    let new_folder = menu_item(&rt, crate::rail::CHAT_FOLDER_MOVE_MENU, "New folder");
    tap(&mut rt, &new_folder);
    let folder = rt
        .state
        .session
        .sidebar
        .shown()
        .and_then(|l| l.folders.keys().next().cloned())
        .expect("a folder");
    assert_eq!(
        rt.state
            .session
            .sidebar
            .shown()
            .and_then(|l| l.chats.get("chat-0"))
            .and_then(|c| c.folder_id.clone()),
        Some(folder.clone())
    );
    let editing = rt
        .state
        .rail
        .rename
        .as_ref()
        .map(|r| (r.target.clone(), r.edit.text.clone()));
    assert_eq!(
        editing,
        Some((
            crate::rail::Paint::Folder(folder.clone()),
            "New folder".to_owned()
        ))
    );
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD));
    rt.state.rail.rename.as_mut().expect("the field").edit = rune::TextEdit::new("  Specs ");
    rt.frame(0.016);
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!(
        rt.state
            .session
            .sidebar
            .shown()
            .and_then(|l| l.folders.get(&folder))
            .map(|f| f.name.clone())
            .as_deref(),
        Some("Specs")
    );
    rt.frame(0.016);
    let opened = folder.clone();
    rt.update(move |s, _| s.open_folder_menu(&opened, None));
    rt.frame(0.016);
    let delete = menu_item(&rt, crate::rail::CHAT_FOLDER_MENU, "Delete folder");
    tap(&mut rt, &delete);
    assert!(
        rt.state
            .session
            .sidebar
            .shown()
            .is_some_and(|l| l.folders.is_empty())
    );
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2"]);
}

/// Seeds the `chat_activity` watch so each of `ids` (chats of alpha) needs you.
fn needs_you(s: &mut crate::State, ids: &[&str]) {
    let sessions: serde_json::Map<String, serde_json::Value> = ids
        .iter()
        .map(|id| ((*id).to_owned(), json!({ "busy": false, "needsYou": true, "unread": false, "turnEnd": null, "projectId": "p-a" })))
        .collect();
    s.apply(client::ws::Output::WatchState {
        watch: troupe_protocol::ws::WsWatchName::ChatActivity,
        scope: String::new(),
        state: json!({ "sessions": sessions }),
    });
}

fn add_folder_after(s: &mut crate::State, id: &str, name: &str, after: &str) {
    s.sidebar_apply(model::sidebar_layout::Op::AddFolder {
        id: id.into(),
        project_id: "p-a".into(),
        name: name.into(),
        color: None,
        before: None,
        after: Some(after.into()),
    });
    confirm_write(s);
}

fn file(s: &mut crate::State, chats: &[&str], folder: &str) {
    for chat in chats {
        s.file_chat(chat, Some(folder));
        confirm_write(s);
    }
}

fn fold_folder(s: &mut crate::State, id: &str) {
    s.sidebar_apply(model::sidebar_layout::Op::SetCollapsed {
        target: model::sidebar_layout::ops::FoldTarget::Folder,
        id: id.into(),
        collapsed: true,
    });
    confirm_write(s);
}

#[test]
fn the_project_count_keeps_a_chat_a_folder_row_pushed_past_the_limit() {
    let mut s = shared_layout_state(5);
    add_folder(&mut s, "f", "Docs");
    file(&mut s, &["chat-0", "chat-1", "chat-2", "chat-3", "chat-4"], "f");
    needs_you(&mut s, &["chat-4"]);
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "rail-chat-chat-4"), "the folder row is row one, so the fifth chat is row six");
    assert_eq!(label(&rt, "project-needs-you-p-a").as_deref(), Some("1 needs you"));
}

#[test]
fn the_project_count_keeps_a_chat_in_a_folded_folder() {
    let mut s = shared_layout_state(3);
    add_folder(&mut s, "f", "Docs");
    file(&mut s, &["chat-1"], "f");
    needs_you(&mut s, &["chat-1"]);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "project-needs-you-p-a"), "its row says Needs you");
    tap(&mut rt, "rail-chat-folder-f");
    confirm_layout_write(&mut rt);
    assert!(!present(&rt, "rail-chat-chat-1"));
    assert_eq!(label(&rt, "project-needs-you-p-a").as_deref(), Some("1 needs you"));
}

#[test]
fn a_folder_being_named_shows_its_field_past_the_row_limit() {
    let mut s = shared_layout_state(5);
    add_folder(&mut s, "g", "Old");
    file(&mut s, &["chat-1", "chat-2", "chat-3", "chat-4"], "g");
    // Folder g and its four chats take the first five rows; h is the sixth.
    add_folder_after(&mut s, "h", "New folder", "g");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "rail-chat-folder-h"), "past the limit");
    rt.update(|s, tx| s.start_rename(crate::rail::Paint::Folder("h".into()), tx));
    rt.frame(0.016);
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD));
}

#[test]
fn a_project_with_only_archived_chats_folds_and_unfolds() {
    let mut s = shared_layout_state(1);
    s.archive_chat("chat-0", true);
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "rail-archived-toggle-p-a"));
    tap(&mut rt, "project-chats-toggle-p-a");
    confirm_layout_write(&mut rt);
    assert!(!present(&rt, "rail-archived-toggle-p-a"), "folded");
    tap(&mut rt, "project-chats-toggle-p-a");
    confirm_layout_write(&mut rt);
    assert!(present(&rt, "rail-archived-toggle-p-a"), "open again");
}

#[test]
fn a_project_whose_only_row_is_an_empty_folder_has_the_fold_chevron() {
    let mut s = shared_layout_state(0);
    add_folder(&mut s, "f", "Docs");
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "rail-chat-folder-f"));
    assert!(present(&rt, "project-chats-toggle-p-a"));
}

#[test]
fn f2_on_the_collapsed_rail_shows_the_field_for_a_chat_in_a_folded_folder() {
    let mut s = shared_layout_state(3);
    add_folder(&mut s, "f", "Docs");
    file(&mut s, &["chat-1"], "f");
    fold_folder(&mut s, "f");
    s.layout.record.rail_expanded = false;
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.05);
    assert!(present(&rt, "rail-chat-chat-1"), "the collapsed rail lists every chat as an icon");
    rt.update(|s, tx| s.start_chat_rename("chat-1", "Chat 1", tx));
    rt.frame(0.05);
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD), "the field is drawn in the peek");
}

#[test]
fn an_archived_chat_offers_no_rename() {
    let mut s = shared_layout_state(3);
    s.archive_chat("chat-1", true);
    confirm_write(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "rail-archived-toggle-p-a");
    confirm_layout_write(&mut rt);
    // F2 on the focused archived row opens no field.
    tap(&mut rt, "rail-chat-chat-1");
    rt.key(rune::KeyEvent { key: rune::Key::Function(2), mods: rune::Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.rail.rename.is_none(), "F2 renames nothing on an archived row");
    // Its menu offers Unarchive and no Rename.
    let (x, y) = rt.find("rail-chat-chat-1").expect("the archived row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    let labels: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .filter_map(|e| e.label.or(e.text))
        .collect();
    assert!(labels.iter().any(|l| l == "Unarchive"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "Rename"), "{labels:?}");
}

#[test]
fn a_row_show_fewer_took_off_the_rail_takes_no_drop() {
    let mut rt = with_shared_layout(7);
    rt.frame(0.016);
    tap(&mut rt, "rail-show-more-p-a");
    confirm_layout_write(&mut rt);
    let at_last = row_point(&rt, "rail-chat-chat-6", 0.8);
    tap(&mut rt, "rail-show-more-p-a");
    confirm_layout_write(&mut rt);
    assert!(!present(&rt, "rail-chat-chat-6"), "Show fewer hides the row");
    assert!(rt.state.rail.drag.chat_rows.contains_key("chat-6"), "its last rect stays");
    drag_to(&mut rt, "rail-chat-chat-0", at_last);
    assert_eq!(order(&rt), ["chat-0", "chat-1", "chat-2", "chat-3", "chat-4", "chat-5", "chat-6"], "no reorder next to a hidden row");
    assert!(rt.state.rail.drag.drop.is_none());
    assert!(rt.state.session.workspace.dragged_chat().is_none());
}

#[test]
fn a_chat_archived_before_an_agent_switch_reads_archived_and_unarchives() {
    let mut s = shared_layout_state(3);
    s.archive_chat("chat-2", true);
    confirm_write(&mut s);
    // The switch continues chat-2 in chat-3: the archived row is keyed by the newest session.
    let next = json!({ "sessionId": "chat-3", "projectId": "p-a", "title": "Chat 3", "continuedFrom": "chat-2", "createdAt": 5.0, "lastActivityAt": 2000.0 });
    s.session.chats.list_mut().push(serde_json::from_value(next).expect("chat"));
    assert!(s.chat_arrange("p-a", "chat-3").expect("arrange").archived, "the menu offers Unarchive");
    assert!(s.chat_archived("chat-3"), "and no Rename");
    s.archive_chat("chat-3", false);
    let (_, value) = layout_write(&s).expect("the unarchive is written");
    assert_eq!(value["data"]["chats"]["chat-2"]["archivedAt"], json!(null), "it reaches the entry the archive is under");
    assert_eq!(value["data"]["chats"]["chat-3"], json!(null));
}

#[test]
fn a_chat_an_agent_switch_moved_to_a_new_session_keeps_its_pin() {
    let mut s = shared_layout_state(3);
    s.pin_chat("p-a", "chat-2", true);
    confirm_write(&mut s);
    // The switch continues chat-2 in chat-3: one row, keyed by the newest session.
    let next = json!({ "sessionId": "chat-3", "projectId": "p-a", "title": "Chat 3", "continuedFrom": "chat-2", "createdAt": 5.0, "lastActivityAt": 2000.0 });
    s.session.chats.list_mut().push(serde_json::from_value(next).expect("chat"));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(order(&rt), ["chat-3", "chat-0", "chat-1"]);
    let arrange = rt.state.chat_arrange("p-a", "chat-3").expect("arrange");
    assert!(arrange.pinned && !arrange.can_move_down);
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-chat-chat-3") && !e.exiting).and_then(|e| e.label);
    assert!(label.is_some_and(|l| l.contains("pinned")), "the row shows the pin too");
    let mut s = rt.state;
    s.pin_chat("p-a", "chat-3", false);
    let (_, value) = layout_write(&s).expect("the unpin is written");
    assert_eq!(value["data"]["chats"]["chat-2"], json!(null), "the unpin reaches the entry the pin is under");
    assert_eq!(value["data"]["chats"]["chat-3"], json!(null));
}

#[test]
fn which_rows_can_move_matches_the_move_plans() {
    let mut s = shared_layout_state(5);
    s.pin_chat("p-a", "chat-3", true);
    confirm_write(&mut s);
    s.pin_chat("p-a", "chat-1", true);
    confirm_write(&mut s);
    let layout = s.session.sidebar.shown().expect("layout").clone();
    let project = s.session.projects.store.projects.iter().find(|p| p.id == "p-a").expect("alpha").clone();
    let chats: Vec<model::sidebar_layout::Chat> = crate::rail_live::RailIndex::new(&s)
        .project_chats(&project)
        .iter()
        .map(|c| model::sidebar_layout::Chat { id: c.session_id.clone(), last_activity_at: c.last_activity_at })
        .collect();
    for chat in &chats {
        let arrange = s.chat_arrange("p-a", &chat.id).expect("arrange");
        let plan = |step| model::sidebar_layout::plan_chat_move(&layout, "p-a", &chats, &chat.id, step).is_some();
        assert_eq!((arrange.can_move_up, arrange.can_move_down), (plan(-1), plan(1)), "{}", chat.id);
    }
}

/// Both ways to open the menu of a row in the peek know where they were pressed.
#[test]
fn a_peek_rows_own_buttons_open_the_menu_without_pin_and_move() {
    use crate::rail_peek_view::tests::rest_on;
    for by_button in [true, false] {
        let mut rt = with_shared_layout(3);
        rt.update_if(|s, _| {
            s.layout.record.rail_expanded = false;
            true
        });
        rt.frame(0.1);
        rest_on(&mut rt, "rail-chat-chat-0", 5.0);
        rt.frame(0.3);
        let row = "rail-peek-chat-chat-1";
        let (x, y) = rt.find(row).expect("a row of the peek");
        rt.pointer_move(x, y);
        rt.frame(0.1);
        if by_button {
            let more = rt.elements().into_iter().find(|e| {
                let mine = e.rect[1] <= y && y <= e.rect[1] + e.rect[3];
                mine && !e.exiting && e.label.as_deref().is_some_and(|l| l.starts_with("More actions for"))
            });
            let more = more.expect("the row's More button");
            let (x, y) = (more.rect[0] + more.rect[2] / 2.0, more.rect[1] + more.rect[3] / 2.0);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        } else {
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
        }
        rt.frame(0.1);
        rt.frame(0.1);
        assert!(menu_has(&rt, "Reload this chat"), "the menu is open, by button: {by_button}");
        assert!(!menu_has(&rt, "Pin") && !menu_has(&rt, "Move up"), "by button: {by_button}");
    }
}

/// A launch that failed has a row, but the shared layout must not name it: no other client
/// knows the chat.
#[test]
fn a_failed_launch_cannot_be_arranged_and_stays_out_of_the_layout() {
    let mut rt = with_shared_layout(3);
    let mut failed = rt.state.session.chats.get("chat-0").expect("a chat").clone();
    failed.session_id = "launch-1".into();
    rt.update_if(|s, _| {
        s.session.chats.set_local(vec![failed.clone()]);
        true
    });
    assert!(order(&rt).contains(&"launch-1".to_owned()), "it is listed");
    assert!(rt.state.chat_arrange("p-a", "launch-1").is_none());
    assert!(rt.state.chat_arrange("p-a", "chat-1").is_some());
    let before = rt.state.session.sync.sent.len();
    rt.state.move_chat("p-a", "chat-1", -1);
    let written = format!("{:?}", &rt.state.session.sync.sent[before..]);
    assert!(written.contains("chat-1") && !written.contains("launch-1"), "{written}");
    let at = |id: &str| order(&rt).iter().position(|c| c == id);
    assert!(at("chat-1") < at("chat-0"), "one step up passes the chat above, not the failed launch: {:?}", order(&rt));
}
