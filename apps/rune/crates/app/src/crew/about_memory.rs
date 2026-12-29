//! The Memory tab: what a member remembers, with add and remove, then what is in the member's own
//! folder: the job, the memory and the files made there.

use model::crew::{self, CrewMemberView};
use model::crew_remembered::origin_of_several;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::FieldMenu;
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::crew::about_folder::{Entry, changed_words};
use crate::crew::about_state::{AboutTab, MemoryStatus};
use crate::crew::form_rows::pressed;
use crate::crew::local_time;

use super::rows::{blank, button, detail, leads, older, part, says, shell, words};
use super::{folder_actions_offered, folder_label, member_file_path, member_home_path};

/// The files the folder card names. The rest is a press away.
const SHOWN_FILES: usize = 8;

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Vec<El> {
    let name = &m.name;
    let count = notes(s).filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default();
    vec![
        part(
            t,
            phone,
            "crew-memory-what",
            &format!("What {name} remembers"),
            &count,
            &format!("{name} adds to this along the way. Remove anything that's wrong and {name} stops using it."),
            vec![memory_body(s, t, m, phone)],
        ),
        part(
            t,
            phone,
            "crew-memory-folder",
            &format!("{name}'s folder"),
            "",
            &format!("What {name} keeps on your computer."),
            vec![folder_card(s, t, m, phone)],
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
            older(t, "crew-memory-unsupported", &i::BRAIN, &it, phone, again("Check again"))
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
    // The host refuses every memory edit while the file is truncated, so do not offer one.
    let pending = s.crew.read_only || s.crew_ui.memory.pending.is_some() || view.truncated;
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
    let look = crate::crew::talk::Look { t, phone };
    // The words under the note say when, too.
    let is_dated = note.from.is_some() && !matches!(origin, Origin::Unknown);
    let date = if is_dated { String::new() } else { note_date(note.added_at, now_ms) };
    let from = match origin {
        Origin::Here(words) => {
            let everywhere = (!note.only_in.is_empty()).then(|| use_everywhere(t, m, note, pending, phone));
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
fn use_everywhere(t: &'static Tokens, m: &CrewMemberView, note: &crew::MemoryNote, pending: bool, phone: bool) -> El {
    let (member, note_seen) = (m.id.clone(), note.clone());
    let button = Button::new("Use everywhere")
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(pending)
        .build(t)
        .label(format!("Use everywhere: \u{201c}{}\u{201d}", note.text))
        .shrink_by(0.0)
        .key(format!("crew-memory-everywhere-{}", note.id));
    // On a phone it stands under the words, and begins where they do.
    let button = if phone { button.ml(-16.0) } else { button };
    pressed(button, pending, move |s| s.use_note_everywhere(&member, &note_seen))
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
        .label(hint.clone())
        .placeholder(hint)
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

/// One row of the folder: its picture and its words.
fn item(t: &Tokens, key: impl Into<String>, glyph: &'static rune::Icon, name: &str, under: &str, phone: bool) -> El {
    shell(key, phone)
        .child(icon(glyph, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(words(t, name, under, phone))
}

/// The folder in the person's words. The names of the files behind them are for Detailed.
fn folder_card(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let home = member_home_path(s, m);
    let file = if s.crew.detailed { "ROLE.md" } else { "" };
    let job = item(t, "crew-memory-file-role", &i::FILE, "The job", file, phone);
    let mut rows = vec![leads(t, job, "The job", false, |s| s.select_about_tab(AboutTab::Job))];
    // The notes are a list above, so only the file is worth a row.
    if s.crew.detailed
        && let MemoryStatus::Ready(view) = &s.crew_ui.memory.status
    {
        let count = match view.notes.len() {
            1 => "1 note".to_owned(),
            n => format!("{n} notes"),
        };
        let words = format!("What {} remembers: {count}", m.name);
        let row = item(t, "crew-memory-file-memory", &i::BRAIN, &words, "MEMORY.md", phone);
        let path = home.as_ref().map(|home| member_file_path(home, &view.file));
        rows.push(match path {
            Some(path) => leads(t, row, &format!("Open {words} in Code"), false, move |s| super::open_path_in_code(s, &path)),
            None => row,
        });
    }
    if let Some(entries) = home.as_deref().and_then(|home| s.crew_ui.folder.of(home)) {
        rows.extend(files(s, t, m, entries, phone));
    }
    rows.extend(folder_actions(s, t, m, home, phone));
    card(t, "crew-memory-folder-card", rows)
}

/// The files the member made, newest first. Troupe's own list, so it is there without a shell.
fn files(s: &State, t: &'static Tokens, m: &CrewMemberView, entries: &[Entry], phone: bool) -> Vec<El> {
    if entries.is_empty() {
        return vec![item(t, "crew-memory-files-none", &i::FOLDER, &format!("Files {} made: none yet", m.name), "", phone)];
    }
    let now = crate::ids::now_ms();
    let native = folder_actions_offered(s);
    let mut rows: Vec<El> = Vec::new();
    for (n, entry) in entries.iter().take(SHOWN_FILES).enumerate() {
        let glyph = if entry.dir { &i::FOLDER } else { &i::FILE };
        let under = changed_words(entry.changed, now).map(|words| words.replacen('c', "C", 1)).unwrap_or_default();
        let row = item(t, format!("crew-memory-made-{n}"), glyph, &entry.name, &under, phone);
        let (path, dir) = (entry.path.clone(), entry.dir);
        rows.push(if dir && !native {
            row
        } else {
            leads(t, row, &format!("Open {}", entry.name), false, move |s| {
                if dir {
                    crate::explorer_host::reveal(s, &path);
                } else {
                    super::open_path_in_code(s, &path);
                }
            })
        });
    }
    let rest = entries.len().saturating_sub(SHOWN_FILES);
    if rest > 0 {
        rows.push(says(t, "crew-memory-files-more", &format!("And {rest} more"), phone));
    }
    rows
}

/// The ways out to the whole folder, where there are any.
fn folder_actions(s: &State, t: &'static Tokens, m: &CrewMemberView, home: Option<String>, phone: bool) -> Option<El> {
    let show = home.filter(|_| folder_actions_offered(s)).map(|path| {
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
