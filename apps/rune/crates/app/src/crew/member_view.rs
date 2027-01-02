//! Member header and home chat, shared by desktop and phone.
use super::page::Page;
use crate::State;
use model::crew::MemberChat;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonVariant};

/// The overlay key of the ⋯ of a teammate's chat, on a phone.
pub(super) const MENU: &str = "crew-member-menu";

pub fn banner(s: &State, t: &Tokens, phone: bool) -> El {
    let Some(card) = banner_card(s, t, phone) else { return col() };
    row().w_full().px(if phone { 16.0 } else { 24.0 }).pt(16.0).child(card)
}

/// Why nothing changes here, when the computer gives no reason of its own.
pub(super) const READ_ONLY: &str = "You can look at this crew here, but not change it.";

/// The banner without the room around it, for a page that draws it in its own column.
pub(super) fn banner_card(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let now = crate::ids::now_ms() as u64;
    if let Some(off) = super::computers::off_card(s, t, phone) {
        return Some(off);
    }
    if s.crew.read_only {
        let message = s
            .crew
            .read_only_reason
            .as_deref()
            .unwrap_or(READ_ONLY);
        return Some(
            text(message.to_owned())
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.warning)
                .wrap()
                .key("crew-record-banner"),
        );
    }
    if !s.crew.paused_at(now) {
        return None;
    }
    Some(
        row()
            .key("crew-record-banner")
            .role("status")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(12.0)
            .items_center()
            .radius(12.0)
            .fill(t.colors.card)
            .border(1.0, t.colors.border)
            .child(icon(&i::PAUSE, 16.0).color(t.colors.muted_foreground))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(paused_words(s, now))
                            .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                            .color(t.colors.foreground)
                            .wrap(),
                    )
                    .child(
                        text("You can still chat with anyone.")
                            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
                            .color(t.colors.muted_foreground)
                            .wrap(),
                    ),
            )
            .child(
                Button::new("Resume now")
                    .disabled(s.crew_ui.mutation_pending)
                    .build(t)
                    .min_h(if phone { 44.0 } else { 36.0 })
                    .key("crew-resume-now")
                    .on_press(|s: &mut State| s.set_crew_paused(false)),
            ),
    )
}

/// "Your crew is paused until 08:00".
pub(super) fn paused_words(s: &State, now: u64) -> String {
    s.crew
        .paused_until
        .filter(|until| *until < super::pause::OPEN_END)
        .and_then(|until| until_label(until, now))
        .map_or_else(
            || "Your crew is paused".to_owned(),
            |until| format!("Your crew is paused until {until}"),
        )
}

/// "08:00", or "Monday 08:00" when the deadline is not today. None for a time the
/// platform cannot read.
fn until_label(until: u64, now: u64) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use chrono::TimeZone;
        let zone = crate::ids::local_zone();
        let at = zone
            .timestamp_millis_opt(i64::try_from(until).ok()?)
            .single()?;
        let today = zone
            .timestamp_millis_opt(i64::try_from(now).ok()?)
            .single()?;
        Some(if at.date_naive() == today.date_naive() {
            at.format("%H:%M").to_string()
        } else {
            at.format("%A %H:%M").to_string()
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        const DAYS: [&str; 7] = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        let at = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(until as f64));
        let today = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(now as f64));
        if at.get_time().is_nan() {
            return None;
        }
        let time = format!("{:02}:{:02}", at.get_hours(), at.get_minutes());
        let day = |d: &js_sys::Date| (d.get_full_year(), d.get_month(), d.get_date());
        Some(if day(&at) == day(&today) {
            time
        } else {
            format!("{} {time}", DAYS.get(at.get_day() as usize)?)
        })
    }
}

/// "Customer chat · new": a teammate's job, and what is not usual about them now.
fn job_words(s: &State, m: &model::crew::CrewMemberView) -> String {
    let state = if m.paused {
        "Paused"
    } else if super::rail_marks::just_hired(s, m) {
        "new"
    } else {
        ""
    };
    let words: Vec<&str> = [m.job.as_str(), state].into_iter().filter(|w| !w.is_empty()).collect();
    words.join(" · ")
}

/// One line of a chat's bar: its name, or what stands beside it.
pub(super) fn bar_line(words: String, weight: f32, ink: rune::Color, phone: bool) -> El {
    text(words)
        .font(sans(if phone { 15.0 } else { 12.0 }, weight, if phone { 18.0 } else { 16.0 }))
        .color(ink)
        .single_line()
        .truncate()
        .min_w(0.0)
}

/// Where a phone's arrow back begins, a button of 44 px. Its glyph starts with the page's words.
pub(super) const BACK_AT: f32 = 2.0;

