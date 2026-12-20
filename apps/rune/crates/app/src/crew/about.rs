//! About a member: a page with tabs (only Job has host data today), Edit job, the pause
//! switch and Let go, plus the let-go dialog that offers a pause instead.
use crate::State;
use model::crew::CrewMemberView;
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, DialogKind};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

/// Tabs from the design; every one but Job waits on host data.
const TABS: [&str; 6] = [
    "Job",
    "Brain",
    "Abilities",
    "Routines",
    "Initiative",
    "Memory and files",
];

pub fn page(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let body = if phone { 15.0 } else { 14.0 };
    let role = s.crew.roles.get(&m.id).cloned().unwrap_or_default();
    let summary = role.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let subtitle = if summary.is_empty() {
        m.job.clone()
    } else {
        format!("{} · {summary}", m.job)
    };
    let back = row()
        .key("crew-about-bar")
        .w_full()
        .h(ui::shell::TOP_ROW)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            Button::icon_only(
                &i::CHEVRON_LEFT,
                format!("Back to {}", m.name),
                ButtonSize::IconXs,
            )
            .variant(ButtonVariant::Ghost)
            .build(t)
            .min_w(if phone { 44.0 } else { 28.0 })
            .min_h(if phone { 44.0 } else { 28.0 })
            .key("crew-about-back")
            .on_press(|s: &mut State| s.crew_ui.about = false),
        )
        .child(
            text(format!("About {}", m.name))
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground),
        )
        .child(el().grow(1.0).h_full().window_drag());
    let edit_id = m.id.clone();
    let head = row()
        .w_full()
        .gap(14.0)
        .items_center()
        .child(super::member_view::avatar(
            s,
            m,
            48.0,
            ui::crew_face::Motion::Ambient,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(m.name.clone())
                        .font(sans(22.0, 500.0, 28.0))
                        .color(t.colors.foreground)
                        .role("heading"),
                )
                .child(
                    text(subtitle)
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
                        .color(t.colors.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(
            Button::new("Edit job")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .icon(&i::EDIT)
                .disabled(locked)
                .build(t)
                .min_h(if phone { 44.0 } else { 28.0 })
                .key("crew-member-edit")
                .on_press(move |s: &mut State| s.edit_crew_member(Some(&edit_id))),
        );
    let mut content = col()
        .key("crew-about")
        .w_full()
        .max_w(900.0)
        .px(if phone { 16.0 } else { 56.0 })
        .py(24.0)
        .gap(20.0)
        .child(head)
        .child(tabs(t))
        .child(section(
            t,
            phone,
            &format!("What {} does", m.name),
            &format!(
                "Sent with every message, so {} never forgets the job.",
                m.name
            ),
            text(if role.is_empty() {
                m.job.clone()
            } else {
                role.clone()
            })
            .font(sans(if phone { 16.0 } else { 15.0 }, 400.0, 22.0))
            .color(t.colors.foreground)
            .wrap()
            .w_full()
            .px(12.0)
            .py(10.0)
            .radius(8.0)
            .border(1.0, t.colors.border)
            .key("crew-about-role"),
        ));
    let pause_id = m.id.clone();
    let go_id = m.id.clone();
    content = content
        .child(section(
            t,
            phone,
            "Working",
            &format!(
                "Pause holds {}'s new work until you turn it back on.",
                m.name
            ),
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    text(if m.paused { "Paused" } else { "Working" })
                        .font(sans(body, 400.0, 20.0))
                        .color(t.colors.muted_foreground)
                        .grow(1.0),
                )
                .child(
                    Button::new(if m.paused { "Resume" } else { "Pause" })
                        .variant(ButtonVariant::Outline)
                        .disabled(locked)
                        .build(t)
                        .min_h(if phone { 44.0 } else { 32.0 })
                        .key("crew-member-pause")
                        .on_press(move |s: &mut State| s.pause_crew_member(&pause_id)),
                ),
        ))
        .child(
            Button::new(format!("Let {} go…", m.name))
                .variant(ButtonVariant::Ghost)
                .ink(t.colors.destructive)
                .disabled(locked)
                .build(t)
                .min_h(if phone { 44.0 } else { 32.0 })
                .key("crew-member-let-go")
                .on_press(move |s: &mut State| s.crew_ui.let_go = Some(go_id.clone())),
        );
    col()
        .key("crew-about-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(back)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .items_center()
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        )
}

fn tabs(t: &Tokens) -> El {
    let mut strip = row()
        .key("crew-about-tabs")
        .role("tablist")
        .label("About")
        .w_full()
        .h(36.0)
        .gap(2.0)
        .scroll_x()
        .border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border);
    for (n, name) in TABS.into_iter().enumerate() {
        let on = n == 0;
        let mut tab = row()
            .key(format!("crew-about-tab-{n}"))
            .role("tab")
            .label(if on {
                name.to_owned()
            } else {
                format!("{name}, coming soon")
            })
            .checked(on)
            .disabled(!on)
            .h(36.0)
            .px(12.0)
            .gap(4.0)
            .center()
            .child(
                text(name)
                    .font(sans(12.0, if on { 500.0 } else { 400.0 }, 16.0))
                    .color(if on {
                        t.colors.foreground
                    } else {
                        t.colors.muted_foreground
                    })
                    .single_line(),
            );
        if on {
            tab = tab.child(
                el().pin(Some(12.0), None, Some(12.0), Some(0.0))
                    .h(1.5)
                    .radius(1.0)
                    .fill(t.colors.foreground)
                    .a11y_hidden(),
            );
        } else {
            tab = tab.child(
                text("Soon")
                    .font(sans(10.0, 500.0, 12.0))
                    .color(t.colors.muted_foreground.alpha(0.7)),
            );
        }
        strip = strip.child(tab);
    }
    strip
}

