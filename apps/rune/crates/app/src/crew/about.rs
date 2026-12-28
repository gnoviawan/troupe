//! About a member: Job, Brain, Abilities, Routines, Initiative and Memory and files. The tab
//! bodies live in sibling modules so this file stays the page frame and shared path helpers.

#[path = "about_rows.rs"]
mod rows;
pub(super) use rows::{button, part};

#[path = "about_job.rs"]
mod job;
#[path = "about_brain.rs"]
mod brain;
pub(super) use brain::{brain_agent, cached_options, level_name, levels, model_label, runs_on};
#[path = "about_abilities.rs"]
mod abilities;
#[path = "about_skills.rs"]
mod skills;
pub(super) use skills::when_line;
#[path = "about_initiative.rs"]
pub(super) mod initiative;
#[path = "about_memory.rs"]
mod memory;
#[path = "about_routines.rs"]
pub(super) mod routines;
#[path = "about_let_go.rs"]
mod let_go;
pub(super) use let_go::dialog as let_go_dialog;

use crate::State;
use model::crew::{CrewMemberView, MemberChat};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::settings::{self, Heading, Layout};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::about_state::AboutTab;
use super::form_rows::pressed;
use super::page::Page;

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

/// A project's files as Code lists them, where nothing here can show the folder itself.
pub(super) fn open_project_in_code(s: &mut State, project: &str) {
    s.save_about_role();
    if s.crew.mode == model::crew::WorkspaceMode::Crew {
        s.switch_workspace(model::crew::WorkspaceMode::Code);
    }
    s.select_project(project);
}

/// The design's column on a desktop window, and its space from the rail.
pub(super) const COLUMN: f32 = 900.0;
/// The space between the page's parts.
const GAP: f32 = 24.0;
/// The tab strip, which scrolls sideways on a phone.
pub(super) const TABS: &str = "crew-about-tabs";
pub(super) const PAD: f32 = 56.0;

/// The room the sections have in a `pane` wide main pane. Before the first layout it is the
/// whole column.
pub(super) fn column_width(pane: f32) -> f32 {
    if pane > 0.0 { (pane - 2.0 * PAD).clamp(0.0, COLUMN) } else { COLUMN }
}

/// The pane from which the column stands in its middle. Narrower, it starts [`PAD`] from the rail.
const CENTRED_FROM: f32 = 1100.0;

/// `column` of a page about a teammate or a group, or its banner, where it stands on a desktop window.
pub(super) fn in_place(s: &State, column: El) -> El {
    if s.crew_ui.pane_width.get() > CENTRED_FROM { column.self_center() } else { column }
}

pub(super) fn page(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    phone: bool,
    layer: &mut Vec<El>,
) -> Page {
    let pane = s.crew_ui.pane_width.get();
    let width = if phone { 390.0 } else { column_width(pane) };
    let sections = settings::crew_page(width, || {
        match s.crew_ui.about_tab {
            AboutTab::Job => {
                let mut out = job::sections(s, t, m, phone, layer);
                if let Some(list) = phone.then(|| routines::phone_list(s, t, m)).flatten() {
                    // Letting go stays the last thing on the page.
                    out.insert(out.len() - 1, list);
                }
                out
            }
            AboutTab::Brain => brain::sections(s, t, m, phone, layer),
            AboutTab::Abilities => abilities::sections(s, t, m, phone),
            AboutTab::Memory => memory::sections(s, t, m, phone),
            AboutTab::Routines => routines::sections(s, t, m, phone, layer),
            AboutTab::Initiative => initiative::sections(s, t, m, phone, layer),
        }
    });
    let content = col()
        .key("crew-about")
        .w_full()
        .max_w(if phone { 900.0 } else { COLUMN + 2.0 * PAD })
        .px(if phone { 16.0 } else { PAD })
        .py(GAP)
        .gap(GAP)
        .child(
            col()
                .key("crew-about-top")
                .w_full()
                .items_stretch()
                .gap(18.0)
                .child(head(s, t, m, phone))
                .child(tabs(s, t, phone)),
        )
        .children(sections);
    let content = if phone { content } else { in_place(s, content) };
    Page::new("crew-about-page").bar(bar(s, t, m, phone)).child(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(content)
            .thin_bar(t),
    )
}

