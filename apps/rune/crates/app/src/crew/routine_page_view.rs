//! What the routine dialog asks for a page: its address and what to tell of it. What Troupe found when it
//! looked is a row of its own under every field of the form, so nothing a person is typing in moves.

use model::crew_routine_page::{choices, sign, unbroken};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewPagePrice, CrewPageTried};
use ui::base::panel_styles::{panel_field_disabled, panel_field_h};
use ui::overlay::FieldMenu;
use ui::type_::sans;
use ui::{Button, ButtonVariant, Segmented, Spinner};

use super::edit;
use crate::State;
use crate::crew::form_rows::{FADE, error, line, note, part, pressed, ringed, small_button, under};
use crate::crew::page::is_small_phone;
use crate::crew::routine_app::watch::LOOKING;
use crate::crew::routine_draft::page::Look;
use crate::crew::routine_draft::{Draft, Field, PagePart};

/// How many of the lines Troupe reads there are shown.
const LINES: usize = 3;

pub(super) fn rows(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> Vec<El> {
    if draft.page.unread() {
        return Vec::new();
    }
    let mut out = vec![address_row(t, draft, locked, touch), tell_row(t, draft, locked, touch)];
    if draft.page.price {
        out.push(limit_row(t, draft, locked, touch));
    }
    out.extend(fault(t, draft, PagePart::Tell, touch));
    out
}

/// The same while When is folded: the whole address, because a person who says yes says it to that.
pub(super) fn folded(t: &'static Tokens, draft: &Draft, touch: bool) -> Option<El> {
    let url = draft.page.url.text.trim();
    (!url.is_empty()).then(|| under(note(t, url, touch).key("crew-routine-address-when").wrap_anywhere()))
}

fn fault(t: &'static Tokens, draft: &Draft, at: PagePart, touch: bool) -> Option<El> {
    let why = match &draft.error {
        Some((Field::Page(part), why)) if *part == at => why.clone(),
        _ => draft.page.asks_again().filter(|_| at == PagePart::Tell)?,
    };
    Some(under(error(t, &why, touch)).key(format!("crew-routine-page-fault-{at:?}").to_lowercase()))
}

fn address_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let page = &draft.page;
    let title = text("Address").font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.foreground);
    let field = panel_field_h(t, &page.url, "toko.example/kopi", touch, if touch { 44.0 } else { 32.0 }).label("Address of the page");
    let field = if locked {
        panel_field_disabled(t, field)
    } else {
        ringed(t, field)
            .on_edit_menu(|s: &mut State| edit(s, |draft| &mut draft.page.url))
            .on_input_change(|s: &mut State, _| {
                if let Some(draft) = &mut s.crew_ui.routines.dialog {
                    draft.page.url_changed();
                    draft.error = None;
                }
            })
            .on_input_key(|s: &mut State, key, _| {
                let look = key.key == rune::Key::Enter;
                if look {
                    s.look_at_page(None);
                }
                look
            })
    };
    // What is there has its own place, once somebody looked.
    let why = page.tried().is_none().then(|| fault(t, draft, PagePart::Address, touch)).flatten();
    col()
        .key("crew-routine-address-row")
        .w_full()
        .child(col().w_full().px(14.0).pt(4.0).pb(if touch { 16.0 } else { 10.0 }).gap(6.0).child(title).child(field.key("crew-routine-address").w_full()))
        .children(why)
}

fn tell_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    const TITLE: &str = "Tell me when";
    let names = if touch && is_small_phone() { ["It changes", "Price is under"] } else { ["It changes", "The price is under"] };
    let mut switch = Segmented::new(TITLE, &names, usize::from(draft.page.price)).page(&[]);
    if touch {
        switch = switch.touch(sans(15.0, 500.0, 20.0));
    }
    let switch = switch.build(t, "crew-routine-tell", false, move |s: &mut State, n| {
        if let Some(draft) = s.crew_ui.routines.dialog.as_mut().filter(|_| !locked) {
            draft.page.set_price(n == 1);
            draft.error = None;
        }
    });
    let switch = if locked { switch.opacity(0.6) } else { switch };
    if touch {
        let title = text(TITLE).font(sans(15.0, 400.0, 16.0)).color(t.colors.foreground);
        return col().key("crew-routine-tell-row").w_full().px(14.0).pb(if draft.page.price { 10.0 } else { 16.0 }).gap(6.0).child(title).child(row().child(switch));
    }
    part(t, TITLE, touch).key("crew-routine-tell-row").child(switch)
}

