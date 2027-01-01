//! The Memory tab: what a member remembers, with add and remove, then what is in the member's own
//! folder: the job, the memory and the files made there.

use model::crew::{self, CrewMemberView};
use model::crew_remembered::origin_of_several;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::FieldMenu;
use ui::settings::{Heading, card};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::crew::about_folder::Entry;
use crate::crew::about_state::{AboutTab, MemoryStatus};
use crate::crew::form_rows::pressed;
use crate::crew::{local_time, memory_tidy};

use super::rows::{blank, button, detail, leads, older, part, part_with, says, shell, words};
use super::{files, folder_actions_offered, folder_label, member_file_path, member_home_path};

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let name = &m.name;
    let count = |many: Option<usize>| many.filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default();
    let home = member_home_path(s, m);
    let made = home.as_deref().and_then(|home| s.crew_ui.folder.of(home));
    vec![
        part_with(
            t,
            phone,
            "crew-memory-what",
            Heading {
                title: &format!("What {name} remembers"),
                meta: &count(notes(s)),
                description: &format!("{name} adds to this along the way. Remove anything that's wrong and {name} stops using it."),
            },
            memory_tidy::ask(s, t, m, phone),
            vec![memory_body(s, t, m, phone)],
        ),
        part(
            t,
            phone,
            "crew-memory-folder",
            &format!("{name}'s folder"),
            &count(made.map(<[Entry]>::len)),
            &format!("What {name} keeps on your computer."),
            vec![folder_card(s, t, m, home.as_deref(), made, phone, layer)],
        ),
    ]
}

/// How many notes there are, once they were read.
fn notes(s: &State) -> Option<usize> {
    if let MemoryStatus::Ready(view) = &s.crew_ui.memory.status { Some(view.notes.len()) } else { None }
}

fn memory_body(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let again = |label| button(t, "crew-memory-retry", label, phone, false, State::retry_about_memory);
    match &s.crew_ui.memory.status {
        MemoryStatus::Unsupported => {
            let it = format!("see what {} remembers", m.name);
            older(s, t, "crew-memory-unsupported", &i::BRAIN, &it, phone, again("Check again"))
        }
        MemoryStatus::Error(why) => {
            let why = if s.crew.detailed { why.as_str() } else { "Your computer did not answer." };
            let title = format!("Could not read what {} remembers", m.name);
            blank(t, "crew-memory-error", &i::ALERT_TRIANGLE, &title, why, phone, Some(again("Try again")))
        }
        MemoryStatus::Ready(view) => ready_card(s, t, m, view, phone),
        _ => card(t, "crew-memory-loading-card", vec![says(t, "crew-memory-loading", "Loading…", phone)]),
    }
}

