//! The Memory tab: what the member remembers, with add and remove through the host memory
//! commands, then the folder card linking ROLE.md and MEMORY.md into Code.

use model::crew::{self, CrewMemberView};
use rune::{El, col, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::FieldMenu;
use ui::settings::{card, empty_state};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;

use crate::crew::about_state::{MEMORY_UNSUPPORTED, MemoryStatus};
use super::{folder_actions_offered, folder_label, member_file_path, member_home_path, section_meta};

pub(super) fn sections(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Vec<El> {
    let count = match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => view.notes.len().to_string(),
        _ => String::new(),
    };
    vec![
        section_meta(
            t,
            "crew-memory-what",
            &format!("What {} remembers", m.name),
            &count,
            &format!("{} adds to this as they learn. Remove anything that's wrong and they stop using it.", m.name),
            vec![memory_body(s, t, m, phone)],
        ),
        section_meta(
            t,
            "crew-memory-folder",
            &format!("{}'s folder", m.name),
            "",
            "Plain files on this computer.",
            vec![folder_card(s, t, m)],
        ),
    ]
}

fn memory_body(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    match &s.crew_ui.memory.status {
        MemoryStatus::Unsupported => empty_state(
            t,
            "crew-memory-unsupported",
            "Brain",
            MEMORY_UNSUPPORTED,
            "Update the server this client connects to, then try again.",
            None,
        ),
        MemoryStatus::Error(message) => empty_state(
            t,
            "crew-memory-error",
            "AlertTriangle",
            "Could not read the memory",
            message,
            Some(
                Button::new("Try again")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("crew-memory-retry")
                    .min_h(32.0)
                    .on_press(|s: &mut State| s.retry_about_memory()),
            ),
        ),
        MemoryStatus::Ready(view) => ready_card(s, t, m, view.clone(), phone),
        _ => card(
            t,
            "crew-memory-loading-card",
            vec![row()
                .key("crew-memory-loading")
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(
                    text("Loading the memory…")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                )],
        ),
    }
}

fn ready_card(s: &State, t: &'static Tokens, m: &CrewMemberView, view: crew::MemoryView, phone: bool) -> El {
    // The host refuses every memory edit while the file is truncated, so do not offer one.
    let pending = s.crew.read_only || s.crew_ui.memory.pending.is_some() || view.truncated;
    let now_ms = crate::ids::now_ms();
    let (shown, hidden) = crew::visible_memory_notes(&view.notes, s.crew_ui.memory.show_all);
    let mut rows: Vec<El> = Vec::new();
    if view.notes.is_empty() {
        rows.push(
            row()
                .key("crew-memory-empty")
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(
                    text(format!("Nothing yet. {} learns from the work you do together.", m.name))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        );
    }
    for note in shown {
        rows.push(note_row(t, m, note, pending, now_ms));
    }
    rows.push(add_row(s, t, m, pending, phone, hidden));
    if let Some(error) = &s.crew_ui.memory.add_error {
        rows.push(
            row()
                .key("crew-memory-add-error")
                .w_full()
                .px(16.0)
                .pb(10.0)
                .child(
                    text(error.clone())
                        .role("alert")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.destructive)
                        .wrap(),
                ),
        );
    }
    if view.truncated {
        rows.push(
            row()
                .key("crew-memory-truncated")
                .w_full()
                .px(16.0)
                .py(8.0)
                .child(
                    text("Showing the newest part of MEMORY.md. Open it in Code to trim it.")
                        .font(sans(11.0, 400.0, 16.0))
                        .color(t.colors.warning)
                        .wrap(),
                ),
        );
    }
    card(t, "crew-memory-card", rows)
}

fn note_row(t: &'static Tokens, m: &CrewMemberView, note: &crew::MemoryNote, pending: bool, now_ms: f64) -> El {
    let member = m.id.clone();
    let note_id = note.id.clone();
    let remove_id = note.id.clone();
    let mut r = row()
        .key(format!("crew-memory-note-{note_id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(
            text(note.text.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    let date = note_date(note.added_at, now_ms);
    if !date.is_empty() {
        r = r.child(
            text(date)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .single_line(),
        );
    }
    r.child(
        Button::icon_only(&i::X, format!("Remove this memory of {}", m.name), ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .disabled(pending)
            .build(t)
            .key(format!("crew-memory-remove-{note_id}"))
            .min_w(28.0)
            .min_h(28.0)
            .on_press(move |s: &mut State| s.remove_about_memory(&member, &remove_id)),
    )
}

/// "Today", "Yesterday" or the short date, in the user's zone.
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
        crate::ids::short_date(ms, now_ms)
    }
}

/// The add row: one line in, Enter or the button adds it through the host.
fn add_row(s: &State, t: &'static Tokens, m: &CrewMemberView, pending: bool, phone: bool, hidden: usize) -> El {
    let id = m.id.clone();
    let field = Input::new(&s.crew_ui.memory.add)
        .label(format!("Tell {} something to remember", m.name))
        .placeholder(format!("Tell {} something to remember", m.name))
        .coarse(phone)
        .disabled(pending)
        .build(t)
        .key("crew-memory-add")
        .w_full()
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.memory.add)
        .on_submit(move |s: &mut State, _tx: &mut rune::Tx| s.add_about_memory(&id));
    let mut out = row()
        .key("crew-memory-add-row")
        .w_full()
        .px(16.0)
        .py(10.0)
        .gap(10.0)
        .items_center()
        .child(rune::icon(&i::PLUS, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(field.grow(1.0).min_w(0.0));
    if hidden > 0 {
        out = out.child(
            row()
                .key("crew-memory-more")
                .role("button")
                .label(format!("Show {hidden} more"))
                .focusable(true)
                .min_h(if phone { 44.0 } else { 28.0 })
                .px(4.0)
                .items_center()
                .hover(t.colors.row_hover)
                .child(
                    text(format!("Show {hidden} more"))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .single_line(),
                )
                .on_press(|s: &mut State| s.crew_ui.memory.show_all = true),
        );
    }
    out
}

/// One pressable file row of the folder card; the press opens the file in a Code editor tab.
fn file_row(t: &'static Tokens, key: String, glyph: &'static rune::Icon, title: &str, detail: String, path: Option<String>) -> El {
    let mut words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(title.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground),
        );
    if !detail.is_empty() {
        words = words.child(
            text(detail)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate(),
        );
    }
    let mut r = row()
        .key(key)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(rune::icon(glyph, 16.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(words);
    if let Some(path) = path {
        r = r
            .child(rune::icon(&i::CHEVRON_RIGHT, 14.0).color(t.colors.muted_foreground).a11y_hidden())
            .role("button")
            .label(format!("Open {title} in Code"))
            .focusable(true)
            .hover(t.colors.row_hover)
            .on_press(move |s: &mut State| super::open_path_in_code(s, &path));
    }
    r
}

fn folder_card(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let home = member_home_path(s, m);
    let missing = || format!("Open {}'s chat once to load the folder", m.name);
    let role_path = home.as_ref().map(|h| member_file_path(h, "ROLE.md"));
    let memory_file = match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => view.file.clone(),
        _ => "MEMORY.md".to_owned(),
    };
    let memory_path = home.as_ref().map(|h| member_file_path(h, &memory_file));
    let notes = match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => format!(" · {} notes", view.notes.len()),
        _ => String::new(),
    };
    let mut rows = vec![
        file_row(
            t,
            "crew-memory-file-role".into(),
            &i::FILE,
            "Job",
            if home.is_some() { "ROLE.md".to_owned() } else { missing() },
            role_path,
        ),
        file_row(
            t,
            "crew-memory-file-memory".into(),
            &i::BRAIN,
            "Memory",
            if home.is_some() {
                format!("MEMORY.md{notes}")
            } else {
                String::new()
            },
            memory_path,
        ),
    ];
    let mut actions = row()
        .key("crew-memory-folder-actions")
        .w_full()
        .px(16.0)
        .py(10.0)
        .gap(8.0)
        .items_center()
        .justify_end();
    if let (Some(home), true) = (&home, folder_actions_offered(s)) {
        let path = home.clone();
        actions = actions.child(
            Button::new(folder_label())
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key("crew-memory-show-folder")
                .min_h(28.0)
                .on_press(move |s: &mut State| crate::explorer_host::reveal(s, &path)),
        );
    }
    let member = m.id.clone();
    rows.push(actions.child(
        Button::new("Open in Code")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .icon(&i::FILE_CODE)
            .build(t)
            .key("crew-memory-open-in-code")
            .min_h(28.0)
            .on_press(move |s: &mut State| super::open_member_in_code(s, &member)),
    ));
    card(t, "crew-memory-folder-card", rows)
}
