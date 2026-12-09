//! The web's attachment channels (`pickAttachmentFilesBrowser`, `useAttachmentDropZone`): a
//! transient hidden `<input type=file>` for the Attach row and the phone's tiles, and files
//! dropped on the page. Both read the files' bytes and leave them in the inbox for the next
//! poll, which stages them by `addFiles`' rule.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::Waker;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{ClipboardEvent, DataTransfer, DragEvent, Event, File, FileList, HtmlInputElement};

use crate::composer::Host;
use crate::composer_attach::{Arrival, PickKind, ReadFile, first_of_each, transfer_file_key};
use ui::composer::attach::read_limit;

type Inbox = Rc<RefCell<Vec<Arrival>>>;
type Listener = Rc<RefCell<Option<Closure<dyn FnMut(Event)>>>>;

/// The picker's hidden input, one at a time: a picker the browser never answered is removed
/// by the next.
const PICK_INPUT_ID: &str = "troupe-attach-input";

thread_local! {
    /// Page drops, for whichever state the app runs now (a reload builds a new one).
    static DROPS: Inbox = Rc::default();
    /// Files pasted into a focused Rune field, stamped with the composer focused at paste time.
    static PASTES: Inbox = Rc::default();
    static FOCUSED: Rc<RefCell<Option<(Host, u64)>>> = Rc::default();
    static WAKE: RefCell<Option<Waker>> = const { RefCell::new(None) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Updates the composer field currently holding focus and its mount epoch, so `paste` captures both synchronously.
pub fn set_focused(host: Option<(Host, u64)>) {
    FOCUSED.with(|f| *f.borrow_mut() = host);
}

/// The page drops read since the last poll.
pub fn take_drops() -> Vec<Arrival> {
    DROPS.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

/// The pasted files read since the last poll.
pub fn take_pastes() -> Vec<Arrival> {
    PASTES.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

/// The pasted files `handlePaste` attaches (`dataTransferFiles`), minus the one PNG Rune's own
/// paste already carries as the pasted image (the first `image/png` file item).
fn pasted_files(data: &DataTransfer) -> Vec<File> {
    let mut all = transfer_files(data);
    if let Some(at) = all.iter().position(|f| f.type_() == "image/png") {
        all.remove(at);
    }
    all
}

/// Opens the browser's file picker for `target`; false when no input could be made. One
/// listener hears both `change` and `cancel`; whichever comes first removes the input and the
/// listener, so neither outlives the pick.
pub fn pick(target: (Host, u64), kind: PickKind, inbox: Inbox, wake: Waker) -> bool {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return false };
    let Some(body) = document.body() else { return false };
    if let Some(stale) = document.get_element_by_id(PICK_INPUT_ID) {
        stale.remove();
    }
    let Some(input) = document.create_element("input").ok().and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) else {
        return false;
    };
    input.set_id(PICK_INPUT_ID);
    input.set_type("file");
    input.set_multiple(kind != PickKind::Camera);
    if kind != PickKind::Files {
        input.set_accept("image/*");
    }
    if kind == PickKind::Camera {
        let _ = input.set_attribute("capture", "environment");
    }
    let _ = input.style().set_property("display", "none");
    if body.append_child(&input).is_err() {
        return false;
    }
    let listener: Listener = Rc::default();
    let picked = input.clone();
    let own = listener.clone();
    let mut answer = Some((target, inbox, wake));
    let on_answer = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some((target, inbox, wake)) = answer.take() else { return };
        let files = (event.type_() == "change").then(|| picked.files()).flatten();
        if let Some(callback) = own.borrow().as_ref() {
            let f = callback.as_ref().unchecked_ref();
            let _ = picked.remove_event_listener_with_callback("change", f);
            let _ = picked.remove_event_listener_with_callback("cancel", f);
        }
        picked.remove();
        // The closure is running: it is dropped once this call has returned.
        let own = own.clone();
        wasm_bindgen_futures::spawn_local(async move {
            own.borrow_mut().take();
        });
        if let Some(files) = files {
            read_into(Some(target), list(&files), inbox, wake);
        }
    });
    let f = on_answer.as_ref().unchecked_ref();
    let _ = input.add_event_listener_with_callback("change", f);
    let _ = input.add_event_listener_with_callback("cancel", f);
    *listener.borrow_mut() = Some(on_answer);
    input.click();
    true
}