fn ready_card(s: &State, t: &'static Tokens, m: &CrewMemberView, view: &crew::MemoryView, phone: bool) -> El {
    // The host refuses every edit of the file while it is truncated, so do not offer one.
    let pending = s.notes_busy() || view.truncated;
    let now_ms = crate::ids::now_ms();
    let (shown, hidden) = crew::visible_memory_notes(&view.notes, s.crew_ui.memory.show_all);
    let mut rows: Vec<El> = Vec::new();
    if view.notes.is_empty() {
        let none = format!("Nothing yet. {} learns from the work you do together.", m.name);
        rows.push(says(t, "crew-memory-empty", &none, phone));
    }
    let origins: Vec<Option<String>> = shown
        .iter()
        .map(|note| crate::crew::remembered::origin_words(s, m, note, now_ms as i64))
        .collect();
    let mut alike = 0;
    for (n, note) in shown.iter().enumerate() {
        alike += 1;
        // Notes that share where they come from say it once, under the last of them. One that a group
        // keeps to itself says it alone: its button is for this note only.
        let goes_on = note.only_in.is_empty() && origins[n].is_some() && origins.get(n + 1) == Some(&origins[n]);
        let origin = match &origins[n] {
            None => Origin::Unknown,
            Some(_) if goes_on => Origin::Below,
            Some(words) => Origin::Here(origin_of_several(words, alike)),
        };
        if !goes_on {
            alike = 0;
        }
        rows.push(note_row(s, t, m, note, origin, pending, now_ms, phone));
    }
    if view.truncated {
        let path = member_home_path(s, m).map(|home| member_file_path(&home, &view.file));
        rows.push(
            shell("crew-memory-truncated", phone)
                .child(
                    detail(t, "The list is too long, so only the newest notes are here. Make it shorter to add or remove any.", phone)
                        .color(t.colors.warning)
                        .max_lines(4)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(path.map(|path| {
                    button(t, "crew-memory-shorten", "Open in Code", phone, false, move |s| super::open_path_in_code(s, &path))
                })),
        );
    }
    rows.push(add_row(s, t, m, pending, phone, hidden));
    if let Some(error) = &s.crew_ui.memory.add_error {
        rows.push(
            shell("crew-memory-add-error", phone)
                .child(detail(t, error, phone).role("alert").color(t.colors.destructive).max_lines(4).grow(1.0).min_w(0.0)),
        );
    }
    card(t, "crew-memory-card", rows)
}

/// What the row of a note says of where it was learned.
enum Origin {
    /// Nobody knows, so it has its date.
    Unknown,
    /// A later note says it for this one too.
    Below,
    Here(String),
}

#[allow(clippy::too_many_arguments)]
fn note_row(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    note: &crew::MemoryNote,
    origin: Origin,
    pending: bool,
    now_ms: f64,
    phone: bool,
) -> El {
    let c = &t.colors;
    let look = crate::crew::talk::Look::new(t, phone);
    // The words under the note say when, too.
    let is_dated = note.from.is_some() && !matches!(origin, Origin::Unknown);
    let date = if is_dated { String::new() } else { note_date(note.added_at, now_ms) };
    let from = match origin {
        Origin::Here(words) => {
            let everywhere = (!note.only_in.is_empty()).then(|| use_everywhere(t, m, note, s.notes_busy(), phone));
            Some(crate::crew::remembered::origin(s, look, note, words, everywhere))
        }
        _ => None,
    };
    let (member, id) = (m.id.clone(), note.id.clone());
    let size = if phone { ButtonSize::IconLg } else { ButtonSize::IconXs };
    let remove = Button::icon_only(&i::X, format!("Remove \u{201c}{}\u{201d}", note.text), size)
        .variant(ButtonVariant::Ghost)
        .rest_ink(c.muted_foreground)
        .disabled(pending)
        .build(t)
        .key(format!("crew-memory-remove-{}", note.id));
    let remove = if phone { remove } else { remove.min_w(28.0).min_h(28.0) };
    shell(format!("crew-memory-note-{}", note.id), phone)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(note.text.clone())
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 22.0 } else { 18.0 }))
                        .color(c.foreground)
                        .wrap()
                        .min_w(0.0),
                )
                .children(from),
        )
        .children((!date.is_empty()).then(|| {
            text(date).font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 18.0)).color(c.muted_foreground).single_line()
        }))
        .child(pressed(remove, pending, move |s| s.remove_about_memory(&member, &id)))
}

/// Under a note that a group keeps to itself: from then on it counts in every chat.
fn use_everywhere(t: &'static Tokens, m: &CrewMemberView, note: &crew::MemoryNote, busy: bool, phone: bool) -> El {
    let (member, note_seen) = (m.id.clone(), note.clone());
    let button = Button::new("Use everywhere")
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(busy)
        .build(t)
        .label(format!("Use everywhere: \u{201c}{}\u{201d}", note.text))
        .shrink_by(0.0)
        .key(format!("crew-memory-everywhere-{}", note.id));
    // On a phone it stands under the words, and begins where they do.
    let button = if phone { button.ml(-16.0) } else { button };
    pressed(button, busy, move |s| s.use_note_everywhere(&member, &note_seen))
}

