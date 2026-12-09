//! An `https:` video on the web (`ChatVideo` with `preload="none"`). The browser's own
//! player sits over the slot, so a host that sends no CORS headers still plays. The desktop
//! fetches the bytes instead: it has no page to host the element.

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::rc::Rc;

    use wasm_bindgen::JsCast;
    use web_sys::HtmlVideoElement;

    struct Inner {
        video: HtmlVideoElement,
    }

    #[derive(Clone)]
    pub struct Page(Rc<Inner>);

    impl Page {
        pub fn open(url: &str, label: &str) -> Result<Self, String> {
            let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
            let document = web_sys::window()
                .and_then(|w| w.document())
                .ok_or("no document")?;
            let video: HtmlVideoElement = document
                .create_element("video")
                .map_err(js)?
                .dyn_into()
                .map_err(|_| "not a video element")?;
            video.set_controls(true);
            video.set_preload("none");
            video.set_autoplay(false);
            let _ = video.set_attribute("playsinline", "");
            let _ = video.set_attribute("aria-label", label);
            video.set_src(url);
            video
                .style()
                .set_property("position", "fixed")
                .map_err(js)?;
            video.style().set_property("z-index", "5").map_err(js)?;
            video
                .style()
                .set_property("object-fit", "contain")
                .map_err(js)?;
            video.style().set_property("display", "none").map_err(js)?;
            // The canvas draws dialogs. This element is on the body, so a high z-index would
            // sit on top of them. The chat hides it while an overlay is open.
            document
                .body()
                .ok_or("no document body")?
                .append_child(&video)
                .map_err(js)?;
            log::info!("[chat] an https video uses the browser player");
            Ok(Self(Rc::new(Inner { video })))
        }

        /// Moves the player onto the slot. A missing rect hides it.
        pub fn place(&self, rect: Option<[f32; 4]>) {
            let style = self.0.video.style();
            let Some([x, y, w, h]) = rect.filter(|r| r[2] > 1.0 && r[3] > 1.0) else {
                let _ = style.set_property("display", "none");
                return;
            };
            let _ = style.set_property("display", "block");
            let _ = style.set_property("left", &format!("{x}px"));
            let _ = style.set_property("top", &format!("{y}px"));
            let _ = style.set_property("width", &format!("{w}px"));
            let _ = style.set_property("height", &format!("{h}px"));
        }

        /// Pause without dropping the element. Hiding the slot does not pause on its own.
        pub fn pause(&self) {
            let _ = self.0.video.pause();
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            let _ = self.video.pause();
            self.video.set_src("");
            self.video.remove();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    /// The desktop has no page player. The app fetches the bytes and uses the file viewer.
    #[derive(Clone)]
    pub struct Page;

    impl Page {
        pub fn open(_url: &str, _label: &str) -> Result<Self, String> {
            Err("the desktop fetches an https video".into())
        }

        pub fn place(&self, _rect: Option<[f32; 4]>) {}

        pub fn pause(&self) {}
    }
}

pub use imp::Page;