/// Files dropped anywhere on the page attach to the composer last used; the page itself never
/// opens a dropped file. The listeners are installed once; `wake` is this state's.
pub fn install_drop(wake: Waker) {
    WAKE.with(|w| *w.borrow_mut() = Some(wake));
    set_focused(None);
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    let Some(window) = web_sys::window() else { return };
    let carries_files = |event: &DragEvent| {
        event.data_transfer().is_some_and(|d| {
            let types = d.types();
            (0..types.length()).any(|n| types.get(n).as_string().as_deref() == Some("Files"))
        })
    };
    let over = Closure::<dyn FnMut(DragEvent)>::new(move |event: DragEvent| {
        if carries_files(&event) {
            event.prevent_default();
        }
    });
    let on_drop = Closure::<dyn FnMut(DragEvent)>::new(move |event: DragEvent| {
        let Some(data) = event.data_transfer() else { return };
        let files = transfer_files(&data);
        if files.is_empty() {
            return;
        }
        event.prevent_default();
        let Some(wake) = WAKE.with(|w| w.borrow().clone()) else { return };
        read_into(None, files, DROPS.with(Rc::clone), wake);
    });
    let _ = window.add_event_listener_with_callback("dragover", over.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("drop", on_drop.as_ref().unchecked_ref());
    // A paste into Rune's hidden text field: the field takes its text and one PNG, and the
    // files come here, stamped with the composer focused at paste time before async reads run.
    let on_paste = Closure::<dyn FnMut(ClipboardEvent)>::new(move |event: ClipboardEvent| {
        let in_field = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element())
            .is_some_and(|e| e.tag_name().eq_ignore_ascii_case("textarea"));
        if !in_field {
            return;
        }
        let Some(target) = FOCUSED.with(crate::composer_attach::capture_paste_host) else {
            log::info!("[composer] pasted files outside a composer; ignored");
            return;
        };
        let Some(data) = event.clipboard_data() else { return };
        let files = pasted_files(&data);
        if files.is_empty() {
            return;
        }
        // `handlePaste`: files attach, and the text beside them (often the file names) does not type.
        if crate::composer_attach::paste_swallows_text(files.len()) {
            event.prevent_default();
        }
        let Some(wake) = WAKE.with(|w| w.borrow().clone()) else { return };
        read_into(Some(target), files, PASTES.with(Rc::clone), wake);
    });
    let _ = window.add_event_listener_with_callback("paste", on_paste.as_ref().unchecked_ref());
    // The page lives as long as the app.
    over.forget();
    on_drop.forget();
    on_paste.forget();
}

fn list(files: &FileList) -> Vec<File> {
    (0..files.length()).filter_map(|n| files.get(n)).collect()
}

/// `dataTransferFiles`: the transfer's files, else the files of its file items (some
/// browsers expose a pasted file only there), each once.
fn transfer_files(data: &DataTransfer) -> Vec<File> {
    let files = data.files().map(|f| list(&f)).unwrap_or_default();
    let candidates: Vec<File> = if files.is_empty() {
        let items = data.items();
        (0..items.length())
            .filter_map(|n| items.get(n))
            .filter(|item| item.kind() == "file")
            .filter_map(|item| item.get_as_file().ok().flatten())
            .collect()
    } else {
        files
    };
    let keys: Vec<String> = candidates
        .iter()
        .map(|f| transfer_file_key(&f.name(), f.size(), &f.type_(), f.last_modified()))
        .collect();
    let keep = first_of_each(&keys);
    if keep.len() < candidates.len() {
        log::info!("[composer] {} repeated transfer file(s) dropped", candidates.len() - keep.len());
    }
    candidates.into_iter().enumerate().filter(|(n, _)| keep.contains(n)).map(|(_, f)| f).collect()
}

/// Reads each file's bytes up to its kind's limit (none past it, none of a type the rule
/// refuses), then hands them over.
fn read_into(target: Option<(Host, u64)>, files: Vec<File>, inbox: Inbox, wake: Waker) {
    if files.is_empty() {
        return;
    }
    let (host, epoch) = match target {
        Some((h, e)) => (Some(h), e),
        None => (None, 0),
    };
    wasm_bindgen_futures::spawn_local(async move {
        let mut read = Vec::with_capacity(files.len());
        let mut failed = 0;
        for file in files {
            let size = file.size() as usize;
            let mime = Some(file.type_()).filter(|m| !m.is_empty());
            let limit = read_limit(&file.name(), mime.as_deref());
            let bytes = if limit > 0 && size <= limit {
                match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                    Ok(buffer) => js_sys::Uint8Array::new(&buffer).to_vec(),
                    Err(_) => {
                        log::warn!("[composer] a picked file could not be read");
                        failed += 1;
                        continue;
                    }
                }
            } else {
                Vec::new()
            };
            read.push(ReadFile { name: file.name(), mime, size, bytes });
        }
        inbox.borrow_mut().push(Arrival { host, epoch, files: read, failed });
        wake();
    });
}
