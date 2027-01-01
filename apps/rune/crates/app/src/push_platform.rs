//! Payload/deep-link codec and browser JS interop (`globalThis.TROUPE_PUSH`) for `push.rs`.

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
/// Rune web bundle mount path so notification clicks load Rune directly without a `/` → `/rune/`
/// redirect stripping `?host=...&chat=...`.
pub const RUNE_DEEP_LINK_PATH: &str = "/rune/";

/// A parsed push deep link (`?host=<hostId>&chat=<chatId>`, `?host=<hostId>`, or `?chat=<chatId>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub host_id: Option<String>,
    pub chat_id: Option<String>,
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

/// Build a same-origin Rune deep link strictly from validated `host_id` and `chat_id`.
/// Targets `/rune/?host=...` so the server serves Rune directly and keeps query params intact.
pub fn build_deep_link(host_id: &str, chat_id: Option<&str>) -> String {
    let encoded_host = percent_encode_query_value(host_id);
    match chat_id.filter(|id| !id.is_empty()) {
        Some(chat_id) => {
            format!(
                "{RUNE_DEEP_LINK_PATH}?host={encoded_host}&chat={}",
                percent_encode_query_value(chat_id)
            )
        }
        None => format!("{RUNE_DEEP_LINK_PATH}?host={encoded_host}"),
    }
}

/// Validate a v1 push payload JSON string and construct a safe same-origin Rune deep link from
/// its `hostId` and `chatId`. Any `url` field in the payload is ignored.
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

/// Parse launch query parameters (`?host=<hostId>&chat=<chatId>`, `?host=<hostId>`, or `?chat=<chatId>`).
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
        let trimmed = decoded.trim();
        if trimmed.is_empty() {
            continue;
        }
        match key {
            "host" if host_id.is_none() => host_id = Some(trimmed.to_owned()),
            "chat" if chat_id.is_none() => chat_id = Some(trimmed.to_owned()),
            _ => {}
        }
    }
    if host_id.is_none() && chat_id.is_none() {
        return None;
    }
    Some(DeepLink { host_id, chat_id })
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
pub(crate) mod bridge {
    use rune::Waker;
    use serde::Deserialize;
    use troupe_protocol::ws::PushSubscription;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::prelude::JsValue;

