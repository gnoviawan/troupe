//! The `serverInfo` an MCP server sends in its `initialize` result (MCP
//! 2025-11-25 `Implementation`), trimmed to what icon resolution and the UI
//! use. The probe produces it; the icon request echoes it back, so the same
//! caps run on both sides: the echoed copy is client-supplied and untrusted.

use rmcp::model::{IconTheme, Implementation};
use serde::{Deserialize, Serialize};
use url::Url;

/// Declared icons kept at most.
pub(crate) const MAX_ICONS: usize = 8;
/// The longest `https` icon or website URL kept.
pub(crate) const MAX_URL_CHARS: usize = 4096;
/// The largest inline icon kept, decoded.
pub(crate) const MAX_INLINE_ICON_BYTES: usize = 128 * 1024;
/// The longest inline `data:` icon kept: the base64 of
/// [`MAX_INLINE_ICON_BYTES`] plus its `data:image/…;base64,` header.
pub(crate) const MAX_DATA_URI_CHARS: usize = MAX_INLINE_ICON_BYTES.div_ceil(3) * 4 + 64;
const MAX_TITLE_CHARS: usize = 200;
const MAX_SIZES: usize = 8;
const MAX_SIZE_CHARS: usize = 16;
const MAX_MIME_CHARS: usize = 64;

/// What an MCP server says about itself in `initialize`.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[schemars(
    description = "What an MCP server said about itself in `initialize` (`serverInfo`), trimmed: its display title, website and declared icons. Icon `src` is an `https` or `data:image/…;base64` URI."
)]
pub struct McpServerInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website_url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<McpServerInfoIcon>,
}

/// One declared icon (MCP `Icon`).
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInfoIcon {
    pub src: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<String>,
    /// `light` (made for a light background) or `dark`; none fits either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
}

impl McpServerInfo {
    /// The trimmed `serverInfo` of an `initialize` result, or `None` when it
    /// carries nothing the UI uses.
    pub(crate) fn from_implementation(info: &Implementation) -> Option<Self> {
        let icons = info
            .icons
            .iter()
            .flatten()
            .map(|icon| McpServerInfoIcon {
                src: icon.src.clone(),
                mime_type: icon.mime_type.clone(),
                sizes: icon.sizes.clone().unwrap_or_default(),
                theme: icon.theme.and_then(|theme| match theme {
                    IconTheme::Light => Some("light".to_string()),
                    IconTheme::Dark => Some("dark".to_string()),
                    #[allow(unreachable_patterns)] // `IconTheme` is non-exhaustive.
                    _ => None,
                }),
            })
            .collect();
        Self {
            title: info.title.clone(),
            website_url: info.website_url.clone(),
            icons,
        }
        .sanitized()
    }

    /// This info with every cap applied and unusable entries dropped, or
    /// `None` when nothing is left.
    pub(crate) fn sanitized(&self) -> Option<Self> {
        let out = Self {
            title: self.title.as_deref().and_then(clean_title),
            website_url: self.website_url.as_deref().and_then(clean_website),
            icons: self
                .icons
                .iter()
                .filter_map(McpServerInfoIcon::sanitized)
                .take(MAX_ICONS)
                .collect(),
        };
        (out.title.is_some() || out.website_url.is_some() || !out.icons.is_empty()).then_some(out)
    }
}

impl McpServerInfoIcon {
    fn sanitized(&self) -> Option<Self> {
        Some(Self {
            src: clean_icon_src(&self.src)?,
            mime_type: self
                .mime_type
                .as_deref()
                .map(str::trim)
                .filter(|mime| !mime.is_empty() && mime.len() <= MAX_MIME_CHARS)
                .map(str::to_ascii_lowercase),
            sizes: self
                .sizes
                .iter()
                .map(|size| size.trim())
                .filter(|size| !size.is_empty() && size.len() <= MAX_SIZE_CHARS)
                .take(MAX_SIZES)
                .map(str::to_string)
                .collect(),
            theme: self
                .theme
                .as_deref()
                .map(str::to_ascii_lowercase)
                .filter(|theme| theme == "light" || theme == "dark"),
        })
    }
}

fn clean_title(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then(|| collapsed.chars().take(MAX_TITLE_CHARS).collect())
}

/// An `http(s)` URL with a host and no credentials, at most
/// [`MAX_URL_CHARS`].
fn web_url(raw: &str, schemes: &[&str]) -> Option<Url> {
    let raw = raw.trim();
    if raw.len() > MAX_URL_CHARS || raw.chars().any(char::is_control) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    (schemes.contains(&url.scheme())
        && url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn clean_website(raw: &str) -> Option<String> {
    web_url(raw, &["https", "http"]).map(String::from)
}

/// An `https` URL, or a `data:image/…;base64,` URI no longer than
/// [`MAX_DATA_URI_CHARS`]. The spec forbids every other scheme.
fn clean_icon_src(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with("data:") {
        let inline = raw.len() <= MAX_DATA_URI_CHARS
            && raw
                .get(..11)
                .is_some_and(|head| head.eq_ignore_ascii_case("data:image/"))
            && !raw.chars().any(|c| c.is_control() || c.is_whitespace());
        return inline.then(|| raw.to_string());
    }
    web_url(raw, &["https"]).map(String::from)
}
