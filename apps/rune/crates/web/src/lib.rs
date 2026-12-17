//! The Rune web client's wasm entry. The page is served by the Troupe server it talks to, so
//! the server is the page's own origin. The device id and the web token live in `localStorage`
//! under the React client's keys (`termul.deviceId`, `termul.webAuthToken`), so both clients
//! sign in as the same device. A hash route that names no screen shows "Page not found"; a
//! chat route (`#/c/<sessionId>`) opens that chat. A fragment query
//! `hostLocalToken` is the desktop server's host-local credential, the same
//! name React reads, and it is not part of the route.

#![forbid(unsafe_code)]

/// `hostLocalToken` from a page fragment (`#hostLocalToken=…` or `#/c/id&hostLocalToken=…`).
/// Empty is absent. The token is not a route.
#[must_use]
pub fn host_local_token(hash: &str) -> Option<String> {
    let body = hash.trim_start_matches('#');
    for pair in body.split('&') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        if key == "hostLocalToken" {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// The hash with `hostLocalToken` removed, so the route parser does not treat the token as a path.
#[must_use]
pub fn hash_without_host_local(hash: &str) -> String {
    let body = hash.trim_start_matches('#');
    let kept: Vec<&str> = body.split('&').filter(|pair| !pair.starts_with("hostLocalToken=")).filter(|pair| !pair.is_empty()).collect();
    if kept.is_empty() { String::new() } else { format!("#{}", kept.join("&")) }
}

#[cfg(test)]
mod tests {
    use super::{hash_without_host_local, host_local_token};

    #[test]
    fn the_fragment_token_is_read_and_removed_from_the_route() {
        assert_eq!(host_local_token("#hostLocalToken=abc"), Some("abc".into()));
        assert_eq!(host_local_token("#/c/chat-1&hostLocalToken=abc"), Some("abc".into()));
        assert_eq!(host_local_token("#hostLocalToken="), None);
        assert_eq!(host_local_token("#/"), None);
        assert_eq!(hash_without_host_local("#hostLocalToken=abc"), "");
        assert_eq!(hash_without_host_local("#/c/chat-1&hostLocalToken=abc"), "#/c/chat-1");
    }
}

#[cfg(target_arch = "wasm32")]
mod page {
    use troupe_app::{Launch, Route};
    use web_sys::Storage;

    const DEVICE_KEY: &str = "termul.deviceId";
    const TOKEN_KEY: &str = "termul.webAuthToken";
    /// Same key the React client uses, so this tab keeps the credential after
    /// the fragment is removed. Never log the value.
    const HOST_LOCAL_KEY: &str = "troupe.hostLocalToken";

    fn random_hex(words: usize) -> String {
        (0..words)
            .map(|_| {
                format!(
                    "{:08x}",
                    (js_sys::Math::random() * f64::from(u32::MAX)) as u32
                )
            })
            .collect()
    }

    fn read(storage: Option<&Storage>, key: &str) -> Option<String> {
        storage?
            .get_item(key)
            .ok()
            .flatten()
            .filter(|v| !v.is_empty())
    }

    /// This browser profile's device id, minted and saved on first use.
    fn device_id(storage: Option<&Storage>) -> String {
        if let Some(id) = read(storage, DEVICE_KEY) {
            return id;
        }
        let id = format!("web-{}", random_hex(4));
        if let Some(storage) = storage
            && storage.set_item(DEVICE_KEY, &id).is_err()
        {
            log::warn!("[web] could not save the device id; this tab uses a new one");
        }
        id
    }

    pub fn launch() -> Launch {
        let Some(window) = web_sys::window() else {
            return Launch::default();
        };
        let storage = window.local_storage().ok().flatten();
        let location = window.location();
        let origin = location.origin().unwrap_or_default();
        let search = location.search().unwrap_or_default();
        let hash = location.hash().unwrap_or_default();
        let session = window.session_storage().ok().flatten();
        let from_fragment = super::host_local_token(&hash);
        if let Some(token) = &from_fragment {
            if let Some(storage) = &session
                && storage.set_item(HOST_LOCAL_KEY, token).is_err()
            {
                log::warn!("[web] could not keep the host-local credential for this tab");
            }
        }
        let host_token = from_fragment.or_else(|| read(session.as_ref(), HOST_LOCAL_KEY));
        let route_hash = super::hash_without_host_local(&hash);
        let pairing = client::device::pairing_from_fragment(&route_hash).ok().flatten();
        if pairing.is_some() {
            // Pairing secrets live in the fragment exactly once. Consume it before any
            // route sync or copy/paste can replay it, as the React client does.
            if let Ok(history) = window.history() {
                let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&location.pathname().unwrap_or_default()));
            }
        } else if route_hash != hash {
            // Drop hostLocalToken from the address bar. The value stays in this tab only.
            let path = location.pathname().unwrap_or_default();
            let url = format!("{path}{search}{route_hash}");
            if let Ok(history) = window.history() {
                let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
            }
        }
        let route = if pairing.is_some() { Route::default() } else { Route::from_hash(&route_hash) };
        let protocol = location.protocol().ok();
        let now_ms = js_sys::Date::now().max(0.0) as u64;
        let base_url = if pairing.is_some() {
            Some(origin.clone())
        } else {
            match troupe_app::resolve_web_launch_route(&origin, protocol.as_deref(), now_ms) {
                troupe_app::WebBaseUrlResolution::Url(url) => Some(url),
                troupe_app::WebBaseUrlResolution::BlockedMixedContent { host_id, reason } => {
                    log::warn!("[web] refusing insecure route for saved host {host_id}: {reason}");
                    None
                }
            }
        };
        let seed = u64::from_str_radix(&random_hex(2), 16).unwrap_or(1);
        let secure = window.is_secure_context() && client::browser_device::available();
        let config = base_url.map(|base_url| {
            // Only send the local origin's legacy bearer token or host-local credential to that same origin;
            // switched remote hosts authenticate with their own enrolled device credential.
            let same_origin = base_url == origin;
            let token = if same_origin { read(storage.as_ref(), TOKEN_KEY) } else { None };
            let host_token = if same_origin { host_token } else { None };
            client::Config {
                base_url,
                token,
                device_id: device_id(storage.as_ref()),
                client_instance_id: format!("rune-web-{}", random_hex(2)),
                seed,
                expected_host_id: None,
                host_local: host_token.map(|token| client::HostLocalCredential::new(move || Some(token.clone()))),
                device: secure.then(|| {
                    let store = client::browser_device::BrowserDeviceStore::new();
                    match pairing {
                        Some(pairing) => client::DeviceAuth::with_pairing(store, pairing),
                        None => client::DeviceAuth::new(store),
                    }
                }),
            }
        });
        Launch {
            config,
            route,
            device_security: if secure {
                client::device::DeviceSecurityState::Ready
            } else {
                client::device::DeviceSecurityState::SecureContextRequired
            },
            hash: route_hash,
            search,
            local_host_id: None,
        }
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg(target_arch = "wasm32")]
    let launch = page::launch();
    #[cfg(not(target_arch = "wasm32"))]
    let launch = troupe_app::Launch::default();
    troupe_app::app(launch).compositor(troupe_app::shell_compositor()).run();
}
