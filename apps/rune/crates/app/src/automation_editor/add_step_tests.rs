//! Adding a step (`AddNodeMenu.tsx`, `CardNodeView.tsx`, `PortEdgeView.tsx`, `FlowToolbar.tsx`):
//! the toolbar "+", the "+" on an open output, the "+" on an edge, and the menu's search.

use model::automations::{Edge, NodeKind, Port};
use rune::Runtime;

use crate::State;
use crate::automations_tests::{answer_all, host, on_alpha};
use crate::tests::{present, tap};

fn editing() -> State {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s
}

fn graph(s: &State) -> &model::automations::Graph {
    &s.session.automations
        .editor
        .as_ref()
        .expect("editor")
        .draft
        .doc
        .graph
}

fn has(s: &State, from: &str, port: Port, to: &str) -> bool {
    graph(s).edges.contains(&Edge {
        from: from.to_owned(),
        port,
        to: to.to_owned(),
    })
}

fn drawn(s: &State, id: &str) -> model::automations::NodePosition {
    let ed = s.session.automations.editor.as_ref().unwrap();
    model::automations::layout::place_nodes(&ed.draft.doc.graph, &ed.draft.layout)[id]
}

fn runtime(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn redraw(rt: &mut Runtime<State>) {
    rt.invalidate();
    let at = rt.state.now + 0.05;
    rt.state.now = at;
    rt.frame(at);
    rt.frame(at + 0.016);
}

#[test]
fn the_toolbar_plus_adds_an_unconnected_step_at_the_canvas_centre() {
    // `addAtCentre`: the free spot under the canvas centre, hanging off nothing.
    let mut s = editing();
    let ed = s.session.automations.editor.as_mut().unwrap();
    ed.flow.size = [800.0, 600.0];
    ed.flow.camera.set([0.0, 0.0], 1.0);
    s.automation_request_add_at_centre();
    assert!(
        s.session.automations.editor.as_ref().unwrap().adding.is_some(),
        "the menu opens"
    );
    s.automation_add(NodeKind::Wait);
    assert!(
        s.session.automations.editor.as_ref().unwrap().adding.is_none(),
        "a pick closes it"
    );
    assert!(
        !graph(&s)
            .edges
            .iter()
            .any(|e| e.from == "wait" || e.to == "wait"),
        "{:?}",
        graph(&s).edges
    );
    let at = drawn(&s, "wait");
    assert_eq!(at.x, 400.0 - 96.0, "centred across");
    assert!(at.y >= 300.0 - 32.0, "at or below the centre: {at:?}");
}

#[test]
fn a_cards_plus_adds_a_step_chained_after_that_port() {
    let mut s = editing();
    let post = drawn(&s, "post");
    s.automation_request_add_after("post", Port::Out, [0.0, 0.0]);
    s.automation_add(NodeKind::Fail);
    assert!(has(&s, "post", Port::Out, "fail"));
    let at = drawn(&s, "fail");
    assert_eq!(at.x, post.x + 192.0 + 80.0, "CHAIN_GAP right of the source");
    let ed = s.session.automations.editor.as_ref().unwrap();
    assert_eq!(
        ed.inspected.as_deref(),
        Some("fail"),
        "the desktop inspects the new step"
    );
}

#[test]
fn an_edges_plus_splits_it_around_the_new_step_and_offers_no_dead_end() {
    let mut s = editing();
    s.automation_request_insert("shape:out->post", [100.0, 100.0], [0.0, 0.0]);
    let groups = s.automation_add_groups();
    assert!(
        !groups
            .iter()
            .any(|(_, kinds)| kinds.contains(&NodeKind::Fail)),
        "a split step must pass the run on"
    );
    s.automation_add(NodeKind::Wait);
    assert!(has(&s, "shape", Port::Out, "wait"));
    assert!(has(&s, "wait", Port::Out, "post"));
    assert!(!has(&s, "shape", Port::Out, "post"));
    // `insertOn` puts the card's input port on the edge's middle.
    let at = drawn(&s, "wait");
    assert_eq!(
        (at.x, at.y),
        (
            (100.0f32 - 96.0).into(),
            (100.0 - model::automations::layout::INPUT_PORT_Y).round()
        )
    );
}

#[test]
fn enter_in_the_search_takes_the_top_match_and_nothing_matching_says_so() {
    let mut s = editing();
    s.automation_request_add_at_centre();
    s.session.automations.editor.as_mut().unwrap().add_query = rune::TextEdit::new("zzz");
    assert!(s.automation_add_groups().is_empty());
    s.automation_add_top();
    assert!(
        s.session.automations.editor.as_ref().unwrap().adding.is_some(),
        "nothing to take"
    );
    s.session.automations.editor.as_mut().unwrap().add_query = rune::TextEdit::new(" WAI");
    s.automation_add_top();
    assert!(graph(&s).node("wait").is_some());
    let ed = s.session.automations.editor.as_ref().unwrap();
    assert!(
        ed.adding.is_none() && ed.add_query.text.is_empty(),
        "a pick clears the search"
    );
}

#[test]
fn the_menu_draws_its_search_and_the_empty_state() {
    let mut rt = runtime(editing());
    tap(&mut rt, "automation-add-step");
    assert!(present(&rt, "automation-add-menu"));
    assert!(present(&rt, "automation-add-search"), "Search steps");
    assert!(present(&rt, "automation-add-wait"));
    // The rows show under the search band, `max-h-80` of them, inside the menu.
    let menu = rt.presented("automation-add-menu").expect("menu").0;
    assert!(menu[3] >= 40.0 + 320.0, "the menu is {}px tall", menu[3]);
    let http = rt.presented("automation-add-http").expect("HTTP row").0;
    assert!(
        http[1] >= menu[1] + 40.0 && http[1] + http[3] <= menu[1] + menu[3],
        "the first row {http:?} shows inside the menu {menu:?}"
    );
    rt.state.session.automations.editor.as_mut().unwrap().add_query = rune::TextEdit::new("zzz");
    redraw(&mut rt);
    assert!(present(&rt, "automation-add-empty"), "No step matches.");
    assert!(!present(&rt, "automation-add-wait"));
}

#[test]
fn open_outputs_and_a_selected_edge_draw_their_plus() {
    let mut rt = runtime(editing());
    // `post` has nothing after it; `trigger` already leads to `fetch`; `error` never offers one.
    assert!(present(&rt, "automation-add-after-post-out"));
    assert!(present(&rt, "automation-add-after-check-false"));
    assert!(!present(&rt, "automation-add-after-trigger-out"));
    assert!(!present(&rt, "automation-add-after-extract-error"));
    assert!(!present(&rt, "automation-insert-shape:out->post"));
    tap(&mut rt, "automation-editor-canvas-wire-shape:out->post");
    assert!(present(&rt, "automation-insert-shape:out->post"));
    tap(&mut rt, "automation-insert-shape:out->post");
    assert!(
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .adding
            .is_some()
    );
    redraw(&mut rt);
    assert!(present(&rt, "automation-add-menu"));
}

#[test]
fn typing_right_after_the_menu_opens_goes_to_the_search() {
    // `autoFocus`: the menu opens on purpose, so typing filters at once.
    let mut rt = runtime(editing());
    tap(&mut rt, "automation-add-step");
    redraw(&mut rt);
    for ch in "zzz".chars() {
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(ch.to_string()),
            mods: rune::Mods::default(),
        });
    }
    redraw(&mut rt);
    let ed = rt.state.session.automations.editor.as_ref().unwrap();
    assert_eq!(ed.add_query.text, "zzz");
    assert!(present(&rt, "automation-add-empty"));
}