/// "Under", the sign of the page's money once it is known, and the amount.
fn limit_row(t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let page = &draft.page;
    let quiet = |words: String| {
        text(words).font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.muted_foreground).single_line().shrink_by(0.0)
    };
    let field = panel_field_h(t, &page.under, "900.000", touch, if touch { 44.0 } else { 28.0 }).label("The price to wait for");
    let field = if locked {
        panel_field_disabled(t, field)
    } else {
        ringed(t, field).on_edit_menu(|s: &mut State| edit(s, |draft| &mut draft.page.under)).on_input_change(|s: &mut State, _| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.page.limit_changed();
                draft.error = None;
            }
        })
    };
    let before = match page.limit_written_out() {
        Some(whole) => Some(quiet(whole).key("crew-routine-limit-read")),
        None => page.currency().map(|currency| quiet(sign(currency).to_owned()).key("crew-routine-limit-sign")),
    };
    let field = field.key("crew-routine-under").w(if touch { 128.0 } else { 120.0 }).shrink_by(0.0);
    if touch && is_small_phone() {
        // No room beside the field, but its height has two lines.
        let title = text("Under").font(sans(15.0, 500.0, 20.0)).color(t.colors.foreground).single_line();
        let words = col().grow(1.0).shrink().min_w(0.0).child(title).children(before);
        return row().key("crew-routine-limit-row").w_full().min_h(52.0).px(14.0).py(8.0).gap(8.0).items_center().child(words).child(field);
    }
    line(t, "Under", touch).key("crew-routine-limit-row").children(before).child(field)
}

