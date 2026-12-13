//! Mermaid views in chat: a moved view is kept by its diagram's key and let go once it is back
//! at rest; the full-window diagram opens over its chat and every way it closes lets it go.

use model::diagram_view::{Action, PanZoom};
use rune::Runtime;
use ui::markdown::{DIAGRAM_ZOOM, ZoomedDiagram};

use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, tap};

const CHAT: &str = "chat-1";
const SOURCE: &str = "graph TD\n  A[Start] --> B[End]\n";

fn zoomed() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let open = crate::chat_diagrams::hooks(s, Some(CHAT), None).open;
        open(s, ZoomedDiagram::new(SOURCE.into()));
        true
    });
    settle(&mut rt);
    // The room's size reaches the state on the frame after its first layout.
    settle(&mut rt);
    assert!(present(&rt, "diagram-zoom-exit"), "the full-window diagram shows");
    rt
}

fn let_go(rt: &Runtime<State>) {
    assert!(!rt.state.overlays.is_open(DIAGRAM_ZOOM));
    assert!(rt.state.session.chat.zoomed_diagram.is_none(), "the diagram is let go");
    assert!(rt.state.session.chat.diagram_session.is_none(), "and the chat it came from");
}

#[test]
fn a_moved_view_is_kept_until_it_is_back_at_rest() {
    let mut rt = claude_chat();
    rt.state.diagram_act("md-m1-seg0-1", Action::ZoomIn);
    assert_eq!(rt.state.session.chat.diagram_views.get("md-m1-seg0-1").map(|v| v.zoom), Some(1.1));
    let view = (crate::chat_diagrams::hooks(&rt.state, Some(CHAT), None).view)("md-m1-seg0-1");
    assert_eq!(view.zoom, 1.1, "the stage reads the kept view");
    rt.state.diagram_act("md-m1-seg0-1", Action::Reset);
    assert!(rt.state.session.chat.diagram_views.is_empty(), "Reset lets it go");
    rt.state.diagram_act("md-m1-seg0-1", Action::Grab);
    rt.state.diagram_act("md-m1-seg0-1", Action::Release);
    // As in Streamdown, a press counts as a touch even when the hand never moves.
    assert!(rt.state.session.chat.diagram_views.get("md-m1-seg0-1").is_some(), "a press keeps the view");
    settle(&mut rt);
}

#[test]
fn the_full_window_stage_fits_the_room_it_measured() {
    let rt = zoomed();
    let z = rt.state.session.chat.zoomed_diagram.clone().expect("open");
    assert!(z.viewport.is_some(), "the stage measured the room");
    assert!(z.view.fit() > 0.0 && z.view.fit() <= 1.0);
    assert_eq!(z.view, PanZoom::fitted(z.view.fit()), "an untouched view sits at its fit");
}

#[test]
fn the_full_window_zoom_box_acts_on_its_own_view() {
    let mut rt = zoomed();
    let before = rt.state.session.chat.zoomed_diagram.as_ref().map(|z| z.view.zoom).expect("open");
    tap(&mut rt, "diagram-zoom-in-diagram-zoom");
    settle(&mut rt);
    let after = rt.state.session.chat.zoomed_diagram.as_ref().map(|z| z.view.zoom).expect("open");
    assert!(after > before, "Zoom in steps the full-window view: {before} -> {after}");
    assert!(rt.state.session.chat.diagram_views.is_empty(), "the inline view is untouched");
}

#[test]
fn exit_fullscreen_lets_the_diagram_go() {
    let mut rt = zoomed();
    tap(&mut rt, "diagram-zoom-exit");
    settle(&mut rt);
    let_go(&rt);
}

#[test]
fn back_lets_the_diagram_go() {
    let mut rt = zoomed();
    rt.update_if(|s, _| s.close_top());
    settle(&mut rt);
    let_go(&rt);
}

#[test]
fn switching_to_another_chat_closes_the_diagram() {
    let mut rt = zoomed();
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    settle(&mut rt);
    rt.state.chat_changes_tick();
    settle(&mut rt);
    let_go(&rt);
}

#[test]
fn the_zoomed_diagrams_download_opens_svg_and_mmd_and_a_pick_closes_it() {
    let mut rt = zoomed();
    assert!(rt.state.session.chat.mermaid_download.is_none());
    tap(&mut rt, "diagram-zoom-download");
    settle(&mut rt);
    let menu = rt.state.session.chat.mermaid_download.clone().expect("Download opens its format menu");
    assert_eq!(menu.diagram.key, "diagram-zoom-download");
    assert_eq!(menu.diagram.source, SOURCE);
    // No PNG pick: rune builds resvg/usvg without their `text` feature, so a raster would drop
    // every label.
    assert!(present(&rt, "chat-mermaid-download-item0"), "SVG shows");
    assert!(present(&rt, "chat-mermaid-download-item1"), "MMD shows");
    assert!(!present(&rt, "chat-mermaid-download-item2"), "no PNG pick until the rasterizer can draw text");
    tap(&mut rt, "chat-mermaid-download-item1");
    settle(&mut rt);
    assert!(rt.state.session.chat.mermaid_download.is_none(), "a pick closes the menu");
    assert_eq!(save(&mut rt, "diagram.mmd"), SOURCE, "MMD saves the source as written");

    tap(&mut rt, "diagram-zoom-download");
    settle(&mut rt);
    tap(&mut rt, "chat-mermaid-download-item0");
    settle(&mut rt);
    let svg = save(&mut rt, "diagram.svg");
    assert!(svg.starts_with("<svg") && svg.contains(">Start</text>"), "SVG saves the re-rendered drawing: {}", &svg[..svg.len().min(120)]);
}

