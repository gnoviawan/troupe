//! Owner-supplied portraits, bundled at 256 px (2x the largest 128 px draw) and decoded
//! through the existing image cache.
use std::sync::LazyLock;

use crate::State;
use base64::Engine;
use rune::{El, SurfaceFit, el};
use theme::Tokens;

/// The largest side a portrait is drawn at, so a 2x screen still shows one pixel per pixel.
pub const MAX_SIDE: f32 = 128.0;

static SOURCES: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    let bytes: [(&str, &[u8]); 12] = [
        ("nina", include_bytes!("../../assets/crew/nina.webp")),
        ("leo", include_bytes!("../../assets/crew/leo.webp")),
        ("mia", include_bytes!("../../assets/crew/mia.webp")),
        ("raka", include_bytes!("../../assets/crew/raka.webp")),
        ("bima", include_bytes!("../../assets/crew/bima.webp")),
        ("sari", include_bytes!("../../assets/crew/sari.webp")),
        ("oki", include_bytes!("../../assets/crew/oki.webp")),
        ("bagas", include_bytes!("../../assets/crew/bagas.webp")),
        ("dimas", include_bytes!("../../assets/crew/dimas.webp")),
        ("rani", include_bytes!("../../assets/crew/rani.webp")),
        ("tari", include_bytes!("../../assets/crew/tari.webp")),
        ("tomo", include_bytes!("../../assets/crew/tomo.webp")),
    ];
    bytes
        .into_iter()
        .map(|(key, bytes)| {
            (
                key,
                format!(
                    "data:image/webp;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                ),
            )
        })
        .collect()
});

/// The bundled portrait's `data:` URL, encoded once per process.
pub fn source(key: &str) -> Option<&'static str> {
    SOURCES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, src)| src.as_str())
}

pub fn face(s: &State, t: &Tokens, key: &str, name: &str, side: f32) -> El {
    let side = side.min(MAX_SIDE);
    if let Some(image) = source(key).and_then(|src| {
        s.session
            .chat
            .images
            .as_ref()
            .and_then(|images| images.get(src))
    }) {
        if image.is_ready() && image.error().is_none() {
            return el()
                .size(side, side)
                .radius(side * 0.28)
                .role("img")
                .label(name.to_owned())
                .pixels_fit(image.pixels(), SurfaceFit::Fill);
        }
    }
    ui::settings::letter_tile(t, name, side).radius(side * 0.28)
}
