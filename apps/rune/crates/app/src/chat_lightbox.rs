//! The chat's image viewer (`ImageGalleryLightbox`) and the reads behind chat pictures: a
//! press on a reply image, a message attachment or a tool result tile opens the viewer on
//! its set; Download saves the image shown (`downloadImage`): the save dialog on desktop, a
//! browser download on web. An `https:` image the app fetched saves its bytes; one the
//! browser loaded opens in the browser instead (`openExternally`).

use std::rc::Rc;

use model::chat_media::{ChatImage, ImageSource, Lightbox, image_file_name, media_file_name};
use rune::El;
use theme::Tokens;
use ui::chat::lightbox::{self, LIGHTBOX};

use crate::State;

impl State {
    /// Opens the viewer on `images` at `at`.
    pub(crate) fn open_lightbox(&mut self, images: Vec<ChatImage>, at: usize) {
        let Some(viewer) = Lightbox::open(images, at) else { return };
        log::info!("[chat] open the image viewer ({} image(s))", viewer.images.len());
        self.session.chat.lightbox = Some(viewer);
        self.overlays.open(LIGHTBOX);
    }

    /// Closes the viewer.
    pub(crate) fn close_lightbox(&mut self) {
        self.close(LIGHTBOX);
        self.lightbox_closed();
    }

    /// The viewer's overlay is gone (closed, popped by Back or the stack).
    pub(crate) fn lightbox_closed(&mut self) {
        self.session.chat.lightbox = None;
    }

    pub(crate) fn lightbox_step(&mut self, delta: isize) {
        if let Some(viewer) = &mut self.session.chat.lightbox {
            viewer.step(delta);
        }
    }

    /// Saves the image the viewer shows (`saveChatImage`).
    pub(crate) fn download_chat_image(&mut self, tx: &mut rune::Tx) {
        let Some(image) = self.session.chat.lightbox.as_ref().map(|v| v.current().clone()) else { return };
        let name = media_file_name(&image);
        let fetched = self.session.chat.images.as_ref().and_then(|store| store.bytes_for(image.source.key()));
        if let (ImageSource::Web(url), None) = (&image.source, &fetched) {
            // No bytes to save (the browser loaded it on web): open it, as React does when
            // it cannot fetch the image.
            log::info!("[chat] a web image opens in the browser to save");
            self.request_link_open(url);
            return;
        }
        let Some(bytes) = fetched else {
            log::warn!("[chat] the image to save has no bytes yet");
            self.toast_error("Failed to download image", "");
            return;
        };
        let mime = match &image.source {
            ImageSource::Data(url) => url.strip_prefix("data:").and_then(|r| r.split([';', ',']).next()).unwrap_or(""),
            _ => "",
        };
        save_bytes(self, "Save image".to_owned(), image_file_name(&name, mime), bytes, "Failed to download image".to_owned(), mime.to_owned(), tx);
    }

    /// Saves a code block or table download (`downloadCodeFile`, `tableDataToCSV`).
    pub(crate) fn download_markdown_text(&mut self, file: ui::markdown::Download, tx: &mut rune::Tx) {
        log::info!("[chat] downloading {}", file.filename);
        save_bytes(self, file.title, file.filename, file.contents.into_bytes(), file.error, file.mime, tx);
    }

    /// Starts the reads and fetches the chat's pictures asked for since the last poll.
    pub(crate) fn pump_chat_images(&mut self) {
        let (files, web) = self.session.chat.clips.pump();
        match &mut self.session.host {
            Some(host) => {
                for path in files {
                    host.fetch_bytes(path);
                }
                #[cfg(not(target_arch = "wasm32"))]
                for url in web {
                    host.fetch_web_video(url);
                }
                #[cfg(target_arch = "wasm32")]
                let _ = web;
            }
            // No host can read the file. Same as a picture: the slot must not stay on Loading.
            None => {
                for key in files.into_iter().chain(web) {
                    let _ = self.session.chat.clips.deliver(&key, &Err(("READ_ERROR".into(), String::new())));
                }
            }
        }
        let Some(store) = self.session.chat.images.clone() else { return };
        let wanted = store.take_wanted();
        if wanted.files.is_empty() && wanted.web.is_empty() {
            return;
        }
        match &mut self.session.host {
            Some(host) => {
                log::info!("[chat] reading {} chat image file(s), fetching {} web image(s)", wanted.files.len(), wanted.web.len());
                for path in wanted.files {
                    host.fetch_bytes(path);
                }
                for url in wanted.web {
                    host.fetch_web_image(url);
                }
            }
            None => {
                for key in wanted.files.into_iter().chain(wanted.web) {
                    store.loaded(&key, None);
                }
            }
        }
    }

