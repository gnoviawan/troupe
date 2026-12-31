//! The Glass appearance settings (`settings/app` `glass`, `glassOpacity`) and what this window
//! can draw of them. The look itself is `ui::glass`.
//!
//! Neither key is in the defaults the React client shares: it keeps keys it does not know, and an
//! unset `glass` follows its `translucentRail`, so turning that on carries over.

use rune::{Cx, Tx, WindowBackdrop};
use serde_json::Value;
use ui::glass::{Glass, OPACITY_DEFAULT, OPACITY_MAX, OPACITY_MIN};

use crate::State;

pub(crate) const ON: &str = "glass";
pub(crate) const OPACITY: &str = "glassOpacity";

#[derive(Default)]
pub struct GlassUi {
    /// The opacity under a drag of the slider, in percent, before its release saves it.
    pub(crate) drag: Option<f64>,
    /// What the window was last asked for: glass on or off.
    asked: Option<bool>,
    /// The look the last build drew, so a change is logged once.
    drawn: std::cell::Cell<Glass>,
}

impl State {
    pub(crate) fn glass_setting(&self) -> bool {
        match self.settings.get(ON) {
            Value::Bool(on) => *on,
            _ => self.settings.get("translucentRail") == &Value::Bool(true),
        }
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

#[cfg(test)]
#[path = "glass_tests.rs"]
mod tests;
