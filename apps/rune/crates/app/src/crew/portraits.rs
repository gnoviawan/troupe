//! Owner-supplied portraits, bundled and decoded through the existing image cache.
use crate::State;
use base64::Engine;
use rune::{El, SurfaceFit, el};
use theme::Tokens;

pub fn face(s: &State, t: &Tokens, key: &str, name: &str, side: f32) -> El {
    let bytes: Option<&[u8]> = match key {
        "nina" => Some(include_bytes!("../../assets/crew/nina.png")),
        "leo" => Some(include_bytes!("../../assets/crew/leo.png")),
        "mia" => Some(include_bytes!("../../assets/crew/mia.png")),
        "raka" => Some(include_bytes!("../../assets/crew/raka.png")),
        "bima" => Some(include_bytes!("../../assets/crew/bima.png")),
        "sari" => Some(include_bytes!("../../assets/crew/sari.png")),
        "oki" => Some(include_bytes!("../../assets/crew/oki.png")),
        "bagas" => Some(include_bytes!("../../assets/crew/bagas.png")),
        "dimas" => Some(include_bytes!("../../assets/crew/dimas.png")),
        "rani" => Some(include_bytes!("../../assets/crew/rani.png")),
        "tari" => Some(include_bytes!("../../assets/crew/tari.png")),
        "tomo" => Some(include_bytes!("../../assets/crew/tomo.png")),
        _ => None,
    };
    if let Some(bytes) = bytes {
        let src = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        if let Some(image) = s
            .session
            .chat
            .images
            .as_ref()
            .and_then(|images| images.get(&src))
        {
            if image.is_ready() && image.error().is_none() {
                return el()
                    .size(side, side)
                    .radius(side * 0.28)
                    .role("img")
                    .label(name.to_owned())
                    .pixels_fit(image.pixels(), SurfaceFit::Fill);
            }
        }
    }
    ui::settings::letter_tile(t, name, side).radius(side * 0.28)
}
