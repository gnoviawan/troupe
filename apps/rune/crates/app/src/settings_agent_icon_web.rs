//! The web icon picker's transient hidden `<input type=file accept=".svg,image/svg+xml">`.
//! It reads the one chosen SVG as text into the dialog inbox and wakes the app; the next poll
//! validates and selects it.

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{Event, HtmlInputElement};

use crate::settings_agents_custom::IconInbox;

const INPUT_ID: &str = "troupe-agent-icon-input";

/// Open the browser picker; false when the document cannot host the input. One listener hears
/// `change` and `cancel`, and whichever arrives first removes the input.
pub fn pick_icon(inbox: IconInbox, wake: rune::Waker) -> bool {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    let Some(body) = document.body() else {
        return false;
    };
    if let Some(stale) = document.get_element_by_id(INPUT_ID) {
        stale.remove();
    }
    let Some(input) = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
    else {
        return false;
    };
    input.set_id(INPUT_ID);
    input.set_type("file");
    input.set_accept(".svg,image/svg+xml");
    input.set_multiple(false);
    let _ = input.style().set_property("display", "none");
    if body.append_child(&input).is_err() {
        return false;
    }
    use std::cell::RefCell;
    use std::rc::Rc;
    let listener: Rc<RefCell<Option<Closure<dyn FnMut(Event)>>>> = Rc::default();
    let picked = input.clone();
    let own = listener.clone();
    let mut answer = Some((inbox, wake));
    let on_answer = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some((inbox, wake)) = answer.take() else {
            return;
        };
        let file = (event.type_() == "change")
            .then(|| picked.files())
            .flatten()
            .and_then(|files| files.get(0));
        if let Some(callback) = own.borrow().as_ref() {
            let f = callback.as_ref().unchecked_ref();
            let _ = picked.remove_event_listener_with_callback("change", f);
            let _ = picked.remove_event_listener_with_callback("cancel", f);
        }
        picked.remove();
        let own = own.clone();
        wasm_bindgen_futures::spawn_local(async move {
            own.borrow_mut().take();
        });
        if let Some(file) = file {
            wasm_bindgen_futures::spawn_local(async move {
                let result = match wasm_bindgen_futures::JsFuture::from(file.text()).await {
                    Ok(text) => text
                        .as_string()
                        .ok_or_else(|| "Failed to read the file.".to_owned()),
                    Err(_) => Err("Failed to read the file.".to_owned()),
                };
                inbox.borrow_mut().push(result);
                wake();
            });
        }
    });
    let f = on_answer.as_ref().unchecked_ref();
    let _ = input.add_event_listener_with_callback("change", f);
    let _ = input.add_event_listener_with_callback("cancel", f);
    *listener.borrow_mut() = Some(on_answer);
    input.click();
    true
}
