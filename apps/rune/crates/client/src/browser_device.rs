//! The browser's non-extractable device keys. The page bridge in
//! `crates/web/index.html` owns IndexedDB and the `CryptoKey` objects; this
//! module keeps the synchronous metadata copy the transport machine needs and
//! persistence in the React client's `troupe-remote-v1` store. A save reports
//! success only once its IndexedDB transaction commits: the web transport waits
//! for [`pending_commit`] before an authenticate signed by that key may leave.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::JsValue;

use crate::device::{
    DeviceAuthError, DeviceCredentialStore, DeviceKeyRecord, MemoryDeviceStore,
    WEBCRYPTO_PRIVATE_KEY,
};

fn bridge() -> Option<JsValue> {
    js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("TROUPE_DEVICE")).ok().filter(|value| !value.is_undefined())
}

fn call0(name: &str) -> Option<JsValue> {
    let bridge = bridge()?;
    let function = js_sys::Reflect::get(&bridge, &JsValue::from_str(name)).ok()?.dyn_into::<js_sys::Function>().ok()?;
    function.call0(&bridge).ok()
}

fn call2(name: &str, first: &str, second: &str) -> Option<JsValue> {
    let bridge = bridge()?;
    let function = js_sys::Reflect::get(&bridge, &JsValue::from_str(name)).ok()?.dyn_into::<js_sys::Function>().ok()?;
    function
        .call2(&bridge, &JsValue::from_str(first), &JsValue::from_str(second))
        .ok()
}

thread_local! {
    /// The newest in-flight IndexedDB save by public SPKI.
    static PENDING: RefCell<HashMap<String, js_sys::Promise>> = RefCell::new(HashMap::new());
}

/// The save still committing for `public_spki`, if any. Callers await it before
/// sending anything signed by that key.
#[must_use]
pub fn pending_commit(public_spki: &str) -> Option<js_sys::Promise> {
    PENDING.with(|pending| pending.borrow().get(public_spki).cloned())
}

/// Wait for `public_spki`'s in-flight save. `Err` means IndexedDB refused it and
/// the key is not durable.
pub async fn committed(promise: Option<js_sys::Promise>) -> Result<(), String> {
    let Some(promise) = promise else { return Ok(()) };
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map(|_| ())
        .map_err(|_| "IndexedDB failed to save the device credential".to_owned())
}

fn metadata(record: &DeviceKeyRecord) -> Value {
    let mut value = serde_json::json!({
        "publicSpki": record.public_spki,
    });
    if let Some(host_public_spki) = &record.host_public_spki {
        value["hostPublicSpki"] = Value::String(host_public_spki.clone());
    }
    if let Some(credential) = &record.credential {
        value["credential"] = Value::String(credential.clone());
    }
    if let Some(device_id) = &record.device_id {
        value["deviceId"] = Value::String(device_id.clone());
    }
    value
}

fn parse_record(value: &Value) -> Option<DeviceKeyRecord> {
    Some(DeviceKeyRecord {
        private_pkcs8: WEBCRYPTO_PRIVATE_KEY.to_owned(),
        public_spki: value.get("publicSpki")?.as_str()?.to_owned(),
        host_public_spki: value.get("hostPublicSpki").and_then(Value::as_str).map(str::to_owned),
        credential: value.get("credential").and_then(Value::as_str).map(str::to_owned),
        device_id: value.get("deviceId").and_then(Value::as_str).map(str::to_owned),
    })
}

/// Whether the page installed its secure device bridge before the wasm started.
#[must_use]
pub fn available() -> bool {
    bridge().is_some()
}

/// Take one pre-generated non-extractable key from the page bridge. The bridge
/// replenishes its small pool asynchronously; no private key material enters wasm.
pub fn generate_device_key() -> Result<DeviceKeyRecord, DeviceAuthError> {
    let text = call0("takeKeyJson").and_then(|value| value.as_string()).ok_or(DeviceAuthError::CryptoUnavailable)?;
    let value: Value = serde_json::from_str(&text).map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    parse_record(&value).ok_or(DeviceAuthError::CryptoUnavailable)
}

/// Sign with a non-extractable browser key. `None` means the key or bridge is gone.
pub fn sign(public_spki: &str, transcript: &str) -> Option<js_sys::Promise> {
    call2("sign", public_spki, transcript)?.dyn_into::<js_sys::Promise>().ok()
}

