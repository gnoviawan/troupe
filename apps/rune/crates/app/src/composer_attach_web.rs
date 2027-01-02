//! The web's attachment channels (`pickAttachmentFilesBrowser`, `useAttachmentDropZone`): a
//! transient hidden `<input type=file>` for the Attach row and the phone's tiles, and files
//! dropped on the page. Both read the files' bytes and leave them in the inbox for the next
//! poll, which stages them by `addFiles`' rule.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::Waker;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{ClipboardEvent, DataTransfer, DragEvent, Event, File, FileList, HtmlInputElement, MouseEvent};

use crate::composer::Host;
use crate::composer_attach::{Arrival, DropZone, PickKind, ReadFile, first_of_each, transfer_file_key, zone_at};
use ui::composer::attach::read_limit;

type Inbox = Rc<RefCell<Vec<Arrival>>>;
type Listener = Rc<RefCell<Option<Closure<dyn FnMut(Event)>>>>;

/// The picker's hidden input, one at a time: a picker the browser never answered is removed
/// by the next.
const PICK_INPUT_ID: &str = "troupe-attach-input";

struct ZoneMap {
    zones: Vec<DropZone>,
    /// Layout size of the root, in the same points as `zones`.
    size: (f32, f32),
}

struct Hover {
    current: Option<Host>,
    dirty: bool,
}