/// The way back, which carries the member's name, and what became of the last change.
fn bar(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    // In Code it may have been opened over another tab than their chat.
    let back_to = if s.in_crew() { format!("Back to {}'s chat", m.name) } else { "Back".to_owned() };
    let back = row()
        .key("crew-about-back")
        .role("button")
        .label(back_to.clone())
        .help(back_to)
        .h(if phone { 44.0 } else { 28.0 })
        .min_w(if phone { 44.0 } else { 28.0 })
        .pl(if phone { 8.0 } else { 6.0 })
        .pr(if phone { 12.0 } else { 10.0 })
        .gap(6.0)
        .items_center()
        .shrink()
        .radius(6.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .press(c.row_hover)
        .child(icon(&i::CHEVRON_LEFT, 16.0).color(if phone { c.foreground } else { c.muted_foreground }).a11y_hidden())
        .child(
            text(m.name.clone())
                .font(if phone { sans(16.0, 500.0, 24.0) } else { sans(12.0, 500.0, 16.0) })
                .color(c.foreground)
                .single_line()
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .on_press(|s: &mut State| s.leave_about());
    row()
        .key("crew-about-bar")
        .w_full()
        .h(if phone { ui::mobile::HEADER } else { ui::shell::TOP_ROW })
        .px(8.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(back)
        .children(super::about_saved::in_bar(s, t, phone))
        .child(el().grow(1.0).h_full().window_drag())
}

/// Who this is: the face, the name, the title, and the way to change those three.
fn head(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let face = super::member_view::avatar(s, m, if phone { 48.0 } else { 56.0 }, ui::crew_face::Motion::Ambient);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(m.name.clone())
                .font(sans(22.0, 500.0, 28.0))
                .color(t.colors.foreground)
                .role("heading")
                .single_line()
                .truncate(),
        )
        .children((!m.job.is_empty()).then(|| {
            text(m.job.clone())
                .key("crew-about-title")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 18.0 }))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate()
        }));
    let id = m.id.clone();
    let edit = Button::new("Edit name and face")
        .variant(ButtonVariant::Outline)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .icon(&i::EDIT)
        .disabled(locked)
        .build(t)
        .key("crew-member-edit");
    let edit = pressed(edit, locked, move |s| s.edit_crew_member(Some(&id)));
    let who = row().key("crew-about-head").w_full().gap(14.0).items_center().child(face).child(words);
    if phone {
        // Beside a face and a name there is no room for the button's words.
        return col().w_full().gap(14.0).items_stretch().child(who).child(row().w_full().child(edit));
    }
    who.child(edit.shrink_by(0.0))
}

/// The strip starts a tab's own side room before the column, so its words start with the page's,
/// and its hairline is as wide as the column. On a phone the tabs stand close enough that the start of
/// the sixth is in view and says that there is more.
fn tabs(s: &State, t: &Tokens, phone: bool) -> El {
    let c = &t.colors;
    let (side, gap, fade) = if phone { (6.0, 0.0, 16.0) } else { (12.0, 2.0, 24.0) };
    let high = if phone { 44.0 } else { 36.0 };
    let mut strip = row()
        .key(TABS)
        .role("tablist")
        .label("About")
        .h(high)
        .gap(gap)
        .ml(-side)
        .mr(-side)
        .scroll_x()
        .scroll_edge_fade(fade)
        // More than fits: whatever tab is brought into view stands in the middle.
        .scroll_margin(COLUMN);
    for tab in AboutTab::ALL {
        let on = s.crew_ui.about_tab == tab;
        let mut item = row()
            .key(tab.key())
            .role("tab")
            .label(tab.label())
            .checked(on)
            .focusable(true)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .h(high)
            .px(side)
            .shrink_by(0.0)
            .center()
            .radius(6.0)
            .child(
                text(tab.label())
                    .font(sans(if phone { 15.0 } else { 12.0 }, if on { 500.0 } else { 400.0 }, if phone { 20.0 } else { 16.0 }))
                    .color(if on { c.foreground } else { c.muted_foreground })
                    .single_line(),
            );
        if on {
            item = item.child(
                el().pin(Some(side), None, Some(side), Some(0.0)).h(1.5).radius(1.0).fill(c.foreground).a11y_hidden(),
            );
        }
        strip = strip.child(item.on_press(move |s: &mut State| s.select_about_tab(tab)));
    }
    col()
        .key("crew-about-tabs-line")
        .w_full()
        .items_stretch()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(strip)
}
