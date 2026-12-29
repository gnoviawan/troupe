//! Where a chat image's picture comes from (`chat-media-source.ts`): a Markdown image in a
//! reply (`chatMediaFromMarkdown`), an ACP content block the user or the agent attached
//! (`chatMediaFromBlock`), and what a message's attachments are (`MediaBlocks`). Also the
//! file name a saved image takes (`mediaFileName` and `imageFileName`).
//!
//! An image source is one string, its key in the app's image cache: a `data:` URL (inline
//! bytes, resource blobs too), an `https:` address, or an absolute file path the host reads.

use serde_json::Value;

use crate::editor::images::local_path;
use crate::editor::media::{MediaKind, mime_for_path};

/// The largest inline image (`MEDIA_MAX_BYTES.image`).
pub const IMAGE_MAX_BYTES: usize = 25 * 1024 * 1024;
/// The longest embedded text a message shows inline (`MAX_INLINE_RESOURCE_TEXT`).
pub const MAX_INLINE_RESOURCE_TEXT: usize = 32 * 1024;

/// Where a picture's bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// A `data:` URL, decoded in process.
    Data(String),
    /// An `https:` address, fetched as a browser loads an `<img>`.
    Web(String),
    /// An absolute path, read through the host's file route (`GET /fs/raw`), or a file of a
    /// group (`crew_group_files::key`).
    File(String),
}

impl ImageSource {
    /// The cache key: the URL or the path.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Data(s) | Self::Web(s) | Self::File(s) => s,
        }
    }

    /// The source a cache key names, without resolving it again: a resolved path is taken
    /// as written, so a literal `%` in a file name is not decoded a second time. None for a
    /// key no resolved source has (a relative path, another scheme).
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        if starts_with_ci(key, "data:") {
            return Some(Self::Data(key.to_owned()));
        }
        if starts_with_ci(key, "https:") {
            return Some(Self::Web(key.to_owned()));
        }
        if crate::crew_group_files::of_key(key).is_some() || crate::crew_made::of_key(key).is_some() {
            return Some(Self::File(key.to_owned()));
        }
        let b = key.as_bytes();
        let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/';
        let absolute = (key.starts_with('/') && !key.starts_with("//")) || drive;
        (absolute && path_kind(key) == Some(MediaKind::Image)).then(|| Self::File(key.to_owned()))
    }
}

/// One image a message shows, with the name its tile and the viewer give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatImage {
    pub name: String,
    pub source: ImageSource,
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix))
}

fn path_kind(path: &str) -> Option<MediaKind> {
    let mime = mime_for_path(path)?;
    if mime.starts_with("image/") {
        Some(MediaKind::Image)
    } else if mime.starts_with("video/") {
        Some(MediaKind::Video)
    } else {
        None
    }
}

/// The path of an `https:` URL without its query or fragment; any other URL as is (`urlPathPart`).
fn url_path_part(url: &str) -> &str {
    if !starts_with_ci(url, "https:") {
        return url;
    }
    let rest = url.splitn(2, "//").nth(1).unwrap_or("");
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    rest.find('/').map_or("/", |i| &rest[i..])
}

/// The MIME type of a `data:` URL.
fn data_mime(url: &str) -> Option<&str> {
    let rest = url.get(5..).filter(|_| starts_with_ci(url, "data:"))?;
    let head = &rest[..rest.find(',')?];
    Some(head.split(';').next().unwrap_or(""))
}

/// `markdownMediaKind`: an image unless the source names a video or audio.
fn is_markdown_image(url: &str) -> bool {
    match data_mime(url) {
        Some(mime) => !mime.starts_with("video/") && !mime.starts_with("audio/"),
        None => path_kind(url_path_part(url)) != Some(MediaKind::Video),
    }
}

