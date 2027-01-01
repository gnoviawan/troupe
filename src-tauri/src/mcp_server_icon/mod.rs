//! MCP server icons: one icon per configured MCP server, resolved host-side so
//! the Connectors menu and tool-call rows can show it (gh-2533).
//!
//! Shared by the desktop `mcp_server_icons_resolve` command and the web
//! `POST /mcp-servers/icons` route so every surface resolves identically.
//! Sources, best first, are in [`sources`]: the server's declared
//! `serverInfo.icons`, its MCP Registry icon, then favicons of its website,
//! its host and its registrable domain.
//!
//! Safety posture (server metadata and icon bytes are untrusted):
//! - The request carries no secret: no headers, env, or OAuth token, and no
//!   URL path or query (only the host is used). Icon fetches send no
//!   credentials or cookies.
//! - Declared icons: `https` (same site as the server) or inline `data:`;
//!   bytes are sniffed against PNG/JPEG/WebP/GIF/SVG, the declared type is
//!   advisory. Favicons go through the link-preview fetcher: public addresses
//!   only, bounded size, time and redirects.
//! - A server on a local or private address triggers no network request.
//! - Icons reach clients as `data:` URIs, so no CSP change and no remote URL
//!   is loaded by a client.
//! - Boundary logs carry the host only, never a URL.

mod cache;
mod server_info;
mod sources;

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod server_info_tests;
#[cfg(test)]
mod sources_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use futures::StreamExt;
use serde::{Deserialize, Serialize};

pub use server_info::{McpServerInfo, McpServerInfoIcon};
pub(crate) use sources::registrable_domain;

use cache::IconStore;
use sources::{data_uri, Fetchers, IconInput};

/// Servers resolved per request at most; the rest answer `null`.
pub const MAX_SERVERS: usize = 64;
/// Lookups that run at once within one request.
const CONCURRENCY: usize = 4;

/// The client's colour scheme, to prefer icons made for its background.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum IconThemePreference {
    Light,
    #[default]
    Dark,
}

/// One server to find an icon for. Only non-secret fields: a config's
/// headers and env are not part of this type and are ignored if sent.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpServerIconQuery {
    /// The client's server id; the reply is keyed by it.
    pub id: String,
    /// `stdio` (default), `http` or `sse`.
    #[serde(default, rename = "type")]
    pub r#type: Option<String>,
    /// The server URL (`http`/`sse`). Only its host is used.
    #[serde(default)]
    pub url: Option<String>,
    /// The MCP Registry name, for a server installed from the catalog.
    #[serde(default)]
    pub catalog_name: Option<String>,
    /// The `serverInfo` a probe of this server returned, if any.
    #[serde(default)]
    pub server_info: Option<McpServerInfo>,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpServerIconsRequest {
    pub servers: Vec<McpServerIconQuery>,
    #[serde(default)]
    pub theme: IconThemePreference,
}

/// Where a resolved icon came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum McpServerIconSource {
    /// The server's own `serverInfo.icons`.
    Declared,
    /// Its MCP Registry entry.
    Registry,
    /// The favicon of its `serverInfo.websiteUrl`.
    Website,
    /// The favicon of the server URL's host.
    Origin,
    /// The favicon of the host's registrable domain.
    Domain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpServerIcon {
    /// `data:image/…;base64,…`
    pub data_uri: String,
    pub source: McpServerIconSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(
    description = "Icons by server id. `null` means no icon was found: show the letter tile."
)]
pub struct McpServerIconsReply {
    pub icons: BTreeMap<String, Option<McpServerIcon>>,
}

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keep resolved icons in `dir` across restarts. Call once at startup,
/// before the first request; without it icons are cached in memory only.
pub fn init(dir: PathBuf) {
    if CACHE_DIR.set(dir).is_err() {
        boundary_warn("icon cache directory already set");
        return;
    }
    let store = store();
    std::thread::spawn(move || store.prune());
}

fn store() -> Arc<IconStore> {
    static STORE: OnceLock<Arc<IconStore>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            Arc::new(IconStore::new(
                CACHE_DIR.get().cloned(),
                Arc::new(std::time::SystemTime::now),
            ))
        })
        .clone()
}

