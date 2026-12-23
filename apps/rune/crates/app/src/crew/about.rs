//! About a member: Job, Brain, Abilities, Routines and Memory and files, with Initiative
//! still marked as coming soon. The tab bodies live in sibling modules so this
//! file stays the page frame and shared path helpers.

#[path = "about_job.rs"]
mod job;
#[path = "about_brain.rs"]
mod brain;
pub(super) use brain::{cached_options, level_name, levels, model_label, runs_on};
#[path = "about_abilities.rs"]
mod abilities;
#[path = "about_memory.rs"]
mod memory;
#[path = "about_routines.rs"]
pub(super) mod routines;

use crate::State;
use model::crew::{CrewMemberView, MemberChat};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, DialogKind};
use ui::settings::{self, Heading, Layout};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::about_state::AboutTab;

/// Build one split settings-style section: its title and note on the left at desktop width,
/// its card or control on the right, stacked on the phone.
pub(super) fn section(t: &Tokens, key: &str, title: &str, note: &str, content: Vec<El>) -> El {
    section_meta(t, key, title, "", note, content)
}

/// [`section`] with a quiet count after the title, as the design's "Apps 3".
pub(super) fn section_meta(t: &Tokens, key: &str, title: &str, meta: &str, note: &str, content: Vec<El>) -> El {
    settings::section(
        t,
        key,
        Heading {
            title,
            meta,
            description: note,
            ..Heading::default()
        },
        Layout::Split,
        vec![],
        content,
    )
}

/// The member's home chat id: the live home chat first, then the host-recorded one.
pub(super) fn member_chat_id(s: &State, m: &CrewMemberView) -> Option<String> {
    if let MemberChat::Open { member_id, chat_id } = &s.crew.member_chat
        && member_id == &m.id
    {
        return Some(chat_id.clone());
    }
    m.chat_id.clone()
}

/// The member home folder as the host opened the home chat in it. `canonical_path` also
/// strips Windows verbatim prefixes, so joining `ROLE.md` produces a path Rune can open.
pub(super) fn member_home_path(s: &State, m: &CrewMemberView) -> Option<String> {
    let chat = member_chat_id(s, m)?;
    let cwd = s.session.chats.get(&chat)?.cwd.as_deref()?;
    (!cwd.is_empty()).then(|| model::workspace::canonical_path(cwd))
}

fn absoluteish(path: &str) -> bool {
    path.starts_with('/')
        || path.starts_with("//")
        || path.starts_with("\\\\")
        || (path.len() >= 3
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':'
            && matches!(path.as_bytes()[2], b'/' | b'\\'))
}

/// `file` as a host path, relative to the member home when the memory contract names only
/// `MEMORY.md`.
pub(super) fn member_file_path(home: &str, file: &str) -> String {
    if file.is_empty() {
        return model::workspace::canonical_path(home);
    }
    if absoluteish(file) {
        return model::workspace::canonical_path(file);
    }
    let sep = if home.ends_with('/') { "" } else { "/" };
    model::workspace::canonical_path(&format!("{home}{sep}{file}"))
}

/// The platform file-manager label used by local folder actions.
pub(super) fn folder_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(target_os = "windows") {
        "Show in File Explorer"
    } else {
        "Show in file manager"
    }
}

/// Desktop file-manager actions exist only when the explorer's local-host gate offers them.
pub(super) fn folder_actions_offered(s: &State) -> bool {
    crate::explorer_host::local_openers_offered(s)
}

/// Open `path` in a Code editor tab, leaving Crew mode as the file-link rows do.
pub(super) fn open_path_in_code(s: &mut State, path: &str) {
    s.save_about_role();
    if s.crew.mode == model::crew::WorkspaceMode::Crew {
        s.switch_workspace(model::crew::WorkspaceMode::Code);
    }
    s.open_file(path);
}

pub(super) fn open_member_in_code(s: &mut State, id: &str) {
    s.save_about_role();
    if s.crew.mode == model::crew::WorkspaceMode::Crew {
        s.switch_workspace(model::crew::WorkspaceMode::Code);
    }
    s.open_code_crew_member(id);
}

/// The design's column on a desktop window, and its space from the rail.
pub(super) const COLUMN: f32 = 900.0;
pub(super) const PAD: f32 = 56.0;

