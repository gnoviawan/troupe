//! Where the page's error reporter (`errorReporter` in the web client's `index.html`) sends its
//! reports. A panic ends this module, so the page holds the host and the headers itself.

use std::cell::RefCell;
use std::collections::BTreeMap;

use wasm_bindgen::{JsCast, JsValue};

type Headers = Vec<(String, String)>;

thread_local! {
    /// The headers of the last request each host answered, by base URL.
    static ACCEPTED: RefCell<BTreeMap<String, Headers>> = const { RefCell::new(BTreeMap::new()) };
    static TOLD: RefCell<Option<(String, String, Option<Headers>)>> = const { RefCell::new(None) };
}

pub(crate) fn accepted(base_url: &str, headers: Headers) {
    ACCEPTED.with_borrow_mut(|hosts| hosts.insert(base_url.to_owned(), headers));
}

/// Tells the page that its reports go to `base_url`, where the computer opened at the address
/// `computer` is reached now. With `plaintext` false they wait: a relay that takes only end-to-end
/// encrypted traffic must not see one.
pub fn publish(computer: &str, base_url: &str, plaintext: bool) {
    let headers = ACCEPTED.with_borrow(|hosts| hosts.get(base_url).filter(|_| plaintext).cloned());
    let target = Some((computer.to_owned(), base_url.to_owned(), headers));
    if TOLD.with_borrow(|told| *told == target) {
        return;
    }
    if let Some((computer, base_url, headers)) = &target
        && let Err(e) = tell_page(computer, base_url, headers.as_ref())
    {
        log::warn!("[web] the page has no error reporter: {e:?}");
    }
    TOLD.set(target);
}

fn tell_page(computer: &str, base_url: &str, headers: Option<&Headers>) -> Result<(), JsValue> {
    let get = |from: &JsValue, name: &str| js_sys::Reflect::get(from, &JsValue::from_str(name));
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let reporter = get(&window, "troupeErrorReporter")?;
    let target: js_sys::Function = get(&reporter, "target")?.dyn_into()?;
    let headers = match headers {
        Some(headers) => {
            let object = js_sys::Object::new();
            for (name, value) in headers {
                js_sys::Reflect::set(&object, &JsValue::from_str(name), &JsValue::from_str(value))?;
            }
            object.into()
        }
        None => JsValue::NULL,
    };
    target.call3(&reporter, &JsValue::from_str(base_url), &headers, &JsValue::from_str(computer))?;
    Ok(())
}