/// `fromUri` for an image: a `data:` or `https:` URL as given, a local file with an image
/// extension (a relative one against `cwd`), else None.
fn from_uri(uri: &str, cwd: Option<&str>) -> Option<ImageSource> {
    let trimmed = uri.trim();
    if starts_with_ci(trimmed, "data:") {
        return Some(ImageSource::Data(trimmed.to_owned()));
    }
    if starts_with_ci(trimmed, "https:") {
        return Some(ImageSource::Web(trimmed.to_owned()));
    }
    // `blob:` URLs belong to another page; nothing here can read them.
    if starts_with_ci(trimmed, "blob:") {
        return None;
    }
    let path = local_path(trimmed, cwd.unwrap_or(""))?;
    (path_kind(&path) == Some(MediaKind::Image)).then_some(ImageSource::File(path))
}

/// The picture a Markdown image `![alt](url)` in a reply shows, or None when it cannot show
/// (`chatMediaFromMarkdown`): the caller draws the alt text. A local file needs an image
/// extension; a remote or inline URL without one is taken as an image.
#[must_use]
pub fn markdown_image(url: &str, cwd: Option<&str>) -> Option<ImageSource> {
    let trimmed = url.trim();
    if trimmed.is_empty() || !is_markdown_image(trimmed) {
        return None;
    }
    from_uri(trimmed, cwd)
}

/// `markdownMediaKind`. Anything that is not a video or an audio data URL is an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkdownKind {
    Image,
    Video,
    Audio,
}

#[must_use]
pub fn markdown_kind(url: &str) -> MarkdownKind {
    let trimmed = url.trim();
    match data_mime(trimmed) {
        Some(mime) if mime.starts_with("video/") => MarkdownKind::Video,
        Some(mime) if mime.starts_with("audio/") => MarkdownKind::Audio,
        Some(_) => MarkdownKind::Image,
        None if path_kind(url_path_part(trimmed)) == Some(MediaKind::Video) => MarkdownKind::Video,
        None => MarkdownKind::Image,
    }
}

/// A video or audio attachment React plays inline (`ChatVideo`, `ChatAudio`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Video,
    Audio,
}

/// Where a clip's bytes come from. The key is the cache and player id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipSource {
    /// A `data:` URL (`fromBase64` builds one for a raw payload).
    Data(String),
    /// An `https:` address. Video only: audio URLs stay file cards (`fromUri`).
    Web(String),
    /// An absolute path. Video only, and only after the reader presses play.
    File(String),
}

impl ClipSource {
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Data(s) | Self::Web(s) | Self::File(s) => s,
        }
    }

    /// A local video stays a play button until the reader asks (`ChatVideo`'s `requested`).
    #[must_use]
    pub fn waits_for_play(&self) -> bool {
        matches!(self, Self::File(_))
    }
}

/// One inline video or audio, with the name its control shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatClip {
    pub name: String,
    pub kind: ClipKind,
    pub source: ClipSource,
}

/// The largest inline video (`MEDIA_MAX_BYTES.video`) and audio (`INLINE_MAX_BYTES.audio`).
const VIDEO_MAX_BYTES: usize = 100 * 1024 * 1024;
const AUDIO_MAX_BYTES: usize = 20 * 1024 * 1024;

fn clip_cap(kind: ClipKind) -> usize {
    match kind {
        ClipKind::Video => VIDEO_MAX_BYTES,
        ClipKind::Audio => AUDIO_MAX_BYTES,
    }
}

fn default_clip_mime(kind: ClipKind) -> &'static str {
    match kind {
        ClipKind::Video => "video/mp4",
        ClipKind::Audio => "audio/mpeg",
    }
}

/// `fromBase64` for a clip: None past the kind's cap.
fn clip_base64(kind: ClipKind, base64: &str, mime: &str) -> Option<ClipSource> {
    if decoded_len(base64) > clip_cap(kind) {
        return None;
    }
    let mime = if mime.is_empty() { default_clip_mime(kind) } else { mime };
    Some(ClipSource::Data(format!("data:{mime};base64,{base64}")))
}

