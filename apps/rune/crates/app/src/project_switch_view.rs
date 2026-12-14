//! The "Switching project…" pill (React `ProjectSwitchIndicator.tsx`): a status line pinned to
//! the top centre of the workspace, over what shows while the new project loads. It takes no
//! pointer input (`pointer-events-none`).

use rune::{El, row, text};
use theme::Tokens;
use ui::Spinner;
use ui::type_::sans;

use crate::State;
use crate::project_switch::INDICATOR;

/// The pill while a slow switch is pending, else nothing.
pub(crate) fn indicator(s: &State, t: &'static Tokens) -> Option<El> {
    if !s.project_switch.visible || s.project_switch_pending().is_none() {
        return None;
    }
    let c = &t.colors;
    let pill = row()
        .key(INDICATOR)
        .role("status")
        .label("Switching project…")
        .gap(8.0)
        .px(12.0)
        .py(6.0)
        .items_center()
        .radius(ui::paint::PILL)
        .fill(c.card)
        .border(1.0, c.border)
        .child(Spinner::new().size(12.0).decorative().build(c.muted_foreground, false))
        .child(text("Switching project…").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    // `absolute left-1/2 top-3`: pinned across the workspace and centred, 12 px down.
    Some(row().key("project-switch-layer").pin(Some(0.0), Some(12.0), Some(0.0), None).justify_center().child(ui::paint::shadows(pill, &t.shadows.elevation_sm)))
}
