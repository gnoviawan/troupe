//! The pages cards hold (`HtmlView`), run by the browser: one sandboxed `<iframe>` each on the
//! document body, kept over the place its card gives it and cut off where the transcript ends.
//! A page whose card is not on screen waits beside the window, so coming back does not restart
//! it. The desktop app has no page to put a frame in, so there a card says where it runs.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use rune::{Cx, Waker};
use ui::markdown::{CardPage, CardPageFace};

use crate::State;

/// How many pages wait off screen before the one longest gone is closed.
const WAITING: usize = 8;

struct Held {
    page: CardPage,
    dark: bool,
    /// The chat whose transcript cuts it off.
    session: Option<String>,
    /// The last view that built its card or had it on screen.
    seen: u64,
    /// None once it left for another address.
    frame: Option<frame::Frame>,
}

#[derive(Default)]
pub(crate) struct CardPages {
    held: RefCell<BTreeMap<String, Held>>,
    view: Cell<u64>,
}

impl CardPages {
    /// Runs `page`, or keeps it running, and says how it stands.
    pub(crate) fn face(&self, page: &CardPage, dark: bool, session: Option<&str>, wake: Option<&Waker>) -> CardPageFace {
        if !frame::RUNS {
            return CardPageFace::Elsewhere;
        }
        let mut held = self.held.borrow_mut();
        let same = held.get(&page.key).is_some_and(|h| h.page.html == page.html);
        if !same {
            log::info!("[chat] a card's page starts, {} bytes", page.html.len());
            let frame = wake.and_then(|wake| frame::Frame::open(page, dark, wake.clone()));
            held.insert(page.key.clone(), Held { page: page.clone(), dark, session: None, seen: 0, frame });
        }
        let Some(h) = held.get_mut(&page.key) else { return CardPageFace::Left };
        h.seen = self.view.get();
        h.session = session.map(str::to_owned);
        if h.frame.as_ref().is_some_and(frame::Frame::left) {
            log::warn!("[chat] a card's page tried to open another one and was closed");
            h.frame = None;
        }
        let Some(frame) = &h.frame else { return CardPageFace::Left };
        if h.page.data != page.data || h.dark != dark {
            frame.tell(&page.data, dark);
            (h.page.data, h.dark) = (page.data.clone(), dark);
        }
        CardPageFace::Runs(frame.height())
    }

    /// Whether a page said something its card shows since this was last asked.
    pub(crate) fn changed(&self) -> bool {
        self.held.borrow().values().filter_map(|h| h.frame.as_ref()).fold(false, |any, frame| frame.news() || any)
    }

    /// After a view is built: each page goes to its card, or beside the window when a menu or
    /// dialog is open over the page or its card has no place in the transcript. The place and not
    /// `face` tells, because a transcript row that did not change is drawn without asking again.
    fn place(&self, cx: &Cx<State>, covered: bool) {
        let mut held = self.held.borrow_mut();
        let view = self.view.replace(self.view.get() + 1);
        for (key, h) in held.iter_mut() {
            let Some(frame) = &h.frame else { continue };
            let place = cx.window_layout(key);
            if place.is_some() {
                h.seen = view;
            }
            let shown = place.filter(|_| !covered).and_then(|place| {
                let room = cx.window_layout(&format!("chat-transcript-{}", h.session.as_deref()?));
                within(place, room?)
            });
            frame.place(shown);
        }
        while held.values().filter(|h| h.seen != view).count() > WAITING {
            let oldest = held.iter().min_by_key(|(_, h)| h.seen).map(|(key, _)| key.clone());
            held.remove(&oldest.unwrap_or_default());
        }
    }
}

/// `[x, y, w, h]`, and how much of its top, right, bottom and left `room` cuts off. None when
/// nothing of it is left.
fn within(place: [f32; 4], room: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    let [x, y, w, h] = place;
    let past = |edge: f32| edge.max(0.0);
    let cut = [past(room[1] - y), past(x + w - room[0] - room[2]), past(y + h - room[1] - room[3]), past(room[0] - x)];
    (w - cut[1] - cut[3] >= 1.0 && h - cut[0] - cut[2] >= 1.0).then_some((place, cut))
}

