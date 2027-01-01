//! The viewers' effects on the host: a media tab on screen reads its file's bytes
//! (`GET /fs/raw`), and the answer opens the image, PDF or video.

use model::Level;
use ui::viewers::Effect;

use crate::State;

pub(crate) fn note(level: Level, message: &str) {
    match level {
        Level::Error => log::error!("[viewer] {message}"),
        Level::Warn => log::warn!("[viewer] {message}"),
        Level::Info => log::info!("[viewer] {message}"),
    }
}

impl State {
    pub(crate) fn run_viewer_effects(&mut self) {
        for effect in std::mem::take(&mut self.session.viewers.effects) {
            match effect {
                Effect::Read { path } => match &mut self.session.host {
                    Some(host) => host.fetch_bytes(path),
                    None => self.session.viewers.loaded(&path, Err(("NO_SERVER".into(), "No server".into()))),
                },
                Effect::Log { level, message } => note(level, &message),
            }
        }
    }

    /// Hands the bytes the host read to their viewers, and takes in what opened off the UI
    /// thread; true when the view changed.
    pub(crate) fn pump_viewers(&mut self) -> bool {
        let read = self.session.host.as_mut().map(crate::host::Host::media_fetched).unwrap_or_default();
        let mut changed = !read.is_empty();
        for (path, result) in read {
            let result = result.map_err(|e| match e {
                client::http::HttpError::Refused { code, message, .. } => (code, message),
                client::http::HttpError::Network(m) => ("NETWORK_ERROR".to_owned(), m),
                client::http::HttpError::InProgress => ("COMMAND_IN_PROGRESS".to_owned(), String::new()),
            });
            let Some(result) = self.viewer_read(&path, result) else { continue };
            // A read the Markdown preview asked for is its own; a media tab on the same
            // file still gets the bytes while it waits for them.
            // A chat picture's read is the chat's; then the preview's; a media tab on the
            // same file still gets the bytes while it waits for them.
            let crew = self.request_page_read(&path, &result) || self.crew_made_read(&path, &result) || self.group_file_read(&path, &result);
            let chat = crew || self.chat_image_read(&path, &result);
            if !(chat || self.editor_image_read(&path, &result)) || self.session.viewers.is_loading(&path) {
                self.session.viewers.loaded(&path, result);
            }
        }
        changed |= self.session.viewers.pump();
        self.run_viewer_effects();
        changed || self.session.viewers.playing()
    }
}
