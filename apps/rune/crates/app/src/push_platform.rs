//! Platform storage, payload/deep-link codec, and browser JS interop (`globalThis.TROUPE_PUSH`)
//! for `push.rs`.

use serde_json::Value;

use crate::push::{BridgeEvent, HIDDEN_BODY_NEEDS_YOU, HIDDEN_TITLE};

#[cfg(target_arch = "wasm32")]
pub(crate) type Inbox = std::rc::Rc<std::cell::RefCell<Vec<BridgeEvent>>>;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Inbox = std::sync::Arc<std::sync::Mutex<Vec<BridgeEvent>>>;

#[cfg(target_arch = "wasm32")]
pub(crate) fn drain_inbox(inbox: &Inbox) -> Vec<BridgeEvent> {
    inbox.borrow_mut().drain(..).collect()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn drain_inbox(inbox: &Inbox) -> Vec<BridgeEvent> {
    inbox.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect()
}

const PAYLOAD_VERSION: u32 = 1;

/// A parsed launch deep link (`?host=<hostId>&chat=<chatId>` or `?chat=<chatId>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub host_id: Option<String>,
    pub chat_id: String,
}

/// A validated v1 Web Push payload. `deep_link` is always constructed from `host_id` and
/// `chat_id`; any `url` field carried by the payload is ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedPush {
    pub event_id: String,
    pub host_id: String,
    pub chat_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub tag: String,
    pub deep_link: String,
}

/// Build a same-origin relative deep link strictly from validated `host_id` and `chat_id`.
pub fn build_deep_link(host_id: &str, chat_id: Option<&str>) -> String {
    let encoded_host = percent_encode_query_value(host_id);
    match chat_id.filter(|id| !id.is_empty()) {
        Some(chat_id) => {
            format!("/?host={encoded_host}&chat={}", percent_encode_query_value(chat_id))
        }
        None => format!("/?host={encoded_host}"),
    }
}

/// Validate a v1 push payload JSON string and construct a safe same-origin deep link from its
/// `hostId` and `chatId`. Any `url` field in the payload is ignored.
pub fn parse_push_payload(raw: &str) -> Option<ValidatedPush> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let obj = value.as_object()?;
    if obj.get("v").and_then(Value::as_u64) != Some(u64::from(PAYLOAD_VERSION)) {
        return None;
    }
    let event_id = obj.get("eventId").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_owned();
    let host_id = obj.get("hostId").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_owned();
    let chat_id = obj
        .get("chatId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let kind = obj.get("kind").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_owned();
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(HIDDEN_TITLE)
        .to_owned();
    let body = obj
        .get("body")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(HIDDEN_BODY_NEEDS_YOU)
        .to_owned();
    let deep_link = build_deep_link(&host_id, chat_id.as_deref());
    let tag = event_id.clone();
    Some(ValidatedPush { event_id, host_id, chat_id, kind, title, body, tag, deep_link })
}

/// Parse launch query parameters (`?host=<hostId>&chat=<chatId>` or `?chat=<chatId>`).
pub fn parse_deep_link(search: &str) -> Option<DeepLink> {
    let query = search.strip_prefix('?').unwrap_or(search);
    if query.is_empty() {
        return None;
    }
    let mut host_id = None;
    let mut chat_id = None;
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let decoded = percent_decode_query_value(value);
        if decoded.is_empty() {
            continue;
        }
        match key {
            "host" if host_id.is_none() => host_id = Some(decoded),
            "chat" if chat_id.is_none() => chat_id = Some(decoded),
            _ => {}
        }
    }
    Some(DeepLink { host_id, chat_id: chat_id? })
}

fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn percent_decode_query_value(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| char::from(b).to_digit(16);
                if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod storage {
    const HIDE_KEY: &str = "troupe.push.hideContent";
    const SUB_ID_KEY: &str = "troupe.push.subscriptionId";

    fn store() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    pub fn load_hide_content() -> Option<bool> {
        match store()?.get_item(HIDE_KEY).ok().flatten()?.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    pub fn save_hide_content(hide: bool) {
        if let Some(store) = store()
            && store.set_item(HIDE_KEY, if hide { "true" } else { "false" }).is_err()
        {
            log::warn!("[push] could not save notification privacy preference to localStorage");
        }
    }

    pub fn load_subscription_id() -> Option<String> {
        store()?.get_item(SUB_ID_KEY).ok().flatten().filter(|id| !id.is_empty())
    }

    pub fn save_subscription_id(id: Option<&str>) {
        if let Some(store) = store() {
            match id {
                Some(id) => {
                    let _ = store.set_item(SUB_ID_KEY, id);
                }
                None => {
                    let _ = store.remove_item(SUB_ID_KEY);
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod storage {
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Prefs {
        hide_content: bool,
    }

    pub fn load_hide_content() -> Option<bool> {
        let path = crate::remote_hosts::push_prefs_file()?;
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<Prefs>(&text).ok().map(|p| p.hide_content)
    }

    pub fn save_hide_content(hide: bool) {
        let Some(path) = crate::remote_hosts::push_prefs_file() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(&Prefs { hide_content: hide })
            && let Err(error) = std::fs::write(&path, text)
        {
            log::warn!("[push] could not save notification privacy preference: {error}");
        }
    }

    pub fn load_subscription_id() -> Option<String> {
        None
    }

    pub fn save_subscription_id(_id: Option<&str>) {}
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod bridge {
    use rune::Waker;
    use serde::Deserialize;
    use troupe_protocol::ws::PushSubscription;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::JsValue;

    use crate::push::{ActiveSubscription, BridgeEvent, PermissionState, PushEnvironment};
    use crate::push_platform::Inbox;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DetectWire {
        secure_context: bool,
        is_ios: bool,
        is_standalone: bool,
        service_worker: bool,
        push_manager: bool,
        notification: bool,
        permission: String,
        origin: String,
    }

    #[derive(Deserialize)]
    struct ExistingWire {
        ok: bool,
        subscription: Option<PushSubscription>,
        origin: Option<String>,
        message: Option<String>,
    }

    #[derive(Deserialize)]
    struct SubscribeWire {
        ok: bool,
        subscription: Option<PushSubscription>,
        origin: Option<String>,
        code: Option<String>,
        message: Option<String>,
    }

    #[derive(Deserialize)]
    struct UnsubscribeWire {
        ok: bool,
        message: Option<String>,
    }

    fn obj() -> Option<JsValue> {
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("TROUPE_PUSH"))
            .ok()
            .filter(|v| !v.is_undefined() && !v.is_null())
    }

    fn call0(name: &str) -> Option<JsValue> {
        let bridge = obj()?;
        let func = js_sys::Reflect::get(&bridge, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call0(&bridge).ok()
    }

    fn call1(name: &str, arg: &str) -> Option<JsValue> {
        let bridge = obj()?;
        let func = js_sys::Reflect::get(&bridge, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call1(&bridge, &JsValue::from_str(arg)).ok()
    }

    fn push_event(inbox: &Inbox, wake: &Option<Waker>, event: BridgeEvent) {
        inbox.borrow_mut().push(event);
        if let Some(wake) = wake {
            wake();
        }
    }

    pub fn detect() -> Option<PushEnvironment> {
        let text = call0("detectJson")?.as_string()?;
        let wire: DetectWire = serde_json::from_str(&text).ok()?;
        Some(PushEnvironment {
            is_web: true,
            secure_context: wire.secure_context,
            is_ios: wire.is_ios,
            is_standalone: wire.is_standalone,
            service_worker: wire.service_worker,
            push_manager: wire.push_manager,
            notification: wire.notification,
            permission: PermissionState::from_str(&wire.permission),
            origin: wire.origin,
        })
    }

    pub fn request_permission(inbox: Inbox, wake: Option<Waker>) -> bool {
        let Some(promise) =
            call0("requestPermission").and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let state = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .map_or(PermissionState::Denied, |s| PermissionState::from_str(&s));
            push_event(&inbox, &wake, BridgeEvent::Permission(state));
        });
        true
    }

    pub fn check_existing(inbox: Inbox, wake: Option<Waker>) {
        let Some(promise) =
            call0("existingSubscriptionJson").and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            push_event(
                &inbox,
                &wake,
                BridgeEvent::Existing(Err("Browser push bridge is unavailable".into())),
            );
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(value) => match value.as_string() {
                    Some(text) => match serde_json::from_str::<ExistingWire>(&text) {
                        Ok(wire) if wire.ok => match (wire.subscription, wire.origin) {
                            (Some(subscription), Some(origin)) => {
                                Ok(Some(ActiveSubscription { subscription, origin }))
                            }
                            (None, _) => Ok(None),
                            (Some(_), None) => {
                                Err("Missing origin for existing push subscription".into())
                            }
                        },
                        Ok(wire) => Err(wire
                            .message
                            .unwrap_or_else(|| "Could not inspect push subscription".into())),
                        Err(_) => Err("Unreadable existing push subscription reply".into()),
                    },
                    None => Err("Empty existing push subscription reply".into()),
                },
                Err(_) => Err("Could not inspect push subscription".into()),
            };
            push_event(&inbox, &wake, BridgeEvent::Existing(outcome));
        });
    }

    pub fn subscribe(vapid_public_key: &str, inbox: Inbox, wake: Option<Waker>) -> bool {
        let Some(promise) = call1("subscribe", vapid_public_key)
            .and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|text| serde_json::from_str::<SubscribeWire>(&text).ok())
                .map_or_else(
                    || Err(("failed".into(), "Could not subscribe to Web Push".into())),
                    |wire| {
                        if wire.ok
                            && let (Some(subscription), Some(origin)) =
                                (wire.subscription, wire.origin)
                        {
                            Ok(ActiveSubscription { subscription, origin })
                        } else {
                            Err((
                                wire.code.unwrap_or_else(|| "failed".into()),
                                wire.message.unwrap_or_else(|| "Push subscribe failed".into()),
                            ))
                        }
                    },
                );
            push_event(&inbox, &wake, BridgeEvent::Subscribed(outcome));
        });
        true
    }

    pub fn unsubscribe(inbox: Inbox, wake: Option<Waker>) -> bool {
        let Some(promise) = call0("unsubscribe").and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|text| serde_json::from_str::<UnsubscribeWire>(&text).ok())
                .map_or(Ok(()), |wire| {
                    if wire.ok {
                        Ok(())
                    } else {
                        Err(wire.message.unwrap_or_else(|| "Push unsubscribe failed".into()))
                    }
                });
            push_event(&inbox, &wake, BridgeEvent::Unsubscribed(outcome));
        });
        true
    }

    /// Remove consumed `host`/`chat` deep-link params from the address bar so a later reload
    /// does not replay the notification target.
    pub fn clear_deep_link_query() {
        let Some(window) = web_sys::window() else { return };
        let Ok(history) = window.history() else { return };
        let location = window.location();
        let search = location.search().unwrap_or_default();
        if search.is_empty() {
            return;
        }
        let kept: Vec<&str> = search
            .strip_prefix('?')
            .unwrap_or(&search)
            .split('&')
            .filter(|pair| {
                let key = pair.split_once('=').map_or(*pair, |(k, _)| k);
                !key.is_empty() && key != "host" && key != "chat"
            })
            .collect();
        let path = location.pathname().unwrap_or_else(|_| "/".into());
        let hash = location.hash().unwrap_or_default();
        let next = if kept.is_empty() {
            format!("{path}{hash}")
        } else {
            format!("{path}?{}{hash}", kept.join("&"))
        };
        let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&next));
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod bridge {
    use rune::Waker;

    use crate::push::PushEnvironment;
    use crate::push_platform::Inbox;

    pub fn detect() -> Option<PushEnvironment> {
        None
    }

    pub fn request_permission(_inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }

    pub fn check_existing(_inbox: Inbox, _wake: Option<Waker>) {}

    pub fn subscribe(_vapid_public_key: &str, _inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }

    pub fn unsubscribe(_inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }

    pub fn clear_deep_link_query() {}
}
