//! The Glass appearance settings (`settings/app` `glass`, `glassOpacity`) and what this window
//! can draw of them. The look itself is `ui::glass`.
//!
//! An experiment of this client: neither key is in the defaults the React client shares, which
//! keeps keys it does not know.

use rune::{Cx, El, Tx, WindowBackdrop, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::glass::{Glass, OPACITY_DEFAULT, OPACITY_MAX, OPACITY_MIN};
use ui::settings::{card, described, setting, switch_row_with};
use ui::type_::TEXT_XS_MEDIUM;

use crate::State;

const ON: &str = "glass";
const OPACITY: &str = "glassOpacity";

#[derive(Default)]
pub struct GlassUi {
    /// The opacity under a drag of the slider, in percent, before its release saves it.
    drag: Option<f64>,
    /// What the window was last asked for: glass on or off.
    asked: Option<bool>,
    /// The look the last build drew, so a change is logged once.
    drawn: std::cell::Cell<Glass>,
}

impl State {
    pub(crate) fn glass_setting(&self) -> bool {
        self.settings.get(ON) == &Value::Bool(true)
    }

    /// The window tint's opacity in percent.
    pub(crate) fn glass_opacity(&self) -> f64 {
        let saved = || self.settings.get(OPACITY).as_f64().filter(|n| n.is_finite());
        self.glass.drag.or_else(saved).unwrap_or(OPACITY_DEFAULT).clamp(OPACITY_MIN, OPACITY_MAX)
    }

    /// Light themes stay solid.
    fn glass_wanted(&self) -> bool {
        self.glass_setting() && self.tokens().dark
    }

    /// Sets the look for this build. The phone layout stays solid, and so does everything while
    /// the system asks for less transparency.
    pub(crate) fn glass_sync(&self, cx: &Cx<State>, phone: bool) {
        let on = self.glass_wanted() && !phone && !cx.system_reduced_transparency();
        // The macOS windows are always transparent, and their root carries the material.
        // Elsewhere the system says whether it took the backdrop.
        let desktop = on && (cfg!(target_os = "macos") || cx.window_backdrop().is_active());
        let look = Glass { on, desktop, opacity: (self.glass_opacity() / 100.0) as f32 };
        let was = self.glass.drawn.replace(look);
        if (was.on, was.desktop) != (on, desktop) {
            log::info!("[glass] surfaces {}, desktop behind the window: {desktop}", if on { "glass" } else { "solid" });
        }
        ui::glass::sync(look);
    }

    /// Asks the system for the window's backdrop when the setting or the theme changes it.
    pub(crate) fn glass_tick(&mut self, tx: &mut Tx) {
        let wanted = self.glass_wanted();
        if self.glass.asked.unwrap_or(false) == wanted {
            return;
        }
        self.glass.asked = Some(wanted);
        if cfg!(target_os = "macos") {
            // The material follows the window's appearance, not the app's theme.
            tx.set_color_scheme(if wanted { rune::ColorScheme::Dark } else { rune::ColorScheme::System });
        }
        if cfg!(target_os = "windows") {
            log::info!("[glass] asking Windows for {} backdrop", if wanted { "the Acrylic" } else { "no" });
            tx.set_window_backdrop(if wanted { WindowBackdrop::Acrylic } else { WindowBackdrop::None });
        }
    }
}

/// Settings → Experimental: the Glass switch and its opacity. Light themes and the phone layout
/// stay solid, so there the controls keep their values and say why they are off.
pub(crate) fn settings_group(s: &State, t: &'static Tokens) -> El {
    let phone = !s.rail.drag.desktop.get();
    let on = s.glass_setting();
    let usable = t.dark && !phone;
    let desktop = cfg!(any(target_os = "macos", target_os = "windows"));
    let about = if phone {
        "Not available on this screen size."
    } else if !t.dark {
        "Available with a dark theme."
    } else if desktop {
        "Show the blurred desktop through the window, and frost menus and dialogs."
    } else {
        "Frost menus, dialogs and the composer. The window itself stays solid here."
    };
    let toggle = switch_row_with(t, "glass", "Glass", about, on, !usable, move |e| {
        e.on_press(move |s: &mut State| s.set_setting(ON, json!(!on)))
    });
    let opacity = s.glass_opacity();
    let track = rune_kit::Slider::new("glass-opacity-slider", opacity as f32)
        .range(OPACITY_MIN as f32..=OPACITY_MAX as f32)
        .step(1.0)
        .keyboard_step(5.0)
        .label("Glass opacity")
        .hide_label()
        .value_text(format!("{opacity:.0}%"))
        .width(160.0)
        .control_size(if ui::pointer::coarse() { rune_kit::ControlSize::ExtraLarge } else { rune_kit::ControlSize::Small })
        .disabled(!(usable && on && desktop))
        .on_change(|s: &mut State, at: f32, done| {
            let at = f64::from(at).round();
            s.glass.drag = (!done).then_some(at);
            if done {
                s.set_setting(OPACITY, json!(at));
            }
        })
        .build(theme::kit(&t.family, t.dark));
    let value = text(format!("{opacity:.0}%")).font(TEXT_XS_MEDIUM).color(t.colors.foreground).single_line().a11y_hidden();
    let control = row().gap(12.0).items_center().child(track).child(row().w(36.0).justify_end().child(value));
    let about = if desktop { "How much of the desktop the window covers." } else { "Applies to the macOS and Windows apps." };
    let rows = vec![toggle, setting(t, "glass-opacity", "Glass opacity", about, Some(control))];
    described(t, "experimental-glass", "Appearance", "Applies to the Rune client on every device.", vec![], vec![card(t, "experimental-glass-card", rows)])
}

#[cfg(test)]
#[path = "glass_tests.rs"]
mod tests;
