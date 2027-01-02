//! The composer's attachment rules (`chat-attachments.ts`, `use-composer-attachments.ts`):
//! which files attach and how, the size limits, the toasts a refusal shows, and the names a
//! chip and the image viewer show. The host reads the bytes; these decide what they become.

use super::attach_claude;
use super::send::{Attachment, basename, guess_mime_type, is_known_text_ext};

/// `MAX_IMAGE_BYTES`: the largest image sent inline.
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// `MAX_EMBED_BYTES`: the largest text file embedded in the prompt.
pub const MAX_EMBED_BYTES: usize = 512 * 1024;

/// The toasts `useComposerAttachments` shows.
pub const TOO_LARGE: &str = "File too large";
pub const IMAGE_TOO_LARGE: &str = "Image too large (max 10 MB)";
pub const NO_EMBED: &str = "This agent can't embed files — use the attach button to link by path";
/// `NO_EMBED` on a remote host, which cannot link this machine's paths.
pub const NO_EMBED_REMOTE: &str = "This agent can't embed files";
pub const NO_IMAGES: &str = "This agent can't accept images in the browser";
pub const UNSUPPORTED: &str = "Unsupported file type (text or image only)";
pub const READ_FAILED: &str = "Failed to read attachment";
pub const LINKED_INSTEAD: &str = "Could not read image inline — linked by path instead";
pub const PICKER_FAILED: &str = "Failed to open file picker";
pub const PASTE_FAILED: &str = "Failed to attach pasted image";
/// A file dropped on the web page while no composer is on screen.
pub const NO_COMPOSER: &str = "Open a chat to attach files";

/// Extension-less names that are still plain text (`TEXT_BASENAMES`).
const TEXT_BASENAMES: &[&str] = &[
    "dockerfile",
    "makefile",
    "rakefile",
    "gemfile",
    "procfile",
    "license",
    "readme",
    ".gitignore",
    ".gitattributes",
    ".env",
    ".npmrc",
    ".editorconfig",
    ".prettierrc",
    ".eslintrc",
    ".babelrc",
];

/// `fileExtension`: the lower-cased extension without its dot, or "".
pub fn file_extension(name: &str) -> String {
    let base = basename(name);
    match base.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < base.len() => base[dot + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// `isImageMime`.
pub fn is_image_mime(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// `isTextLike`: files an LLM reads as text (code, config, docs).
pub fn is_text_like(name: &str, mime: Option<&str>) -> bool {
    if let Some(mime) = mime.filter(|m| !m.is_empty()) {
        if mime.starts_with("text/") {
            return true;
        }
        if matches!(
            mime,
            "application/json" | "application/xml" | "application/yaml" | "application/toml" | "application/sql" | "application/graphql"
        ) {
            return true;
        }
    }
    let ext = file_extension(name);
    if ext.is_empty() {
        return TEXT_BASENAMES.contains(&basename(name).to_lowercase().as_str());
    }
    ext == "svg" || is_known_text_ext(&ext)
}

/// What the agent a composer sends to takes (`promptCapabilities`), and whether this client can
/// write a temp file the agent reads by path (the desktop: its server runs on this machine).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub image: bool,
    pub embed: bool,
    pub temp_files: bool,
    /// The agent is Claude Agent ACP (`attach_claude`).
    pub claude: bool,
    /// The agent is OpenCode 2 (`attach_opencode`).
    pub opencode: bool,
}

/// A file read by bytes: a paste, a drop, or the web's file input (`addFiles`). `path` is set
/// when the file is on this machine (a desktop drop): an image the agent can't take inline is
/// linked there instead of a temp copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub name: String,
    /// The browser's type, when it gave one.
    pub mime: Option<String>,
    pub size: usize,
    pub path: Option<String>,
}

/// What `addFiles` makes of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// An inline base64 `image` block.
    Image { mime: String },
    /// A `resource_link` to `path`, the file itself.
    Link { mime: String, path: String },
    /// Bytes written to a temp file the app owns, then a `resource_link` to it.
    TempLink { mime: String },
    /// An embedded text `resource`.
    Embed { mime: String },
    /// An embedded binary `resource`.
    EmbedBlob { mime: String },
    Refuse(&'static str),
}

/// `addFiles`' rule for one file: images inline when the agent takes them (10 MB at most), else
/// linked by path where this client has one; text embedded when the agent embeds (512 KB at
/// most); anything else refused.
pub fn plan_file(file: &Incoming, caps: Caps) -> Plan {
    if caps.opencode {
        return super::attach_opencode::plan(file, caps).unwrap_or_else(|| match shared_plan(&attach_claude::normalized(file), caps) {
            Plan::Refuse(UNSUPPORTED) => Plan::Refuse(attach_claude::UNSUPPORTED),
            plan => plan,
        });
    }
    if !caps.claude {
        return shared_plan(file, caps);
    }
    if let Some(plan) = attach_claude::plan(file, caps) {
        return plan;
    }
    match shared_plan(&attach_claude::normalized(file), caps) {
        Plan::Refuse(UNSUPPORTED) => Plan::Refuse(attach_claude::UNSUPPORTED),
        plan => plan,
    }
}

fn shared_plan(file: &Incoming, caps: Caps) -> Plan {
    let given = file.mime.clone().filter(|m| !m.is_empty());
    let mime = given.clone().unwrap_or_else(|| guess_mime_type(&file.name).to_owned());
    if is_image_mime(&mime) {
        if caps.image {
            return if file.size > MAX_IMAGE_BYTES { Plan::Refuse(TOO_LARGE) } else { Plan::Image { mime } };
        }
        if let Some(path) = &file.path {
            return Plan::Link { mime, path: path.clone() };
        }
        return if caps.temp_files { Plan::TempLink { mime } } else { Plan::Refuse(NO_IMAGES) };
    }
    if is_text_like(&file.name, given.as_deref()) {
        if !caps.embed {
            return Plan::Refuse(NO_EMBED);
        }
        return if file.size > MAX_EMBED_BYTES { Plan::Refuse(TOO_LARGE) } else { Plan::Embed { mime } };
    }
    Plan::Refuse(UNSUPPORTED)
}

/// What `pickFiles` makes of one picked path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathPlan {
    /// Read the image and send it inline; a failed read links it by path.
    Inline { mime: String },
    /// A `resource_link`; `thumb` asks for a preview read of an image.
    Link { mime: String, thumb: bool },
    Unsupported,
}

