//! Crew Today: who needs the user, what the crew works on, what comes and what is done. One page
//! that scrolls as a whole: two columns where there is room, one on a phone, where what needs the
//! user comes first. The rows of the crew's chats are in `today_rows`.

use model::crew::{self, CrewPage};
use model::crew_intro;
use model::crew_requests::Heard;
use model::workspace::Tab;
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;

use super::apps::SettingsPage;
use super::page::Page;
use crate::State;

/// The phone's menu beside the headline.
pub(super) const MENU: &str = "crew-today-menu";
/// The design's columns, and the room between them.
const MAIN: f32 = 640.0;
const SIDE: f32 = 260.0;
const GAP: f32 = 48.0;
/// The narrowest pane that has both columns.
const SPLIT: f32 = 820.0;

/// The synthetic tab `chat_view::tab_body` needs to draw a chat outside the Code tabs.
#[must_use]
pub fn chat_tab(session_id: &str) -> Tab {
    Tab::AgentChat {
        id: format!("crew-{session_id}"),
        session_id: session_id.to_owned(),
        mount_key: None,
    }
}

/// Today, a chat, a member, a group, or Settings.
pub(super) fn main_pane(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Page {
    if s.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none()) {
        return super::hire::page(s, t, phone);
    }
    match &s.crew.crew_page {
        CrewPage::Chat { session_id } => chat_pane(s, t, session_id, phone),
        CrewPage::Settings => match s.crew_apps.page {
            SettingsPage::Approvals => super::approval_settings_view::pane(s, t, phone),
            SettingsPage::Apps => super::apps_view::pane(s, t, phone),
            SettingsPage::Initiative => super::initiative_page::pane(s, t, phone, layer),
            SettingsPage::Projects => super::projects::pane(s, t, phone),
            SettingsPage::Phone => super::phone_view::pane(s, t, phone, layer),
        },
        CrewPage::Member { id } => super::member_view::pane(s, t, id, phone, layer),
        CrewPage::Group { id } => super::group_page::pane(s, t, id, phone, layer),
        CrewPage::Schedule => super::schedule::page(s, t, phone, layer),
        CrewPage::Activity => super::activity::page(s, t, phone, layer),
        CrewPage::Today => today_pane(s, t, phone, layer),
    }
}

fn chat_pane(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Page {
    let tab = chat_tab(session_id);
    let place = if phone {
        ui::composer::view::Place::Phone
    } else {
        ui::composer::view::Place::Chat
    };
    Page::new("crew-chat")
        .strip()
        .bar(super::member_view::chat_header(s, t, session_id, phone))
        .children(crate::chat_view::tab_body(s, t, &tab, place))
}

/// The crew's chats that need the user and have no request to approve, plus every request that
/// waits and every job that stands still until the user answers: Today's headline, the rail and the phone header all show this count.
pub(super) fn things_waiting(s: &State) -> usize {
    let asked = |chat: &str| s.crew_requests().any(|r| r.session_id == chat);
    let ours = |chat: &str| s.crew.crew_chat(chat).is_some();
    crew::needs_you(&s.rail.live.activity, |chat| ours(chat) && !asked(chat)) + s.crew_requests().count() + s.jobs_waiting(None)
}

impl State {
    /// The link is back, and what it missed is on its way. The rows stay with their numbers;
    /// "nobody" waits for the lists of this link.
    pub(crate) fn crew_link_back(&mut self) {
        // A computer without the ledger is not asked for it again.
        if !self.crew_ui.approvals.unsupported {
            self.crew_ui.approvals.heard.link_back();
        }
        self.rail.live.heard.link_back();
        self.crew_ui.routines.link_back();
        self.crew_ui.hand_offs.link_back();
        self.crew_ui.works.heard.link_back();
        self.crew_ui.rooms.link_back();
        self.crew_faces.ask_for_lost_pictures_again();
    }
}

pub(super) fn link_live(s: &State) -> bool {
    s.session.status == client::link::Status::Live
}

/// Whether [`things_waiting`] is the whole truth: all lists it counts were read, over the link
/// that is live now.
fn heard(s: &State) -> Heard {
    let least = s.crew_ui.approvals.heard.min(s.rail.live.heard).min(s.crew_ui.works.heard);
    if link_live(s) { least } else { least.min(Heard::Old) }
}

/// [`things_waiting`], as far as it can be said. The rows it counts stay on screen when the link
/// drops, so their number stays with them. Only zero, "nobody", waits until it is known.
pub(super) fn counted_waiting(s: &State) -> Option<usize> {
    let (heard, count) = (heard(s), things_waiting(s));
    (heard.known() || heard != Heard::Nothing && count > 0).then_some(count)
}

pub(super) const COULD_NOT_CHECK: &str = "Could not check what needs you. Troupe keeps trying.";

/// What is said of what needs the user until that is known. None once it is.
pub(super) fn checking(s: &State) -> Option<&'static str> {
    match heard(s) {
        Heard::Answer | Heard::HasNone => None,
        Heard::Nothing | Heard::Old if super::computers::is_off(s) => Some("What needs you shows up here once the computer is back."),
        Heard::Nothing | Heard::Old => Some("Checking what needs you…"),
        Heard::Refused => Some(COULD_NOT_CHECK),
    }
}

