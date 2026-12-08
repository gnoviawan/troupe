//! Where an MCP server's icon comes from, best first, and the fetch of each.
//!
//! 1. Icons the server declares in `serverInfo.icons` (theme match first).
//! 2. Its MCP Registry icon, when it was installed from the catalog.
//! 3. The favicon of `serverInfo.websiteUrl`.
//! 4. The favicon of the server URL's host (`mcp.example.com`).
//! 5. The favicon of that host's registrable domain (`example.com`).
//!
//! Per the MCP icon rules, a declared `https` icon or website must be on the
//! server's own site (same registrable domain). A stdio server has no site,
//! so its declared icons are taken as is. A server on a local or private
//! address never causes a network fetch: only an inline `data:` icon counts.

use std::net::IpAddr;
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use futures::future::BoxFuture;
use url::Url;

use super::server_info::{McpServerInfo, MAX_INLINE_ICON_BYTES};
use super::{IconThemePreference, McpServerIcon, McpServerIconSource};
use crate::mcp_catalog::icon::{sniff, Icon};

/// Declared `https` icons tried at most before moving to the next source.
const MAX_DECLARED_FETCHES: usize = 3;

/// The non-secret facts icon resolution needs about one server.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub(crate) struct IconInput {
    pub transport: String,
    /// The server URL's host, lowercase. Never the path or query, which can
    /// carry tokens.
    pub host: Option<String>,
    pub public: bool,
    pub catalog_name: Option<String>,
    pub server_info: Option<McpServerInfo>,
    pub theme: IconThemePreference,
}