/// `pickFiles`' rule for a picked path: an image is read inline when the agent takes images,
/// else linked with a thumbnail; a text file is linked; anything else is refused.
pub fn plan_path(path: &str, image_capable: bool) -> PathPlan {
    let name = basename(path);
    let mime = guess_mime_type(name).to_owned();
    if is_image_mime(&mime) {
        if image_capable {
            return PathPlan::Inline { mime };
        }
        return PathPlan::Link { mime, thumb: true };
    }
    if is_text_like(name, None) {
        return PathPlan::Link { mime, thumb: false };
    }
    PathPlan::Unsupported
}

/// How many bytes the web reads of a picked or dropped file before `addFiles`' rule runs: an
/// image up to the inline limit, a text file up to the embed limit, nothing of anything else
/// (the rule refuses it by its type, or by its size past the limit).
pub fn read_limit(name: &str, mime: Option<&str>) -> usize {
    if let Some(limit) = attach_claude::pdf_read_limit(name, mime) {
        return limit;
    }
    let given = mime.filter(|m| !m.is_empty());
    let guessed = given.unwrap_or_else(|| guess_mime_type(name));
    if is_image_mime(guessed) {
        MAX_IMAGE_BYTES
    } else if is_text_like(name, given) {
        MAX_EMBED_BYTES
    } else {
        0
    }
}

/// The refusals of one batch, each toast once, in `addFiles`' order.
pub fn refusal_toasts(refusals: &[&'static str]) -> Vec<&'static str> {
    [TOO_LARGE, NO_EMBED, NO_IMAGES, UNSUPPORTED]
        .into_iter()
        .chain(attach_claude::REFUSALS)
        .chain(super::attach_opencode::REFUSALS)
        .filter(|t| refusals.contains(t))
        .collect()
}

/// `writeImageBytesToTempLink`'s file name: anything outside `[A-Za-z0-9_.-]` runs become `_`.
pub fn safe_temp_name(name: &str) -> String {
    let name = if name.is_empty() { "pasted-image.png" } else { name };
    let mut out = String::with_capacity(name.len());
    let mut run = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') {
            out.push(ch);
            run = false;
        } else if !run {
            out.push('_');
            run = true;
        }
    }
    out
}

const GENERIC_IMAGE_NAMES: &[&str] = &["", "image", "image.png", "pasted-image.png"];
const DISPLAY_NAME_MAX: usize = 24;

/// `GUID_LIKE_STEM_RE` (`^\{?[0-9a-f]{8}-[0-9a-f]{4}-`), which also covers the full GUID.
fn guid_like(stem: &str) -> bool {
    let s = stem.strip_prefix('{').unwrap_or(stem).as_bytes();
    s.len() >= 14 && s[..8].iter().all(u8::is_ascii_hexdigit) && s[8] == b'-' && s[9..13].iter().all(u8::is_ascii_hexdigit) && s[13] == b'-'
}

