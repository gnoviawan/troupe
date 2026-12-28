//! Scenes for `components/ui` primitives the gallery does not draw yet. Each shows what Rune has
//! for it until the scene is built.

use rune::El;

use crate::kit::pending;
use crate::{Ctx, registry};

/// The scene's own name: the kitchen sink draws these beside other scenes, so the scene on
/// screen (`c.s.scene`) is not always this one.
fn name(id: &str) -> &'static str {
    registry::find(id).map_or("", |s| s.name)
}

pub fn mobile_sheet(c: &Ctx) -> El {
    pending(c.t, name("mobile-sheet"), "Not split out", "ui::overlay::MobileSheet exists; the Sheet scene opens it from its Phone trigger.")
}

pub fn image_gallery(c: &Ctx) -> El {
    pending(c.t, name("image-gallery"), "Not ported", "Rune has no image gallery lightbox yet.")
}

pub fn animated_menu(c: &Ctx) -> El {
    pending(c.t, name("animated-menu"), "Not split out", "Menu motion lives in ui::overlay::Menu; no scene shows the popover surfaces alone.")
}

pub fn progress(c: &Ctx) -> El {
    pending(c.t, name("progress"), "Not ported", "Rune has no ProgressBar component yet.")
}