/// The bar over a talk, with a teammate or in a group.
pub(super) fn bar(t: &Tokens, key: &'static str, phone: bool) -> El {
    let bar = row()
        .key(key)
        .w_full()
        .pl(if phone { BACK_AT } else { 16.0 })
        .pr(if phone { 8.0 } else { 16.0 })
        .gap(if phone { 4.0 } else { 8.0 })
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border);
    if phone { bar.min_h(ui::mobile::HEADER) } else { bar.h(ui::shell::TOP_ROW) }
}

/// Avatar plus "Name  Title" on the left; Simple | Detailed and About on the right. There is no
/// way back here: the desktop rail is always beside the chat.
fn header(s: &State, t: &'static Tokens, m: &model::crew::CrewMemberView) -> El {
    let c = &t.colors;
    let modes = ui::Segmented::new(
        "Transcript detail",
        &["Simple", "Detailed"],
        usize::from(s.crew.detailed),
    )
    .page(&[])
    .build(t, "crew-mode", false, |s: &mut State, i| s.show_every_step(i == 1));
    let about_id = m.id.clone();
    bar(t, "crew-member-head", false)
        .child(avatar_on_page(s, m, 20.0, ui::crew_face::Motion::Ambient))
        .child(bar_line(m.name.clone(), 500.0, c.foreground, false))
        .child(bar_line(job_words(s, m), 400.0, c.muted_foreground, false).key("crew-member-job"))
        .child(el().grow(1.0).h_full().window_drag())
        .child(modes.shrink_by(0.0))
        .child(
            about_button(s, t, &i::INFO, format!("About {}", m.name), false)
                .min_h(28.0)
                .key("crew-member-about")
                .on_press(move |s: &mut State| s.open_crew_about(&about_id)),
        )
}

/// A phone's: the way back, the teammate, who opens their About, and a menu with what a desktop
/// window has in its bar.
fn phone_header(s: &State, t: &'static Tokens, m: &model::crew::CrewMemberView, layer: &mut Vec<El>) -> El {
    const MORE: &str = "crew-member-more";
    let c = &t.colors;
    let who = row()
        .key("crew-member-about")
        .role("button")
        .label(format!("About {}", m.name))
        .grow(1.0)
        .min_w(0.0)
        .min_h(44.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .press(c.row_hover)
        .child(avatar_on_page(s, m, 28.0, ui::crew_face::Motion::Ambient))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(bar_line(m.name.clone(), 500.0, c.foreground, true))
                .child(bar_line(job_words(s, m), 400.0, c.muted_foreground, true).key("crew-member-job")),
        );
    let about = m.id.clone();
    let who = who.on_press(move |s: &mut State| s.open_crew_about(&about));
    if s.overlays.is_open(MENU) {
        let about = m.id.clone();
        Menu::new(MENU)
            .name(m.name.clone())
            .open(true)
            .touch(true)
            .placement(Placement::BottomEnd)
            .on_close(|s: &mut State| s.close(MENU))
            .item(MenuItem::new(format!("About {}", m.name)).icon(&i::INFO).on_select(move |s: &mut State| {
                s.close(MENU);
                s.open_crew_about(&about);
            }))
            .item(MenuItem::new("Show every step").icon(&i::LIST).switch(s.crew.detailed).on_select(|s: &mut State| {
                s.close(MENU);
                s.show_every_step(!s.crew.detailed);
            }))
            .overlay(t, layer, MORE);
    }
    bar(t, "crew-member-head", true)
        .child(back_button(s, t, "crew-member-back"))
        .child(who)
        .child(
            ui::mobile::icon_button(t, &i::MORE_HORIZONTAL, "More")
                .key(MORE)
                .shrink_by(0.0)
                .expanded(s.overlays.is_open(MENU))
                .on_press(|s: &mut State| s.overlays.open(MENU)),
        )
}

/// A phone's arrow on every page that is no tab. Its label says where it goes.
pub(super) fn back_button(s: &State, t: &'static Tokens, key: &'static str) -> El {
    ui::mobile::icon_button(t, &i::CHEVRON_LEFT, s.leave_crew_page_words())
        .key(key)
        .shrink_by(0.0)
        .on_press(|s: &mut State| s.leave_crew_page())
}

