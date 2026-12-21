//! Browser pane components for the Rune client: JPEG screencast decoding
//! (`decode_jpeg`, `decode_base64_jpeg`), Rune-to-CDP input mapping (`input`),
//! the interactive `El::pixels` viewport and custom overlay context menu (`pane`).

use base64::Engine;

pub mod input;
pub mod pane;

pub use pane::{
    CONTEXT_MENU, ContextAction, ContextMenuProps, DragBox, KeyDisposition, PaneCallbacks,
    PaneSurfaceProps, build_context_menu, drag_box_key, surface, surface_key,
};

/// One decoded frame: straight-alpha sRGB RGBA, top row first, `width * 4` bytes per row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Absolute ceiling on either side of a decoded frame, in device px. The
/// server caps screencasts at 1920 and viewports at 4096; nothing larger is
/// ever legitimate, so a bigger header is refused before any allocation.
pub const MAX_FRAME_SIDE: u32 = 4096;

/// Highest device scale the pane budgets for when bounding a frame by its size.
pub const MAX_DEVICE_SCALE: f32 = 3.0;

/// Slack over pane size × device scale, for frames still in flight across a resize.
pub const FRAME_MARGIN: f32 = 1.25;

/// Largest base64 payload accepted for one frame (a 4096² JPEG is far smaller).
pub const MAX_ENCODED_FRAME: usize = 24 * 1024 * 1024;

/// The largest frame `(width, height)` to accept for a pane laid out at
/// `pane` points: pane × [`MAX_DEVICE_SCALE`] × [`FRAME_MARGIN`], capped at
/// [`MAX_FRAME_SIDE`]. An unmeasured pane gets the absolute ceiling.
#[must_use]
pub fn frame_cap(pane: (f32, f32)) -> (u32, u32) {
    let side = |points: f32| {
        if !points.is_finite() || points < 1.0 {
            return MAX_FRAME_SIDE;
        }
        let px = (points * MAX_DEVICE_SCALE * FRAME_MARGIN).ceil();
        if px >= MAX_FRAME_SIDE as f32 {
            MAX_FRAME_SIDE
        } else {
            px as u32
        }
    };
    (side(pane.0), side(pane.1))
}

/// Decodes a raw JPEG byte slice into straight RGBA, or `None` if malformed,
/// unsupported, or larger than [`MAX_FRAME_SIDE`] on either side.
#[must_use]
pub fn decode_jpeg(bytes: &[u8]) -> Option<Frame> {
    decode_jpeg_capped(bytes, (MAX_FRAME_SIDE, MAX_FRAME_SIDE))
}

/// Decodes a raw JPEG byte slice into straight RGBA, refusing (before the
/// pixel buffer is allocated) any frame whose header declares a side above
/// `max` (each side also clamped to [`MAX_FRAME_SIDE`]).
///
/// Chromium (libjpeg-turbo with optimal Huffman coding) emits baseline JPEGs with
/// three non-interleaved scans, one per component. `jpeg-decoder` decodes all scans
/// accurately on both native and wasm32 (`default-features = false`).
#[must_use]
pub fn decode_jpeg_capped(bytes: &[u8], max: (u32, u32)) -> Option<Frame> {
    let (max_w, max_h) = (max.0.min(MAX_FRAME_SIDE), max.1.min(MAX_FRAME_SIDE));
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    decoder.read_info().ok()?;
    let header = decoder.info()?;
    let (width, height) = (u32::from(header.width), u32::from(header.height));
    if width == 0 || height == 0 || width > max_w || height > max_h {
        return None;
    }
    // Bound the decoder's own buffers too: at most 4 bytes (CMYK) per pixel.
    let budget = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    decoder.set_max_decoding_buffer_size(budget);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    if (u32::from(info.width), u32::from(info.height)) != (width, height) {
        return None;
    }
    let rgba = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            let mut rgba = Vec::with_capacity(pixels.len() / 3 * 4);
            for p in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            rgba
        }
        jpeg_decoder::PixelFormat::L8 => {
            let mut rgba = Vec::with_capacity(pixels.len() * 4);
            for &v in &pixels {
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
            rgba
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            let mut rgba = Vec::with_capacity(pixels.len() / 4 * 4);
            for p in pixels.chunks_exact(4) {
                let k = 255 - u16::from(p[3]);
                let c = |v: u8| (u16::from(v) * k / 255) as u8;
                rgba.extend_from_slice(&[c(p[0]), c(p[1]), c(p[2]), 255]);
            }
            rgba
        }
        jpeg_decoder::PixelFormat::L16 => return None,
    };
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }
    Some(Frame { width, height, rgba })
}

/// Decodes a base64-encoded JPEG screencast frame payload into straight RGBA.
#[must_use]
pub fn decode_base64_jpeg(encoded: &str) -> Option<Frame> {
    decode_base64_jpeg_capped(encoded, (MAX_FRAME_SIDE, MAX_FRAME_SIDE))
}

/// [`decode_base64_jpeg`] bounded by `max` (see [`decode_jpeg_capped`]);
/// payloads over [`MAX_ENCODED_FRAME`] are refused before decoding.
#[must_use]
pub fn decode_base64_jpeg_capped(encoded: &str, max: (u32, u32)) -> Option<Frame> {
    if encoded.len() > MAX_ENCODED_FRAME {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    decode_jpeg_capped(&bytes, max)
}

#[cfg(test)]
mod tests;