/// A label column with a note beside (desktop) or above (phone) the section's control.
fn section(t: &Tokens, phone: bool, title: &str, note: &str, control: El) -> El {
    let words = col()
        .gap(4.0)
        .child(
            text(title.to_owned())
                .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, 20.0))
                .color(t.colors.foreground),
        )
        .child(
            text(note.to_owned())
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        );
    let out = if phone {
        col().w_full().gap(10.0).child(words).child(control)
    } else {
        row()
            .w_full()
            .gap(24.0)
            .items_start()
            .child(words.w(240.0))
            .child(col().grow(1.0).min_w(0.0).child(control))
    };
    out.pb(20.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border)
}

pub fn let_go_dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(id) = &s.crew_ui.let_go else {
        return;
    };
    let member = s.crew.members.iter().find(|m| &m.id == id);
    let name = member.map_or(id.as_str(), |m| m.name.as_str());
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let line = |glyph: &'static rune::Icon, words: String| {
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(icon(glyph, 14.0).color(t.colors.muted_foreground))
            .child(
                text(words)
                    .font(sans(15.0, 400.0, 22.0))
                    .color(t.colors.foreground)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
    };
    let mut dialog = Dialog::new("crew-let-go", format!("Let {name} go?"))
        .kind(DialogKind::Alert)
        .width(540.0)
        .child(
            col()
                .key("crew-let-go-list")
                .w_full()
                .gap(8.0)
                .child(line(
                    &i::PAUSE,
                    format!("{name} leaves your crew and takes no new work."),
                ))
                .child(line(&i::CHAT, format!("Your chat with {name} is kept.")))
                .child(line(
                    &i::ARCHIVE,
                    format!("{name}'s folder is archived, not deleted."),
                )),
        );
    if let Some(m) = member {
        dialog = dialog
            .title_icon(super::member_view::avatar(
                s,
                m,
                48.0,
                ui::crew_face::Motion::Ambient,
            ))
            .description(format!("{} · on your crew", m.job));
        if !m.paused {
            let pause_id = m.id.clone();
            dialog = dialog.child(
                row()
                    .key("crew-let-go-pause-card")
                    .w_full()
                    .gap(12.0)
                    .px(14.0)
                    .py(12.0)
                    .items_center()
                    .radius(10.0)
                    .border(1.0, t.colors.border)
                    .child(icon(&i::PAUSE, 16.0).color(t.colors.muted_foreground))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(format!("Just need a break from {name}?"))
                                    .font(sans(14.0, 500.0, 20.0))
                                    .color(t.colors.foreground),
                            )
                            .child(
                                text("Pausing keeps everything and holds new work.")
                                    .font(sans(12.0, 400.0, 18.0))
                                    .color(t.colors.muted_foreground)
                                    .wrap(),
                            ),
                    )
                    .child(
                        Button::new(format!("Pause {name}"))
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Xs)
                            .disabled(locked)
                            .build(t)
                            .min_h(32.0)
                            .key("crew-let-go-pause")
                            .on_press(move |s: &mut State| {
                                s.crew_ui.let_go = None;
                                s.pause_crew_member(&pause_id);
                            }),
                    ),
            );
        }
    }
    dialog
        .footer(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .build(t)
                .min_h(44.0)
                .on_press(|s: &mut State| s.crew_ui.let_go = None),
        )
        .footer(
            Button::new(format!("Let {name} go"))
                .variant(ButtonVariant::Destructive)
                .disabled(locked)
                .build(t)
                .min_h(44.0)
                .key("crew-let-go-confirm")
                .on_press(|s: &mut State| s.let_go_crew_member()),
        )
        .open(true)
        .on_close(|s: &mut State| s.crew_ui.let_go = None)
        .build(t, layer);
}