/// `fromDataUrl` for video and audio: base64 only. An image data URL is not a clip.
fn clip_data_url(url: &str, kind: ClipKind) -> Option<ClipSource> {
    let rest = url.get(5..).filter(|_| starts_with_ci(url, "data:"))?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.split(';').any(|part| part == "base64") {
        return None;
    }
    if decoded_len(payload) > clip_cap(kind) {
        return None;
    }
    Some(ClipSource::Data(url.to_owned()))
}

/// `fromUri` for a video or audio. A `blob:` URL belongs to another page. Audio is inline
/// bytes only: an address or a file stays a card.
fn clip_uri(uri: &str, kind: ClipKind, cwd: Option<&str>) -> Option<ClipSource> {
    let trimmed = uri.trim();
    if starts_with_ci(trimmed, "blob:") {
        return None;
    }
    if starts_with_ci(trimmed, "data:") {
        return clip_data_url(trimmed, kind);
    }
    if kind == ClipKind::Audio {
        return None;
    }
    if starts_with_ci(trimmed, "https:") {
        return Some(ClipSource::Web(trimmed.to_owned()));
    }
    let path = local_path(trimmed, cwd.unwrap_or(""))?;
    (path_kind(&path) == Some(MediaKind::Video)).then_some(ClipSource::File(path))
}

/// `fromInlineData`.
fn clip_inline(data: &str, kind: ClipKind, mime: &str) -> Option<ClipSource> {
    if starts_with_ci(data, "data:") || starts_with_ci(data, "blob:") {
        return clip_uri(data, kind, None);
    }
    clip_base64(kind, data, mime)
}

fn clip_kind_of(mime: &str, uri: Option<&str>, name: &str) -> Option<ClipKind> {
    if mime.starts_with("video/") {
        return Some(ClipKind::Video);
    }
    if mime.starts_with("audio/") {
        return Some(ClipKind::Audio);
    }
    let video = |path: &str| (path_kind(url_path_part(path)) == Some(MediaKind::Video)).then_some(ClipKind::Video);
    uri.and_then(video).or_else(|| video(name))
}

/// The clip a Markdown image plays, or None when it is a still image or cannot play
/// (`chatMediaFromMarkdown` for video and audio). The caller draws the alt text.
#[must_use]
pub fn markdown_clip(url: &str, alt: &str, cwd: Option<&str>) -> Option<ChatClip> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let kind = match markdown_kind(trimmed) {
        MarkdownKind::Image => return None,
        MarkdownKind::Video => ClipKind::Video,
        MarkdownKind::Audio => ClipKind::Audio,
    };
    Some(ChatClip { name: alt.to_owned(), kind, source: clip_uri(trimmed, kind, cwd)? })
}

/// The clip an ACP block plays inline, or None when it is a picture, a file card or text
/// (`chatMediaFromBlock` for video and audio).
#[must_use]
pub fn block_clip(block: &Value) -> Option<ChatClip> {
    let name = block_raw_name(block);
    let mime = block_mime(block).unwrap_or("");
    let data = str_at(block, "data").map(str::trim).filter(|d| !d.is_empty());
    let clip = |kind: ClipKind, source: ClipSource| ChatClip { name: name.clone(), kind, source };
    match str_at(block, "type") {
        Some("audio") => {
            if !mime.starts_with("audio/") {
                return None;
            }
            data.and_then(|d| clip_inline(d, ClipKind::Audio, mime)).map(|source| clip(ClipKind::Audio, source))
        }
        Some("resource" | "resource_link") => {
            if resource(block).is_some_and(|r| r.get("text").is_some_and(Value::is_string)) {
                return None;
            }
            let uri = block_uri(block);
            let kind = clip_kind_of(mime, uri, str_at(block, "name").unwrap_or(""))?;
            if let Some(blob) = resource(block).and_then(|r| str_at(r, "blob")).filter(|b| !b.is_empty()) {
                let mime = if mime.starts_with("video/") || mime.starts_with("audio/") { mime } else { default_clip_mime(kind) };
                return clip_base64(kind, blob, mime).map(|source| clip(kind, source));
            }
            uri.and_then(|uri| clip_uri(uri, kind, None)).map(|source| clip(kind, source))
        }
        _ => None,
    }
}

