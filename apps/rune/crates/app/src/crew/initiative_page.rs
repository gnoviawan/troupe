//! Crew Settings → Initiative (mockup 75): everyone on the crew with how much they do alone.
//! What a member looks at, when and how much is on their own page.

use model::crew::CrewMemberView;
use model::crew_initiative::{Level, MemberInitiative, Status};
use model::crew_initiative_settings::Field;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::settings::card;
use ui::type_::sans;

use super::about::initiative::{levels, not_ready};
use super::approval_settings_view::section;
use super::form_rows::{FADE, choices, error, note, picker, under, value};
use super::initiative_settings::Spot;
use super::local_time;
use super::page::Page;
use crate::State;

/// Overlay key of the level menu, for the member in `leveling`.
const LEVEL: &str = "crew-initiative-level";
const WHAT: &str = "How much your crew does before you ask.";
const WEEK: i64 = 7 * 24 * 3_600_000;

pub(super) fn pane(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Page {
    let mut page = col().w_full().max_w(900.0);
    if phone {
        page = page.child(note(t, WHAT, true).mt(16.0));
    } else {
        let title = text("Initiative").font(sans(22.0, 500.0, 28.0).tracking(-0.2)).color(t.colors.foreground);
        page = page.child(col().gap(4.0).pb(16.0).child(title.role("heading")).child(note(t, WHAT, false)));
    }
    let list = &s.crew_ui.initiative.list;
    let mut rows = Vec::new();
    for m in &s.crew.members {
        if let Some(x) = s.member_initiative(&m.id) {
            rows.push(member_row(s, t, m, &x, phone, layer));
        }
    }
    let body = match &list.status {
        Status::Ready if s.crew.loaded && rows.is_empty() => {
            let words = row().w_full().px(14.0).py(12.0).child(note(t, "Nobody works here yet. Hire someone first.", phone));
            card(t, "crew-initiative-nobody", vec![words])
        }
        Status::Ready if s.crew.loaded => card(t, "crew-initiative-members", rows),
        status => not_ready(s, t, status, phone),
    };
    page = page.child(section(t, phone, "Your crew", None, "Everyone starts Quiet. You choose who looks around.", body));
    let scroller = col()
        .key("crew-initiative-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(if phone { 16.0 } else { 56.0 })
        .pt(if phone { 0.0 } else { 24.0 })
        .pb(40.0)
        .child(page)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .thin_bar(t);
    let page = Page::new("crew-initiative-page").child(scroller);
    if phone { page } else { page.bar(super::settings_rail::top_bar(t)) }
}

fn member_row(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    x: &MemberInitiative,
    phone: bool,
    layer: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.initiative;
    let now = crate::ids::now_ms() as i64;
    // Why nobody looks comes before where they would.
    let held = x.held(now).filter(|_| x.level != Level::Quiet);
    let hint = held.map_or_else(
        || x.hint(ui.list.ideas_since(&m.id, now - WEEK)),
        |held| x.held_words(held, ui.list.waiting(&m.id), |at| local_time::soon(at, now)),
    );
    let size = if phone { 15.0 } else { 12.0 };
    let name = text(m.name.clone()).font(sans(size, 500.0, 16.0)).color(c.foreground).single_line().truncate_fade_width(FADE);
    let anchor = format!("crew-initiative-of-{}", m.id);
    let open = s.overlays.is_open(LEVEL) && ui.settings.leveling.as_ref() == Some(&m.id);
    let title = format!("How much {} does alone", m.name);
    if open {
        let offered = levels(x.level);
        let names: Vec<&str> = offered.iter().map(|level| level.label()).collect();
        let at = offered.iter().position(|level| *level == x.level);
        let id = m.id.clone();
        choices(s, t, LEVEL, &anchor, &title, &names, at, layer, move |s, n| s.choose_level_in_settings(&id, offered[n]));
    }
    let id = m.id.clone();
    let level = picker(t, &anchor, &title, x.level.label(), open, s.ideas_locked(), phone, move |s| {
        s.crew_ui.initiative.settings.leveling = Some(id.clone());
        s.overlays.open(LEVEL);
    });
    let face = super::member_view::avatar(s, m, 24.0, ui::crew_face::Motion::Still);
    let line = row().w_full().min_h(if phone { 60.0 } else { 48.0 }).px(14.0).py(8.0).gap(12.0).items_center().child(face);
    let line = if phone {
        // Beside the name a hint has no room left on a phone.
        line.child(col().grow(1.0).min_w(0.0).child(name).child(note(t, &hint, true)))
    } else {
        line.child(name.grow(1.0).min_w(0.0)).child(value(t, &hint, false))
    };
    let why = ui.settings.error(&m.id, &Spot::Field(Field::Level));
    col()
        .key(format!("crew-initiative-row-{}", m.id))
        .w_full()
        // As wide for every level, so the boxes of the list stand under each other.
        .child(line.child(level.shrink_by(0.0).min_w(if phone { 104.0 } else { 96.0 }).justify_between()))
        .children(why.map(|why| under(error(t, why, phone).key("crew-initiative-level-error"))))
}
