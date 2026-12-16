//! The rail's inline filter (`rail-filter.test.ts` and `ProjectSidebar.test.tsx` cover React).

use crate::tests::{present, tap, with_chats_runtime};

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
