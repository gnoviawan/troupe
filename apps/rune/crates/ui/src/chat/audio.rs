//! Inline audio (`ChatAudio`). On the web the browser plays the bytes. On the desktop a
//! player process plays the same bytes; Pause stops it and Play starts it from the beginning.

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::rc::Rc;

    use wasm_bindgen::JsCast;
    use web_sys::HtmlAudioElement;

    struct Inner {
        audio: HtmlAudioElement,
        url: String,
    }

    #[derive(Clone)]
    pub struct Player(Rc<Inner>);

    impl Player {
        /// `useBytesObjectUrl`: a blob URL, never a `data:` URL.
        pub fn open(mime: &str, bytes: &[u8]) -> Result<Self, String> {
            let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
            let document = web_sys::window()
                .and_then(|w| w.document())
                .ok_or("no document")?;
            let array = js_sys::Uint8Array::from(bytes);
            let parts = js_sys::Array::of1(&array);
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(if mime.is_empty() { "audio/mpeg" } else { mime });
            let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
                .map_err(js)?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;
            let audio: HtmlAudioElement = document
                .create_element("audio")
                .map_err(js)?
                .dyn_into()
                .map_err(|_| "not an audio element")?;
            // The bar is drawn in the chat. This element only plays. It stays in the
            // document, hidden, because a detached element does not play in every browser.
            audio.set_preload("metadata");
            audio.set_src(&url);
            audio.style().set_property("display", "none").map_err(js)?;
            document
                .body()
                .ok_or("no document body")?
                .append_child(&audio)
                .map_err(js)?;
            Ok(Self(Rc::new(Inner { audio, url })))
        }

        #[must_use]
        pub fn current(&self) -> f64 {
            self.0.audio.current_time()
        }

        #[must_use]
        pub fn duration(&self) -> f64 {
            let duration = self.0.audio.duration();
            if duration.is_finite() { duration } else { 0.0 }
        }

        #[must_use]
        pub fn playing(&self) -> bool {
            !self.0.audio.paused() && !self.0.audio.ended()
        }

        pub fn toggle(&self) {
            if self.playing() {
                let _ = self.0.audio.pause();
            } else {
                let _ = self.0.audio.play();
            }
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            let _ = self.audio.pause();
            self.audio.set_src("");
            self.audio.remove();
            let _ = web_sys::Url::revoke_object_url(&self.url);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::io::Write;
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};

    struct Inner {
        path: tempfile::TempPath,
        child: Mutex<Option<Child>>,
    }

    #[derive(Clone)]
    pub struct Player(Arc<Inner>);

    fn command(path: &std::path::Path) -> Command {
        let mut command = Command::new(program());
        command
            .args(args())
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn program() -> &'static str {
        if cfg!(target_os = "macos") {
            "afplay"
        } else {
            "ffplay"
        }
    }

    fn args() -> &'static [&'static str] {
        if cfg!(target_os = "macos") {
            &[]
        } else {
            &["-nodisp", "-autoexit", "-loglevel", "error"]
        }
    }

    impl Player {
        pub fn open(mime: &str, bytes: &[u8]) -> Result<Self, String> {
            let _ = mime;
            let mut file = tempfile::Builder::new()
                .prefix("troupe-audio-")
                .suffix(".bin")
                .tempfile()
                .map_err(|e| e.to_string())?;
            file.write_all(bytes).map_err(|e| e.to_string())?;
            let path = file.into_temp_path();
            // Play waits for the control. `open` only keeps the bytes.
            Ok(Self(Arc::new(Inner {
                path,
                child: Mutex::new(None),
            })))
        }

        #[must_use]
        pub fn playing(&self) -> bool {
            let mut child = self
                .0
                .child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match child.as_mut() {
                Some(proc) => is_running(proc),
                None => false,
            }
        }

        /// `ffplay` and `afplay` do not report a position. The bar shows `0:00`.
        #[must_use]
        pub fn current(&self) -> f64 {
            0.0
        }

        #[must_use]
        pub fn duration(&self) -> f64 {
            0.0
        }

        /// Pause stops a clip that is still playing. Play starts the bytes from the
        /// beginning, including after the clip has already ended.
        pub fn toggle(&self) {
            let mut child = self
                .0
                .child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(mut proc) = child.take()
                && is_running(&mut proc)
            {
                let _ = proc.kill();
                let _ = proc.wait();
                return;
            }
            if let Ok(proc) = command(&self.0.path).spawn() {
                *child = Some(proc);
            } else {
                log::warn!("[chat] audio playback could not start again");
            }
        }
    }

    /// True while `proc` has not exited. A finished process, including one whose status
    /// `playing` already collected, is not running, so Play starts it again.
    pub(super) fn is_running(proc: &mut Child) -> bool {
        matches!(proc.try_wait(), Ok(None))
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            if let Some(mut proc) = self
                .child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                let _ = proc.kill();
                let _ = proc.wait();
            }
        }
    }
}

pub use imp::Player;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "audio_tests.rs"]
mod tests;
