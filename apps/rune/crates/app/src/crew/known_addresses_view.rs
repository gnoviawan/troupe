//! "Addresses Troupe knows" in Crew Settings → Approvals: its row under what always asks, and the
//! side sheet with the list, on a phone the whole page.

use std::hash::{DefaultHasher, Hash, Hasher};

use model::crew_addresses::{KnownAddress, kept_line};
use model::settings::mcp_catalog::count;
use rune::{Direction, El, ScrollPos, TextEdit, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ButtonVariant;
use ui::overlay::{FieldMenu as _, Sheet};
use ui::settings::{card, filter_tall};

use super::approval_settings_view::{line, retry};
use super::apps_view::{button, quiet, words};
use super::rule_sheet::WIDTH;
use crate::State;

const TITLE: &str = "Addresses Troupe knows";
const EMPTY: &str = "None yet. An address counts as known after you wrote it or allowed something to it.";
const AFTER: &str = "Remove one, and it counts as new again.";
/// Under a site, whose row alone is not what keeps it known.
const STAYS: &str = "Also known from a mail address there.";
const REMOVE_TOO: &str = "Also known from a mail address there. Remove that one too.";
/// Without its padding, a [`line`] of a card starts here too.
const SIDE: f32 = 20.0;
const LINE_SIDE: f32 = 14.0;
/// How far from the end the next page is asked for.
const NEAR: f32 = 600.0;

const BODY: &str = "crew-known-body";

/// The element of an address. It does not repeat the address, because keys can get into a log.
pub(super) fn row_key(address: &str) -> String {
    let mut hash = DefaultHasher::new();
    address.hash(&mut hash);
    format!("crew-known-{:x}", hash.finish())
}

/// The row that opens the list. None with an older Troupe on the computer, and before it answered.
pub(super) fn row_card(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let ui = &s.crew_ui.known;
    if !ui.has_row() {
        return None;
    }
    let c = &t.colors;
    let title = match (&ui.list, ui.total) {
        (None, _) => TITLE.to_owned(),
        (Some(_), 0) => format!("{TITLE} \u{b7} none yet"),
        (Some(_), total) => format!("{TITLE} \u{b7} {}", count(total)),
    };
    let open = row()
        .key("crew-known-open")
        .role("button")
        .label(title.clone())
        .w_full()
        .min_h(if phone { 44.0 } else { 40.0 })
        .px(LINE_SIDE)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .hover(c.row_hover)
        .on_press(|s: &mut State| s.crew_ui.known.open = true)
        .child(text(title).font(words(phone, 400.0)).color(c.secondary_foreground).wrap().grow(1.0).min_w(0.0))
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden());
    Some(card(t, "crew-known-card", vec![open]))
}

/// Draws the open list. `phone` is a phone's width.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<f32>, layer: &mut Vec<El>) {
    let ui = &s.crew_ui.known;
    if !ui.open || !ui.has_row() || !s.crew_approval_settings_open() {
        return;
    }
    let touch = phone.is_some();
    let rail = if s.layout.record.rail_expanded { s.layout.record.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
    let mut sheet = Sheet::new("crew-known-sheet", TITLE)
        .pane(phone.unwrap_or(WIDTH))
        .touch(touch)
        .page(if touch { 0.0 } else { rail }, ui::shell::TOP_ROW)
        .wire_body(|body| {
            body.key(BODY).on_scroll_offset_state(|s: &mut State, at: ScrollPos, tx: &mut Tx| {
                if !s.known_addresses_scrolled(at.max[1] - at.offset[1] < NEAR) {
                    tx.live_only();
                }
            })
        })
        .child(found(s, t, touch));
    if ui.total > 0 || !ui.search.text.is_empty() {
        sheet = sheet.over(search(s, t, touch));
    }
    sheet.open(true).on_close(|s: &mut State| s.crew_ui.known.close()).build(t, layer);
}

