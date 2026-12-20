//! The web Icon picker: a transient hidden `<input type=file>` (as `settings_agent_icon_web`)
//! whose one chosen image is decoded by the browser and drawn into a 128 px canvas,
//! centre-cropped, as `lib/project-icon-image.ts` does. The PNG `data:` URI (or the inline
//! error) lands in the inbox and wakes the app; the next poll saves it.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{Blob, BlobPropertyBag, CanvasRenderingContext2d, Event, File, HtmlCanvasElement, HtmlImageElement, HtmlInputElement, Url};

use crate::project_icon_upload::{ICON_PX, Inbox, UNREADABLE, file_error, svg_with_size};

const INPUT_ID: &str = "troupe-project-icon-input";
const ACCEPT: &str = ".png,.jpg,.jpeg,.webp,.svg,.ico,image/png,image/jpeg,image/webp,image/svg+xml,image/x-icon,image/vnd.microsoft.icon";

/// Open the browser picker; false when the document cannot host the input.
pub fn pick_icon(inbox: Inbox, wake: rune::Waker) -> bool {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return false };
    let Some(body) = document.body() else { return false };
    if let Some(stale) = document.get_element_by_id(INPUT_ID) {
        stale.remove();
    }
    let Some(input) = document.create_element("input").ok().and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) else { return false };
    input.set_id(INPUT_ID);
    input.set_type("file");
    input.set_accept(ACCEPT);
    input.set_multiple(false);
    let _ = input.style().set_property("display", "none");
    if body.append_child(&input).is_err() {
        return false;
    }
    let listener: Rc<RefCell<Option<Closure<dyn FnMut(Event)>>>> = Rc::default();
    let picked = input.clone();
    let own = listener.clone();
    let mut answer = Some((inbox, wake));
    let on_answer = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some((inbox, wake)) = answer.take() else { return };
        let file = (event.type_() == "change").then(|| picked.files()).flatten().and_then(|files| files.get(0));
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
                let result = resize(&file).await;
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

/// The file as a 128 px PNG `data:` URI, or the inline error.
async fn resize(file: &File) -> Result<String, String> {
    if let Some(error) = file_error(&file.name(), &file.type_(), file.size() as u64) {
        return Err(error.to_owned());
    }
    let blob = decodable(file).await;
    let url = Url::create_object_url_with_blob(&blob).map_err(|_| UNREADABLE.to_owned())?;
    let drawn = draw(&url).await;
    let _ = Url::revoke_object_url(&url);
    drawn.ok_or_else(|| UNREADABLE.to_owned())
}

/// What the browser decodes: an SVG with an explicit size (`svg_with_size`), else the file.
async fn decodable(file: &File) -> Blob {
    let svg = file.type_() == "image/svg+xml" || file.name().to_ascii_lowercase().ends_with(".svg");
    if !svg {
        return file.clone().into();
    }
    let text = wasm_bindgen_futures::JsFuture::from(file.text()).await.ok().and_then(|t| t.as_string());
    let Some(sized) = text.and_then(|markup| svg_with_size(&markup, ICON_PX)) else { return file.clone().into() };
    let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(&sized));
    let options = BlobPropertyBag::new();
    options.set_type("image/svg+xml");
    Blob::new_with_str_sequence_and_options(&parts, &options).unwrap_or_else(|_| file.clone().into())
}

async fn draw(url: &str) -> Option<String> {
    let document = web_sys::window()?.document()?;
    let image = HtmlImageElement::new().ok()?;
    image.set_src(url);
    wasm_bindgen_futures::JsFuture::from(image.decode()).await.ok()?;
    // An SVG is given its size before decoding; one that still decodes at 0×0 fills the square.
    let px = f64::from(ICON_PX);
    let width = if image.natural_width() > 0 { f64::from(image.natural_width()) } else { px };
    let height = if image.natural_height() > 0 { f64::from(image.natural_height()) } else { px };
    let side = width.min(height);
    let canvas = document.create_element("canvas").ok()?.dyn_into::<HtmlCanvasElement>().ok()?;
    canvas.set_width(ICON_PX);
    canvas.set_height(ICON_PX);
    let context = canvas.get_context("2d").ok()??.dyn_into::<CanvasRenderingContext2d>().ok()?;
    context.set_image_smoothing_enabled(true);
    context
        .draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            &image,
            (width - side) / 2.0,
            (height - side) / 2.0,
            side,
            side,
            0.0,
            0.0,
            px,
            px,
        )
        .ok()?;
    canvas.to_data_url_with_type("image/png").ok().filter(|uri| uri.starts_with("data:image/png"))
}