/// [`checking`] where what needs the user goes.
pub(super) fn not_known(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let words = checking(s)?;
    Some(super::today_routines::quiet(t, words, phone).key("crew-today-not-known").role("status"))
}

/// The chats that need the user and the ones at work. One whose request is on the page already
/// is not listed twice.
pub(super) fn board(s: &State) -> crew::TodayBoard<'_> {
    let mut board = crew::today_board(&s.crew, &s.rail.live.activity);
    board.needs_you.retain(|row| !s.crew_requests().any(|r| r.session_id == row.session_id));
    board
}

fn today_pane(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Page {
    if phone && s.crew_ui.done.page {
        return super::done_alone_view::page(s, t);
    }
    let page = Page::new("crew-today");
    let page = if phone { page } else { page.bar(today_bar(s, t)) };
    // The people Master Crew suggests, opened from the empty Today, until they are hired.
    if let Some(meet) = super::first_run_view::in_crew(s, t, phone) {
        return page.child(meet);
    }
    let split = !phone && s.crew_ui.pane_width.get() >= SPLIT;
    let pad = if phone { 16.0 } else if split { 72.0 } else { 40.0 };
    let body = col()
        .key("crew-today-body")
        .w_full()
        .px(pad)
        .pt(if phone { 16.0 } else { 36.0 })
        .pb(24.0)
        .gap(if phone { 24.0 } else { 28.0 });
    let scroller = |body: El| {
        let out = super::card_places::scrolls(col(), super::approval_card::TODAY).key("crew-today-scroll").w_full().grow(1.0).min_h(0.0);
        out.scroll(rune::ScrollSpec { stick_bottom: false }).child(body).thin_bar(t)
    };
    // Nothing is known yet: an empty crew is not said of ten people who are on their way.
    if !s.crew.loaded && s.crew.unavailable.is_none() {
        return page.child(scroller(body.child(headline(s, t, phone, layer))));
    }
    let needs = super::approval_card::today_group(s, t, phone);
    if s.crew.members.is_empty() && needs.is_none() {
        return page.child(scroller(super::zero::view(s, t, phone, pad)));
    }
    let banner = super::member_view::banner_card(s, t, phone).filter(|_| !phone);
    let messenger = super::phone_view::today_line(s, t, phone);
    let body = body
        .children(banner.into_iter().chain(messenger).map(|card| row().w_full().max_w(MAIN).child(card)))
        .child(headline(s, t, phone, layer))
        .children(s.crew.unavailable.as_ref().map(|reason| super::member_view::unavailable(s, t, reason, phone)));
    // What needs the user pushes the rest down, so the rest comes with it and not before. After a
    // refusal it does not wait: that can take long.
    let heard = heard(s);
    if heard == Heard::Nothing {
        let needs = needs.or_else(|| not_known(s, t, phone));
        if phone {
            return page.own_banner().child(scroller(body.children(needs)));
        }
        let main = col().key("crew-today-main").gap(28.0).child(super::intro::today_ask(s, t, layer)).children(needs);
        let side = split.then(|| super::today_routines::columns(s, t, phone));
        return page.own_banner().child(scroller(body.child(in_columns(main, side))));
    }
    let quiet = needs.is_none();
    // After a lost link the rows of before it stand here, and a line over them would push them down.
    let needs = needs.into_iter().chain((heard != Heard::Old).then(|| not_known(s, t, phone)).flatten());
    let ideas = super::today_ideas::section(s, t, phone);
    let offers = super::today_offers::section(s, t, phone);
    let suggested = super::suggested::section(s, t, phone);
    let skills = super::skill_offer::section(s, t, phone);
    // The offers and what teammates suggest read as the last of the ideas, as the design has them.
    let any = ideas.is_some() || offers.is_some() || suggested.is_some() || skills.is_some();
    let ideas = any.then(|| {
        let ideas = ideas.unwrap_or_else(|| super::today_ideas::head(t, 0, phone));
        let out = col().key("crew-today-ideas").w_full().gap(8.0).child(ideas);
        out.children(offers).children(suggested).children(skills)
    });
    let working = super::today_rows::working(s, t, phone);
    let hello = super::intro::hello_list(s, t, phone);
    let quiet = quiet && ideas.is_none() && working.is_none();
    // Whether a day is quiet, or the first, is known only then. A crew that is paused is not asked to
    // start something new.
    let paused = s.crew.paused_at(crate::ids::now_ms() as u64);
    let try_these = (heard.known() && !paused).then(|| super::intro::or_try(s, t, phone, quiet)).flatten();
    let side = super::today_routines::columns(s, t, phone);
    if phone {
        // A person on a phone writes to someone on that one's page, so there is no box here.
        let body = body.children(needs).children(working).children(hello).child(side.w_full());
        let looking = super::today_ideas::looking_around(s, t, true);
        return page.own_banner().child(scroller(body.children(ideas).children(try_these).children(looking)));
    }
    let main = col()
        .key("crew-today-main")
        .gap(28.0)
        .child(super::intro::today_ask(s, t, layer))
        .children(needs)
        .children(ideas)
        .children(working)
        .children(hello)
        .children(try_these);
    let columns = if split {
        in_columns(main, Some(side))
    } else {
        in_columns(main, None).child(side.w_full())
    };
    page.own_banner().child(scroller(body.child(columns)))
}

/// The page's own column, with `side` beside it or room for more under it.
fn in_columns(main: El, side: Option<El>) -> El {
    match side {
        Some(side) => {
            let main = main.grow(1.0).flex_basis(0.0).min_w(0.0).max_w(MAIN);
            row().w_full().gap(GAP).items_start().child(main).child(side.w(SIDE).shrink_by(0.0))
        }
        None => col().w_full().max_w(MAIN).gap(28.0).child(main.w_full()),
    }
}

/// Who needs the user, or a greeting, over the day and what it holds.
fn headline(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let now = crate::ids::now_ms();
    let heard = heard(s);
    let things = counted_waiting(s);
    let first = heard >= Heard::Old && super::intro::first_day(s);
    let hour = super::local_time::minute(now as i64).hour;
    let counts = crew_intro::Counts {
        working: super::works_today::working(s).len(),
        done: super::today_routines::done_count(s).unwrap_or(0),
        ideas: super::today_ideas::waiting(s),
    };
    let mut day = vec![super::local_time::long_day(now as i64)];
    // One line in one step: a count that came first would be pushed along by the next.
    if s.crew.loaded && heard != Heard::Nothing {
        // It breaks between two of them and not inside one.
        day.extend(counts.words(things, first).into_iter().map(|words| words.replace(' ', "\u{a0}")));
    }
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(crew_intro::headline(things.unwrap_or(0), first, hour))
                .key("crew-today-headline")
                .font(sans(22.0, 500.0, 28.0))
                .color(t.colors.foreground)
                .wrap()
                .role("heading"),
        )
        .child(
            // The mark stays at the end of a line and never begins the next one.
            text(day.join("\u{a0}· "))
                .key("crew-today-date")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap()
                // The rows of the ideas and the offers are placed from here (`idea_places`).
                .on_layout_tx(|s: &mut State, [_, y, _, _], tx| {
                    s.crew_ui.initiative.places.page_at(y, tx.clock());
                    s.crew_ui.offers.places.page_at(y, tx.clock());
                    tx.live_only();
                }),
        );
    row().w_full().gap(8.0).items_start().child(words).children(phone.then(|| more(s, t, layer)).flatten())
}