impl IconInput {
    pub(crate) fn new(
        transport: Option<&str>,
        url: Option<&str>,
        catalog_name: Option<&str>,
        server_info: Option<&McpServerInfo>,
        theme: IconThemePreference,
    ) -> Self {
        let transport = transport
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "stdio".to_string());
        let url = (transport != "stdio")
            .then(|| url.and_then(|raw| Url::parse(raw.trim()).ok()))
            .flatten()
            .filter(|url| matches!(url.scheme(), "http" | "https"));
        Self {
            host: url
                .as_ref()
                .and_then(Url::host_str)
                .map(|host| host.trim_end_matches('.').to_ascii_lowercase()),
            public: url.as_ref().is_some_and(crate::link_preview::is_public_url),
            transport,
            catalog_name: catalog_name
                .map(str::trim)
                .filter(|name| !name.is_empty() && name.len() <= 256)
                .map(str::to_string),
            server_info: server_info.and_then(McpServerInfo::sanitized),
            theme,
        }
    }

    /// Where the server lives, for the same-site rule and the favicon steps.
    pub(crate) fn site(&self) -> Site {
        if self.transport == "stdio" {
            return Site::Stdio;
        }
        match &self.host {
            Some(host) if self.public => Site::Remote {
                host: host.clone(),
                domain: registrable_domain(host),
            },
            _ => Site::Local,
        }
    }

    /// The host part of a boundary log line: never a URL.
    pub(crate) fn log_host(&self) -> &str {
        match self.site() {
            Site::Stdio => "stdio",
            Site::Local => "local",
            Site::Remote { .. } => self.host.as_deref().unwrap_or(""),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Site {
    /// A stdio server: no URL, so no site to compare with.
    Stdio,
    /// An `http`/`sse` server on a public host.
    Remote {
        host: String,
        /// The registrable domain (`example.com` for `mcp.example.com`);
        /// `None` for an IP address.
        domain: Option<String>,
    },
    /// No usable URL, or a local/private host: nothing is fetched.
    Local,
}

/// The registrable ("main") domain of a host name, from the Public Suffix
/// List: `mcp.example.co.uk` → `example.co.uk`. `None` for an IP address or a
/// bare public suffix.
pub(crate) fn registrable_domain(host: &str) -> Option<String> {
    let host = host.trim_end_matches('.');
    if host.parse::<IpAddr>().is_ok() || host.starts_with('[') {
        return None;
    }
    psl::domain_str(host).map(str::to_ascii_lowercase)
}

impl Site {
    /// Whether `url` belongs to this server's site (the MCP rule that a
    /// declared icon comes from the server's own origin, widened to the
    /// registrable domain so `cdn.example.com` serves `mcp.example.com`).
    pub(crate) fn owns(&self, url: &Url) -> bool {
        match self {
            Self::Stdio => true,
            Self::Local => false,
            Self::Remote { host, domain } => {
                let Some(other) = url.host_str() else {
                    return false;
                };
                let other = other.trim_end_matches('.').to_ascii_lowercase();
                match domain {
                    Some(domain) => registrable_domain(&other).as_deref() == Some(domain),
                    None => &other == host,
                }
            }
        }
    }
}

/// One thing to try, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// A declared inline icon, already validated: a `data:` URI.
    Inline(String),
    /// A declared `https` icon to fetch.
    Declared(Url),
    /// The MCP Registry icon of this catalog server name.
    Registry(String),
    /// A site whose favicon to fetch.
    Favicon(Url, McpServerIconSource),
}

impl Step {
    pub(crate) fn source(&self) -> McpServerIconSource {
        match self {
            Self::Inline(_) | Self::Declared(_) => McpServerIconSource::Declared,
            Self::Registry(_) => McpServerIconSource::Registry,
            Self::Favicon(_, source) => *source,
        }
    }
}

/// The steps for `input`, best first. Pure: nothing is fetched here.
pub(crate) fn plan(input: &IconInput) -> Vec<Step> {
    let site = input.site();
    let mut steps = Vec::new();
    if let Some(info) = &input.server_info {
        let wanted = match input.theme {
            IconThemePreference::Light => "light",
            IconThemePreference::Dark => "dark",
        };
        let mut icons: Vec<_> = info.icons.iter().collect();
        // Made for this theme, then any theme, then the other theme.
        icons.sort_by_key(|icon| match icon.theme.as_deref() {
            Some(theme) if theme == wanted => 0,
            None => 1,
            Some(_) => 2,
        });
        let mut fetches = 0;
        for icon in icons {
            if icon.src.starts_with("data:") {
                if let Some(uri) = inline_icon(&icon.src) {
                    steps.push(Step::Inline(uri));
                }
            } else if let Ok(url) = Url::parse(&icon.src) {
                if fetches < MAX_DECLARED_FETCHES && url.scheme() == "https" && site.owns(&url) {
                    fetches += 1;
                    steps.push(Step::Declared(url));
                }
            }
        }
    }
    if let Some(name) = &input.catalog_name {
        steps.push(Step::Registry(name.clone()));
    }
    let mut favicon = |url: Url, source| {
        let seen = steps
            .iter()
            .any(|step| matches!(step, Step::Favicon(known, _) if known == &url));
        if !seen && crate::link_preview::is_public_url(&url) {
            steps.push(Step::Favicon(url, source));
        }
    };
    if let Some(website) = input
        .server_info
        .as_ref()
        .and_then(|info| info.website_url.as_deref())
        .and_then(|raw| Url::parse(raw).ok())
        .filter(|url| site.owns(url))
    {
        favicon(website, McpServerIconSource::Website);
    }
    if let Site::Remote { host, domain } = &site {
        if let Ok(origin) = Url::parse(&format!("https://{host}/")) {
            favicon(origin, McpServerIconSource::Origin);
        }
        if let Some(domain) = domain.as_ref().filter(|domain| *domain != host) {
            if let Ok(root) = Url::parse(&format!("https://{domain}/")) {
                favicon(root, McpServerIconSource::Domain);
            }
        }
    }
    steps
}

/// A declared `data:image/…;base64,` icon whose bytes really are a PNG,
/// JPEG, WebP, GIF or SVG, re-labelled with the sniffed type. The declared
/// type is advisory.
pub(crate) fn inline_icon(raw: &str) -> Option<String> {
    let (header, payload) = raw.split_once(',')?;
    let header = header.to_ascii_lowercase();
    if !header.starts_with("data:image/") || !header.ends_with(";base64") {
        return None;
    }
    let bytes = B64.decode(payload).ok()?;
    if bytes.len() > MAX_INLINE_ICON_BYTES {
        return None;
    }
    let kind = sniff(&bytes)?;
    Some(format!(
        "data:{};base64,{}",
        kind.mime(),
        B64.encode(&bytes)
    ))
}

/// A fetched icon as a `data:` URI.
pub(crate) fn data_uri(icon: &Icon) -> String {
    format!(
        "data:{};base64,{}",
        icon.content_type.mime(),
        B64.encode(&icon.bytes)
    )
}

type FetchUrl = Arc<dyn Fn(Url) -> BoxFuture<'static, Option<String>> + Send + Sync>;
type FetchName = Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>;

/// The network side of each step, each answering a `data:` URI or `None`.
/// Tests swap these for fakes.
#[derive(Clone)]
pub(crate) struct Fetchers {
    pub declared: FetchUrl,
    pub registry: FetchName,
    pub favicon: FetchUrl,
}

/// Try the steps in order and keep the first icon.
pub(crate) async fn resolve_uncached(
    input: &IconInput,
    fetchers: &Fetchers,
) -> Option<McpServerIcon> {
    for step in plan(input) {
        let source = step.source();
        let found = match step {
            Step::Inline(uri) => Some(uri),
            Step::Declared(url) => (fetchers.declared)(url).await,
            Step::Registry(name) => (fetchers.registry)(name).await,
            Step::Favicon(url, _) => (fetchers.favicon)(url).await,
        };
        if let Some(data_uri) = found {
            return Some(McpServerIcon { data_uri, source });
        }
    }
    None
}
