//! The Rune web client's wasm entry. The page is served by the Troupe server it talks to, so
//! the server is the page's own origin. The device id and the web token live in `localStorage`
//! under the React client's keys (`termul.deviceId`, `termul.webAuthToken`), so both clients
//! sign in as the same device. A hash route that names no screen shows "Page not found"; a
//! chat route (`#/c/<sessionId>`) opens that chat.

#![forbid(unsafe_code)]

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
        let raw_hash = location.hash().unwrap_or_default();
        let fragment = client::take_host_local_token(&raw_hash);
        let session = window.session_storage().ok().flatten();
        if let Some(token) = &fragment.token {
            if let Some(storage) = &session
                && storage.set_item(HOST_LOCAL_KEY, token).is_err()
            {
                log::warn!("[web] could not keep the host-local credential for this tab");
            }
        }
        let host_token = fragment.token.clone().or_else(|| read(session.as_ref(), HOST_LOCAL_KEY));
        let hash = fragment.hash;
        let pairing = client::device::pairing_from_fragment(&hash).ok().flatten();
        if pairing.is_some() {
            // Pairing secrets live in the fragment exactly once. Consume it before any
            // route sync or copy/paste can replay it, as the React client does.
            if let Ok(history) = window.history() {
                let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&location.pathname().unwrap_or_default()));
            }
        } else if hash != raw_hash {
            // Drop hostLocalToken from the address bar. The value stays in this tab only.
            let path = location.pathname().unwrap_or_default();
            let search = location.search().unwrap_or_default();
            let url = format!("{path}{search}{hash}");
            if let Ok(history) = window.history() {
                let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
            }
        }
        let route = if pairing.is_some() { Route::default() } else { Route::from_hash(&hash) };
        let seed = u64::from_str_radix(&random_hex(2), 16).unwrap_or(1);
        let secure = window.is_secure_context() && client::browser_device::available();
        Launch {
            config: Some(client::Config {
                base_url: origin,
                token: read(storage.as_ref(), TOKEN_KEY),
                device_id: device_id(storage.as_ref()),
                client_instance_id: format!("rune-web-{}", random_hex(2)),
                seed,
                host_local: host_token.filter(|token| !token.is_empty()).map(|token| {
                    client::HostLocalCredential::new(move || Some(token.clone()))
                }),
                device: secure.then(|| {
                    let store = client::browser_device::BrowserDeviceStore::new();
                    match pairing {
                        Some(pairing) => client::DeviceAuth::with_pairing(store, pairing),
                        None => client::DeviceAuth::new(store),
                    }
                }),
            }),
            route,
            device_security: if secure {
                client::device::DeviceSecurityState::Ready
            } else {
                client::device::DeviceSecurityState::SecureContextRequired
            },
            hash,
        }
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg(target_arch = "wasm32")]
    let launch = page::launch();
    #[cfg(not(target_arch = "wasm32"))]
    let launch = troupe_app::Launch::default();
    troupe_app::app(launch).run();
}