/// Somebody works here, nobody is paused yet, and this device may change that.
pub(super) fn can_pause(s: &State) -> bool {
    let paused = s.crew.paused_at(crate::ids::now_ms() as u64);
    s.crew.loaded && !s.crew.members.is_empty() && !s.crew.read_only && !paused
}

/// The phone's ⋯: what a desktop window has in its bar.
fn more(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> Option<El> {
    if !can_pause(s) {
        return None;
    }
    let button = ui::Button::icon_only(&i::MORE_HORIZONTAL, "More for your crew", ui::ButtonSize::IconLg)
        .variant(ui::ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key("crew-today-more")
        .on_press(|s: &mut State| s.overlays.open(MENU));
    Menu::new(MENU)
        .name("Your crew")
        .open(s.overlays.is_open(MENU))
        .touch(true)
        .placement(Placement::BottomEnd)
        .on_close(|s: &mut State| s.close(MENU))
        .item(MenuItem::new("Pause crew").icon(&i::PAUSE).on_select(|s: &mut State| {
            s.close(MENU);
            s.crew_ui.pause_all = true;
        }))
        .overlay(t, layer, "crew-today-more");
    // The glyph, not its 44 px box, ends where the page does.
    Some(row().shrink_by(0.0).mt(-8.0).mr(-14.0).child(button))
}

pub(super) fn top_bar(t: &'static Tokens, title: &str) -> El {
    row()
        .key("crew-top")
        .w_full()
        .h(ui::shell::TOP_ROW)
        .px(16.0)
        .items_center()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            text(title.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        )
        .child(el_drag())
}

fn el_drag() -> El {
    rune::el().grow(1.0).h_full().window_drag()
}

/// Initials circle for a chat that is no teammate's home chat.
pub fn initials(t: &Tokens, name: &str, side: f32) -> El {
    ui::settings::letter_tile(t, name, side).radius(side / 2.0)
}

fn today_bar(s: &State, t: &'static Tokens) -> El {
    row()
        .w_full()
        .h(ui::shell::TOP_ROW)
        .px(16.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            text("Today")
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground),
        )
        .child(el_drag())
        .children(can_pause(s).then(|| {
            ui::Button::new("Pause crew")
                .variant(ui::ButtonVariant::Ghost)
                .size(ui::ButtonSize::Xs)
                .icon(&i::PAUSE)
                .rest_ink(t.colors.muted_foreground)
                .disabled(s.crew_ui.mutation_pending)
                .build(t)
                .key("crew-pause-all-open")
                .on_press(|s: &mut State| s.crew_ui.pause_all = true)
        }))
}
