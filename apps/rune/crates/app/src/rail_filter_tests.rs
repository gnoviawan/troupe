//! The rail's inline filter (`rail-filter.test.ts` and `ProjectSidebar.test.tsx` cover React).

use crate::tests::{confirm_write, present, runtime_with, shared_layout_state, tap, with_chats_runtime};

fn typed(rt: &mut rune::Runtime<crate::State>, text: &str) {
    rt.update(|s, _| s.rail.filter.as_mut().expect("the field").text = text.to_owned());
    rt.frame(0.016);
}

#[test]
fn the_filter_narrows_the_rail_to_matching_projects_and_chats_and_escape_clears_it() {
    let mut rt = with_chats_runtime(6);
    assert!(present(&rt, "project-item-p-b"));
    tap(&mut rt, "rail-filter-toggle");
    assert!(present(&rt, crate::rail_filter::FILTER_FIELD));
    assert!(rt.state.rail.filter.is_some());
    typed(&mut rt, "chat 5");
    assert!(!present(&rt, "project-item-p-b"), "a project with nothing that matches goes");
    assert!(present(&rt, "project-item-p-a"));
    assert!(present(&rt, "rail-chat-chat-5"), "a match past the first few rows shows");
    assert!(!present(&rt, "rail-chat-chat-0"), "only the matching chats list");
    let more: Vec<String> = rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.key.clone()).filter(|k| k.starts_with("rail-show-more")).collect();
    assert!(more.is_empty(), "{more:?}");
    typed(&mut rt, "nothing like it");
    assert!(present(&rt, "rail-filter-empty"), "No matches");
    rt.update(|_, tx| tx.focus_when_shown(crate::rail_filter::FILTER_FIELD, false));
    rt.frame(0.016);
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.rail.filter.is_none());
    assert!(present(&rt, "project-item-p-b"));
    assert!(present(&rt, "rail-chat-chat-0"));
}

#[test]
fn a_project_kept_by_its_name_lists_as_it_is() {
    let mut rt = with_chats_runtime(3);
    let name = rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-b").expect("beta").name.clone();
    tap(&mut rt, "rail-filter-toggle");
    typed(&mut rt, &name.to_uppercase());
    assert!(present(&rt, "project-item-p-b"));
    assert!(!present(&rt, "project-item-p-a"));
    assert!(rt.state.rail_filtering());
    tap(&mut rt, "rail-filter-toggle");
    assert!(!rt.state.rail_filtering(), "the button closes it too");
}

fn focused(rt: &mut rune::Runtime<crate::State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

#[test]
fn escape_and_the_close_button_put_focus_back_on_the_toggle() {
    let mut rt = with_chats_runtime(3);
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    rt.frame(0.016);
    assert_eq!(focused(&mut rt).as_deref(), Some(crate::rail_filter::FILTER_FIELD));
    typed(&mut rt, "chat");
    rt.update(|_, tx| tx.focus_when_shown(crate::rail_filter::FILTER_FIELD, false));
    rt.frame(0.016);
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(rt.state.rail.filter.is_none());
    assert_eq!(focused(&mut rt).as_deref(), Some(crate::rail_filter::FILTER_TOGGLE));
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    rt.frame(0.016);
    tap(&mut rt, "rail-filter-close");
    rt.pointer_move(900.0, 700.0);
    rt.frame(0.016);
    assert!(rt.state.rail.filter.is_none());
    assert_eq!(focused(&mut rt).as_deref(), Some(crate::rail_filter::FILTER_TOGGLE));
}

#[test]
fn no_project_no_filter_toggle() {
    let mut rt = with_chats_runtime(0);
    assert!(present(&rt, crate::rail_filter::FILTER_TOGGLE));
    rt.update(|s, _| s.session.projects.store.projects.clear());
    rt.frame(0.016);
    assert!(!present(&rt, crate::rail_filter::FILTER_TOGGLE));
    assert!(present(&rt, "rail-add-project"), "the add menu stays");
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

#[test]
fn an_empty_folder_whose_name_matches_keeps_its_project_and_shows() {
    let mut s = shared_layout_state(3);
    add_folder(&mut s, "specs", "Specs");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    typed(&mut rt, "\u{feff}specs");
    assert!(!present(&rt, "rail-filter-empty"));
    assert!(present(&rt, "project-item-p-a"));
    assert!(present(&rt, "rail-chat-folder-specs"));
    assert!(!present(&rt, "rail-chat-chat-0"));
}

fn expanded(rt: &rune::Runtime<crate::State>, key: &str) -> Option<bool> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.expanded)
}

