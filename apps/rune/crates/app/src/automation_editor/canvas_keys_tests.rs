//! The editor's keys (`AutomationEditor.tsx:274-283`, `AutomationFlow.tsx:452-462`) and the
//! canvas toolbar (`FlowToolbar.tsx`).

use model::automations::NodeKind;
use rune::{Key, KeyEvent, Mods, Runtime};
use troupe_flow::canvas::{Selection, Tool};

use crate::State;
use crate::automations_tests::{answer_all, host, on_alpha};
use crate::tests::{present, tap};

fn runtime() -> Runtime<State> {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    // A press on the canvas gives the editor the keys, as React's capture handler does.
    let (x, y) = rt.find("automation-editor-canvas").expect("canvas");
    rt.pointer_down(x - 300.0, y + 200.0);
    rt.pointer_up(x - 300.0, y + 200.0);
    step(&mut rt);
    rt
}

fn step(rt: &mut Runtime<State>) {
    rt.invalidate();
    let at = rt.state.now + 0.05;
    rt.state.now = at;
    rt.frame(at);
    rt.frame(at + 0.016);
}

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    step(rt);
}

fn cmd(shift: bool) -> Mods {
    Mods {
        cmd: true,
        ctrl: true,
        shift,
        ..Mods::default()
    }
}

fn pending(rt: &Runtime<State>) -> usize {
    rt.state
        .session.automations
        .editor
        .as_ref()
        .unwrap()
        .draft
        .pending
        .len()
}

#[test]
fn mod_z_undoes_and_shift_mod_z_or_mod_y_redo() {
    let mut rt = runtime();
    rt.update_if(|s, _| {
        s.automation_request_add_at_centre();
        s.automation_add(NodeKind::Wait);
        true
    });
    step(&mut rt);
    assert_eq!(pending(&rt), 1);
    press(&mut rt, Key::Command('z'), cmd(false));
    assert_eq!(pending(&rt), 0, "Mod+Z undoes");
    press(&mut rt, Key::Command('z'), cmd(true));
    assert_eq!(pending(&rt), 1, "Shift+Mod+Z redoes");
    press(&mut rt, Key::Command('z'), cmd(false));
    press(&mut rt, Key::Command('y'), cmd(false));
    assert_eq!(pending(&rt), 1, "Mod+Y redoes");
    let alt = Mods {
        alt: true,
        ..cmd(false)
    };
    press(&mut rt, Key::Command('z'), alt);
    assert_eq!(pending(&rt), 1, "Alt turns the chord into someone else's");
}

#[test]
fn delete_and_backspace_remove_the_selection() {
    let mut rt = runtime();
    rt.state.session.automations.editor.as_mut().unwrap().flow.selection =
        Some(Selection::Card("post".into()));
    press(&mut rt, Key::Delete, Mods::default());
    let graph = |rt: &Runtime<State>| {
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .draft
            .doc
            .graph
            .clone()
    };
    assert!(graph(&rt).node("post").is_none());
    rt.state.session.automations.editor.as_mut().unwrap().flow.selection =
        Some(Selection::Wire("check:true->shape".into()));
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(
        !graph(&rt)
            .edges
            .iter()
            .any(|e| e.key() == "check:true->shape")
    );
    // A box of cards goes at once; the trigger never does.
    rt.state.session.automations.editor.as_mut().unwrap().flow.selection = Some(Selection::Cards(vec![
        "trigger".into(),
        "shape".into(),
        "alert".into(),
    ]));
    press(&mut rt, Key::Delete, Mods::default());
    assert!(graph(&rt).node("shape").is_none() && graph(&rt).node("alert").is_none());
}

#[test]
fn keys_typed_into_an_inspector_field_stay_the_fields() {
    let mut rt = runtime();
    rt.update_if(|s, _| {
        s.automation_request_add_at_centre();
        s.automation_add(NodeKind::Wait);
        true
    });
    step(&mut rt);
    tap(&mut rt, "automation-field-label");
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .draft
            .doc
            .graph
            .node("wait")
            .is_some(),
        "Backspace edits the name, not the canvas"
    );
}

