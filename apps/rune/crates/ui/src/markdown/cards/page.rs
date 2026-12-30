//! `HtmlView`: a page an agent wrote, with its own script, inside a card. The app runs it in a
//! frame that is sandboxed to scripts alone: an origin of its own, so nothing of Troupe's page,
//! storage or sign-in is in its reach, and no forms, pop-ups or requests but to the script CDNs
//! the published library allows. The numbers in `data` are all it is told, and only while it is
//! the page the card holds: one that goes to another address is closed.

use openui_lang::{Element, Value};
use rune::{El, col, el, text};

use super::draw::{Pen, string};
use super::tool::number;
use crate::type_::{TEXT_SM, TEXT_XS, floored};

/// The heights a page may have. One that states none starts at the last and then fits.
const HEIGHTS: [f32; 3] = [80.0, 2400.0, 360.0];

/// A page to run at the element `key` draws.
#[derive(Clone, Debug, PartialEq)]
pub struct CardPage {
    pub key: String,
    pub html: String,
    pub title: String,
    /// The height it states. Without one it fits its content.
    pub height: Option<f32>,
    pub data: Vec<(String, f64)>,
}

/// How a [`CardPage`] stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardPageFace {
    /// It runs, and measured its content this tall.
    Runs(Option<f32>),
    /// It went to another address, so it was closed.
    Left,
    /// This app has no page to run it in.
    Elsewhere,
}

const CDNS: &str = "https://cdn.jsdelivr.net https://unpkg.com https://cdnjs.cloudflare.com https://esm.sh";

impl CardPage {
    /// The whole document its frame loads.
    #[must_use]
    pub fn document(&self, dark: bool) -> String {
        let scheme = if dark { "dark" } else { "light" };
        let policy = format!(
            "default-src 'none'; script-src 'unsafe-inline' {CDNS}; style-src 'unsafe-inline' {CDNS}; font-src data:; \
             img-src data: blob:; media-src data: blob:; connect-src {CDNS}; frame-src 'none'; form-action 'none'; base-uri 'none'"
        );
        // The policy comes first, so it covers all of the agent's markup.
        format!(
            "<!doctype html><html style=\"color-scheme:{scheme}\"><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{policy}\">\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
             <style>html,body{{margin:0}}body{{font:14px/1.5 system-ui,sans-serif}}</style><script>{}</script>{}",
            include_str!("page.js"),
            self.html
        )
    }
}

impl<S: 'static> Pen<'_, S> {
    pub(super) fn page(&self, e: &Element, path: &str) -> Option<El> {
        let html = string(e, "html");
        if html.trim().is_empty() {
            return None;
        }
        let [least, most, start] = HEIGHTS;
        let data = match e.props.get("data") {
            Some(Value::Map(map)) => map.iter().filter_map(|(name, v)| if let Value::Num(n) = v { n.is_finite().then(|| (name.to_string(), *n)) } else { None }).collect(),
            _ => Vec::new(),
        };
        let title = string(e, "title");
        let page = CardPage {
            key: format!("{}-page", self.keyed(path)),
            html,
            title: if title.is_empty() { "Interactive view".to_owned() } else { title },
            height: number(e, "height").filter(|h| *h > 0.0).map(|h| (h as f32).clamp(least, most)),
            data,
        };
        let c = &self.t.colors;
        // Inside a column, as whatever holds the page gives its child a key of its own, and the app finds
        // the page's place by this one.
        let frame = |height: f32| {
            let place = el().key(page.key.clone()).role("group").label(page.title.clone()).w_full().h(height).radius(8.0).border(1.0, c.border);
            col().w_full().child(place)
        };
        let says = |words: &str| {
            let words = text(words.to_owned()).font(floored(TEXT_XS)).color(c.muted_foreground).wrap();
            col().w_full().gap(4.0).padding(12.0).radius(8.0).border(1.0, c.border).child(text(page.title.clone()).font(floored(TEXT_SM)).color(c.foreground).wrap()).child(words)
        };
        // A page still being written would start over with every word.
        if self.streaming {
            return Some(says("Preparing the interactive view…"));
        }
        Some(match (self.cards.page)(&page) {
            CardPageFace::Runs(measured) => frame(page.height.or(measured.map(|h| (h + 2.0).clamp(least, most))).unwrap_or(start)),
            CardPageFace::Left => says("This page tried to open another one, so it was closed."),
            CardPageFace::Elsewhere => says("This view runs in Troupe in the browser."),
        })
    }
}