    use crate::push::{ActiveSubscription, BridgeEvent, PermissionState, PushEnvironment};
    use crate::push_platform::{DeepLink, Inbox};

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
    #[serde(rename_all = "camelCase")]
    struct ExistingWire {
        ok: bool,
        subscription: Option<PushSubscription>,
        origin: Option<String>,
        application_server_key: Option<String>,
        message: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SubscribeWire {
        ok: bool,
        subscription: Option<PushSubscription>,
        origin: Option<String>,
        application_server_key: Option<String>,
        code: Option<String>,
        endpoint: Option<String>,
        message: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct NavigateWire {
        host_id: Option<String>,
        chat_id: Option<String>,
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

    fn call1(name: &str, arg: &JsValue) -> Option<JsValue> {
        let bridge = obj()?;
        let func = js_sys::Reflect::get(&bridge, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call1(&bridge, arg).ok()
    }

    fn call2(name: &str, arg1: &JsValue, arg2: &JsValue) -> Option<JsValue> {
        let bridge = obj()?;
        let func = js_sys::Reflect::get(&bridge, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        func.call2(&bridge, arg1, arg2).ok()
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

    /// Whether the push called `id` came to this device while the page was open.
    pub fn has_come(id: &str) -> bool {
        call1("hasCome", &JsValue::from_str(id)).and_then(|come| come.as_bool()).unwrap_or(false)
    }

    /// The page itself shows `notice` for the news called `id`. It goes when the push comes.
    pub fn is_shown(id: &str, notice: &JsValue) {
        call2("isShown", &JsValue::from_str(id), notice);
    }

    /// Subscribe to in-place `troupe:push-navigate` messages forwarded by `TROUPE_PUSH`.
    pub fn subscribe_navigate(inbox: Inbox, wake: Option<Waker>) {
        let cb = Closure::<dyn FnMut(String)>::new(move |text: String| {
            let Ok(wire) = serde_json::from_str::<NavigateWire>(&text) else {
                return;
            };
            let host_id = wire.host_id.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
            let chat_id = wire.chat_id.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
            if host_id.is_none() && chat_id.is_none() {
                return;
            }
            push_event(&inbox, &wake, BridgeEvent::DeepLink(DeepLink { host_id, chat_id }));
        });
        if call1("onNavigate", cb.as_ref()).is_some() {
            // Kept for the SPA lifetime, matching `chat_route.rs` and `notify.rs`.
            cb.forget();
        }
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
                            (Some(subscription), Some(origin)) => Ok(Some(ActiveSubscription {
                                subscription,
                                origin,
                                application_server_key: wire
                                    .application_server_key
                                    .filter(|k| !k.is_empty()),
                            })),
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

    pub fn subscribe(
        vapid_public_key: &str,
        replace_expected_endpoint: Option<&str>,
        inbox: Inbox,
        wake: Option<Waker>,
    ) -> bool {
        let replace_arg =
            replace_expected_endpoint.map(JsValue::from_str).unwrap_or(JsValue::NULL);
        let Some(promise) = call2(
            "subscribe",
            &JsValue::from_str(vapid_public_key),
            &replace_arg,
        )
        .and_then(|v| v.dyn_into::<js_sys::Promise>().ok()) else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|text| serde_json::from_str::<SubscribeWire>(&text).ok())
                .map_or_else(
                    || Err(("failed".into(), "Could not subscribe to Web Push".into(), None)),
                    |wire| {
                        if wire.ok
                            && let (Some(subscription), Some(origin)) =
                                (wire.subscription, wire.origin)
                        {
                            Ok(ActiveSubscription {
                                subscription,
                                origin,
                                application_server_key: wire
                                    .application_server_key
                                    .filter(|k| !k.is_empty()),
                            })
                        } else {
                            Err((
                                wire.code.unwrap_or_else(|| "failed".into()),
                                wire.message.unwrap_or_else(|| "Push subscribe failed".into()),
                                wire.endpoint.filter(|e| !e.is_empty()),
                            ))
                        }
                    },
                );
            push_event(&inbox, &wake, BridgeEvent::Subscribed(outcome));
        });
        true
    }

    pub fn unsubscribe(
        expected_endpoint: Option<&str>,
        inbox: Inbox,
        wake: Option<Waker>,
    ) -> bool {
        let arg = expected_endpoint.map(JsValue::from_str).unwrap_or(JsValue::UNDEFINED);
        let Some(promise) =
            call1("unsubscribe", &arg).and_then(|v| v.dyn_into::<js_sys::Promise>().ok())
        else {
            return false;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string())
                .map_or_else(
                    || Err("Could not clean up browser push subscription".into()),
                    |text| super::parse_unsubscribe_wire(&text),
                );
            push_event(&inbox, &wake, BridgeEvent::Unsubscribed(outcome));
        });
        true
    }

    /// Navigate to a validated saved-host Rune deep-link URL (reloads into target host).
    pub fn navigate_to(url: &str) {
        if call1("navigateTo", &JsValue::from_str(url)).is_some() {
            return;
        }
        if let Some(window) = web_sys::window() {
            let _ = window.location().assign(url);
        }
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
        let path = location.pathname().unwrap_or_else(|_| "/rune/".into());
        let hash = location.hash().unwrap_or_default();
        let next = if kept.is_empty() {
            format!("{path}{hash}")
        } else {
            format!("{path}?{}{hash}", kept.join("&"))
        };
        let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&next));
    }
}

#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
#[derive(serde::Deserialize)]
struct UnsubscribeWire {
    ok: bool,
    #[serde(default)]
    unsubscribed: Option<bool>,
    #[serde(default)]
    skipped: Option<bool>,
    #[serde(default)]
    message: Option<String>,
}

