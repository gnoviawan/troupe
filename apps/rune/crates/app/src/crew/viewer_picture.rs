//! A picture that was opened here and stands in the viewer of the chats: whether it can be drawn at all.

use model::crew_viewer::Trouble;
use rune::{ImageLimits, RasterFormat, probe_raster_with_format};
use ui::chat::lightbox::LIGHTBOX;

use crate::State;

/// Why the `bytes` of a picture are not drawn, when the decoder `said` this. Only one of a kind and a
/// size that Troupe draws can be damaged.
fn why_not(bytes: &[u8], said: &str) -> Trouble {
    use RasterFormat::{Bmp, Gif, Ico, Jpeg, Png, Webp};
    let is_ours = matches!(probe_raster_with_format(bytes, ImageLimits::new()), Ok((_, Png | Jpeg | Gif | Webp | Bmp | Ico)));
    let is_beyond = ["unsupported", "exceeds"].iter().any(|word| said.contains(word));
    if is_ours && !is_beyond { Trouble::Damaged } else { Trouble::Kind }
}

impl State {
    /// A picture that is here but can't be drawn, and one that somebody closed.
    pub(super) fn watch_picture(&mut self) -> bool {
        let ui = &mut self.crew_ui.viewer;
        let Some(file) = &ui.picture else { return false };
        if !self.overlays.is_open(LIGHTBOX) {
            ui.picture = None;
            return false;
        }
        let place = file.places.first().map_or("", String::as_str);
        let Some(store) = &self.session.chat.images else { return false };
        let kept = store.kept(place);
        let Some(error) = kept.as_ref().and_then(|image| image.error()) else { return false };
        let why = why_not(&store.bytes_for(place).unwrap_or_default(), &error.0);
        self.picture_failed(why);
        true
    }
}
