//! The workspace shell's parts (`components/shell/`): the rail, the main area's top row, the
//! side panel and the tool strip, at the redesign's metrics (the browser's computed rects of
//! the web client at 1280x800). Each builder returns the element without handlers; the app
//! adds keys, presses and drags.
//!
//! The desktop frame is rail | main area | side panel | tool strip, edge to edge on the
//! background surface, split by hairlines. The rail header, the main area's top row and the
//! side panel header share one 44 px top row, and one hairline runs under it from the rail to
//! the tool strip. Where it is the window's titlebar (Windows), the
//! caption buttons sit over the tool strip's top and the row left of the strip ends with
//! [`controls_inset`].

mod parts;
mod rail;
mod rail_marks;

pub use parts::{
    TROUPE_MARK, caption_band, caption_height, caption_width, controls_inset, launcher_heading, launcher_question, panel_header, panel_header_badge,
    panel_skeleton, resize_handle, sync_caption, tool_button, tool_button_toned, top_row,
};
pub use rail_marks::{Cutout, agent_stack, chat_status_dot, crash_mark, needs_you_pill, phone_chat_status, rail_chat_trail, running_mark, status_dot_fill};
pub use rail::{
    TRAFFIC_LIGHT_GAP, age_ink, nav_row, ProjectFace, project_avatar_fill, project_color, project_monogram, project_monogram_size, project_tile,
    RowActions, project_row, rail_button, rail_header, rail_header_row, row_ink, section_divider, section_fold_header, section_header, section_toggle,
};

/// Height of the shared top row (`h-11`).
pub const TOP_ROW: f32 = 44.0;
/// Width of the tool strip on the window's right edge.
pub const TOOL_STRIP: f32 = 44.0;
/// Width of the collapsed rail (`w-14`): the icon column sits at x = 28 in both densities.
pub const COLLAPSED_RAIL: f32 = 56.0;
/// macOS: where the close button sits (`trafficLightPosition`), in points from the window's
/// top-left. Rune takes `y` as the button's top, so 15 centres AppKit's 14 pt buttons on the
/// 44 pt top row (y = 22), the line of the Troupe mark and the rail toggle. x = 22 mirrors the
/// toggle's 23 pt from the rail's right edge.
pub const TRAFFIC_LIGHTS: (f32, f32) = (22.0, (TOP_ROW - 14.0) / 2.0);

/// The titlebar the macOS window draws: the shell's top row, with the traffic lights at
/// [`TRAFFIC_LIGHTS`]. The view sets it with `controls(false)` to hide them.
pub fn mac_titlebar() -> rune::Titlebar {
    rune::Titlebar::new(TOP_ROW).traffic_lights(TRAFFIC_LIGHTS.0, TRAFFIC_LIGHTS.1)
}

/// Below this window width the web client shows its phone shell (`MOBILE_WEB_SHELL_MAX_PX`).
pub const PHONE_MAX_WIDTH: f32 = 767.0;

#[cfg(test)]
mod tests;