/// `readFailureText` with the verb "play". The size note is omitted: the host's refusal
/// reaches the client as a code, without the byte counts.
#[must_use]
pub fn play_failure(name: &str, code: &str) -> String {
    match code {
        "FILE_TOO_LARGE" => format!("{name} is too large to play inline"),
        "NOT_FOUND" => format!("{name} was not found"),
        _ => format!("{name} couldn't be read"),
    }
}

/// The decoded size of a base64 payload (`decodedLength`).
fn decoded_len(base64: &str) -> usize {
    let padding = if base64.ends_with("==") {
        2
    } else {
        usize::from(base64.ends_with('='))
    };
    (base64.len() * 3 / 4).saturating_sub(padding)
}

/// Base64 bytes under `mime` as a `data:` URL, or None past the inline cap (`fromBase64`).
fn from_base64(base64: &str, mime: &str) -> Option<ImageSource> {
    if decoded_len(base64) > IMAGE_MAX_BYTES {
        return None;
    }
    let mime = if mime.starts_with("image/") { mime } else { "image/png" };
    Some(ImageSource::Data(format!("data:{mime};base64,{base64}")))
}

fn str_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn resource(block: &Value) -> Option<&Value> {
    block.get("resource").filter(|r| r.is_object())
}

/// `blockMimeType`.
fn block_mime(block: &Value) -> Option<&str> {
    str_at(block, "mimeType").filter(|m| !m.is_empty()).or_else(|| resource(block).and_then(|r| str_at(r, "mimeType")))
}

/// `blockUri`.
fn block_uri(block: &Value) -> Option<&str> {
    str_at(block, "uri").filter(|u| !u.is_empty()).or_else(|| resource(block).and_then(|r| str_at(r, "uri")))
}