/// Over the list, so it stays while that is scrolled.
fn search(s: &State, t: &'static Tokens, touch: bool) -> El {
    let field = filter_tall(
        t,
        "crew-known-search",
        &s.crew_ui.known.search,
        "Search the addresses",
        "Search",
        touch,
        28.0,
        |e| {
            e.on_edit_menu(|s: &mut State| &mut s.crew_ui.known.search).on_input_change(|s: &mut State, tx: &mut Tx| {
                s.crew_ui.known.searched();
                tx.scroll_to_y(BODY, 0.0);
            })
        },
        |e| {
            e.on_press(|s: &mut State| {
                s.crew_ui.known.search = TextEdit::default();
                s.crew_ui.known.searched();
            })
        },
    );
    row().w_full().px(SIDE).py(12.0).border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border).child(field.grow(1.0))
}

/// The rows, or why there are none.
fn found(s: &State, t: &'static Tokens, touch: bool) -> El {
    let ui = &s.crew_ui.known;
    let locked = s.known_addresses_locked();
    let mut out = col().key("crew-known-found").w_full();
    let said = |key: &str, words: &str| inset(line(t, touch, key, words));
    if ui.failed {
        out = out.child(inset(retry(t, touch, "crew-known-failed", "Could not load this.", |s: &mut State| s.crew_ui.known.ask_again())));
        // What is listed is for another search.
        if !ui.is_for_search() {
            return out;
        }
    }
    let Some(list) = &ui.list else {
        return if ui.failed { out } else { out.child(said("crew-known-loading", "Loading\u{2026}")) };
    };
    let now = crate::ids::now_ms() as i64;
    let rows: Vec<El> = ui.rows().enumerate().map(|(n, known)| address_row(s, t, touch, known, locked, now, n == 0)).collect();
    if rows.is_empty() && !ui.has_more() {
        return out.child(if list.words.is_empty() {
            said("crew-known-empty", EMPTY)
        } else {
            said("crew-known-no-match", &format!("Nothing matches \u{201c}{}\u{201d}.", list.words))
        });
    }
    if !locked && list.words.is_empty() {
        out = out.child(quiet(t, touch, AFTER).wrap().px(SIDE).pt(12.0).pb(4.0));
    }
    out = out.child(col().key("crew-known-list").role("list").label(TITLE).w_full().children(rows));
    if ui.more_failed {
        let again = |s: &mut State| s.known_addresses_more_again();
        out = out.child(inset(retry(t, touch, "crew-known-more-failed", "Could not load more.", again)));
    } else if ui.has_more() {
        out = out.child(said("crew-known-more", "Loading more\u{2026}"));
    }
    out
}

/// A line of a card, in line with the sections of a sheet.
fn inset(line: El) -> El {
    row().w_full().px(SIDE - LINE_SIDE).child(line)
}

/// The line stands over every row but the first, as between the parts of a panel.
fn address_row(s: &State, t: &'static Tokens, touch: bool, known: &KnownAddress, locked: bool, now: i64, first: bool) -> El {
    let c = &t.colors;
    let address = &known.address;
    let key = row_key(address);
    let when = i64::try_from(known.last_at).ok().filter(|at| *at > 0).map(|at| super::local_time::ended(at, now));
    let groups: Vec<&str> = known.only_in.iter().filter_map(|id| s.group_named(id)).map(|group| group.name.as_str()).collect();
    let stays = known.stays.then(|| if locked { STAYS } else { REMOVE_TOO }.to_owned());
    let origin = Some(known.origin(when.as_deref())).filter(|line| !line.is_empty());
    let under = origin.into_iter().chain(kept_line(&groups)).chain(stays);
    // Whole, however long it is, and from left to right among any other text.
    let name = text(address.clone()).font(words(touch, 500.0)).color(c.foreground).wrap_anywhere().isolate(0..address.len(), Direction::Ltr);
    let about = col().grow(1.0).min_w(0.0).gap(2.0).child(name).children(under.map(|line| quiet(t, touch, line).wrap()));
    let remove = (!locked).then(|| {
        let press = address.clone();
        button(t, &format!("{key}-remove"), "Remove", ButtonVariant::Secondary, false, touch)
            .label(format!("Remove {address}"))
            .on_press(move |s: &mut State, tx: &mut Tx| s.remove_known_address(&press, tx.clock()))
    });
    row()
        .key(key)
        .role("listitem")
        .w_full()
        .min_h(56.0)
        .px(SIDE)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .border_sides([if first { 0.0 } else { 0.5 }, 0.0, 0.0, 0.0], c.border)
        .child(about)
        .children(remove)
}