#[test]
fn rows_the_filter_holds_open_show_open_and_save_no_fold() {
    let mut s = shared_layout_state(3);
    add_folder(&mut s, "f", "Docs");
    s.file_chat("chat-1", Some("f"));
    confirm_write(&mut s);
    s.set_chat_folder_collapsed("f", true);
    confirm_write(&mut s);
    s.toggle_project_chats("p-a");
    confirm_write(&mut s);
    let group: model::projects::Group =
        serde_json::from_value(serde_json::json!({ "id": "g", "name": "Work", "projectIds": ["p-a"], "isCollapsed": true })).expect("a group");
    s.session.projects.store.groups = vec![group];
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(!rt.state.project_chats_expanded("p-a"));
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    typed(&mut rt, "chat 1");
    assert!(present(&rt, "rail-chat-chat-1"), "the filter holds the project, group and folder open");
    assert_eq!(expanded(&rt, "project-chats-toggle-p-a"), Some(true));
    assert_eq!(expanded(&rt, "rail-group-g"), Some(true));
    assert_eq!(expanded(&rt, "rail-chat-folder-f"), Some(true));
    for key in ["project-chats-toggle-p-a", "project-item-p-a", "rail-chat-folder-f", "rail-group-g"] {
        tap(&mut rt, key);
        // A write may still carry the arrangement; none carries a changed fold.
        let data = crate::tests::layout_write(&rt.state).expect("the layout").1["data"].clone();
        assert_eq!(data["projects"]["p-a"]["collapsed"], serde_json::json!(true), "{key}");
        assert_eq!(data["folders"]["f"]["collapsed"], serde_json::json!(true), "{key}");
        assert_ne!(data["groups"]["g"]["collapsed"], serde_json::json!(false), "{key}");
    }
    // Left and Right on those rows send no fold either (`rail_keys`).
    let groups = rt.state.session.projects.store.groups.clone();
    for key in ["project-item-p-a", "rail-chat-folder-f", "rail-group-g"] {
        let row = key.to_owned();
        rt.update(move |_, tx| tx.focus_when_shown(&row, false));
        rt.frame(0.016);
        for arrow in [rune::Key::Left, rune::Key::Right] {
            let before = crate::tests::layout_write(&rt.state).map(|w| w.0);
            rt.key(rune::KeyEvent { key: arrow.clone(), mods: rune::Mods::default() });
            rt.frame(0.016);
            assert_eq!(crate::tests::layout_write(&rt.state).map(|w| w.0), before, "{key} {arrow:?}");
            assert_eq!(rt.state.session.projects.store.groups, groups, "{key} {arrow:?}");
        }
    }
    assert!(!rt.state.project_chats_expanded("p-a"));
    assert_eq!(rt.state.session.projects.store.groups[0].is_collapsed, Some(true));
    assert!(present(&rt, "rail-chat-chat-1"));
}

#[test]
fn a_new_folder_shows_its_name_field_while_the_filter_narrows_the_list() {
    let mut rt = runtime_with(shared_layout_state(3), (1280.0, 800.0));
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    typed(&mut rt, "chat 1");
    rt.update(|s, tx| {
        s.create_chat_folder("p-a", None, tx);
    });
    rt.frame(0.016);
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD), "the new, empty folder keeps its row");
    assert!(present(&rt, "rail-chat-chat-1"));
}

#[test]
fn a_new_folder_from_the_collapsed_rail_expands_it_to_be_named() {
    let mut rt = runtime_with(shared_layout_state(3), (1280.0, 800.0));
    rt.update(|s, _| s.layout.record.rail_expanded = false);
    rt.frame(0.016);
    assert!(rt.state.rail.collapsed_drawn.get());
    rt.update(|s, tx| {
        s.create_chat_folder("p-a", None, tx);
    });
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(rt.state.layout.record.rail_expanded);
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD));
}

#[test]
fn escape_closes_the_empty_field_too() {
    let mut rt = with_chats_runtime(3);
    tap(&mut rt, crate::rail_filter::FILTER_TOGGLE);
    rt.update(|_, tx| tx.focus_when_shown(crate::rail_filter::FILTER_FIELD, false));
    rt.frame(0.016);
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.rail.filter.is_none());
}
