//! Project settings → Icon (`ProjectIconField`, `lib/project-icon-image.ts`): pick an image,
//! turn it into a 128 px square PNG `data:` URI centre-cropped like `object-fit: cover`, and
//! store it as the project's custom icon (`project_custom_icons`). Every format, SVG included,
//! is rasterized, so no SVG markup or script reaches the stored icon. The desktop asks the
//! system picker and decodes here (`rune::image`); the web reads and resizes through the
//! browser's canvas (`project_icon_upload_web`), as the renderer does.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::json;

use crate::State;

/// Edge of the stored icon, in px.
pub const ICON_PX: u32 = 128;
/// Largest file accepted before it is decoded.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// The extensions the picker offers.
pub const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "svg", "ico"];

pub const UNSUPPORTED: &str = "Unsupported image. Use a PNG, JPG, WebP, SVG or ICO file.";
pub const TOO_LARGE: &str = "Image is too large. Pick a file under 1 MB.";
pub const UNREADABLE: &str = "Could not read this image.";

/// What the web picker read: a `data:` URI, or the inline error.
pub type Inbox = Rc<RefCell<Vec<Result<String, String>>>>;

fn extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// `customIconFileError`: the inline error for a picked file, or None when it may be decoded.
/// `mime` is the browser's type (empty on the desktop, which goes by the extension).
pub fn file_error(name: &str, mime: &str, size: u64) -> Option<&'static str> {
    const TYPES: [&str; 6] = ["image/png", "image/jpeg", "image/webp", "image/svg+xml", "image/x-icon", "image/vnd.microsoft.icon"];
    let known = TYPES.contains(&mime) || extension(name).is_some_and(|e| EXTENSIONS.contains(&e.as_str()));
    if !known {
        Some(UNSUPPORTED)
    } else if size > MAX_BYTES {
        Some(TOO_LARGE)
    } else {
        None
    }
}