/// Decode `TROUPE_PUSH.unsubscribe(expectedEndpoint)` JSON:
/// succeeds silently only when `skipped: true` (endpoint mismatch) or `unsubscribed: true`;
/// surfaces a cleanup error when an endpoint-matching browser unsubscribe returns `false`.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub(crate) fn parse_unsubscribe_wire(text: &str) -> Result<(), String> {
    let wire: UnsubscribeWire = serde_json::from_str(text)
        .map_err(|_| "Could not clean up browser push subscription".to_owned())?;
    if wire.ok && (wire.skipped == Some(true) || wire.unsubscribed == Some(true)) {
        Ok(())
    } else {
        Err(wire
            .message
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "Browser refused to remove the push subscription.".to_owned()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod bridge {
    #[cfg(test)]
    use std::cell::{Cell, RefCell};

    use rune::Waker;

    use crate::push::PushEnvironment;
    use crate::push_platform::Inbox;

    #[cfg(test)]
    thread_local! {
        static TEST_SUBSCRIBE_FAILS: Cell<bool> = const { Cell::new(false) };
        static TEST_LAST_SUBSCRIBE_REPLACE: RefCell<Option<Option<String>>> = const { RefCell::new(None) };
        static TEST_BROWSER_UNSUBSCRIBES: Cell<usize> = const { Cell::new(0) };
        static TEST_CLEAR_QUERY_CALLS: Cell<usize> = const { Cell::new(0) };
    }

    #[cfg(test)]
    pub fn set_subscribe_kickoff_fails(fails: bool) {
        TEST_SUBSCRIBE_FAILS.with(|slot| slot.set(fails));
    }

    #[cfg(test)]
    pub fn reset_test_counters() {
        TEST_SUBSCRIBE_FAILS.with(|slot| slot.set(false));
        TEST_LAST_SUBSCRIBE_REPLACE.with(|slot| *slot.borrow_mut() = None);
        TEST_BROWSER_UNSUBSCRIBES.with(|slot| slot.set(0));
        TEST_CLEAR_QUERY_CALLS.with(|slot| slot.set(0));
    }

    #[cfg(test)]
    pub fn last_subscribe_replace_endpoint() -> Option<Option<String>> {
        TEST_LAST_SUBSCRIBE_REPLACE.with(|slot| slot.borrow().clone())
    }

    #[cfg(test)]
    pub fn browser_unsubscribe_calls() -> usize {
        TEST_BROWSER_UNSUBSCRIBES.with(Cell::get)
    }

    #[cfg(test)]
    pub fn clear_query_calls() -> usize {
        TEST_CLEAR_QUERY_CALLS.with(Cell::get)
    }

    pub fn detect() -> Option<PushEnvironment> {
        None
    }

    pub fn subscribe_navigate(_inbox: Inbox, _wake: Option<Waker>) {}

    pub fn request_permission(_inbox: Inbox, _wake: Option<Waker>) -> bool {
        false
    }

    pub fn check_existing(_inbox: Inbox, _wake: Option<Waker>) {}

    pub fn subscribe(
        _vapid_public_key: &str,
        _replace_expected_endpoint: Option<&str>,
        _inbox: Inbox,
        _wake: Option<Waker>,
    ) -> bool {
        #[cfg(test)]
        {
            TEST_LAST_SUBSCRIBE_REPLACE.with(|slot| {
                *slot.borrow_mut() = Some(_replace_expected_endpoint.map(str::to_owned));
            });
            !TEST_SUBSCRIBE_FAILS.with(Cell::get)
        }
        #[cfg(not(test))]
        {
            false
        }
    }

    pub fn unsubscribe(
        _expected_endpoint: Option<&str>,
        _inbox: Inbox,
        _wake: Option<Waker>,
    ) -> bool {
        #[cfg(test)]
        {
            TEST_BROWSER_UNSUBSCRIBES.with(|c| c.set(c.get() + 1));
        }
        false
    }

    pub fn navigate_to(_url: &str) {}

    pub fn clear_deep_link_query() {
        #[cfg(test)]
        {
            TEST_CLEAR_QUERY_CALLS.with(|c| c.set(c.get() + 1));
        }
    }
}
