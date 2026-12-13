//! The full-window table: every way it closes lets its table go, and it closes when its chat
//! is no longer the one shown.

use rune::Runtime;

use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, tap};
use ui::markdown::{TABLE_ZOOM, ZoomedTable};

const CHAT: &str = "chat-1";

/// `claude_chat` with the table of its chat zoomed, as the table's Fullscreen button does.
fn zoomed() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.chat.zoomed_table = Some(ZoomedTable { src: "| a |\n| - |\n| b |\n".into(), drawn: "| a |\n| - |\n| b |\n".into() });
        s.session.chat.zoomed_session = Some(CHAT.into());
        s.overlays.open(TABLE_ZOOM);
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "table-zoom-exit"), "the full-window table shows");
    rt
}

fn let_go(rt: &Runtime<State>) {
    assert!(!rt.state.overlays.is_open(TABLE_ZOOM));
    assert!(rt.state.session.chat.zoomed_table.is_none(), "the table's Markdown is let go");
    assert!(rt.state.session.chat.zoomed_session.is_none(), "and the chat it came from");
}

#[test]
fn exit_fullscreen_lets_the_table_go() {
    let mut rt = zoomed();
    tap(&mut rt, "table-zoom-exit");
    settle(&mut rt);
    let_go(&rt);
    assert!(!present(&rt, "table-zoom-exit"));
}

#[test]
fn back_lets_the_table_go() {
    let mut rt = zoomed();
    rt.update_if(|s, _| s.close_top());
    settle(&mut rt);
    let_go(&rt);
}

#[test]
fn switching_to_another_chat_closes_the_table() {
    let mut rt = zoomed();
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    settle(&mut rt);
    assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "chat-2 shows now");
    rt.state.chat_changes_tick();
    settle(&mut rt);
    let_go(&rt);
    assert!(!present(&rt, "table-zoom-exit"), "chat-1's table no longer covers chat-2");
}


#[test]
fn a_thread_window_keeps_its_own_chats_table() {
    let mut rt = zoomed();
    rt.state.route = crate::Route::ThreadWindow(CHAT.into());
    rt.state.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
    rt.state.chat_changes_tick();
    assert!(rt.state.overlays.is_open(TABLE_ZOOM), "the thread window still shows its chat");
    assert_eq!(rt.state.session.chat.zoomed_session.as_deref(), Some(CHAT));
    rt.state.route = crate::Route::Snapshots;
    rt.state.chat_changes_tick();
    assert!(!rt.state.overlays.is_open(TABLE_ZOOM), "no chat is shown under Snapshots");
    assert!(rt.state.session.chat.zoomed_table.is_none());
}

#[test]
fn the_zoomed_tables_download_opens_csv_and_markdown_and_a_pick_closes_it() {
    let mut rt = zoomed();
    assert!(rt.state.session.chat.table_download.is_none());
    tap(&mut rt, "table-zoom-download");
    settle(&mut rt);
    let menu = rt.state.session.chat.table_download.clone().expect("Download opens its format menu");
    assert_eq!(menu.table.key, "table-zoom-download");
    assert!(present(&rt, "chat-table-download-item0"), "CSV shows");
    assert!(present(&rt, "chat-table-download-item1"), "Markdown shows");
    tap(&mut rt, "chat-table-download-item1");
    settle(&mut rt);
    assert!(rt.state.session.chat.table_download.is_none(), "a pick closes the menu");
    assert!(!present(&rt, "chat-table-download-item1"));
}

#[test]
fn closing_the_zoomed_table_lets_its_download_menu_go() {
    let mut rt = zoomed();
    tap(&mut rt, "table-zoom-download");
    settle(&mut rt);
    assert!(rt.state.session.chat.table_download.is_some());
    rt.update_if(|s, _| s.close_top());
    settle(&mut rt);
    let_go(&rt);
    assert!(rt.state.session.chat.table_download.is_none());
}

#[test]
fn the_table_stays_while_its_chat_shows() {
    let mut rt = zoomed();
    rt.state.chat_changes_tick();
    settle(&mut rt);
    assert!(rt.state.overlays.is_open(TABLE_ZOOM));
    assert_eq!(rt.state.session.chat.zoomed_session.as_deref(), Some(CHAT));
}

#[test]
fn a_quick_chats_table_stays_while_the_quick_chat_shows() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        s.session.chat.zoomed_table = Some(ZoomedTable { src: "| a |\n".into(), drawn: "| a |\n".into() });
        s.session.chat.zoomed_session = Some("chat-q".into());
        s.overlays.open(TABLE_ZOOM);
        true
    });
    settle(&mut rt);
    rt.state.chat_changes_tick();
    assert!(rt.state.overlays.is_open(TABLE_ZOOM), "the quick chat is the main view");
    assert_eq!(rt.state.session.chat.zoomed_session.as_deref(), Some("chat-q"));
    // Leaving the quick chat for the workspace, where chat-1 shows, closes it.
    rt.update_if(|s, _| {
        s.new_chat.quick = None;
        true
    });
    settle(&mut rt);
    rt.state.chat_changes_tick();
    let_go(&rt);
}