/// Durably delete `host_id`'s device credential in IndexedDB and wait for the
/// transaction to commit before returning. Propagates storage errors so host
/// removal never deletes the saved-host row while credential material remains.
pub async fn clear_async(host_id: &str) -> Result<(), String> {
    let Some(bridge) = bridge() else {
        return Err("Browser device credential store is unavailable".to_owned());
    };
    let function = js_sys::Reflect::get(&bridge, &JsValue::from_str("clearAsync"))
        .ok()
        .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
        .ok_or_else(|| "Browser device credential deletion is unavailable".to_owned())?;
    let value = function
        .call1(&bridge, &JsValue::from_str(host_id))
        .map_err(|_| "Could not start browser device credential deletion".to_owned())?;
    let promise = value
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "Browser device credential deletion did not return a promise".to_owned())?;
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| "IndexedDB failed to delete the device credential".to_owned())?;
    Ok(())
}

/// A synchronous metadata cache whose writes go through to the React-compatible
/// IndexedDB object store. The private key stays a `CryptoKey` in the page bridge.
#[derive(Default)]
pub struct BrowserDeviceStore {
    memory: MemoryDeviceStore,
    /// Hosts whose last save IndexedDB refused after `try_save` had started it.
    failed: Arc<Mutex<BTreeSet<String>>>,
}

impl BrowserDeviceStore {
    #[must_use]
    pub fn new() -> Arc<Self> {
        let store = Self::default();
        if let Some(text) = call0("snapshotJson").and_then(|value| value.as_string())
            && let Ok(value) = serde_json::from_str::<Value>(&text)
            && let Some(records) = value.get("records").and_then(Value::as_object)
        {
            for (host_id, record) in records {
                if let Some(record) = parse_record(record) {
                    store.memory.install(host_id, record);
                }
            }
        }
        Arc::new(store)
    }
}

impl DeviceCredentialStore for BrowserDeviceStore {
    fn load(&self, host_id: &str) -> Option<DeviceKeyRecord> {
        self.memory.load(host_id)
    }

    fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
        if self.try_save(host_id, record).is_err() {
            self.memory.save(host_id, record);
        }
    }

    fn try_save(&self, host_id: &str, record: &DeviceKeyRecord) -> Result<(), String> {
        let metadata = metadata(record).to_string();
        let Some(promise) = call2("saveAsync", host_id, &metadata).and_then(|value| value.dyn_into::<js_sys::Promise>().ok())
        else {
            log::warn!("[client] browser device credential persistence is unavailable");
            return Err("browser device credential persistence is unavailable".to_owned());
        };
        let spki = record.public_spki.clone();
        PENDING.with(|pending| pending.borrow_mut().insert(spki.clone(), promise.clone()));
        let failed = self.failed.clone();
        let host = host_id.to_owned();
        wasm_bindgen_futures::spawn_local(async move {
            let result = committed(Some(promise.clone())).await;
            PENDING.with(|pending| {
                let mut pending = pending.borrow_mut();
                if pending.get(&spki).is_some_and(|current| js_sys::Object::is(current, &promise)) {
                    pending.remove(&spki);
                }
            });
            let mut failed = failed.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            match result {
                Ok(()) => {
                    failed.remove(&host);
                }
                Err(e) => {
                    log::warn!("[client] {e}; retrying on the next handshake");
                    failed.insert(host);
                }
            }
        });
        self.memory.save(host_id, record);
        Ok(())
    }

    fn clear(&self, host_id: &str) {
        self.memory.clear(host_id);
        let bridge = bridge();
        if let Some(bridge) = bridge
            && let Ok(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("clear"))
            && let Ok(function) = function.dyn_into::<js_sys::Function>()
        {
            let _ = function.call1(&bridge, &JsValue::from_str(host_id));
        }
    }

    fn clear_memory(&self, host_id: &str) {
        self.memory.clear(host_id);
    }

    fn take_write_failure(&self, host_id: &str) -> bool {
        self.failed.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(host_id)
    }

    fn external_signing(&self) -> bool {
        true
    }

    fn has_any_credential(&self) -> bool {
        self.memory.has_any_credential()
    }
}
