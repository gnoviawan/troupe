//! The Settings rail's search (`SettingsLayout`): the field with its Clear search button, the
//! results with their count in place of the pages, and the empty state. A result opens its
//! page, opens the closed disclosure its row sits in, scrolls to the row and marks it for two
//! seconds (`SETTINGS_TARGET_MS`). App Preferences and a project's settings each search their
//! own index (`search-index.ts`, `PROJECT_SETTINGS_SEARCH_INDEX`).

use ui::overlay::FieldMenu as _;
use model::settings::search::{Entry, Hit, search};
use model::settings::search_index;
use rune::{El, TextEdit, col, icon, row, text};
use theme::Tokens;
use ui::settings::pages;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_view::Window;

/// How long a jump marks its row, in seconds (`SETTINGS_TARGET_MS`).
pub const TARGET_SECS: f64 = 2.0;
/// The page's scroll viewport, which a jump scrolls.
pub const PAGE_SCROLL: &str = "settings-page-scroll";

impl State {
    /// The window's index for this runtime (`appPrefSearchIndex()` or the project index).
    fn search_index(&self, w: Window) -> Vec<&'static Entry> {
        match w {
            Window::App => search_index::app(crate::settings_about::is_web(self)),
            Window::Project => search_index::project(),
        }
    }

    /// The results for the rail's query, best first; empty while the field is blank.
    pub(crate) fn settings_hits(&self, w: Window) -> Vec<Hit> {
        search(&self.settings_ui.search.text, &self.search_index(w))
    }

    pub(crate) fn settings_searching(&self) -> bool {
        !self.settings_ui.search.text.trim().is_empty()
    }

    pub(crate) fn clear_settings_search(&mut self) {
        self.settings_ui.search = TextEdit::new("");
    }

    /// `openResult`: the page, its closed disclosure opened, the row scrolled to and marked.
    pub(crate) fn open_search_result(&mut self, w: Window, entry: &'static Entry, tx: &mut rune::Tx) {
        log::info!("[settings] search result opens {} (row: {})", entry.page, entry.anchor.is_some());
        let before = self.window_page(w).id;
        self.pick_page(w, entry.page);
        if entry.anchor.is_none() && entry.page != before {
            tx.scroll_to_y(PAGE_SCROLL, 0.0);
        }
        if let Some(id) = entry.reveal
            && !self.settings_ui.open.contains(&id)
        {
            self.settings_ui.open.push(id);
        }
        self.settings_ui.target = entry.anchor.map(|key| (key, self.now + TARGET_SECS));
        if let Some(key) = entry.anchor {
            tx.scroll_into_view_in(PAGE_SCROLL, key);
        }
    }

    /// The row a jump marks, while its two seconds last.
    pub(crate) fn settings_target(&self) -> Option<&'static str> {
        self.settings_ui.target.filter(|(_, until)| *until > self.now).map(|(key, _)| key)
    }

    /// A row that draws only once its page's data arrives (Troupe Connect's This computer card
    /// waits for the host status) asks the jump to scroll again while its mark lasts, as React's
    /// `openResult` waits up to `SETTINGS_ANCHOR_WAIT_FRAMES` for a late row.
    pub(crate) fn settings_row_arrived(&mut self) {
        if let Some(key) = self.settings_target() {
            self.settings_ui.target = Some((key, self.now + TARGET_SECS));
            self.settings_ui.rescroll = true;
        }
    }

    /// Each poll: the focus Settings asked for, and the scroll a late row asked for.
    pub(crate) fn settings_rescroll_tick(&mut self, tx: &mut rune::Tx) {
        if let Some(key) = self.settings_ui.refocus.take() {
            tx.focus(key, true);
        }
        if !std::mem::take(&mut self.settings_ui.rescroll) {
            return;
        }
        if let Some(key) = self.settings_target() {
            tx.scroll_into_view_in(PAGE_SCROLL, key);
        }
    }

    /// Each poll: the mark goes when its two seconds are up. Returns whether it went, and when
    /// to look again.
    pub(crate) fn settings_target_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        match self.settings_ui.target {
            Some((_, until)) if until <= now => {
                self.settings_ui.target = None;
                (true, None)
            }
            Some((_, until)) => (false, Some(until)),
            None => (false, None),
        }
    }
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// The search field, with Clear search while it holds a query.
pub(crate) fn field(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let query = !s.settings_ui.search.text.is_empty();
    let side = if phone { 44.0 } else { 28.0 };
    let mut input = ui::panel_field(t, &s.settings_ui.search, "Search settings…", phone)
        .key("settings-search")
        .label("Search settings")
        .w_full()
        .h(side)
        .py((side - if phone { 24.0 } else { 16.0 }) / 2.0)
        .pl(30.0)
        // `h-7 rounded-md border-0 bg-foreground/[0.04]`: no edge, a faint wash.
        .radius(6.0)
        .fill(c.foreground.alpha(0.04))
        .border(0.0, c.border)
        .on_edit_menu(|s: &mut State| &mut s.settings_ui.search);
    if query {
        input = input.pr(side);
    }
    let mut well = row().key("field").w_full().items_center().child(input).child(
        icon(glyph("Search"), 13.0)
            .color(c.muted_foreground)
            .pin(Some(11.0), Some((side - 13.0) / 2.0), None, None)
            .a11y_hidden(),
    );
    if query {
        let clear_side = if phone { 44.0 } else { 24.0 };
        well = well.child(
            ui::quiet_icon_button(t, glyph("X"), "Clear search", clear_side, 13.0)
                .key("settings-search-clear")
                .pin(None, Some((side - clear_side) / 2.0), Some(if phone { 0.0 } else { 2.0 }), None)
                .on_press(|s: &mut State| s.clear_settings_search()),
        );
    }
    row().key("settings-search-band").w_full().px(12.0).pt(4.0).pb(8.0).child(well)
}