    /// Hands a raw read or fetch to the chat's pictures; true when it was theirs.
    pub(crate) fn chat_image_read(&mut self, key: &str, result: &Result<Vec<u8>, (String, String)>) -> bool {
        if self.session.chat.clips.deliver(key, result) {
            return true;
        }
        let Some(store) = &self.session.chat.images else { return false };
        if let Err((code, _)) = result
            && store.is_reading(key)
        {
            log::warn!("[chat] a chat image read was refused ({code})");
        }
        store.loaded(key, result.as_ref().ok().cloned())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_bytes(s: &mut State, title: String, name: String, bytes: Vec<u8>, error: String, mime: String, tx: &mut rune::Tx) {
    let _ = &mime;
    s.asks_where = true;
    let options = rune::FileDialogOptions { title, file_name: Some(name), ..Default::default() };
    tx.save_file(options, move |s: &mut State, answer, _tx| {
        s.asks_where = false;
        match answer {
            Ok(Some(dest)) => match std::fs::write(&dest, &bytes) {
                Ok(()) => log::info!("[chat] saved a chat download"),
                Err(e) => {
                    log::warn!("[chat] could not save a chat download: {}", e.kind());
                    s.toast_error(&error, "");
                }
            },
            Ok(None) => log::info!("[chat] download cancelled"),
            Err(e) => {
                log::warn!("[chat] the save dialog did not open: {e}");
                s.toast_error(&error, "");
            }
        }
    });
}

/// `anchorDownload`: the bytes as a blob behind a temporary `<a download>`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn save_bytes(s: &mut State, title: String, name: String, bytes: Vec<u8>, error: String, mime: String, _tx: &mut rune::Tx) {
    let _ = title;
    use wasm_bindgen::JsCast;
    let saved = (|| -> Option<()> {
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        let parts = js_sys::Array::of1(&array);
        let options = web_sys::BlobPropertyBag::new();
        options.set_type(&mime);
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
        let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
        let document = web_sys::window()?.document()?;
        let anchor: web_sys::HtmlAnchorElement = document.create_element("a").ok()?.dyn_into().ok()?;
        anchor.set_href(&url);
        anchor.set_download(&name);
        anchor.set_rel("noopener");
        document.body()?.append_child(&anchor).ok()?;
        anchor.click();
        anchor.remove();
        // WebKit can abort a download whose object URL goes away at once (`REVOKE_DELAY_MS`).
        let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        web_sys::window()?.set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 30_000).ok()?;
        Some(())
    })();
    if saved.is_none() {
        log::warn!("[chat] the browser did not start the download");
        s.toast_error(&error, "");
    }
}

/// Opens the viewer on a set of chat images: the hook replies, attachments and tool tiles call.
pub(crate) fn opener() -> ui::chat::attachments::OnImageOpen<State> {
    Rc::new(|s: &mut State, images: Vec<ChatImage>, at: usize| s.open_lightbox(images, at))
}

/// What a press on a message's picture that could not be read does.
pub(crate) fn again(s: &State) -> Option<ui::chat::picture::Again<State>> {
    let (store, asked) = (s.session.chat.images.clone()?, s.session.chat.images.clone()?);
    Some(ui::chat::picture::Again {
        failed: Rc::new(move |key: &str| store.has_failed(key)),
        ask: Rc::new(move |_: &mut State, key: &str| asked.ask_again(key)),
    })
}

/// The viewer, when it is open.
pub fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(viewer) = s.session.chat.lightbox.as_ref().filter(|_| s.overlays.is_open(LIGHTBOX)) else { return };
    let picture = s.session.chat.images.as_ref().and_then(|store| store.get(viewer.current().source.key()));
    let actions = lightbox::Actions::<State> {
        close: Rc::new(State::close_lightbox),
        lens: |s: &mut State| s.session.chat.lightbox.as_mut(),
        zoom_key: Rc::new(|s: &State, key: &rune::KeyEvent| zoom_shortcut(s, key)),
        download: Rc::new(State::download_chat_image),
    };
    lightbox::view(t, viewer, picture, phone, actions, crate::crew::viewer_picture_note(s, t, phone), layer);
    crate::crew::viewer_picture_coming(s, t, phone, layer);
}

/// The whole-UI zoom shortcut `key` is bound to, which zooms the picture while the viewer is
/// open: the user's own bindings, or the defaults (`Ctrl+=` on desktop, `Alt+=` on web).
pub(crate) fn zoom_shortcut(s: &State, key: &rune::KeyEvent) -> Option<lightbox::ZoomKey> {
    let chord = crate::keys::chord(key, s.shortcuts.platform)?;
    match model::shortcuts::find_match(&s.shortcuts, &chord)?.id.as_str() {
        "zoomIn" => Some(lightbox::ZoomKey::In),
        "zoomOut" => Some(lightbox::ZoomKey::Out),
        "zoomReset" => Some(lightbox::ZoomKey::Fit),
        _ => None,
    }
}

#[cfg(test)]
#[path = "chat_lightbox_tests.rs"]
mod tests;