fn basename(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `%XX` escapes decoded; the raw text when an escape is malformed (`decodeURIComponent` falling back).
fn decode_or_raw(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
            let (Some(h), Some(l)) = (hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) else { return s.to_owned() };
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// The raw name of a block before humanizing (`blockDisplayName` without
/// `humanizeAttachmentName`): its name or title, the last part of its URI, "Image" for an
/// image block, else its type.
#[must_use]
pub fn block_raw_name(block: &Value) -> String {
    if let Some(direct) = str_at(block, "name").or_else(|| str_at(block, "title")).filter(|n| !n.is_empty()) {
        return direct.to_owned();
    }
    if let Some(uri) = block_uri(block) {
        let bare = uri.split(['?', '#']).next().unwrap_or(uri);
        return decode_or_raw(basename(bare));
    }
    let kind = str_at(block, "type").unwrap_or("");
    if kind == "image" { "Image".to_owned() } else { kind.to_owned() }
}

/// `fromInlineData`: a `data:` URL as given, else base64 under `mime`.
fn from_inline(data: &str, mime: &str) -> Option<ImageSource> {
    if starts_with_ci(data, "data:") || starts_with_ci(data, "blob:") {
        return from_uri(data, None);
    }
    from_base64(data, mime)
}

/// The picture an ACP content block shows inline, or None for a block that renders as a file
/// card, embedded text or another kind of media (`chatMediaFromBlock`, images only). An
/// image block's bytes or address; a resource or resource link whose MIME type, URI or name
/// says image, by its blob or its address.
#[must_use]
pub fn block_image_source(block: &Value) -> Option<ImageSource> {
    let mime = block_mime(block).unwrap_or("");
    let data = str_at(block, "data").map(str::trim).filter(|d| !d.is_empty());
    match str_at(block, "type") {
        Some("image") => match data {
            Some(data) => from_inline(data, mime),
            None => block_uri(block).and_then(|uri| from_uri(uri, None)),
        },
        Some("resource" | "resource_link") => {
            let res = resource(block);
            if res.is_some_and(|r| r.get("text").is_some_and(Value::is_string)) {
                return None;
            }
            let uri = block_uri(block);
            let by_mime = if mime.starts_with("image/") {
                Some(MediaKind::Image)
            } else if mime.starts_with("video/") || mime.starts_with("audio/") {
                Some(MediaKind::Video)
            } else {
                None
            };
            let kind = by_mime.or_else(|| uri.and_then(|u| path_kind(url_path_part(u)))).or_else(|| str_at(block, "name").and_then(path_kind));
            if kind != Some(MediaKind::Image) {
                return None;
            }
            if let Some(blob) = res.and_then(|r| str_at(r, "blob")).filter(|b| !b.is_empty()) {
                let mime = if mime.starts_with("image/") { mime } else { uri.and_then(mime_for_path).unwrap_or("") };
                return from_base64(blob, mime);
            }
            uri.and_then(|uri| from_uri(uri, None))
        }
        _ => None,
    }
}

/// One non-text block of a message, as `MediaBlocks` draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attachment {
    /// A 96 point tile that opens the image viewer. `name` is the raw name; the tile and
    /// viewer humanize it.
    Image(ChatImage),
    /// An inline video (`ChatVideo`). A local file stays a play button until it is asked.
    Video(ChatClip),
    /// An inline audio control (`ChatAudio`). Bytes only; an address stays a file card.
    Audio(ChatClip),
    /// A file card: the file glyph and the name on hover, for a file that does not play.
    File { name: String, mime: Option<String> },
    /// An embedded text resource, cut at [`MAX_INLINE_RESOURCE_TEXT`].
    Text { name: String, text: String },
}

/// The attachments of a message, in block order: every block but text (`MediaBlocks`).
#[must_use]
pub fn attachments(blocks: &[Value]) -> Vec<Attachment> {
    blocks
        .iter()
        .filter(|b| str_at(b, "type") != Some("text"))
        .map(|block| {
            let name = block_raw_name(block);
            if let Some(text) = resource(block).and_then(|r| str_at(r, "text")) {
                let text = match text.char_indices().nth(MAX_INLINE_RESOURCE_TEXT) {
                    Some((cut, _)) => format!("{}\n…", &text[..cut]),
                    None => text.to_owned(),
                };
                return Attachment::Text { name, text };
            }
            if let Some(source) = block_image_source(block) {
                return Attachment::Image(ChatImage { name, source });
            }
            match block_clip(block) {
                Some(clip) if clip.kind == ClipKind::Audio => Attachment::Audio(clip),
                Some(clip) => Attachment::Video(clip),
                None => Attachment::File { name, mime: block_mime(block).map(str::to_owned) },
            }
        })
        .collect()
}

/// The images among `attachments`, in order: the set one message's viewer pages through.
#[must_use]
pub fn images_of(attachments: &[Attachment]) -> Vec<ChatImage> {
    attachments
        .iter()
        .filter_map(|a| match a {
            Attachment::Image(image) => Some(image.clone()),
            _ => None,
        })
        .collect()
}

/// The extension a saved image takes from its MIME type (`IMAGE_EXTENSION_BY_MIME`).
fn extension_for_mime(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/avif" => "avif",
        "image/x-icon" => "ico",
        "image/svg+xml" => "svg",
        _ => "png",
    }
}