/// "Today", "Yesterday" or "8 Dec", in the user's zone.
fn note_date(added_at: Option<f64>, now_ms: f64) -> String {
    let Some(ms) = added_at.filter(|ms| ms.is_finite() && *ms > 0.0) else {
        return String::new();
    };
    let days = crate::ids::days(now_ms);
    if ms >= days.today {
        "Today".to_owned()
    } else if ms >= days.yesterday {
        "Yesterday".to_owned()
    } else {
        local_time::ended(ms as i64, now_ms as i64)
    }
}

/// The add row: one line in, Enter adds it.
fn add_row(s: &State, t: &'static Tokens, m: &CrewMemberView, pending: bool, phone: bool, hidden: usize) -> El {
    let id = m.id.clone();
    let hint = format!("Tell {} something to remember", m.name);
    let field = Input::new(&s.crew_ui.memory.add)
        // Beside "Show 57 more" a phone has no room for the whole sentence.
        .placeholder(if phone { "Add a note".to_owned() } else { hint.clone() })
        .label(hint)
        .coarse(phone)
        .disabled(pending)
        .build(t)
        .key("crew-memory-add")
        .w_full()
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.memory.add)
        .on_submit(move |s: &mut State, _tx: &mut rune::Tx| s.add_about_memory(&id));
    let more = (hidden > 0).then(|| {
        button(t, "crew-memory-more", &format!("Show {hidden} more"), phone, false, |s| s.crew_ui.memory.show_all = true)
    });
    shell("crew-memory-add-row", phone)
        .child(icon(&i::PLUS, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(field.grow(1.0).min_w(0.0))
        .children(more)
}

/// The folder in the person's words. The names of the files behind them are for Detailed.
fn folder_card(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    home: Option<&str>,
    made: Option<&[Entry]>,
    phone: bool,
    layer: &mut Vec<El>,
) -> El {
    // The arrows stand under those of the files, each of which has a "⋯" after it.
    let no_more = || made.is_none_or(|made| !made.is_empty()).then(|| files::no_more(phone));
    let file = if s.crew.detailed { "ROLE.md" } else { "" };
    let job = shell("crew-memory-file-role", phone).child(files::badge(t, "ROLE.md", false, phone)).child(words(t, "The job", file, phone));
    let job = leads(t, job, "The job", false, |s| s.select_about_tab(AboutTab::Job)).children(no_more());
    let mut rows = vec![job];
    // The notes are a list above, so only the file is worth a row.
    if s.crew.detailed
        && let MemoryStatus::Ready(view) = &s.crew_ui.memory.status
    {
        let count = match view.notes.len() {
            1 => "1 note".to_owned(),
            n => format!("{n} notes"),
        };
        let remembers = format!("What {} remembers: {count}", m.name);
        let row = shell("crew-memory-file-memory", phone)
            .child(files::badge(t, "MEMORY.md", false, phone))
            .child(words(t, &remembers, "MEMORY.md", phone));
        let path = home.map(|home| member_file_path(home, &view.file));
        let row = match path {
            Some(path) => {
                leads(t, row, &format!("Open {remembers} in Code"), false, move |s| super::open_path_in_code(s, &path))
            }
            None => row,
        };
        rows.push(row.children(no_more()));
    }
    if let Some(entries) = made {
        rows.extend(files::rows(s, t, m, entries, phone, layer));
    }
    rows.extend(folder_actions(s, t, m, home, phone));
    card(t, "crew-memory-folder-card", rows)
}

/// The ways out to the whole folder, where there are any.
fn folder_actions(s: &State, t: &'static Tokens, m: &CrewMemberView, home: Option<&str>, phone: bool) -> Option<El> {
    let show = home.filter(|_| folder_actions_offered(s)).map(str::to_owned).map(|path| {
        button(t, "crew-memory-show-folder", folder_label(), phone, false, move |s| crate::explorer_host::reveal(s, &path))
    });
    let member = m.id.clone();
    let code = s.crew.detailed.then(|| {
        button(t, "crew-memory-open-in-code", "Open in Code", phone, false, move |s| super::open_member_in_code(s, &member))
    });
    if show.is_none() && code.is_none() {
        return None;
    }
    Some(row().key("crew-memory-folder-actions").w_full().px(16.0).py(10.0).gap(8.0).justify_end().children(show).children(code))
}
