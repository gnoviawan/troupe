//! The canvas toolbar (`FlowToolbar.tsx`), bottom centre over the canvas. View mode is the
//! "Diagram view" toolbar: Fit to view, Zoom in and Zoom out. The editor's "Canvas tools"
//! add the "+", the Select and Pan tools (desktop), Undo, Redo and Delete selected; the phone
//! keeps "+", Fit to view, Undo, Redo and Delete.

use ui::glass::Float as _;
use rune::{El, row};
use theme::Tokens;
use troupe_flow::canvas::{FlowState, Selection, Tool};
use ui::automations::glyph;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::automation_editor::EditorUi;

pub(crate) type FlowLens = fn(&mut State) -> &mut FlowState;

/// One ghost icon button (`size="icon-sm"`, `touch` and `w-11` on the phone); a pressed
/// tool wears the keycap.
fn control(phone: bool, glyph_name: &str, label: &str) -> Button {
    Button::icon_only(
        glyph(glyph_name),
        label,
        if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::IconSm
        },
    )
    .variant(ButtonVariant::Ghost)
}

fn built(t: &Tokens, phone: bool, button: Button, key: String) -> El {
    let el = button.build(t).key(key);
    if phone { el.w(44.0) } else { el }
}

fn pressed(t: &Tokens, phone: bool, glyph_name: &str, label: &str, key: String, on: bool) -> El {
    let mut button = control(phone, glyph_name, label);
    if on {
        button = button.fill(t.colors.keycap_fill).ink(t.colors.foreground);
    }
    let el = built(t, phone, button, key).checked(on);
    if on {
        ui::paint::shadows(el, &t.shadows.keycap_shadow)
    } else {
        el
    }
}

/// Fit to view, Zoom in and Zoom out for the canvas `lens` reaches, keyed `{prefix}-fit`,
/// `{prefix}-zoom-in` and `{prefix}-zoom-out`; `fit_only` keeps just the first.
pub(crate) fn view_controls(
    t: &Tokens,
    prefix: &str,
    lens: FlowLens,
    phone: bool,
    fit_only: bool,
) -> Vec<El> {
    let fit = built(
        t,
        phone,
        control(phone, "Maximize2", "Fit to view"),
        format!("{prefix}-fit"),
    )
    .on_press(move |s: &mut State| {
        let flow = lens(s);
        if let Some(content) = flow.content {
            flow.camera.fit(content, flow.size);
        }
    });
    if fit_only {
        return vec![fit];
    }
    let zoom_in = built(
        t,
        phone,
        control(phone, "ZoomIn", "Zoom in"),
        format!("{prefix}-zoom-in"),
    )
    .on_press(move |s: &mut State| {
        let flow = lens(s);
        flow.camera.zoom_in(flow.size);
    });
    let zoom_out = built(
        t,
        phone,
        control(phone, "ZoomOut", "Zoom out"),
        format!("{prefix}-zoom-out"),
    )
    .on_press(move |s: &mut State| {
        let flow = lens(s);
        flow.camera.zoom_out(flow.size);
    });
    vec![fit, zoom_in, zoom_out]
}

/// The floating bar: groups split by a hairline, `bottom-3` and centred.
fn shell(t: &Tokens, key: &str, label: &str, groups: Vec<Vec<El>>) -> El {
    let c = &t.colors;
    let mut bar = row()
        .key(key.to_owned())
        .role("toolbar")
        .label(label.to_owned())
        .gap(2.0)
        .padding(4.0)
        .radius(12.0)
        .border(1.0, c.border)
        .float_fill(t, c.popover)
        .items_center();
    for (i, group) in groups.into_iter().filter(|g| !g.is_empty()).enumerate() {
        let mut part = row().gap(2.0).items_center().children(group);
        if i > 0 {
            part = part.pl(2.0).border_sides([0.0, 0.0, 0.0, 1.0], c.border);
        }
        bar = bar.child(part);
    }
    let bar = ui::paint::shadows(bar, &t.shadows.elevation_lg);
    row()
        .pin(Some(0.0), None, Some(0.0), Some(12.0))
        .justify_center()
        .child(bar)
}

/// The view-only canvas's bar (`aria-label="Diagram view"`).
pub(crate) fn diagram_toolbar(t: &Tokens, prefix: &str, lens: FlowLens, phone: bool) -> El {
    shell(
        t,
        &format!("{prefix}-toolbar"),
        "Diagram view",
        vec![view_controls(t, prefix, lens, phone, false)],
    )
}

fn editor_lens(s: &mut State) -> &mut FlowState {
    &mut s
        .session.automations
        .editor
        .as_mut()
        .expect("the editor is open")
        .flow
}

/// The editor's bar (`aria-label="Canvas tools"`).
pub(crate) fn editor_toolbar(t: &Tokens, ed: &EditorUi, phone: bool) -> El {
    let deletable = match &ed.flow.selection {
        Some(Selection::Card(id)) => id != model::automations::TRIGGER,
        Some(Selection::Cards(ids)) => ids.iter().any(|id| id != model::automations::TRIGGER),
        Some(Selection::Wire(_)) => true,
        None => false,
    };
    let locked = ed.saving;
    let add = built(
        t,
        phone,
        control(phone, "Plus", "Add a step").disabled(locked),
        "automation-add-step".to_owned(),
    )
    .on_press(move |s: &mut State| {
        let open = s
            .session.automations
            .editor
            .as_ref()
            .is_some_and(|e| e.adding.as_ref().is_some_and(|r| r.anchor.is_none()));
        if open {
            s.automation_close_add();
        } else {
            s.automation_request_add_at_centre();
            s.automation_add_on_phone(phone);
        }
    });
    let mut first = vec![add];
    if !phone {
        let tool = ed.flow.tool;
        first.push(
            pressed(
                t,
                phone,
                "MousePointer2",
                "Select",
                "automation-tool-select".into(),
                tool == Tool::Select,
            )
            .on_press(|s: &mut State| editor_lens(s).tool = Tool::Select),
        );
        first.push(
            pressed(
                t,
                phone,
                "Hand",
                "Pan",
                "automation-tool-pan".into(),
                tool == Tool::Pan,
            )
            .on_press(|s: &mut State| editor_lens(s).tool = Tool::Pan),
        );
    }
    let history = vec![
        built(
            t,
            phone,
            control(phone, "Undo2", "Undo").disabled(locked || ed.draft.undo.is_empty()),
            "automation-undo".into(),
        )
        .on_press(|s: &mut State| s.automation_undo()),
        built(
            t,
            phone,
            control(phone, "Redo2", "Redo").disabled(locked || ed.draft.redo.is_empty()),
            "automation-redo".into(),
        )
        .on_press(|s: &mut State| s.automation_redo()),
    ];
    let delete = vec![
        built(
            t,
            phone,
            control(phone, "Trash2", "Delete selected").disabled(locked || !deletable),
            "automation-delete-selection".into(),
        )
        .on_press(|s: &mut State| s.automation_delete_selected()),
    ];
    shell(
        t,
        "automation-canvas-tools",
        "Canvas tools",
        vec![
            first,
            view_controls(t, "automation", editor_lens, phone, phone),
            history,
            delete,
        ],
    )
}