#[test]
fn a_table_opened_full_window_from_a_pane_that_is_not_the_active_one_stays_open() {
    let mut rt = claude_chat();
    let chat_pane = rt.state.session.workspace.tree().active_pane_id.clone();
    rt.update_if(|s, _| {
        let first = s.session.workspace.tree().active_pane_id.clone();
        let tab = model::workspace::Tab::AgentChat { id: "chat-other".into(), session_id: "other".into(), mount_key: None };
        s.session.workspace.step(model::workspace::Event::SplitPane(first, model::workspace::Direction::Horizontal, tab, None, None));
        true
    });
    settle(&mut rt);
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some("other"), "the other pane is the active one");
    rt.update_if(|s, _| {
        let zoom = crate::chat_view::hooks_pane(s, Some(CHAT), None, Some(chat_pane.as_str())).on_table_zoom;
        zoom(s, ZoomedTable { src: "| a |\n| - |\n| b |\n".into(), drawn: "| a |\n| - |\n| b |\n".into() });
        true
    });
    assert_eq!(rt.state.session.workspace.tree().active_pane_id, chat_pane, "opening the table focuses the pane it was drawn in");
    settle(&mut rt);
    rt.state.chat_changes_tick();
    assert!(rt.state.overlays.is_open(TABLE_ZOOM), "the full-window table outlives the next tick");
    assert_eq!(rt.state.session.chat.zoomed_session.as_deref(), Some(CHAT));
}

#[test]
fn a_chat_switch_closes_the_download_menu_and_marks_the_frame() {
    let mut rt = zoomed();
    tap(&mut rt, "table-zoom-download");
    settle(&mut rt);
    assert!(rt.state.session.chat.table_download.is_some());
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "chat-2 shows now");
    let (changed, _) = rt.state.chat_changes_tick();
    assert!(changed, "closing the menu marks the poll so the frame drops it");
    assert!(rt.state.session.chat.table_download.is_none(), "chat-2 does not keep chat-1's Download menu");
    let (again, _) = rt.state.chat_changes_tick();
    assert!(!again, "a second tick changes nothing");
}

#[test]
fn keys_from_a_folded_activity_row_close_the_inline_download_menu() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.chat.table_download = Some(super::TableDownloadMenu {
            table: ui::markdown::TableDownload { key: "md-a1-table-0-download".into(), drawn: "| A |\n".into() },
            session: Some(CHAT.into()),
        });
        true
    });
    let report = crate::chat_view::hooks(&rt.state, Some(CHAT)).visible_rows.expect("a row report");
    let mut closed = false;
    rt.update_if(|s, _| {
        // A folded Activity row reports its own key and not the narration message inside it.
        closed = report(s, CHAT, vec!["activity:u1".into()]);
        closed
    });
    assert!(closed, "the menu closes when its table's row is not on screen");
    assert!(rt.state.session.chat.table_download.is_none());
}

#[test]
fn an_inline_table_download_trigger_names_its_transcript_row() {
    assert_eq!(crate::chat_view::table_menu_row_key("md-message-1-table-3-download"), Some("message-1"));
    assert_eq!(crate::chat_view::table_menu_row_key("md-id-with-table-text-table-12-download"), Some("id-with-table-text"));
    assert_eq!(crate::chat_view::table_menu_row_key("table-zoom-download"), None);
    assert_eq!(crate::chat_view::table_menu_row_key("md-message-1-table-download"), None);
}

#[test]
fn opening_a_table_full_window_drops_the_last_full_window_copy_tick() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        s.session.chat.copy_ticks.insert(ui::markdown::TABLE_ZOOM_COPY.to_owned(), f64::MAX);
        s.session.chat.copy_ticks.insert("copy:md-m1-seg0:code:0".to_owned(), f64::MAX);
        let zoom = crate::chat_view::hooks(s, Some(CHAT)).on_table_zoom;
        zoom(s, ZoomedTable { src: "| b |\n| - |\n| 2 |\n".into(), drawn: "| b |\n| - |\n| 2 |\n".into() });
        true
    });
    settle(&mut rt);
    assert!(rt.state.overlays.is_open(TABLE_ZOOM));
    assert!(!rt.state.session.chat.copy_ticks.contains_key(ui::markdown::TABLE_ZOOM_COPY), "the new table's Copy reads Copy");
    assert!(rt.state.session.chat.copy_ticks.contains_key("copy:md-m1-seg0:code:0"), "other Copy ticks keep theirs");
}

#[test]
fn a_table_download_menu_opened_in_a_pane_that_is_not_the_active_one_stays_open() {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let first = s.session.workspace.tree().active_pane_id.clone();
        let tab = model::workspace::Tab::AgentChat { id: "chat-other".into(), session_id: "other".into(), mount_key: None };
        s.session.workspace.step(model::workspace::Event::SplitPane(first, model::workspace::Direction::Horizontal, tab, None, None));
        true
    });
    settle(&mut rt);
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some("other"), "the other pane is the active one");
    rt.update_if(|s, _| {
        let open = crate::chat_view::hooks(s, Some(CHAT)).on_table_download_menu.expect("chat replies open a menu");
        open(s, ui::markdown::TableDownload { key: "table-zoom-download".into(), drawn: "| A |\n".into() });
        true
    });
    settle(&mut rt);
    rt.state.chat_changes_tick();
    settle(&mut rt);
    assert!(rt.state.session.chat.table_download.is_some(), "the menu outlives the next tick");
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "its chat's pane is the active one");
}
