//! Member header and home chat, shared by desktop and phone.
use crate::State;
use model::crew::{CrewPage, MemberChat};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;
use ui::{Button, ButtonVariant};

pub fn banner(s: &State, t: &Tokens, phone: bool) -> El {
    if !s.crew.read_only && !s.crew.paused_at(crate::ids::now_ms() as u64) {
        return col();
    }
    let message = if s.crew.read_only {
        s.crew
            .read_only_reason
            .as_deref()
            .unwrap_or("This crew record is read-only.")
    } else {
        "Your crew is paused. You can still chat with anyone."
    };
    row()
        .w_full()
        .items_center()
        .gap(12.0)
        .child(
            text(message.to_owned())
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.warning)
                .wrap()
                .px(16.0)
                .py(8.0)
                .key("crew-record-banner")
                .grow(1.0),
        )
        .children((!s.crew.read_only).then(|| {
            Button::new("Resume now")
                .build(t)
                .min_h(44.0)
                .on_press(|s: &mut State| s.set_crew_paused(false))
        }))
}

/// The host gave no Crew view, with its reason.
pub fn unavailable(t: &Tokens, reason: &str, phone: bool) -> El {
    col()
        .key("crew-unavailable")
        .w_full()
        .gap(8.0)
        .child(
            text(model::crew::UNAVAILABLE)
                .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, 20.0))
                .color(t.colors.foreground)
                .role("heading"),
        )
        .child(
            text(reason.to_owned())
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        )
}

pub fn pane(s: &State, t: &'static Tokens, id: &str, phone: bool) -> El {
    let mut out = col().key("crew-member-chat").grow(1.0).w_full().min_h(0.0);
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
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let button = |label: &str| {
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .build(t)
            .min_h(if phone { 44.0 } else { 32.0 })
    };
    let pause_id = id.to_owned();
    let edit_id = id.to_owned();
    let go_id = id.to_owned();
    let mut head = (if phone { col() } else { row().items_center() })
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .child(avatar(s, t, m, ui::AvatarSize::Px32))
                .child(
                    (if phone {
                        col()
                    } else {
                        row().items_center().gap(8.0)
                    })
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(m.name.clone())
                            .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, 20.0))
                            .color(t.colors.foreground),
                    )
                    .child(
                        text(format!(
                            "{}{}",
                            m.job,
                            if m.paused { " · Paused" } else { "" }
                        ))
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                        .color(t.colors.muted_foreground),
                    ),
                )
                .child(
                    button("Back")
                        .key("crew-member-back")
                        .on_press(|s: &mut State| s.open_crew_page(CrewPage::Today)),
                ),
        );
    // Two rows on narrow screens keep every action reachable without horizontal clipping.
    let mut modes = row().gap(4.0);
    for (label, detailed) in [("Simple", false), ("Detailed", true)] {
        let mut b = button(label).key(format!("crew-mode-{label}"));
        if s.crew.detailed == detailed {
            b = b.fill(t.colors.foreground.alpha(0.10));
        }
        modes = modes.child(b.on_press(move |s: &mut State| {
            s.crew.detailed = detailed;
            s.persist_crew();
        }));
    }
    head = head.child(modes.radius(8.0).fill(t.colors.muted)).child(
        button(&format!("About {}", m.name))
            .key("crew-member-about")
            .on_press(|s: &mut State| s.crew_ui.about = !s.crew_ui.about),
    );
    out = out.child(head);
    if s.crew_ui.about {
        out = out
            .child(
                text(
                    s.crew
                        .roles
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| m.job.clone()),
                )
                .font(sans(16.0, 400.0, 24.0))
                .color(t.colors.foreground)
                .wrap()
                .px(24.0)
                .py(16.0),
            )
            .child(
                row()
                    .gap(4.0)
                    .child(
                        Button::new(if m.paused { "Resume" } else { "Pause" })
                            .variant(ButtonVariant::Ghost)
                            .disabled(locked)
                            .build(t)
                            .min_h(if phone { 44.0 } else { 32.0 })
                            .key("crew-member-pause")
                            .on_press(move |s: &mut State| s.pause_crew_member(&pause_id)),
                    )
                    .child(
                        Button::new("Edit role")
                            .variant(ButtonVariant::Ghost)
                            .disabled(locked)
                            .build(t)
                            .min_h(if phone { 44.0 } else { 32.0 })
                            .key("crew-member-edit")
                            .on_press(move |s: &mut State| s.edit_crew_member(Some(&edit_id))),
                    )
                    .child(
                        Button::new("Let go")
                            .variant(ButtonVariant::Ghost)
                            .disabled(locked)
                            .build(t)
                            .min_h(if phone { 44.0 } else { 32.0 })
                            .key("crew-member-let-go")
                            .on_press(move |s: &mut State| s.crew_ui.let_go = Some(go_id.clone())),
                    ),
            );
    }
    match &s.crew.member_chat {
        MemberChat::Open { member_id, chat_id } if member_id == id => {
            let tab = super::today::chat_tab(chat_id);
            out.children(crate::chat_view::tab_body(
                s,
                t,
                &tab,
                if phone {
                    ui::composer::view::Place::Phone
                } else {
                    ui::composer::view::Place::Chat
                },
            ))
        }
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

/// Shared kit portrait and host chat-activity presence, with an initials fallback.
pub fn avatar(s: &State, t: &Tokens, m: &model::crew::CrewMemberView, size: ui::AvatarSize) -> El {
    let activity = m
        .chat_id
        .as_ref()
        .and_then(|id| s.rail.live.activity.sessions.get(id));
    let status = if model::chat_activity::chat_needs_you(activity, None) {
        Some(ui::AvatarStatus::NeedsYou)
    } else if activity.is_some_and(|a| a.busy) {
        Some(ui::AvatarStatus::Working)
    } else if m.paused {
        Some(ui::AvatarStatus::Paused)
    } else {
        None
    };
    if let Some(key) = m.rest.get("avatar").and_then(serde_json::Value::as_str) {
        return super::portraits::face(s, t, key, &m.name, size.px()).opacity(if m.paused {
            0.5
        } else {
            1.0
        });
    }
    let mut avatar = ui::Avatar::new(&m.name).size(size).paused(m.paused);
    if let Some(status) = status {
        avatar = avatar.status(status);
    }
    avatar.build(t)
}