fn declared_client() -> Option<&'static crate::mcp_catalog::icon::IconClient> {
    use crate::mcp_catalog::icon::{system_lookup, IconClient, Policy};
    static CLIENT: OnceLock<Option<IconClient>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            IconClient::new(Policy::PUBLIC_HTTPS, system_lookup())
                .map_err(|error| boundary_warn(&format!("icon client failed to build: {error}")))
                .ok()
        })
        .as_ref()
}

fn live_fetchers() -> Fetchers {
    Fetchers {
        declared: Arc::new(|url| {
            Box::pin(async move {
                let host = url.host_str().unwrap_or("").to_string();
                match declared_client()?.fetch(&url).await {
                    Ok(icon) => Some(data_uri(&icon)),
                    Err(error) => {
                        boundary_info(&format!("declared icon from {host} skipped: {error}"));
                        None
                    }
                }
            })
        }),
        registry: Arc::new(|name| {
            Box::pin(async move {
                let service = crate::mcp_catalog::McpCatalogService::shared().await;
                service.icon(&name).await.ok().map(|icon| data_uri(&icon))
            })
        }),
        favicon: Arc::new(|url| {
            Box::pin(async move { crate::link_preview::site_icon(&url).await })
        }),
    }
}

/// Resolve icons for `request.servers` (at most [`MAX_SERVERS`]). Every id in
/// the request is in the reply; `null` means no icon.
pub async fn resolve_icons(request: McpServerIconsRequest) -> McpServerIconsReply {
    resolve_with(request, &store(), &live_fetchers()).await
}

pub(crate) async fn resolve_with(
    request: McpServerIconsRequest,
    store: &IconStore,
    fetchers: &Fetchers,
) -> McpServerIconsReply {
    if request.servers.len() > MAX_SERVERS {
        boundary_warn(&format!(
            "icon request for {} servers; resolving the first {MAX_SERVERS}",
            request.servers.len()
        ));
    }
    let mut icons = BTreeMap::new();
    let mut by_key: HashMap<String, (IconInput, Vec<String>)> = HashMap::new();
    for (index, server) in request.servers.into_iter().enumerate() {
        if index >= MAX_SERVERS {
            icons.insert(server.id, None);
            continue;
        }
        let input = IconInput::new(
            server.r#type.as_deref(),
            server.url.as_deref(),
            server.catalog_name.as_deref(),
            server.server_info.as_ref(),
            request.theme,
        );
        let key = cache::key(&input);
        if let Some(hit) = store.get(&key) {
            icons.insert(server.id, hit);
            continue;
        }
        by_key
            .entry(key)
            .or_insert_with(|| (input, Vec::new()))
            .1
            .push(server.id);
    }
    let resolved: Vec<_> = futures::stream::iter(by_key)
        .map(|(key, (input, ids))| async move {
            let icon = sources::resolve_uncached(&input, fetchers).await;
            match &icon {
                Some(icon) => boundary_info(&format!(
                    "icon resolved source={} host={}",
                    source_name(icon.source),
                    input.log_host()
                )),
                None => boundary_info(&format!("icon unavailable host={}", input.log_host())),
            }
            (key, icon, ids)
        })
        .buffer_unordered(CONCURRENCY)
        .collect()
        .await;
    for (key, icon, ids) in resolved {
        store.put(&key, icon.clone());
        for id in ids {
            icons.insert(id, icon.clone());
        }
    }
    McpServerIconsReply { icons }
}

fn source_name(source: McpServerIconSource) -> &'static str {
    match source {
        McpServerIconSource::Declared => "declared",
        McpServerIconSource::Registry => "registry",
        McpServerIconSource::Website => "website",
        McpServerIconSource::Origin => "origin",
        McpServerIconSource::Domain => "domain",
    }
}

/// Durable boundary log on both logger facades the crate uses (desktop `log`,
/// `troupe-server` `tracing`). Callers pass a host at most, never a URL.
fn boundary_info(message: &str) {
    log::info!("[mcp_server_icon] {message}");
    tracing::info!(target: "termul::mcp_server_icon", "{message}");
}

fn boundary_warn(message: &str) {
    log::warn!("[mcp_server_icon] {message}");
    tracing::warn!(target: "termul::mcp_server_icon", "{message}");
}