/// Answers the save dialog a Download pick opened, checking the name it offers, and returns
/// what landed on disk.
fn save(rt: &mut Runtime<State>, offered: &str) -> String {
    let name = rt.file_dialog().and_then(|(_, options)| options.file_name.clone());
    assert_eq!(name.as_deref(), Some(offered), "the save dialog offers the file's name");
    let dest = std::env::temp_dir().join(format!("troupe-diagram-download-{}-{offered}", std::process::id()));
    rt.resolve_file_dialog(Some(dest.clone())).expect("a save dialog is open");
    settle(rt);
    let saved = std::fs::read_to_string(&dest).expect("the pick wrote the file");
    let _ = std::fs::remove_file(&dest);
    saved
}

#[test]
fn each_download_pick_names_its_file_and_type() {
    use crate::chat_diagrams::{DiagramFormat, diagram_download};
    let t = theme::tokens("termul", true);
    let mmd = diagram_download(t, SOURCE, DiagramFormat::Mmd).expect("the source always downloads");
    assert_eq!((mmd.filename.as_str(), mmd.mime.as_str(), mmd.contents.as_str()), ("diagram.mmd", "text/plain", SOURCE));
    let svg = diagram_download(t, SOURCE, DiagramFormat::Svg).expect("a flowchart renders");
    assert_eq!((svg.filename.as_str(), svg.mime.as_str()), ("diagram.svg", "image/svg+xml"));
    assert!(svg.contents.starts_with("<svg"));
    assert_eq!(diagram_download(t, "not a diagram", DiagramFormat::Svg), None, "a source that no longer renders saves nothing");
}

#[test]
fn a_download_menu_opened_in_a_pane_that_is_not_the_active_one_stays_open() {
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
        let open = crate::chat_view::hooks(s, Some(CHAT)).on_mermaid_download_menu.expect("chat replies open a menu");
        open(s, ui::markdown::MermaidDownload { key: "code-download-md-m1-seg0-0".into(), source: SOURCE.into() });
        true
    });
    settle(&mut rt);
    rt.state.chat_changes_tick();
    settle(&mut rt);
    assert!(rt.state.session.chat.mermaid_download.is_some(), "the menu outlives the next tick");
    assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "its chat's pane is the active one, as a press inside it makes it");
}

#[test]
fn a_diagram_opened_full_window_from_a_pane_that_is_not_the_active_one_stays_open() {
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
        let open = crate::chat_diagrams::hooks(s, Some(CHAT), Some(chat_pane.as_str())).open;
        open(s, ZoomedDiagram::new(SOURCE.into()));
        true
    });
    assert_eq!(rt.state.session.workspace.tree().active_pane_id, chat_pane, "View fullscreen focuses the pane it was drawn in");
    settle(&mut rt);
    settle(&mut rt);
    rt.state.chat_changes_tick();
    assert!(rt.state.overlays.is_open(DIAGRAM_ZOOM), "the full-window diagram outlives the next tick");
    assert_eq!(rt.state.session.chat.diagram_session.as_deref(), Some(CHAT));
}

#[test]
fn closing_the_zoomed_diagram_lets_its_download_menu_go() {
    let mut rt = zoomed();
    tap(&mut rt, "diagram-zoom-download");
    settle(&mut rt);
    assert!(rt.state.session.chat.mermaid_download.is_some());
    rt.update_if(|s, _| s.close_top());
    settle(&mut rt);
    let_go(&rt);
    assert!(rt.state.session.chat.mermaid_download.is_none(), "the zoom-anchored menu goes with it");
}

#[test]
fn a_thread_window_keeps_its_own_chats_diagram() {
    let mut rt = zoomed();
    rt.state.route = crate::Route::ThreadWindow(CHAT.into());
    rt.state.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
    rt.state.chat_changes_tick();
    assert!(rt.state.overlays.is_open(DIAGRAM_ZOOM), "the thread window still shows its chat");
    assert_eq!(rt.state.session.chat.diagram_session.as_deref(), Some(CHAT));
}

#[test]
fn the_snapshots_page_closes_the_diagram() {
    let mut rt = zoomed();
    rt.state.route = crate::Route::Snapshots;
    rt.state.chat_changes_tick();
    assert!(!rt.state.overlays.is_open(DIAGRAM_ZOOM), "no chat is shown under Snapshots");
    assert!(rt.state.session.chat.diagram_session.is_none());
}