/// `imageFileName`: a name safe to save, with no control or path characters and no trailing
/// dots or spaces, and an image extension taken from the MIME type when it has none.
#[must_use]
pub fn image_file_name(name: &str, mime: &str) -> String {
    let printable: String = name.chars().filter(|c| *c >= ' ' && *c != '\u{7f}').collect();
    let mut clean = String::with_capacity(printable.len());
    let mut in_run = false;
    for c in printable.chars() {
        if "\\/:*?\"<>|".contains(c) {
            if !in_run {
                clean.push('_');
            }
            in_run = true;
        } else {
            clean.push(c);
            in_run = false;
        }
    }
    let clean = clean.trim_end_matches(['.', ' ']).trim().to_owned();
    if !clean.is_empty() && path_kind(&clean) == Some(MediaKind::Image) {
        return clean;
    }
    let base = if clean.is_empty() { "image" } else { clean.as_str() };
    format!("{base}.{}", extension_for_mime(mime))
}

/// `mediaFileName`: the file's own image name, else the image's name, with an image extension.
#[must_use]
pub fn media_file_name(image: &ChatImage) -> String {
    let base = match &image.source {
        ImageSource::File(path) => basename(path).to_owned(),
        ImageSource::Web(url) => decode_or_raw(basename(url_path_part(url))),
        ImageSource::Data(_) => String::new(),
    };
    let mime = match &image.source {
        ImageSource::Data(url) => data_mime(url).unwrap_or(""),
        _ => "",
    };
    let name = if path_kind(&base) == Some(MediaKind::Image) { base.as_str() } else if image.name.is_empty() { base.as_str() } else { image.name.as_str() };
    image_file_name(name, mime)
}

/// The full-window image viewer (`ImageGalleryLightbox`): a set of images, the one shown and
/// how far the reader zoomed and moved it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lightbox {
    pub images: Vec<ChatImage>,
    index: usize,
    /// The picture's zoom and pan; paging starts the next one at fit.
    pub zoom: crate::image_zoom::ImageZoom,
    /// How far a swipe at fit has carried the picture across, in points.
    pub swipe: f32,
    /// A zoomed picture is being dragged (the closed hand).
    pub grabbing: bool,
}

impl Lightbox {
    /// The viewer on `images` at `index` (clamped), or None for no images.
    #[must_use]
    pub fn open(images: Vec<ChatImage>, index: usize) -> Option<Self> {
        if images.is_empty() {
            return None;
        }
        let index = index.min(images.len() - 1);
        Some(Lightbox { images, index, zoom: Default::default(), swipe: 0.0, grabbing: false })
    }

    #[must_use]
    pub fn index(&self) -> usize {
        self.index
    }

    #[must_use]
    pub fn current(&self) -> &ChatImage {
        &self.images[self.index]
    }

    /// "2 / 5" for the viewer's pill, or None for a single image.
    #[must_use]
    pub fn position(&self) -> Option<String> {
        (self.images.len() > 1).then(|| format!("{} / {}", self.index + 1, self.images.len()))
    }

    /// "2 of 5", or None for a single image.
    #[must_use]
    pub fn counter(&self) -> Option<String> {
        (self.images.len() > 1).then(|| format!("{} of {}", self.index + 1, self.images.len()))
    }

    #[must_use]
    pub fn has_prev(&self) -> bool {
        self.index > 0
    }

    #[must_use]
    pub fn has_next(&self) -> bool {
        self.index + 1 < self.images.len()
    }

    /// Steps by `delta`, stopping at the ends (`clampIndex`); true when it moved.
    pub fn step(&mut self, delta: isize) -> bool {
        let last = self.images.len().saturating_sub(1) as isize;
        let next = (self.index as isize).saturating_add(delta).clamp(0, last) as usize;
        let moved = next != self.index;
        self.index = next;
        self.swipe = 0.0;
        if moved {
            // The next picture measures itself again and opens at fit.
            let stage = self.zoom.stage();
            self.zoom = crate::image_zoom::ImageZoom::default();
            self.zoom.set_stage(stage[0], stage[1]);
        }
        moved
    }
}

#[cfg(test)]
#[path = "chat_media_tests.rs"]
mod tests;