/// The room the sections have in a `pane` wide main pane. Before the first layout it is the
/// whole column.
pub(super) fn column_width(pane: f32) -> f32 {
    if pane > 0.0 { (pane - 2.0 * PAD).clamp(0.0, COLUMN) } else { COLUMN }
}

pub fn page(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    phone: bool,
    layer: &mut Vec<El>,
) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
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
        .h(if phone { ui::mobile::HEADER } else { ui::shell::TOP_ROW })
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
            .on_press(|s: &mut State| s.close_crew_about()),
        )
        .child(
            text(format!("About {}", m.name))
                .font(if phone { sans(16.0, 500.0, 24.0) } else { sans(12.0, 500.0, 16.0) })
                .color(t.colors.foreground),
        )
        .child(el().grow(1.0).h_full().window_drag());
    let edit_id = m.id.clone();
    let head = row()
        .key("crew-about-head")
        .w_full()
        .gap(14.0)
        .items_center()
        .child(super::member_view::avatar(
            s,
            m,
            if phone { 48.0 } else { 56.0 },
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
    let width = if phone { 390.0 } else { column_width(s.crew_ui.pane_width.get()) };
    let sections = settings::page(width, || {
        match s.crew_ui.about_tab {
            AboutTab::Job => {
                let mut out = job::sections(s, t, m, phone);
                if phone {
                    out.extend(routines::phone_list(s, t, m));
                }
                out
            }
            AboutTab::Brain => brain::sections(s, t, m, phone, layer),
            AboutTab::Abilities => abilities::sections(s, t, m, phone),
            AboutTab::Memory => memory::sections(s, t, m, phone),
            AboutTab::Routines => routines::sections(s, t, m, phone, layer),
            AboutTab::Initiative => Vec::new(),
        }
    });
    let mut content = col()
        .key("crew-about")
        .w_full()
        .max_w(if phone { 900.0 } else { COLUMN + 2.0 * PAD })
        .px(if phone { 16.0 } else { PAD })
        .py(24.0)
        .gap(24.0)
        .child(
            col()
                .key("crew-about-top")
                .w_full()
                .gap(if phone { 24.0 } else { 18.0 })
                .child(head)
                .child(tabs(s, t)),
        );
    content = content.children(sections);
    col()
        .key("crew-about-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(back)
        .children(phone.then(|| super::member_view::banner(s, t, true)))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        )
}

fn tabs(s: &State, t: &Tokens) -> El {
    let mut strip = row()
        .key("crew-about-tabs")
        .role("tablist")
        .label("About")
        .w_full()
        .h(36.0)
        .gap(2.0)
        .scroll_x()
        .border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border);
    for tab in AboutTab::ALL {
        let on = s.crew_ui.about_tab == tab;
        let enabled = tab.enabled();
        let key = format!(
            "crew-about-tab-{}",
            tab.label().to_lowercase().replace(' ', "-")
        );
        let mut item = row()
            .key(key)
            .role("tab")
            .label(if enabled {
                tab.label().to_owned()
            } else {
                format!("{}, coming soon", tab.label())
            })
            .checked(on)
            .disabled(!enabled)
            .focusable(enabled)
            .h(36.0)
            .px(12.0)
            .gap(4.0)
            .center()
            .child(
                text(tab.label())
                    .font(sans(12.0, if on { 500.0 } else { 400.0 }, 16.0))
                    .color(if on {
                        t.colors.foreground
                    } else {
                        t.colors.muted_foreground
                    })
                    .single_line(),
            );
        if on {
            item = item.child(
                el().pin(Some(12.0), None, Some(12.0), Some(0.0))
                    .h(1.5)
                    .radius(1.0)
                    .fill(t.colors.foreground)
                    .a11y_hidden(),
            );
        } else if !enabled {
            item = item.child(
                text("Soon")
                    .font(sans(10.0, 500.0, 12.0))
                    .color(t.colors.muted_foreground.alpha(0.7)),
            );
        }
        if enabled {
            item = item.on_press(move |s: &mut State| s.select_about_tab(tab));
        }
        strip = strip.child(item);
    }
    strip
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
                .children(
                    super::routine_parts::stops_words(s, id).map(|words| line(&i::CALENDAR_X, words)),
                )
                .children(
                    model::crew_groups::leaving_words(&s.crew.groups, &s.crew.members, id, name)
                        .into_iter()
                        .map(|words| line(&i::USERS, words)),
                )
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
