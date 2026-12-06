use model::workspace::Position;

use super::*;

struct Counter(u32);

impl model::Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn geometry() -> Geometry {
    Geometry {
        contents: vec![("left".into(), [0.0, 40.0, 400.0, 400.0])],
        bars: vec![("left".into(), [0.0, 0.0, 400.0, 40.0])],
        tabs: Vec::new(),
    }
}

fn workspace() -> Workspace {
    Workspace::new(Box::new(Counter(0)))
}

#[test]
fn a_press_that_never_passes_the_slop_places_nothing() {
    let mut ws = workspace();
    ws.begin_chat_drag("c", [10.0, 10.0]);
    assert!(!ws.move_chat_drag([390.0, 240.0], [3.9, 3.9], &geometry()), "under the slop");
    assert_eq!(ws.drop_target(), None, "no overlay before the drag starts");
    assert_eq!(ws.dragged_chat(), None);
    assert_eq!(ws.end_chat_drag(false), None);
}

#[test]
fn an_edge_splits_the_centre_and_a_tab_bar_take_the_chat_into_the_pane() {
    for (point, position) in [
        ([390.0, 240.0], Position::Right),
        ([10.0, 240.0], Position::Left),
        ([200.0, 50.0], Position::Top),
        ([200.0, 430.0], Position::Bottom),
        ([200.0, 240.0], Position::Center),
        ([200.0, 20.0], Position::Center),
    ] {
        let mut ws = workspace();
        ws.begin_chat_drag("c", [10.0, 10.0]);
        assert!(ws.move_chat_drag(point, [40.0, 0.0], &geometry()), "the move that starts the drag");
        assert!(!ws.move_chat_drag(point, [41.0, 0.0], &geometry()), "only once");
        assert_eq!(ws.dragged_chat(), Some("c"));
        assert!(matches!(ws.drop_target(), Some(Some(_))), "{point:?}: a target lights up");
        assert_eq!(ws.end_chat_drag(false), Some(("c".into(), "left".into(), position)), "{point:?}");
        assert!(ws.chat_drag.is_none());
    }
}

#[test]
fn a_cancel_or_a_drop_off_the_panes_places_nothing() {
    let mut ws = workspace();
    ws.begin_chat_drag("c", [10.0, 10.0]);
    ws.move_chat_drag([200.0, 240.0], [40.0, 0.0], &geometry());
    assert_eq!(ws.end_chat_drag(true), None, "cancelled");
    assert!(ws.chat_drag.is_none());

    ws.begin_chat_drag("c", [10.0, 10.0]);
    ws.move_chat_drag([600.0, 240.0], [40.0, 0.0], &geometry());
    assert_eq!(ws.drop_target(), Some(None), "moving over nothing");
    assert_eq!(ws.end_chat_drag(false), None);
}

#[test]
fn a_fullscreen_pane_takes_no_zone_but_its_tab_bar_still_does() {
    let mut ws = workspace();
    let pane = ws.tree().active_pane_id.clone();
    ws.store.tree.fullscreen_pane_id = Some(pane.clone());
    let g = Geometry {
        contents: vec![(pane.clone(), [0.0, 40.0, 400.0, 400.0])],
        bars: vec![(pane.clone(), [0.0, 0.0, 400.0, 40.0])],
        tabs: Vec::new(),
    };
    ws.begin_chat_drag("c", [10.0, 10.0]);
    ws.move_chat_drag([200.0, 240.0], [40.0, 0.0], &g);
    assert_eq!(ws.drop_target(), Some(None));
    ws.move_chat_drag([200.0, 20.0], [40.0, 0.0], &g);
    assert_eq!(ws.end_chat_drag(false), Some(("c".into(), pane, Position::Center)));
}

#[test]
fn the_slop_is_rune_click_slop_per_axis_not_the_diagonal() {
    // (3.5, 3.5) travels 4.95 pt, but rune still counts that release as a click: no drag.
    for travel in [[3.5, 3.5], [4.0, 0.0], [0.0, -4.0], [-4.0, 4.0]] {
        let mut ws = workspace();
        ws.begin_chat_drag("c", [10.0, 10.0]);
        assert!(!ws.move_chat_drag([390.0, 240.0], travel, &geometry()), "{travel:?} is still a click");
        assert_eq!(ws.dragged_chat(), None);
        assert_eq!(ws.end_chat_drag(false), None);
    }
    for travel in [[4.5, 0.0], [0.0, -4.5], [5.0, 1.0]] {
        let mut ws = workspace();
        ws.begin_chat_drag("c", [10.0, 10.0]);
        assert!(ws.move_chat_drag([390.0, 240.0], travel, &geometry()), "{travel:?} drags");
    }
}
