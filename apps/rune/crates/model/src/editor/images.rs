//! Where a Markdown image in the editor's preview comes from (`editor-file-url.ts` with
//! `resolveLocalImagePath`): a `data:` URL decodes in process, a web address is the
//! browser's to load, and a local path, a relative one against the open file's folder, is
//! read through the host's file route (`GET /fs/raw`, the same route React reads it from).
//!
//! A local path must stay inside the project: `../` cannot climb out of it and an absolute
//! path or `file://` URL elsewhere is refused, so the preview shows the broken-image glyph
//! and the alt text, as it does for a file the host cannot read.

use crate::workspace::{canonical_path, normalize_path};

/// What an image source resolves to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A `data:` URL, decoded in process.
    Data,
    /// An `http:`/`https:` address.
    Web,
    /// A file inside the project, read through the host.
    File(String),
    /// Nothing this preview reads: another scheme, a remote share, a malformed escape, or a
    /// path outside the project.
    None,
}

fn has_scheme(url: &str) -> bool {
    let Some(colon) = url.find(':') else { return false };
    let scheme = &url[..colon];
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
}

fn is_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// `%XX` escapes decoded, or None for a malformed escape or invalid UTF-8 (`safeDecodeUrl`).
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
            let (Some(h), Some(l)) = (hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) else { return None };
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The folder that holds `file`.
fn folder(file: &str) -> &str {
    match file.rfind(['/', '\\']) {
        Some(0) => "/",
        Some(i) => &file[..i],
        None => "",
    }
}

/// The absolute path a local image destination names, a relative one against the folder
/// `base` (none without one), or None (`resolveLocalImagePath`).
pub(crate) fn local_path(url: &str, base: &str) -> Option<String> {
    if url.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://")) {
        let rest = percent_decode(&url[7..])?;
        // An authority (`file://server/share`) is a remote share, not a local read.
        if !rest.starts_with('/') {
            return None;
        }
        let rest = if is_drive(&rest[1..]) { &rest[1..] } else { &rest[..] };
        return Some(canonical_path(rest));
    }
    let decoded = percent_decode(url)?;
    if decoded.starts_with("//") || decoded.starts_with("\\\\") {
        return None;
    }
    if is_drive(&decoded) {
        return Some(canonical_path(&decoded));
    }
    if has_scheme(&decoded) {
        return None;
    }
    if decoded.starts_with(['/', '\\']) {
        return Some(canonical_path(&decoded));
    }
    if base.is_empty() {
        return None;
    }
    Some(canonical_path(&format!("{}/{decoded}", base.trim_end_matches(['/', '\\']))))
}

/// Whether `path` is `root` or inside it, compared in canonical form.
#[must_use]
pub fn inside(path: &str, root: &str) -> bool {
    let (path, root) = (normalize_path(path), normalize_path(root));
    if root.is_empty() {
        return false;
    }
    path == root || path.strip_prefix(root.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'))
}

/// Where the image `src` of the Markdown file `file` comes from, with local files kept
/// inside `project` (the project's root folder; None refuses every local file).
#[must_use]
pub fn resolve(src: &str, file: &str, project: Option<&str>) -> Source {
    let url = src.trim();
    if url.is_empty() {
        return Source::None;
    }
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if lower.starts_with("data:") {
        return Source::Data;
    }
    if lower.starts_with("http:") || lower.starts_with("https:") {
        return Source::Web;
    }
    match (local_path(url, folder(file)), project) {
        (Some(path), Some(root)) if inside(&path, root) => Source::File(path),
        _ => Source::None,
    }
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