/// The bar of a chat that is no teammate's own: who works in it, and the routine that began it.
pub(super) fn chat_header(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> El {
    let c = &t.colors;
    let side = if phone { 28.0 } else { 20.0 };
    let run = s.crew_ui.routines.run_in(chat);
    let routine = run.and_then(|run| {
        let list = &s.crew_ui.routines.list;
        let name = Some(run.routine_name.clone()).filter(|name| !name.trim().is_empty());
        name.or_else(|| list.get(&run.routine_id).map(|routine| routine.name.clone()))
    });
    let who = run.and_then(|run| s.crew.members.iter().find(|m| Some(m.id.as_str()) == run.whose.member()));
    let title = || crate::chat_view::tab_title(s, &super::today::chat_tab(chat)).unwrap_or_else(|| "Chat".to_owned());
    let name = who.map_or_else(title, |m| m.name.clone());
    let who = who.or_else(|| s.crew.seat(chat).filter(|seat| !seat.is_personal())?.member);
    let face = match who {
        Some(m) => avatar_on_page(s, m, side, ui::crew_face::Motion::Still),
        None => super::today::initials(t, &name, side),
    };
    let name = bar_line(name, 500.0, c.foreground, phone);
    let from = routine.map(|routine| {
        bar_line(format!("From the routine “{routine}”"), 400.0, c.muted_foreground, phone).key("crew-chat-from")
    });
    let back = super::apart_bar::way_back(s, t, chat, phone);
    let out = bar(t, "crew-chat-head", phone);
    if phone {
        return out
            .child(back_button(s, t, "crew-phone-back"))
            .child(face)
            // Beside a button a title like "Bima's work for teammates" takes two lines.
            .child(col().grow(1.0).min_w(0.0).pl(4.0).child(if back.is_some() { name.wrap().max_lines(2) } else { name }).children(from))
            .children(back);
    }
    out.child(face).child(name).children(from).child(el().grow(1.0).h_full().window_drag()).children(back)
}

/// A chat's way to its settings: words where the bar has room for them, else an icon that says
/// them under the pointer.
pub(super) fn about_button(s: &State, t: &'static Tokens, glyph: &'static rune::Icon, words: String, phone: bool) -> El {
    if !phone && super::page::about_in_words(s, &words) {
        return Button::new(words).variant(ButtonVariant::Ghost).size(ui::ButtonSize::Xs).build(t).shrink_by(0.0);
    }
    let icon = Button::icon_only(glyph, words.clone(), ui::ButtonSize::IconXs).variant(ButtonVariant::Ghost).build(t).shrink_by(0.0);
    if phone { icon.min_w(44.0) } else { icon.min_w(28.0).help(words) }
}

/// "Studio PC has an older Troupe": the computer by its name when it is not this one.
pub(super) fn older_title(s: &State) -> String {
    let computer = s.session.remote_host.as_ref().map(|host| host.display_name.trim()).filter(|name| !name.is_empty());
    format!("{} has an older Troupe", computer.unwrap_or("Your computer"))
}

/// [`older_title`] and what an update lets a person do. `it` is that from its verb on.
pub(super) fn older_words(s: &State, it: &str) -> String {
    format!("{}. Update it to {it}.", older_title(s))
}

/// What stands under [`older_words`]: the way to a newer Troupe, and `again` for after it.
pub(super) fn older_ways(t: &Tokens, again: El, phone: bool) -> El {
    let how = how_to_update(t, if phone { ui::ButtonSize::Touch } else { ui::ButtonSize::Xs });
    row().key("crew-older-ways").gap(8.0).flex_wrap().child(how).child(again)
}

/// Why there is no crew, with the computer's name where its Troupe is the reason.
pub(super) fn no_crew_words(s: &State, reason: &str) -> String {
    if reason == model::crew::OUTDATED { older_words(s, "use Crew") } else { reason.to_owned() }
}

/// No crew from this computer: why, and the way out where there is one.
pub fn unavailable(s: &State, t: &Tokens, reason: &str, phone: bool) -> El {
    let words = text(no_crew_words(s, reason))
        .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, if phone { 24.0 } else { 20.0 }))
        .color(t.colors.foreground)
        .wrap()
        .w_full()
        .role("heading");
    let mut out = col().key("crew-unavailable").w_full().gap(12.0).items_start().child(words);
    if reason == model::crew::OUTDATED {
        out = out.child(how_to_update(t, if phone { ui::ButtonSize::Touch } else { ui::ButtonSize::Sm }));
    }
    out
}

/// Opens the page the newest Troupe comes from.
pub(super) fn how_to_update(t: &Tokens, size: ui::ButtonSize) -> El {
    Button::new("How to update")
        .variant(ButtonVariant::Secondary)
        .size(size)
        .build(t)
        .key("crew-how-to-update")
        .shrink_by(0.0)
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.add_computer_open_download(tx))
}