/// `svgWithIntrinsicSize`: an SVG with no px `width` and `height` (a `viewBox` alone) has no
/// intrinsic size, and the browser rasterizes it at a default size the canvas crop does not
/// match (the icon filled 85% of the tile, shifted up and left). The markup with an explicit
/// size on its root instead, the `viewBox` aspect with the short side `px`; `None` when it has a
/// px size already or no `<svg>` root.
#[must_use]
pub fn svg_with_size(markup: &str, px: u32) -> Option<String> {
    let (start, end) = svg_root_tag(markup)?;
    // Between `<svg` and `>` (a self-closing root keeps its `/`).
    let body = &markup[start + 4..end - 1];
    let attrs = tag_attributes(body);
    let attr = |name: &str| attrs.iter().find(|(n, ..)| *n == name).map(|(_, v, _)| *v);
    if attr("width").and_then(px_length).is_some() && attr("height").and_then(px_length).is_some() {
        return None;
    }
    let aspect = attr("viewBox").and_then(view_box_aspect).unwrap_or(1.0);
    let short = f64::from(px);
    let (width, height) = if aspect >= 1.0 { (short * aspect, short) } else { (short, short / aspect) };
    // The root's own width and height go; the size goes first.
    let mut kept = String::new();
    let mut at = 0;
    for (name, _, (from, to)) in &attrs {
        if *name == "width" || *name == "height" {
            // With the space before it.
            kept.push_str(body[at..*from].trim_end());
            at = *to;
        }
    }
    kept.push_str(&body[at..]);
    Some(format!(r#"{}<svg width="{width}" height="{height}"{kept}>{}"#, &markup[..start], &markup[end..]))
}

/// The byte range of the root `<svg …>` start tag, past a prolog, comments and a doctype.
fn svg_root_tag(markup: &str) -> Option<(usize, usize)> {
    let mut at = 0;
    loop {
        at += markup[at..].find('<')?;
        let rest = &markup[at..];
        if rest.starts_with("<?") {
            at += rest.find("?>")? + 2;
        } else if rest.starts_with("<!--") {
            at += rest.find("-->")? + 3;
        } else if rest.starts_with("<!") {
            at += rest.find('>')? + 1;
        } else {
            let named_svg = rest.starts_with("<svg") && rest[4..].starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/');
            if !named_svg {
                return None;
            }
            // The tag ends at the first `>` outside a quoted value.
            let mut quote = None;
            for (i, c) in rest.char_indices() {
                match (quote, c) {
                    (None, '"' | '\'') => quote = Some(c),
                    (Some(q), c) if c == q => quote = None,
                    (None, '>') => return Some((at, at + i + 1)),
                    _ => {}
                }
            }
            return None;
        }
    }
}

/// `name="value"` pairs of a start tag's body, with each pair's byte span in `body`.
fn tag_attributes(body: &str) -> Vec<(&str, &str, (usize, usize))> {
    let bytes = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let from = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'/' {
            i += 1;
        }
        let name = &body[from..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            if name.is_empty() {
                // A stray character: step over it.
                i += 1;
            } else {
                out.push((name, "", (from, i)));
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let Some(&q) = bytes.get(i).filter(|q| **q == b'"' || **q == b'\'') else { break };
        let Some(len) = body[i + 1..].find(q as char) else { break };
        let value = &body[i + 1..i + 1 + len];
        i += len + 2;
        out.push((name, value, (from, i)));
    }
    out
}

/// A `width`/`height` as plain px, or `None` (a percentage, another unit, not positive).
fn px_length(value: &str) -> Option<f64> {
    let value = value.trim();
    let number = value.strip_suffix("px").unwrap_or(value);
    number.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

/// The `viewBox` width over its height.
fn view_box_aspect(value: &str) -> Option<f64> {
    let parts: Vec<f64> = value.split(|c: char| c.is_whitespace() || c == ',').filter(|p| !p.is_empty()).map(str::parse).collect::<Result<_, _>>().ok()?;
    match parts.as_slice() {
        [_, _, w, h] if *w > 0.0 && *h > 0.0 && w.is_finite() && h.is_finite() => Some(w / h),
        _ => None,
    }
}

/// The file's bytes as the stored icon: a 128 px PNG `data:` URI.
#[cfg(not(target_arch = "wasm32"))]
pub fn icon_data_uri(name: &str, bytes: &[u8]) -> Result<String, &'static str> {
    use base64::Engine as _;
    use image::ImageEncoder as _;
    if let Some(error) = file_error(name, "", bytes.len() as u64) {
        return Err(error);
    }
    let svg = extension(name).as_deref() == Some("svg");
    let rgba = if svg {
        rune::image::svg_rgba_cover(bytes, ICON_PX)
    } else {
        rune::image::raster_rgba_cover(model::picture_bytes::picture_bytes(bytes), ICON_PX, rune::image::ImageLimits::new())
    }
    .map_err(|e| {
        log::info!("[project-icons] a picked icon did not decode: {e:?}");
        UNREADABLE
    })?;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgba, ICON_PX, ICON_PX, image::ExtendedColorType::Rgba8)
        .map_err(|_| UNREADABLE)?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

impl State {
    /// Upload image… / Change…: the picker, then the resize, then the save.
    pub(crate) fn project_icon_upload(&mut self, tx: &mut rune::Tx) {
        self.session.project_ui.icon_error = None;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            let Some(wake) = self.waker.clone() else { return };
            let inbox = self.session.project_ui.icon_inbox.clone();
            if !crate::project_icon_upload_web::pick_icon(inbox, wake) {
                self.session.project_ui.icon_error = Some(UNREADABLE.to_owned());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = rune::FileDialogOptions { title: "Upload image".into(), ..Default::default() }.filter("Images", &EXTENSIONS);
            tx.open_file(options, |s: &mut State, answer, _tx| match answer {
                Ok(Some(path)) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    let result = match file_error(&name, "", size) {
                        Some(error) => Err(error.to_owned()),
                        None => std::fs::read(&path)
                            .map_err(|_| UNREADABLE.to_owned())
                            .and_then(|bytes| icon_data_uri(&name, &bytes).map_err(str::to_owned)),
                    };
                    s.project_icon_picked(result);
                }
                Ok(None) => {}
                Err(_) => s.session.project_ui.icon_error = Some(UNREADABLE.to_owned()),
            });
        }
    }

    /// One picked icon (or its error) from either picker: saved as the custom icon of the
    /// project the form edits.
    pub(crate) fn project_icon_picked(&mut self, result: Result<String, String>) {
        self.session.project_ui.icon_busy = false;
        let Some(id) = self.session.project_ui.inited.clone() else { return };
        match result {
            Ok(uri) => {
                self.session.project_ui.icon_error = None;
                log::info!("[project-icons] custom icon picked for {id} ({} chars)", uri.len());
                self.set_project_custom_icon(&id, Some(json!({ "dataUri": uri, "mime": "image/png", "source": "custom" })));
            }
            Err(error) => {
                log::info!("[project-icons] custom icon for {id} refused: {error}");
                self.session.project_ui.icon_error = Some(error);
            }
        }
    }

    /// Reset to default: the custom icon goes, and the default is resolved again.
    pub(crate) fn project_icon_reset(&mut self) {
        let Some(id) = self.session.project_ui.inited.clone() else { return };
        self.session.project_ui.icon_error = None;
        self.set_project_custom_icon(&id, None);
    }

    /// Drains what the web picker read. Runs every poll; true when something arrived, so the
    /// frame rebuilds and an inline error (refused before any decode, with no store echo to
    /// repaint it) shows at once.
    pub(crate) fn project_icon_inbox_tick(&mut self) -> bool {
        let picked: Vec<_> = self.session.project_ui.icon_inbox.borrow_mut().drain(..).collect();
        let arrived = !picked.is_empty();
        for result in picked {
            self.project_icon_picked(result);
        }
        arrived
    }
}

#[cfg(test)]
#[path = "project_icon_upload_tests.rs"]
mod tests;
