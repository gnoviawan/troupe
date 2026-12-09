//! The browser file input for bug-report screenshots. Bytes land on the next tick.

use std::cell::RefCell;

use rune::Waker;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

thread_local! {
    static PICKED_SHOTS: RefCell<Vec<(String, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn take_picked_shots() -> Vec<(String, Vec<u8>)> {
    PICKED_SHOTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// Opens the browser file picker. False when no input could be made.
pub(crate) fn pick(wake: Option<Waker>) -> bool {
    let Some(wake) = wake else { return false };
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return false };
    let Some(body) = document.body() else { return false };
    let Some(input) = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return false;
    };
    input.set_type("file");
    input.set_accept("image/png,image/jpeg,image/gif");
    let _ = input.style().set_property("display", "none");
    if body.append_child(&input).is_err() {
        return false;
    }
    let picked = input.clone();
    let on_change = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let file = (event.type_() == "change")
            .then(|| picked.files())
            .flatten()
            .and_then(|list| list.get(0));
        picked.remove();
        let Some(file) = file else { return };
        let name = file.name();
        let wake = wake.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await else {
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
            PICKED_SHOTS.with(|q| q.borrow_mut().push((name, bytes)));
            wake();
        });
    });
    let function = on_change.as_ref().unchecked_ref();
    if input.add_event_listener_with_callback("change", function).is_err() {
        return false;
    }
    on_change.forget();
    input.click();
    true
}
