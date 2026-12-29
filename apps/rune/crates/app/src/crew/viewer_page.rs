//! A web page that a teammate made. Troupe doesn't draw it: the computer gives an address, good for
//! one browser and a few minutes, and the browser shows the page alone. The address is here before
//! anybody presses, because a browser opens a tab only right after a press.

use client::http::{HttpError, HttpRequest, Method};
use model::crew_sources::Source;
use model::crew_viewer::{self as say, Shown, Trouble};
use rune::Tx;
use serde_json::{Value, json};

use super::{LOOK_AGAIN, MOST_BY_IDS, Since, Stage, trouble};
use crate::State;
use crate::host::Fetch;

/// A new address is asked for this often, in seconds. One is good for ten minutes.
pub(super) const RENEW: f64 = 300.0;
/// The biggest page the computer gives a browser, in bytes.
const MOST_PAGE: u64 = 10 * 1024 * 1024;

impl State {
    /// Ask for an address of the open web page, which has `size` bytes, or zero when nobody knows.
    pub(super) fn ask_page(&mut self, size: u64) {
        let Some(open) = &self.crew_ui.viewer.open else { return };
        let Some(Source::Made { id, mark, item }) = open.file.source() else { return };
        if self.on_connect_relay() {
            // Only the app can sign in there.
            return self.viewer_shows(Stage::Not(Trouble::NoWay));
        }
        if size > MOST_PAGE {
            return self.viewer_shows(Stage::Not(if size > MOST_BY_IDS { Trouble::TooBig } else { Trouble::TooLong }));
        }
        let tag = Fetch::CrewViewer(open.ticket, super::Ask::Page);
        match &mut self.session.host {
            Some(host) => {
                let body = json!({"id": id, "mark": mark, "item": item, "origin": host.address()});
                host.request(HttpRequest { method: Method::Post, path: "/html-preview/alone".to_owned(), body: Some(body), command_id: None }, tag);
            }
            None => self.viewer_shows(Stage::Not(Trouble::Offline)),
        }
    }

    pub(super) fn page_answered(&mut self, result: Result<Value, HttpError>) {
        let place = self.crew_ui.viewer.open.as_ref().and_then(|open| open.found.clone());
        if let (Err(HttpError::Refused { code, .. }), Some(place)) = (&result, place) {
            self.made_refused(&place, code);
        }
        let is_live = self.session.status == client::link::Status::Live;
        let now = self.now;
        let address = self.session.host.as_ref().map(|host| host.address().trim_end_matches('/').to_owned());
        let Some(open) = &mut self.crew_ui.viewer.open else { return };
        let was_there = matches!(open.stage, Stage::Page(_));
        let path = result.as_ref().ok().and_then(|value| value.get("path")?.as_str()).filter(|path| path.starts_with('/'));
        let stage = match (&result, path, address) {
            (Ok(_), Some(path), Some(address)) => Stage::Page(format!("{address}{path}")),
            (Ok(_), ..) => Stage::Not(Trouble::Unread),
            // The address that is here may still be good.
            (Err(HttpError::Network(_) | HttpError::InProgress), ..) if was_there => {
                open.look = Some(now + LOOK_AGAIN);
                return;
            }
            // An older computer has no such question, and shows the page as its words.
            (Err(HttpError::Network(_)), ..) if is_live => {
                open.kind = Shown::Text;
                return self.show_found();
            }
            (Err(why), ..) => match trouble(why) {
                Trouble::Changed if was_there => {
                    open.since = Since::Changed;
                    open.look = None;
                    return;
                }
                Trouble::TooBig => Stage::Not(Trouble::TooLong),
                // The computer gives none where it can't hold the page back from the internet.
                Trouble::Kind => Stage::Not(Trouble::NoWay),
                why => Stage::Not(why),
            },
        };
        self.viewer_shows(stage);
    }

    /// The browser shows the page.
    pub(crate) fn open_viewed_page(&mut self, tx: &mut Tx) {
        let Some(Stage::Page(address)) = self.crew_ui.viewer.open.as_ref().map(|open| &open.stage) else { return };
        // Whoever has the address can open the page, so it stays out of the log.
        let asked = tx.open_url_redacted_then(address, |s: &mut State, opened, _| {
            if opened.is_err() {
                s.toast_error(say::PAGE_NOT_OPENED, "");
            }
        });
        if asked.is_err() {
            self.toast_error(say::PAGE_NOT_OPENED, "");
        }
    }
}