impl State {
    pub(crate) fn sync_card_pages(&self, cx: &Cx<State>, covered: bool) {
        self.session.chat.card_pages.place(cx, covered);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod frame {
    use rune::Waker;
    use ui::markdown::CardPage;

    pub(super) const RUNS: bool = false;

    pub(super) enum Frame {}

    impl Frame {
        pub(super) fn open(_: &CardPage, _: bool, _: Waker) -> Option<Frame> {
            None
        }
        pub(super) fn height(&self) -> Option<f32> {
            match *self {}
        }
        pub(super) fn left(&self) -> bool {
            match *self {}
        }
        pub(super) fn news(&self) -> bool {
            match *self {}
        }
        pub(super) fn tell(&self, _: &[(String, f64)], _: bool) {
            match *self {}
        }
        pub(super) fn place(&self, _: Option<([f32; 4], [f32; 4])>) {
            match *self {}
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod frame {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use js_sys::Reflect;
    use rune::Waker;
    use serde_json::json;
    use ui::markdown::CardPage;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use web_sys::{Event, HtmlIFrameElement, MessageEvent, MessagePort, PointerEvent, PointerEventInit, WheelEvent, WheelEventInit};

    pub(super) const RUNS: bool = true;

    #[derive(Default)]
    struct Heard {
        height: Cell<Option<f32>>,
        /// How many documents it loaded. The first is the card's own.
        loads: Cell<u32>,
        /// It went to another address, or its own document did.
        left: Cell<bool>,
        /// The way to the card's own document alone: what takes its place in the frame has no end
        /// of it. None until that document starts.
        port: RefCell<Option<MessagePort>>,
        /// Its top left corner in the window, and the corners of what shows of it.
        shown: Cell<Option<[[f32; 2]; 3]>>,
        data: RefCell<Vec<(String, f64)>>,
        /// Whether it was told numbers, so it hears when there are none left.
        told: Cell<bool>,
        dark: Cell<bool>,
        news: Cell<bool>,
    }

    pub(super) struct Frame {
        iframe: HtmlIFrameElement,
        heard: Rc<Heard>,
        on_start: Closure<dyn FnMut(MessageEvent)>,
        _on_message: Closure<dyn FnMut(MessageEvent)>,
        _on_load: Closure<dyn FnMut(Event)>,
    }

    fn number(from: &JsValue, name: &str) -> Option<f64> {
        Reflect::get(from, &name.into()).ok()?.as_f64().filter(|n| n.is_finite())
    }

    /// Sends the page its numbers and the theme.
    fn post(heard: &Heard) {
        let port = heard.port.borrow();
        let Some(port) = &*port else { return };
        let data: serde_json::Map<String, serde_json::Value> = heard.data.borrow().iter().map(|(name, n)| (name.clone(), json!(n))).collect();
        let scheme = json!({ "card": "scheme", "scheme": if heard.dark.get() { "dark" } else { "light" } });
        for message in [scheme].into_iter().chain((heard.told.get() || !data.is_empty()).then(|| data.into())) {
            if let Ok(message) = js_sys::JSON::parse(&message.to_string()) {
                let _ = port.post_message(&message);
            }
        }
        heard.told.set(heard.told.get() || !heard.data.borrow().is_empty());
    }

    fn hang_up(heard: &Heard) {
        if let Some(port) = heard.port.take() {
            port.set_onmessage(None);
            port.close();
        }
    }

    /// Closes a page that went to another address, whatever loads there.
    fn leave(iframe: &HtmlIFrameElement, heard: &Heard) {
        heard.left.set(true);
        heard.news.set(true);
        hang_up(heard);
        iframe.remove();
    }

    /// Scrolls the app under the page by what the page had no use for. Only where the page shows:
    /// the rest of the app is not its to point at.
    fn scroll(shown: Option<[[f32; 2]; 3]>, message: &JsValue) -> Option<()> {
        let [corner, least, most] = shown?;
        let canvas = web_sys::window()?.document()?.query_selector("canvas").ok()??;
        let at = |name: &str, n: usize| Some((number(message, name)? as f32 + corner[n]).max(least[n]).min(most[n]) as i32);
        let (x, y) = (at("x", 0)?, at("y", 1)?);
        let here = PointerEventInit::new();
        here.set_client_x(x);
        here.set_client_y(y);
        here.set_pointer_type("mouse");
        here.set_is_primary(true);
        here.set_bubbles(true);
        let turn = WheelEventInit::new();
        turn.set_client_x(x);
        turn.set_client_y(y);
        turn.set_delta_x(number(message, "dx")?);
        turn.set_delta_y(number(message, "dy")?);
        turn.set_bubbles(true);
        turn.set_cancelable(true);
        let (here, turn) = (PointerEvent::new_with_event_init_dict("pointermove", &here).ok()?, WheelEvent::new_with_event_init_dict("wheel", &turn).ok()?);
        let _ = canvas.dispatch_event(&here);
        let _ = canvas.dispatch_event(&turn);
        Some(())
    }

    impl Frame {
        pub(super) fn open(page: &CardPage, dark: bool, wake: Waker) -> Option<Frame> {
            let window = web_sys::window()?;
            let document = window.document()?;
            let iframe: HtmlIFrameElement = document.create_element("iframe").ok()?.dyn_into().ok()?;
            iframe.set_title(&page.title);
            // Scripts alone: without `allow-same-origin` it shares nothing with this page.
            iframe.set_attribute("sandbox", "allow-scripts").ok()?;
            let _ = iframe.set_attribute("referrerpolicy", "no-referrer");
            iframe.set_srcdoc(&page.document(dark));
            let style = iframe.style();
            for (name, value) in [("position", "fixed"), ("z-index", "5"), ("border", "0"), ("box-sizing", "border-box"), ("border-radius", "8px"), ("width", "600px"), ("height", "360px")] {
                let _ = style.set_property(name, value);
            }
            let heard = Rc::new(Heard { data: RefCell::new(page.data.clone()), dark: Cell::new(dark), ..Heard::default() });

            let kind = |message: &JsValue| Reflect::get(message, &"card".into()).ok().and_then(|kind| kind.as_string());
            let (from, told, woken) = (iframe.clone(), Rc::clone(&heard), wake.clone());
            let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                let message = event.data();
                match kind(&message).as_deref() {
                    Some("height") => {
                        told.height.set(number(&message, "height").map(|h| h as f32));
                        told.news.set(true);
                        woken();
                    }
                    Some("scroll") => {
                        let _ = scroll(told.shown.get(), &message);
                    }
                    Some("left") => {
                        leave(&from, &told);
                        woken();
                    }
                    _ => {}
                }
            });
            // The app's own script is the first to run in the card's document, so the first port to
            // come from the frame is that document's.
            let (from, told, hears) = (iframe.clone(), Rc::clone(&heard), on_message.as_ref().unchecked_ref::<js_sys::Function>().clone());
            let on_start = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                let (Some(page), Some(source)) = (from.content_window(), event.source()) else { return };
                if AsRef::<JsValue>::as_ref(&page) != AsRef::<JsValue>::as_ref(&source) || kind(&event.data()).as_deref() != Some("start") || told.port.borrow().is_some() {
                    return;
                }
                if let Ok(port) = event.ports().get(0).dyn_into::<MessagePort>() {
                    port.set_onmessage(Some(&hears));
                    told.port.replace(Some(port));
                    post(&told);
                }
            });
            window.add_event_listener_with_callback("message", on_start.as_ref().unchecked_ref()).ok()?;
            let (from, told) = (iframe.clone(), Rc::clone(&heard));
            let on_load = Closure::<dyn FnMut(Event)>::new(move |_| {
                told.loads.set(told.loads.get() + 1);
                if told.loads.get() > 1 {
                    leave(&from, &told);
                    wake();
                }
            });
            let _ = iframe.add_event_listener_with_callback("load", on_load.as_ref().unchecked_ref());
            let frame = Frame { iframe, heard, on_start, _on_message: on_message, _on_load: on_load };
            frame.place(None);
            document.body()?.append_child(&frame.iframe).ok()?;
            Some(frame)
        }

        pub(super) fn height(&self) -> Option<f32> {
            self.heard.height.get()
        }

        pub(super) fn left(&self) -> bool {
            self.heard.left.get()
        }

        pub(super) fn news(&self) -> bool {
            self.heard.news.take()
        }

        pub(super) fn tell(&self, data: &[(String, f64)], dark: bool) {
            *self.heard.data.borrow_mut() = data.to_vec();
            self.heard.dark.set(dark);
            post(&self.heard);
        }

        /// Inside its card's border at the place of the first, less the second. Without one it
        /// keeps its size beside the window.
        pub(super) fn place(&self, shown: Option<([f32; 4], [f32; 4])>) {
            let style = self.iframe.style();
            let set = |name: &str, value: String| {
                if style.get_property_value(name).ok().as_deref() != Some(&value) {
                    let _ = style.set_property(name, &value);
                }
            };
            let Some(([x, y, w, h], cut)) = shown else {
                self.heard.shown.set(None);
                set("left", "-10000px".to_owned());
                return;
            };
            self.heard.shown.set(Some([[x + 1.0, y + 1.0], [x + cut[3], y + cut[0]], [x + w - cut[1], y + h - cut[2]]]));
            set("left", format!("{}px", x + 1.0));
            set("top", format!("{}px", y + 1.0));
            set("width", format!("{}px", (w - 2.0).max(1.0)));
            set("height", format!("{}px", (h - 2.0).max(1.0)));
            let [top, right, bottom, left] = cut.map(|c| (c - 1.0).max(0.0));
            set("clip-path", if cut == [0.0; 4] { "none".to_owned() } else { format!("inset({top}px {right}px {bottom}px {left}px)") });
        }
    }

    impl Drop for Frame {
        fn drop(&mut self) {
            if let Some(window) = web_sys::window() {
                let _ = window.remove_event_listener_with_callback("message", self.on_start.as_ref().unchecked_ref());
            }
            hang_up(&self.heard);
            self.iframe.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::within;

    #[test]
    fn a_page_is_cut_off_where_its_transcript_ends() {
        let room = [100.0, 50.0, 400.0, 300.0];
        assert_eq!(within([120.0, 60.0, 200.0, 100.0], room), Some(([120.0, 60.0, 200.0, 100.0], [0.0; 4])));
        assert_eq!(within([120.0, 20.0, 200.0, 400.0], room), Some(([120.0, 20.0, 200.0, 400.0], [30.0, 0.0, 70.0, 0.0])));
        assert_eq!(within([120.0, 400.0, 200.0, 100.0], room), None, "below it");
        assert_eq!(within([120.0, -60.0, 200.0, 100.0], room), None, "above it");
    }
}