#[test]
fn escape_closes_the_add_menu() {
    let mut rt = runtime();
    tap(&mut rt, "automation-add-step");
    assert!(present(&rt, "automation-add-menu"));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .adding
            .is_none()
    );
}

#[test]
fn the_toolbar_fits_zooms_and_switches_tools() {
    let mut rt = runtime();
    for key in [
        "automation-add-step",
        "automation-tool-select",
        "automation-tool-pan",
        "automation-fit",
        "automation-zoom-in",
        "automation-zoom-out",
        "automation-undo",
        "automation-redo",
        "automation-delete-selection",
    ] {
        assert!(present(&rt, key), "{key}");
    }
    let zoom = |rt: &Runtime<State>| {
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .flow
            .camera
            .zoom
            .get()
    };
    let before = zoom(&rt);
    tap(&mut rt, "automation-zoom-in");
    assert!((zoom(&rt) - (before * 1.2).min(2.0)).abs() < 1e-4);
    tap(&mut rt, "automation-zoom-out");
    assert!((zoom(&rt) - before).abs() < 1e-4);
    tap(&mut rt, "automation-fit");
    assert!(zoom(&rt) <= 1.0);
    tap(&mut rt, "automation-tool-pan");
    assert_eq!(
        rt.state.session.automations.editor.as_ref().unwrap().flow.tool,
        Tool::Pan
    );
    tap(&mut rt, "automation-tool-select");
    assert_eq!(
        rt.state.session.automations.editor.as_ref().unwrap().flow.tool,
        Tool::Select
    );
}

#[test]
fn the_view_only_diagram_has_the_diagram_view_toolbar() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    // Tall enough that the diagram's bottom edge, where the bar sits, is on screen.
    let mut rt = Runtime::new(s, crate::view, (1280.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    for key in [
        "automation-diagram-toolbar",
        "automation-diagram-fit",
        "automation-diagram-zoom-in",
        "automation-diagram-zoom-out",
    ] {
        assert!(present(&rt, key), "{key}");
    }
    // View mode has no editing tools.
    assert!(!present(&rt, "automation-add-step") && !present(&rt, "automation-undo"));
    let before = rt.state.session.automations.diagram.camera.zoom.get();
    tap(&mut rt, "automation-diagram-zoom-out");
    let after = rt.state.session.automations.diagram.camera.zoom.get();
    assert!(
        (after - (before / 1.2).max(0.2)).abs() < 1e-4,
        "{before} -> {after}"
    );
}

#[test]
fn the_phone_editor_keeps_add_fit_undo_redo_and_delete() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    let mut rt = Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    for key in [
        "automation-add-step",
        "automation-fit",
        "automation-undo",
        "automation-redo",
        "automation-delete-selection",
    ] {
        assert!(present(&rt, key), "{key}");
    }
    for key in [
        "automation-tool-select",
        "automation-tool-pan",
        "automation-zoom-in",
        "automation-zoom-out",
    ] {
        assert!(!present(&rt, key), "{key} is desktop-only");
    }
}

/// The control that had the keyboard can go away: the add menu closes on a pick, and Undo turns off after the last step.
/// The undo keys must still reach the editor then, without a click on the canvas first.
#[test]
fn undo_and_redo_keys_work_after_the_focused_control_goes_away() {
    let mut rt = runtime();
    tap(&mut rt, "automation-add-step");
    tap(&mut rt, "automation-add-wait");
    step(&mut rt);
    assert!(!present(&rt, "automation-add-menu"), "the pick closes the menu");
    assert_eq!(pending(&rt), 1, "the step is added");
    press(&mut rt, Key::Command('z'), cmd(false));
    assert_eq!(pending(&rt), 0, "Mod+Z undoes right after the pick");
    press(&mut rt, Key::Command('z'), cmd(true));
    assert_eq!(pending(&rt), 1, "Shift+Mod+Z redoes");

    tap(&mut rt, "automation-undo");
    step(&mut rt);
    let undo = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("automation-undo")).expect("Undo");
    assert!(undo.disabled && pending(&rt) == 0, "nothing is left to undo, so Undo turns off under the focus");
    press(&mut rt, Key::Command('y'), cmd(false));
    assert_eq!(pending(&rt), 1, "Mod+Y redoes all the same");
}
