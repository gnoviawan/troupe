//! `Spinner` (`components/ui/spinner.tsx`): the comet ring, a full ring that fades into its tail
//! with a dot at its head, one lap every `--duration-very-slow` (500 ms). Reduced motion holds it
//! still: the spinner reads the window's setting itself ([`crate::motion::reduced_motion`]), so no
//! caller has to remember to pass it. The ring is drawn
//! from short arcs whose opacity climbs to the head, as the CSS conic gradient does.

use std::sync::OnceLock;

use rune::{El, Icon, LoopSpec, icon};
use theme::Tokens;

/// One lap in seconds when no tokens are given: `--duration-very-slow` (500 ms) in every theme.
/// [`Spinner::tokens`] reads the token itself.
pub const LAP_S: f64 = 0.5;

/// Arcs in the tail: enough that neighbours differ by under 2 % opacity.
const ARCS: usize = 60;

fn comet() -> &'static Icon {
    static ICON: OnceLock<Icon> = OnceLock::new();
    ICON.get_or_init(|| {
        // A 100-unit box; the stroke is 12 % of the diameter, centred on the ring.
        let stroke = 12.0_f32;
        let r = 50.0 - stroke / 2.0;
        let mut body = String::from(r#"<g fill="none" stroke="currentColor">"#);
        for i in 0..ARCS {
            let a0 = i as f32 / ARCS as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / ARCS as f32 * std::f32::consts::TAU + 0.01;
            let point = |a: f32| (50.0 + r * a.sin(), 50.0 - r * a.cos());
            let (x0, y0) = point(a0);
            let (x1, y1) = point(a1);
            let alpha = (i as f32 + 0.5) / ARCS as f32;
            body.push_str(&format!(
                r#"<path d="M{x0:.3} {y0:.3}A{r} {r} 0 0 1 {x1:.3} {y1:.3}" stroke-width="{stroke}" stroke-opacity="{alpha:.3}"/>"#
            ));
        }
        body.push_str(&format!(
            r#"</g><circle cx="50" cy="{}" r="{}" fill="currentColor"/>"#,
            stroke / 2.0,
            stroke / 2.0
        ));
        Icon {
            name: "TroupeComet",
            view: 100.0,
            body: Box::leak(body.into_boxed_str()),
        }
    })
}

pub struct Spinner {
    size: f32,
    label: Option<String>,
    lap: f64,
}

impl Spinner {
    /// A 16 px spinner announced as "Loading".
    pub fn new() -> Spinner {
        Spinner {
            size: 16.0,
            label: Some("Loading".into()),
            lap: LAP_S,
        }
    }

    /// One lap every `t.numbers.duration_very_slow`, as `.tm-comet-spin` reads the token.
    pub fn tokens(mut self, t: &Tokens) -> Self {
        let ms = t.numbers.duration_very_slow;
        if ms.is_finite() && ms > 0.0 {
            self.lap = f64::from(ms) / 1000.0;
        }
        self
    }

    /// Seconds per lap.
    pub fn lap(&self) -> f64 {
        self.lap
    }

    /// Diameter in points.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The accessible name when the spinner is the only status for this wait.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Hidden from assistive technology: nearby text already names the wait.
    pub fn decorative(mut self) -> Self {
        self.label = None;
        self
    }

    /// The ring in `ink` (the web client's `currentColor`). It holds still when `still` or when
    /// the window reduces motion.
    pub fn build(self, ink: rune::Color, still: bool) -> El {
        let still = still || crate::motion::reduced_motion();
        let ring = icon(comet(), self.size).color(ink);
        let ring = if still { ring } else { ring.looping(LoopSpec::rotation(self.lap)) };
        match self.label {
            Some(l) => ring.role("status").label(l),
            None => ring.a11y_hidden(),
        }
    }
}

impl Default for Spinner {
    fn default() -> Spinner {
        Spinner::new()
    }
}

#[cfg(test)]
#[path = "spinner_tests.rs"]
mod tests;