/// The home chat this member's page shows: the one the host opened, or while that call is on its
/// way the one the crew names, once this app has read it. Coming back shows it at once. A chat
/// with nothing in it waits for the host, which can put a new one in its place: words typed into
/// the old one would stay behind.
pub(super) fn shown_chat<'a>(s: &'a State, id: &str) -> Option<&'a str> {
    match &s.crew.member_chat {
        MemberChat::Open { member_id, chat_id } if member_id == id => Some(chat_id),
        MemberChat::Opening { member_id, .. } if member_id == id => {
            let member = s.crew.members.iter().find(|m| m.id == id)?;
            let acp = &s.session.chat.acp;
            let used = |chat: &str| {
                acp.messages.get(chat).is_some_and(|said| !said.is_empty()) || acp.tool_calls.get(chat).is_some_and(|calls| !calls.is_empty())
            };
            member.chat_id.as_deref().filter(|chat| s.session.chat.loaded.contains(*chat) && used(*chat))
        }
        _ => None,
    }
}

pub fn pane(s: &State, t: &'static Tokens, id: &str, phone: bool, layer: &mut Vec<El>) -> Page {
    let mut out = Page::new("crew-member-chat");
    let Some(m) = s.crew.members.iter().find(|m| m.id == id) else {
        if let Some(reason) = &s.crew.unavailable {
            return out.child(unavailable(s, t, reason, phone).px(16.0).py(16.0));
        }
        return out.child(
            text(if s.crew.loaded {
                "This teammate is no longer on the crew."
            } else {
                "Loading crew…"
            })
            .color(t.colors.muted_foreground),
        );
    };
    if s.crew_ui.about {
        return super::about::page(s, t, m, phone, layer);
    }
    let bar = if phone { phone_header(s, t, m, layer) } else { header(s, t, m) };
    out = out.strip().bar(bar).children(super::apart_row::under_bar(s, t, m, phone));
    if let Some(chat) = shown_chat(s, id) {
        let tab = super::today::chat_tab(chat);
        let place = if phone { ui::composer::view::Place::Phone } else { ui::composer::view::Place::Chat };
        return out.children(crate::chat_view::tab_body(s, t, &tab, place));
    }
    let failed = matches!(&s.crew.member_chat, MemberChat::Error { member_id, .. } if member_id == id);
    if failed {
        return out.child(super::chat_wait::not_open(t, m, phone));
    }
    out.child(super::chat_wait::opening(s, t, m, phone)).children(super::chat_wait::waiting_box(s, t, m, phone))
}

/// The member's face acting out its home chat. A paused member is dimmed and sleeps. A picture only dims.
pub fn avatar(
    s: &State,
    m: &model::crew::CrewMemberView,
    side: f32,
    motion: ui::crew_face::Motion,
) -> El {
    face(s, m, side, motion, false)
}

/// [`avatar`] where it stands on the page itself. In a light theme the page is as white as a chin,
/// so the head has a thin line around it there.
pub fn avatar_on_page(s: &State, m: &model::crew::CrewMemberView, side: f32, motion: ui::crew_face::Motion) -> El {
    face(s, m, side, motion, !s.tokens().dark)
}

/// The mark of the picture that `m` has instead of a character.
pub(super) fn picture_of<'a>(s: &State, m: &'a model::crew::CrewMemberView) -> Option<&'a str> {
    m.rest.get("picture").and_then(serde_json::Value::as_str).filter(|_| s.crew.takes.pictures)
}

/// Every face of a teammate is drawn here: their picture, or their character as long as it is not here.
fn face(s: &State, m: &model::crew::CrewMemberView, side: f32, motion: ui::crew_face::Motion, edged: bool) -> El {
    let paused = super::rail_marks::is_paused(s, m);
    let picture = picture_of(s, m).and_then(|mark| s.crew_faces.picture(mark, side, edged));
    picture
        .unwrap_or_else(|| character(s, m, side, if paused { ui::crew_face::Motion::Asleep } else { motion }, edged))
        // Beside a long line on a phone it keeps its size.
        .min_w(side)
        .opacity(if paused { 0.5 } else { 1.0 })
}

fn character(s: &State, m: &model::crew::CrewMemberView, side: f32, motion: ui::crew_face::Motion, edged: bool) -> El {
    let face = model::crew_face::Face::of_member(
        &m.id,
        m.rest.get("avatar").and_then(serde_json::Value::as_str),
    );
    let state = match motion {
        ui::crew_face::Motion::Still | ui::crew_face::Motion::Asleep => model::crew_face::FaceState::Idle,
        _ => s.crew_face_state(m.chat_id.as_deref()),
    };
    let faces = &s.crew_faces;
    if edged { faces.view_edged(face, state, side, motion) } else { faces.view(face, state, side, motion) }
}