/// The row about what is there, under the fields. A saved routine has none while When is folded and nobody
/// looked, and neither has a trigger that only the host can read.
pub(super) fn found_row(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> Option<El> {
    let page = &draft.page;
    let asks = draft.when_open || draft.proposed || !matches!(page.look, Look::Not);
    (draft.is_page() && !page.unread() && asks).then(|| found(s, t, draft, locked, touch))
}

/// What is there: before the first look what a press does, then how far it is, then what was found. Its
/// head has the same height from the press to the answer, so the end of the form does not move either.
fn found(s: &State, t: &'static Tokens, draft: &Draft, locked: bool, touch: bool) -> El {
    let c = &t.colors;
    let page = &draft.page;
    let live = s.session.status == client::link::Status::Live;
    let asking = page.asking();
    let button = match page.look {
        Look::Not => "See what's there",
        Look::Asking(_) => "Looking…",
        Look::Found { .. } | Look::Failed(_) => "Look again",
    };
    let off = locked || !live;
    let press = small_button(t, Button::new(button).variant(ButtonVariant::Secondary).disabled(off).settling(asking), touch);
    let press = pressed(press.key("crew-routine-look").shrink_by(0.0), off, |s| s.look_at_page(None));
    let font = |weight: f32| sans(if touch { 15.0 } else { 12.0 }, weight, if touch { 20.0 } else { 16.0 });
    let say = |words: &str| text(words.to_owned()).font(font(400.0)).color(c.muted_foreground).wrap();
    let strong = |words: String| text(words).font(font(500.0)).color(c.foreground).wrap();
    let (words, more) = match &page.look {
        _ if asking => (say(LOOKING), None),
        Look::Failed(why) => (text(why.clone()).font(font(400.0)).color(c.destructive).wrap(), None),
        Look::Found { tried, .. } => there(t, draft, tried, locked, touch),
        _ => match page.price_now().filter(|_| page.price) {
            Some(price) => (strong(format!("{price} at the last look")), None),
            None if !live => (say("Not connected. You can look once the connection is back."), None),
            None => (say("Troupe looks once, so you see what is there first."), None),
        },
    };
    let words = words.key("crew-routine-found").role("status").grow(1.0).shrink().min_w(0.0);
    let spinner = asking.then(|| Spinner::new().size(14.0).decorative().build(c.muted_foreground, false));
    // A phone has the button under all of it, so that it does not stand between a question and its answers.
    let (head, foot) = if touch {
        let head = row().w_full().min_h(56.0).px(12.0).py(8.0).gap(10.0).items_center().children(spinner).child(words);
        (head, Some(row().w_full().px(12.0).pb(10.0).child(press)))
    } else {
        let head = row().w_full().min_h(52.0).px(12.0).py(8.0).gap(12.0).items_center();
        (head.child(words).children(spinner).child(press), None)
    };
    let led = page.led.then(|| {
        let words = format!("That address leads to {}, so Troupe watches that page.", page.url.text);
        let words = note(t, &words, touch).wrap_anywhere().key("crew-routine-led").role("status");
        row().w_full().px(12.0).pb(10.0).child(words.w_full())
    });
    let card = col().key("crew-routine-there").w_full().radius(8.0).border(1.0, c.border).child(head).children(more).children(led).children(foot);
    let why = page.tried().and_then(|_| fault(t, draft, PagePart::Address, touch));
    col().key("crew-routine-found-row").w_full().child(row().w_full().px(14.0).py(12.0).child(card)).children(why)
}

/// The words of a look that worked, and what stands under them.
fn there(t: &'static Tokens, draft: &Draft, tried: &CrewPageTried, locked: bool, touch: bool) -> (El, Option<El>) {
    let c = &t.colors;
    let page = &draft.page;
    let font = |weight: f32| sans(if touch { 15.0 } else { 12.0 }, weight, if touch { 20.0 } else { 16.0 });
    let strong = |words: String| text(words).font(font(500.0)).color(c.foreground).wrap();
    if page.price {
        let lower = |only: &CrewPagePrice| {
            let other = tried.prices.iter().find(|price| *price != only)?;
            let words = format!("{} stands beside it. Troupe watches the lowest price.", unbroken(other));
            let words = text(words).key("crew-routine-lower").font(font(400.0)).color(c.muted_foreground).wrap();
            Some(col().w_full().px(12.0).pb(10.0).child(words))
        };
        return match choices(&tried.prices).as_slice() {
            [] => (strong("There is no price on the page.".to_owned()), None),
            [only] => (strong(format!("Now {}", unbroken(only))), lower(only)),
            several => (strong("Which price?".to_owned()), Some(prices(t, draft, several, locked, touch))),
        };
    }
    if !tried.changes {
        return (strong("Only the price can be watched on this page.".to_owned()), None);
    }
    let lines = tried.preview.iter().filter(|line| !line.trim().is_empty()).take(LINES).enumerate().map(|(n, words)| {
        text(words.clone())
            .key(format!("crew-routine-line-{n}"))
            .font(font(400.0))
            .color(c.muted_foreground)
            .single_line()
            .truncate_fade_width(FADE)
            .w_full()
    });
    let lines: Vec<El> = lines.collect();
    let lines = (!lines.is_empty()).then(|| col().key("crew-routine-lines").w_full().px(12.0).pb(10.0).gap(4.0).children(lines));
    (strong("The page begins with:".to_owned()), lines)
}

/// Several prices, each with the words beside it on the page, to pick one.
fn prices(t: &'static Tokens, draft: &Draft, prices: &[&CrewPagePrice], locked: bool, touch: bool) -> El {
    let c = &t.colors;
    let font = |weight: f32| sans(if touch { 15.0 } else { 12.0 }, weight, if touch { 20.0 } else { 16.0 });
    let picked = draft.page.picked_price();
    let rows = prices.iter().enumerate().map(|(n, price)| {
        let on = picked.is_some_and(|picked| picked == *price);
        let read = price.read_as.as_ref().map(|read| format!("read as {read}"));
        let beside: Vec<String> = read.into_iter().chain(price.beside.clone()).collect();
        let beside = beside.join(" · ");
        let (glyph, ink) = if on { (&i::CIRCLE_DOT, c.foreground) } else { (&i::CIRCLE, c.muted_foreground) };
        let words = text(beside.clone()).font(font(400.0)).color(c.muted_foreground);
        let amount = text(price.shown.clone()).font(font(500.0)).color(c.foreground).single_line();
        // On a phone the words have the whole width, under the amount. Beside it they begin under one another.
        // They are never cut, because the end can say what the amount is: "(from)".
        let named = if touch {
            let words = (!beside.is_empty()).then(|| words.wrap());
            col().grow(1.0).shrink().min_w(0.0).child(amount).children(words)
        } else {
            let words = words.wrap().grow(1.0).shrink().min_w(0.0);
            row().grow(1.0).shrink().min_w(0.0).gap(10.0).items_center().child(amount.min_w(84.0).shrink_by(0.0)).child(words)
        };
        let row = row()
            .key(format!("crew-routine-price-{n}"))
            .role("radio")
            .checked(on)
            .label(format!("{} {beside}", price.shown).trim_end().to_owned())
            .w_full()
            .min_h(if touch { 44.0 } else { 32.0 })
            .px(12.0)
            .py(4.0)
            .gap(10.0)
            .items_center()
            .radius(6.0)
            .child(icon(glyph, 14.0).color(ink).shrink_by(0.0).a11y_hidden())
            .child(named);
        if locked {
            return row.disabled(true).opacity(0.6);
        }
        let price = (*price).clone();
        row.focusable(true).focus_ring(2.0, -2.0, c.focus_ring).hover(c.row_hover).on_press(move |s: &mut State| {
            if let Some(draft) = &mut s.crew_ui.routines.dialog {
                draft.page.pick(&price);
                draft.error = None;
            }
        })
    });
    let rows: Vec<El> = rows.collect();
    col().key("crew-routine-prices").role("radiogroup").label("Which price?").w_full().pb(4.0).children(rows)
}