/// Where a result lives: "Group · Page", or the page alone when the group has its name
/// ("Terminal", not "Terminal · Terminal").
pub(crate) fn breadcrumb(group: Option<&str>, label: &str) -> String {
    match group {
        Some(group) if !group.eq_ignore_ascii_case(label) => format!("{group} · {label}"),
        _ => label.to_owned(),
    }
}

/// The rail's list while searching: the count and the results, or the empty state. On a phone
/// the count hides (`hidden md:block`) and the results run along the strip.
pub(crate) fn results(s: &State, t: &'static Tokens, w: Window, phone: bool) -> Vec<El> {
    let c = &t.colors;
    let hits = s.settings_hits(w);
    if hits.is_empty() {
        let query = s.settings_ui.search.text.trim();
        let clear = Button::new("Clear search")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key("settings-search-empty-clear")
            .h(if phone { 44.0 } else { 28.0 })
            .on_press(|s: &mut State| s.clear_settings_search());
        return vec![
            col()
                .key("settings-search-empty")
                .items_start()
                .gap(8.0)
                .px(8.0)
                .py(12.0)
                .child(text(format!("No settings match \"{query}\".")).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap())
                .child(clear),
        ];
    }
    let mut out = Vec::with_capacity(hits.len() + 1);
    if !phone {
        let count = if hits.len() == 1 { "1 result".to_owned() } else { format!("{} results", hits.len()) };
        out.push(
            row()
                .key("settings-search-count")
                .w_full()
                .px(8.0)
                .pt(8.0)
                .pb(4.0)
                .child(text(count).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground)),
        );
    }
    let all = w.pages();
    for (i, hit) in hits.into_iter().enumerate() {
        let entry = hit.entry;
        let page = pages::find(all, entry.page);
        let place = breadcrumb(page.group, page.label);
        let words = col()
            .key("words")
            .min_w(0.0)
            .gap(2.0)
            .items_start()
            .child(text(entry.label).font(sans(12.0, 500.0, 16.0)).color(c.secondary_foreground).single_line().truncate())
            .child(text(place).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate());
        let mut r = row()
            .key(format!("settings-result-{i}"))
            .role("button")
            .label(entry.label)
            .min_h(if phone { 44.0 } else { 32.0 })
            .px(8.0)
            .py(6.0)
            .radius(6.0)
            .items_center()
            .focusable(true)
            // A list row's highlight: the hover wash, a firmer press, and Return presses the
            // focused result.
            .hover(c.foreground.alpha(0.04))
            .press(c.foreground.alpha(0.08))
            .focus_highlight(c.foreground.alpha(0.04))
            .child(words)
            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.open_search_result(w, entry, tx));
        if !phone {
            r = r.w_full();
        }
        out.push(r);
    }
    out
}

#[cfg(test)]
#[path = "settings_search_tests.rs"]
mod tests;
