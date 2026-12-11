//! The glyph atlas the ASCII pass samples. Paper Mono stands in for the web
//! `ui-monospace` face. Five mip levels, box-filtered the same way as
//! `create-ascii-glow.ts`.

use super::{CELL_H, CELL_W, GLYPHS, MIPS};

const FONT_PX: f32 = 62.0;
const PAPER_MONO: &[u8] = include_bytes!("../../../theme/assets/fonts/PaperMono.ttf");

/// One mip of the atlas, tightly packed RGBA8. The ASCII shader reads the red channel.
pub struct Level {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct Atlas {
    pub levels: Vec<Level>,
}

/// Builds the atlas, or says why the font could not be read.
pub fn build() -> Result<Atlas, &'static str> {
    let font = fontdue::Font::from_bytes(PAPER_MONO, fontdue::FontSettings::default())?;
    let count = GLYPHS.chars().count() as u32;
    let width = CELL_W * count;
    let mut rgba = vec![0u8; (width * CELL_H * 4) as usize];
    for (i, ch) in GLYPHS.chars().enumerate() {
        stamp(&font, ch, &mut rgba, width, i as u32);
    }
    let mut levels = vec![Level {
        width,
        height: CELL_H,
        rgba,
    }];
    for _ in 1..MIPS {
        let next = downsample(levels.last().expect("the full atlas is first"));
        levels.push(next);
    }
    Ok(Atlas { levels })
}

/// Draws `ch` into cell `index`, centred, then 4% of the cell lower, as the
/// canvas `fillText` does (`textBaseline: middle` plus `height * 0.04`).
fn stamp(font: &fontdue::Font, ch: char, rgba: &mut [u8], atlas_w: u32, index: u32) {
    let (metrics, bitmap) = font.rasterize(ch, FONT_PX);
    if metrics.width == 0 || metrics.height == 0 {
        return;
    }
    let dx = (CELL_W as i32 - metrics.width as i32) / 2;
    let dy = (CELL_H as i32 - metrics.height as i32) / 2 + (CELL_H as f32 * 0.04) as i32;
    let origin_x = index as i32 * CELL_W as i32 + dx;
    for row in 0..metrics.height {
        for col in 0..metrics.width {
            let x = origin_x + col as i32;
            let y = dy + row as i32;
            if x < 0 || y < 0 || x >= atlas_w as i32 || y >= CELL_H as i32 {
                continue;
            }
            let cov = bitmap[row * metrics.width + col];
            let i = ((y as u32 * atlas_w + x as u32) * 4) as usize;
            rgba[i] = cov;
            rgba[i + 1] = cov;
            rgba[i + 2] = cov;
            rgba[i + 3] = cov;
        }
    }
}

/// The 2×2 box filter from `uploadGlyphAtlas`, with the `+ 2` round.
fn downsample(source: &Level) -> Level {
    let w = source.width;
    let h = source.height;
    let nw = w / 2;
    let nh = h / 2;
    let mut rgba = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let a = ((y * 2 * w + x * 2) * 4) as usize;
            let c = a + w as usize * 4;
            for ch in 0..4 {
                let sum = u32::from(source.rgba[a + ch])
                    + u32::from(source.rgba[a + 4 + ch])
                    + u32::from(source.rgba[c + ch])
                    + u32::from(source.rgba[c + 4 + ch])
                    + 2;
                rgba[((y * nw + x) * 4 + ch as u32) as usize] = (sum >> 2) as u8;
            }
        }
    }
    Level {
        width: nw,
        height: nh,
        rgba,
    }
}
