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
        let open = crate::chat_diagrams::hooks(s, Some(CHAT)).open;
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
    assert!(rt.state.chat.zoomed_diagram.is_none(), "the diagram is let go");
    assert!(rt.state.chat.diagram_session.is_none(), "and the chat it came from");
}

#[test]
fn a_moved_view_is_kept_until_it_is_back_at_rest() {
    let mut rt = claude_chat();
    rt.state.diagram_act("md-m1-seg0-1", Action::ZoomIn);
    assert_eq!(rt.state.chat.diagram_views.get("md-m1-seg0-1").map(|v| v.zoom), Some(1.1));
    let view = (crate::chat_diagrams::hooks(&rt.state, Some(CHAT)).view)("md-m1-seg0-1");
    assert_eq!(view.zoom, 1.1, "the stage reads the kept view");
    rt.state.diagram_act("md-m1-seg0-1", Action::Reset);
    assert!(rt.state.chat.diagram_views.is_empty(), "Reset lets it go");
    rt.state.diagram_act("md-m1-seg0-1", Action::Grab);
    rt.state.diagram_act("md-m1-seg0-1", Action::Release);
    assert!(rt.state.chat.diagram_views.is_empty(), "a press that never moved keeps nothing");
    settle(&mut rt);
}

#[test]
fn the_full_window_stage_fits_the_room_it_measured() {
    let rt = zoomed();
    let z = rt.state.chat.zoomed_diagram.clone().expect("open");
    assert!(z.viewport.is_some(), "the stage measured the room");
    assert!(z.view.fit() > 0.0 && z.view.fit() <= 1.0);
    assert_eq!(z.view, PanZoom::fitted(z.view.fit()), "an untouched view sits at its fit");
}

#[test]
fn the_full_window_zoom_box_acts_on_its_own_view() {
    let mut rt = zoomed();
    let before = rt.state.chat.zoomed_diagram.as_ref().map(|z| z.view.zoom).expect("open");
    tap(&mut rt, "diagram-zoom-in-diagram-zoom");
    settle(&mut rt);
    let after = rt.state.chat.zoomed_diagram.as_ref().map(|z| z.view.zoom).expect("open");
    assert!(after > before, "Zoom in steps the full-window view: {before} -> {after}");
    assert!(rt.state.chat.diagram_views.is_empty(), "the inline view is untouched");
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
        s.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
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
    assert!(rt.state.chat.mermaid_download.is_none());
    tap(&mut rt, "diagram-zoom-download");
    settle(&mut rt);
    let menu = rt.state.chat.mermaid_download.clone().expect("Download opens its format menu");
    assert_eq!(menu.diagram.key, "diagram-zoom-download");
    assert_eq!(menu.diagram.source, SOURCE);
    // No PNG pick: rune's rasterizer has no fonts, so a raster would drop every label.
    assert!(present(&rt, "chat-mermaid-download-item0"), "SVG shows");
    assert!(present(&rt, "chat-mermaid-download-item1"), "MMD shows");
    assert!(!present(&rt, "chat-mermaid-download-item2"), "no PNG pick until the rasterizer can draw text");
    tap(&mut rt, "chat-mermaid-download-item1");
    settle(&mut rt);
    assert!(rt.state.chat.mermaid_download.is_none(), "a pick closes the menu");
}

#[test]
fn closing_the_zoomed_diagram_lets_its_download_menu_go() {
    let mut rt = zoomed();
    tap(&mut rt, "diagram-zoom-download");
    settle(&mut rt);
    assert!(rt.state.chat.mermaid_download.is_some());
    rt.update_if(|s, _| s.close_top());
    settle(&mut rt);
    let_go(&rt);
    assert!(rt.state.chat.mermaid_download.is_none(), "the zoom-anchored menu goes with it");
}

#[test]
fn a_thread_window_keeps_its_own_chats_diagram() {
    let mut rt = zoomed();
    rt.state.route = crate::Route::ThreadWindow(CHAT.into());
    rt.state.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
    rt.state.chat_changes_tick();
    assert!(rt.state.overlays.is_open(DIAGRAM_ZOOM), "the thread window still shows its chat");
    assert_eq!(rt.state.chat.diagram_session.as_deref(), Some(CHAT));
}

#[test]
fn the_snapshots_page_closes_the_diagram() {
    let mut rt = zoomed();
    rt.state.route = crate::Route::Snapshots;
    rt.state.chat_changes_tick();
    assert!(!rt.state.overlays.is_open(DIAGRAM_ZOOM), "no chat is shown under Snapshots");
    assert!(rt.state.chat.diagram_session.is_none());
}
