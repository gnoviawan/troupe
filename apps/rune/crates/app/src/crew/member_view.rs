//! Member header and home chat, shared by desktop and phone.
use super::page::Page;
use crate::State;
use model::crew::MemberChat;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonVariant};

pub fn banner(s: &State, t: &Tokens, phone: bool) -> El {
    let Some(card) = banner_card(s, t, phone) else { return col() };
    row().w_full().px(if phone { 12.0 } else { 24.0 }).pt(16.0).child(card)
}

/// The banner without the room around it, for a page that draws it in its own column.
pub(super) fn banner_card(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let now = crate::ids::now_ms() as u64;
    if s.crew.read_only {
        let message = s
            .crew
            .read_only_reason
            .as_deref()
            .unwrap_or("This crew record is read-only.");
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
    let title = paused_words(s, now);
    Some(
        row()
            .key("crew-record-banner")
            .role("status")
            .w_full()
            .max_w(680.0)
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
                        text(title)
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
    s
        .crew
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
        use chrono::{Local, TimeZone};
        let at = Local
            .timestamp_millis_opt(i64::try_from(until).ok()?)
            .single()?;
        let today = Local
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

/// Avatar plus "Name  Title" on the left; Simple | Detailed and About on the right.
/// Back is a phone-only control: the desktop rail is always beside the chat.
fn header(s: &State, t: &'static Tokens, m: &model::crew::CrewMemberView, phone: bool) -> El {
    let small = if phone { 15.0 } else { 12.0 };
    let mut head = row()
        .key("crew-member-head")
        .w_full()
        .px(if phone { 8.0 } else { 16.0 })
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border);
    head = if phone { head.min_h(ui::mobile::HEADER) } else { head.h(ui::shell::TOP_ROW) };
    if phone {
        head = head.child(
            Button::icon_only(&i::CHEVRON_LEFT, s.leave_crew_page_words(), ui::ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .build(t)
                .min_w(44.0)
                .min_h(44.0)
                .key("crew-member-back")
                .on_press(|s: &mut State| s.leave_crew_page()),
        );
    }
    head = head.child(avatar(
        s,
        m,
        if phone { 28.0 } else { 20.0 },
        ui::crew_face::Motion::Ambient,
    ));
    let line = if phone { 18.0 } else { 16.0 };
    let name = text(m.name.clone())
        .font(sans(small, 500.0, line))
        .color(t.colors.foreground)
        .single_line()
        .truncate()
        .min_w(0.0);
    let now = crate::ids::now_ms() as u64;
    let state = if m.paused {
        "Paused"
    } else if !s.crew.paused_at(now) && model::crew_intro::is_new(m, &s.rail.live.activity, now) {
        "new"
    } else {
        ""
    };
    let words: Vec<&str> = [m.job.as_str(), state].into_iter().filter(|w| !w.is_empty()).collect();
    let job = text(words.join(" · "))
        .key("crew-member-job")
        .font(sans(small, 400.0, line))
        .color(t.colors.muted_foreground)
        .single_line()
        .truncate()
        .min_w(0.0);
    // A phone stacks the job under the name.
    head = if phone {
        head.child(col().grow(1.0).min_w(0.0).child(name).child(job))
    } else {
        head.child(name)
            .child(job)
            .child(el().grow(1.0).h_full().window_drag())
    };
    let modes = ui::Segmented::new(
        "Transcript detail",
        &["Simple", "Detailed"],
        usize::from(s.crew.detailed),
    )
    .page(&[])
    .build(t, "crew-mode", false, |s: &mut State, i| {
        s.crew.detailed = i == 1;
        s.persist_crew();
    });
    let about_id = m.id.clone();
    let about = about_button(s, t, &i::INFO, format!("About {}", m.name), phone);
    head.child(modes.shrink_by(0.0)).child(
        about
            .min_h(if phone { 44.0 } else { 28.0 })
            .key("crew-member-about")
            .on_press(move |s: &mut State| s.open_crew_about(&about_id)),
    )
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

/// No crew from this computer: why, and the way out where there is one.
pub fn unavailable(t: &Tokens, reason: &str, phone: bool) -> El {
    let words = text(reason.to_owned())
        .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, if phone { 24.0 } else { 20.0 }))
        .color(t.colors.foreground)
        .wrap()
        .w_full()
        .role("heading");
    let mut out = col().key("crew-unavailable").w_full().gap(12.0).items_start().child(words);
    if reason == model::crew::OUTDATED {
        out = out.child(how_to_update(t, phone));
    }
    out
}

/// Opens the page the newest Troupe comes from.
pub(super) fn how_to_update(t: &Tokens, phone: bool) -> El {
    Button::new("How to update")
        .variant(ButtonVariant::Secondary)
        .size(if phone { ui::ButtonSize::Touch } else { ui::ButtonSize::Sm })
        .build(t)
        .key("crew-how-to-update")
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
            return out.child(unavailable(t, reason, phone).px(16.0).py(16.0));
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
    let button = |label: &str| {
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .build(t)
            .min_h(if phone { 44.0 } else { 32.0 })
    };
    out = out.bar(header(s, t, m, phone));
    if let Some(chat) = shown_chat(s, id) {
        let tab = super::today::chat_tab(chat);
        let place = if phone { ui::composer::view::Place::Phone } else { ui::composer::view::Place::Chat };
        return out.children(crate::chat_view::tab_body(s, t, &tab, place));
    }
    match &s.crew.member_chat {
        MemberChat::Error {
            member_id,
            message: _,
        } if member_id == id => {
            let id = id.to_owned();
            out.child(
                col()
                    .px(16.0)
                    .py(16.0)
                    .gap(12.0)
                    .child(
                        text("Your teammate’s conversation couldn’t open. Try again when the host is connected.")
                            .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                            .color(t.colors.destructive)
                            .wrap(),
                    )
                    .child(
                        button("Try again")
                            .key("crew-member-retry")
                            .on_press(move |s: &mut State| s.open_crew_member(&id)),
                    ),
            )
        }
        _ => out.child(
            text("Opening home chat…")
                .key("crew-member-opening")
                .font(sans(16.0, 400.0, 24.0))
                .color(t.colors.muted_foreground)
                .px(16.0)
                .py(16.0),
        ),
    }
}

/// The member's face acting out its home chat. A paused member is dimmed and sleeps.
pub fn avatar(
    s: &State,
    m: &model::crew::CrewMemberView,
    side: f32,
    motion: ui::crew_face::Motion,
) -> El {
    let face = model::crew_face::Face::of_member(
        &m.id,
        m.rest.get("avatar").and_then(serde_json::Value::as_str),
    );
    let paused = super::rail_marks::is_paused(s, m);
    let motion = if paused {
        ui::crew_face::Motion::Asleep
    } else {
        motion
    };
    let state = match motion {
        ui::crew_face::Motion::Still | ui::crew_face::Motion::Asleep => model::crew_face::FaceState::Idle,
        _ => s.crew_face_state(m.chat_id.as_deref()),
    };
    s.crew_faces
        .view(face, state, side, motion)
        // Beside a long line on a phone it keeps its size.
        .min_w(side)
        .opacity(if paused { 0.5 } else { 1.0 })
}