thread_local! {
    /// Page drops, for whichever state the app runs now (a reload builds a new one).
    static DROPS: Inbox = Rc::default();
    /// Files pasted into a focused Rune field, stamped with the composer focused at paste time.
    static PASTES: Inbox = Rc::default();
    static FOCUSED: Rc<RefCell<Option<(Host, u64)>>> = Rc::default();
    static WAKE: RefCell<Option<Waker>> = const { RefCell::new(None) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    static ZONES: RefCell<ZoneMap> = RefCell::new(ZoneMap { zones: Vec::new(), size: (0.0, 0.0) });
    /// Where a picture for a teammate's face can be dropped, and who takes it. It lies over every
    /// composer.
    static FACE: RefCell<Option<([f32; 4], Inbox)>> = const { RefCell::new(None) };
    static HOVER: RefCell<Hover> = RefCell::new(Hover { current: None, dirty: false });
}

/// Updates the composer field currently holding focus and its mount epoch, so `paste` captures both synchronously.
pub fn set_focused(host: Option<(Host, u64)>) {
    FOCUSED.with(|f| *f.borrow_mut() = host);
}

/// The page drops read since the last poll.
pub fn take_drops() -> Vec<Arrival> {
    DROPS.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

/// The composers drawn last frame, for the drag hit-test.
pub fn publish_zones(zones: Vec<DropZone>, size: (f32, f32)) {
    ZONES.with(|map| *map.borrow_mut() = ZoneMap { zones, size });
}

/// The place for a picture that was drawn last frame, if one was.
pub fn publish_face_zone(zone: Option<([f32; 4], Inbox)>) {
    FACE.with(|face| *face.borrow_mut() = zone);
}

fn face_under(x: f32, y: f32) -> Option<Inbox> {
    FACE.with(|face| {
        let face = face.borrow();
        let ([left, top, w, h], inbox) = face.as_ref()?;
        (x >= *left && x < left + w && y >= *top && y < top + h).then(|| inbox.clone())
    })
}

/// The composer a web file drag is over, when that changed since the last poll.
pub fn take_hover() -> Option<Option<Host>> {
    HOVER.with(|hover| {
        let mut hover = hover.borrow_mut();
        if !hover.dirty {
            return None;
        }
        hover.dirty = false;
        Some(hover.current.clone())
    })
}

fn set_hover(next: Option<Host>) {
    let changed = HOVER.with(|hover| {
        let mut hover = hover.borrow_mut();
        if hover.current == next {
            return false;
        }
        hover.current = next;
        hover.dirty = true;
        true
    });
    if changed
        && let Some(wake) = WAKE.with(|w| w.borrow().clone())
    {
        wake();
    }
}

/// The drag point in layout points. The canvas CSS box maps onto the root's layout size, which
/// already includes UI zoom.
fn event_point(event: &DragEvent) -> (f32, f32) {
    let mouse: &MouseEvent = event.as_ref();
    let raw = (mouse.client_x() as f32, mouse.client_y() as f32);
    let (vw, vh) = ZONES.with(|map| map.borrow().size);
    let Some(canvas) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.query_selector("canvas").ok().flatten()) else {
        return raw;
    };
    let rect = canvas.get_bounding_client_rect();
    let (cw, ch) = (rect.width(), rect.height());
    if cw < 1.0 || ch < 1.0 || vw <= 0.0 || vh <= 0.0 {
        return ((mouse.client_x() as f64 - rect.left()) as f32, (mouse.client_y() as f64 - rect.top()) as f32);
    }
    let x = (mouse.client_x() as f64 - rect.left()) * f64::from(vw) / cw;
    let y = (mouse.client_y() as f64 - rect.top()) * f64::from(vh) / ch;
    (x as f32, y as f32)
}

fn zone_under(x: f32, y: f32) -> Option<(Host, u64)> {
    ZONES.with(|map| {
        let map = map.borrow();
        zone_at(&map.zones, x, y).map(|zone| (zone.host.clone(), zone.epoch))
    })
}

fn carries_files(event: &DragEvent) -> bool {
    event.data_transfer().is_some_and(|data| {
        let types = data.types();
        let typed = (0..types.length()).any(|n| types.get(n).as_string().as_deref() == Some("Files"));
        // A synthetic drag (Playwright) can carry file items before `types` lists `Files`.
        typed || data.files().is_some_and(|files| files.length() > 0)
    })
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

/// Opens the browser's file picker; its files, or a cancel, come back as `answer` (see
/// `State::pick_answer`). False when no input could be made. One listener hears both `change`
/// and `cancel`; whichever comes first removes the input and the listener, so neither outlives
/// the pick.
pub fn pick(answer: Arrival, kind: PickKind, inbox: Inbox, wake: Waker) -> bool {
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
    input.set_multiple(!matches!(kind, PickKind::Camera | PickKind::Picture));
    match kind {
        PickKind::Files => {}
        PickKind::Photos | PickKind::Camera => input.set_accept("image/*"),
        PickKind::Picture => input.set_accept("image/png,image/jpeg,image/webp"),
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
    let mut pending = Some((answer, inbox, wake));
    let on_answer = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some((answer, inbox, wake)) = pending.take() else { return };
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
        match files {
            Some(files) if files.length() > 0 && kind == PickKind::Picture => read_face(list(&files), inbox, wake),
            Some(files) if files.length() > 0 => read_into(answer, list(&files), inbox, wake),
            _ => {
                inbox.borrow_mut().push(answer);
                wake();
            }
        }
    });
    let f = on_answer.as_ref().unchecked_ref();
    let _ = input.add_event_listener_with_callback("change", f);
    let _ = input.add_event_listener_with_callback("cancel", f);
    *listener.borrow_mut() = Some(on_answer);
    input.click();
    true
}

/// Files dropped on a composer attach to that composer. A drop on the rest of the page does not
/// attach, and the page never opens the file. The listeners are installed once; `wake` is this
/// state's.
pub fn install_drop(wake: Waker) {
    WAKE.with(|w| *w.borrow_mut() = Some(wake));
    set_focused(None);
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    let Some(window) = web_sys::window() else { return };
    let over = Closure::<dyn FnMut(DragEvent)>::new(move |event: DragEvent| {
        if !carries_files(&event) {
            return;
        }
        event.prevent_default();
        let (x, y) = event_point(&event);
        let face = face_under(x, y).is_some();
        let hit = zone_under(x, y).filter(|_| !face);
        if let Some(data) = event.data_transfer() {
            let _ = data.set_drop_effect(if face || hit.is_some() { "copy" } else { "none" });
        }
        set_hover(hit.map(|(host, _)| host));
    });
    let on_drop = Closure::<dyn FnMut(DragEvent)>::new(move |event: DragEvent| {
        let Some(data) = event.data_transfer() else { return };
        let files = transfer_files(&data);
        if files.is_empty() {
            return;
        }
        event.prevent_default();
        set_hover(None);
        let (x, y) = event_point(&event);
        if let Some(inbox) = face_under(x, y) {
            if let Some(wake) = WAKE.with(|w| w.borrow().clone()) {
                read_face(files, inbox, wake);
            }
            return;
        }
        let Some((host, epoch)) = zone_under(x, y) else {
            log::info!("[composer] a file drop landed outside a composer");
            return;
        };
        log::info!("[composer] {} file(s) dropped on {}", files.len(), host.log_key());
        let Some(wake) = WAKE.with(|w| w.borrow().clone()) else { return };
        read_into(Arrival { host: Some(host), epoch, ..Arrival::default() }, files, DROPS.with(Rc::clone), wake);
    });
    let on_leave = Closure::<dyn FnMut(DragEvent)>::new(move |event: DragEvent| {
        // A leave whose related target is set moved onto a child of the window.
        if event.related_target().is_none() {
            set_hover(None);
        }
    });
    let on_end = Closure::<dyn FnMut(DragEvent)>::new(move |_event: DragEvent| set_hover(None));
    let _ = window.add_event_listener_with_callback("dragover", over.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("drop", on_drop.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("dragleave", on_leave.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("dragend", on_end.as_ref().unchecked_ref());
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
        let (host, epoch) = target;
        read_into(Arrival { host: Some(host), epoch, ..Arrival::default() }, files, PASTES.with(Rc::clone), wake);
    });
    let _ = window.add_event_listener_with_callback("paste", on_paste.as_ref().unchecked_ref());
    // The page lives as long as the app.
    over.forget();
    on_drop.forget();
    on_leave.forget();
    on_end.forget();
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

/// Reads a picture for a teammate's face. The form hears at once that it comes, as reading it can take
/// a while.
fn read_face(mut files: Vec<File>, inbox: Inbox, wake: Waker) {
    files.truncate(1);
    let started = Arrival { epoch: crate::ids::random_u64(), reading: true, ..Arrival::default() };
    inbox.borrow_mut().push(started.clone());
    wake();
    read_into(Arrival { reading: false, ..started }, files, inbox, wake);
}

/// Reads each file's bytes up to its kind's limit (none past it, none of a type the rule
/// refuses), then hands them over on `arrival`, which names the composer.
fn read_into(mut arrival: Arrival, files: Vec<File>, inbox: Inbox, wake: Waker) {
    if files.is_empty() {
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        arrival.files.reserve(files.len());
        for file in files {
            let size = file.size() as usize;
            let mime = Some(file.type_()).filter(|m| !m.is_empty());
            let limit = read_limit(&file.name(), mime.as_deref());
            let bytes = if limit > 0 && size <= limit {
                match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                    Ok(buffer) => js_sys::Uint8Array::new(&buffer).to_vec(),
                    Err(_) => {
                        log::warn!("[composer] a picked file could not be read");
                        arrival.failed += 1;
                        continue;
                    }
                }
            } else {
                Vec::new()
            };
            arrival.files.push(ReadFile { name: file.name(), mime, size, bytes });
        }
        inbox.borrow_mut().push(arrival);
        wake();
    });
}