/// `FAIZUI_TEMP_RE` (`^faizui-[0-9a-f-]+-`): the desktop's temp-file prefix.
fn temp_named(base: &str) -> bool {
    let lower = base.to_lowercase();
    let Some(rest) = lower.strip_prefix("faizui-") else { return false };
    let run = rest.bytes().take_while(|b| b.is_ascii_hexdigit() || *b == b'-').count();
    // `[0-9a-f-]+` then `-`: a dash anywhere after the run's first character.
    run >= 2 && rest.as_bytes()[1..run].contains(&b'-')
}

/// `isOpaqueAttachmentName`: a GUID, a temp prefix or a generic paste name.
pub fn is_opaque_name(name: &str) -> bool {
    let base = basename(name.trim());
    if GENERIC_IMAGE_NAMES.contains(&base.to_lowercase().as_str()) || temp_named(base) {
        return true;
    }
    let stem = match base.rfind('.') {
        Some(dot) if dot > 0 => &base[..dot],
        _ => base,
    };
    GENERIC_IMAGE_NAMES.contains(&stem.to_lowercase().as_str()) || guid_like(stem)
}

/// `humanizeAttachmentName`: "Screenshot" or "Image" for opaque names, else the name cut to 24.
pub fn humanize_name(name: &str) -> String {
    let base = basename(name.trim());
    if is_opaque_name(base) {
        let lower = base.to_lowercase();
        return if lower.contains("screenshot") || lower == "pasted-image.png" { "Screenshot" } else { "Image" }.to_owned();
    }
    if base.chars().count() <= DISPLAY_NAME_MAX {
        return base.to_owned();
    }
    let cut: String = base.chars().take(DISPLAY_NAME_MAX - 1).collect();
    format!("{cut}…")
}

/// `attachmentAriaLabel`: the shown name, with the file's own name after it when they differ.
pub fn aria_label(name: &str) -> String {
    let human = humanize_name(name);
    let base = basename(name.trim());
    if human == base || is_opaque_name(base) {
        return human;
    }
    format!("{human} ({base})")
}

/// `formatAttachmentSize`: whole KB under 1 MB, one decimal above.
pub fn format_size(bytes: usize) -> String {
    if bytes < 1024 * 1024 {
        return format!("{} KB", ((bytes as f64 / 1024.0).round() as usize).max(1));
    }
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// `base64Bytes`: the decoded size of a base64 payload.
pub fn base64_bytes(base64: &str) -> usize {
    let padding = if base64.ends_with("==") {
        2
    } else if base64.ends_with('=') {
        1
    } else {
        0
    };
    (base64.len() * 3 / 4).saturating_sub(padding)
}

impl Attachment {
    pub fn id(&self) -> &str {
        match self {
            Attachment::Image { id, .. } | Attachment::FileRef { id, .. } | Attachment::FileEmbed { id, .. } | Attachment::FileBlob { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Attachment::Image { name, .. } | Attachment::FileRef { name, .. } | Attachment::FileEmbed { name, .. } | Attachment::FileBlob { name, .. } => name,
        }
    }

    pub fn mime_type(&self) -> &str {
        match self {
            Attachment::Image { mime_type, .. } | Attachment::FileRef { mime_type, .. } | Attachment::FileEmbed { mime_type, .. } | Attachment::FileBlob { mime_type, .. } => mime_type,
        }
    }

    /// The size in bytes; a file linked by its path has none here.
    pub fn size(&self) -> Option<usize> {
        match self {
            Attachment::Image { base64, .. } | Attachment::FileBlob { base64, .. } => Some(base64_bytes(base64)),
            Attachment::FileEmbed { size, .. } => Some(*size),
            Attachment::FileRef { .. } => None,
        }
    }

    /// Whether a chip and the viewer have a picture to show: an image's own bytes, or a linked
    /// image's thumbnail (`previewUrl`). The host draws the decoded thumb, never a `data:` URL.
    pub fn has_preview(&self) -> bool {
        match self {
            Attachment::Image { .. } => true,
            Attachment::FileRef { preview_url, .. } => preview_url.is_some(),
            Attachment::FileEmbed { .. } | Attachment::FileBlob { .. } => false,
        }
    }

    /// `pendingToAttachmentData`'s name: opaque names hidden on pictures, real names kept.
    pub fn chip_name(&self) -> String {
        if self.has_preview() {
            humanize_name(self.name())
        } else {
            self.name().to_owned()
        }
    }

    /// The temp file the app wrote for this attachment, which removing it deletes.
    pub fn owned_temp(&self) -> Option<&str> {
        match self {
            Attachment::FileRef { path, app_owned_temp: true, .. } => Some(path),
            _ => None,
        }
    }
}
