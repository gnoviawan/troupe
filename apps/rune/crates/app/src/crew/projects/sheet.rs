//! "Add projects": the projects of Code with a tick each, and a folder that becomes one. A dialog on a
//! wide window, a sheet on a phone. The folder picker stands over it.

use model::crew_folders::short_path;
use model::crew_projects::MAX_PROJECTS;
use rune::{El, ScrollSpec, TextEdit, col, row, text};
use theme::Tokens;
use ui::git::checkbox;
use ui::overlay::{Dialog, FieldMenu as _};
use ui::settings::card;
use ui::{Button, ButtonSize, ButtonVariant, Input, ThinBar as _};

use crate::State;
use crate::crew::about::where_rows::{adds, picks, room};
use crate::crew::apps_view::{quiet, words};
use crate::crew::approval_settings_view::line;
use crate::crew::form_rows::{phone_form, pressed};
use crate::new_project::PickFor;

/// Overlay key of the sheet.
pub(super) const KEY: &str = "crew-projects-add";
/// The row of a page that opens it.
pub(super) const ADD: &str = "crew-projects-add-open";
const TITLE: &str = "Add projects";
const FOLDER: &str = "crew-projects-add-folder";
/// More projects than this have a search over them.
const LONG: usize = 8;
/// Six rows and a half, so that a long list is seen to go on.
const LIST: f32 = 286.0;

/// One that can get a tick.
struct Offered<'a> {
    id: &'a str,
    name: &'a str,
    path: &'a str,
}

/// `phone` is the window on a phone.
pub(in crate::crew) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    if !s.overlays.is_open(KEY) || !s.can_add_projects() {
        return;
    }
    let touch = phone.is_some();
    let picker = &s.crew_ui.projects.picker;
    let count = picker.picked.len();
    let label = match count {
        0 => "Add projects".to_owned(),
        1 => "Add 1 project".to_owned(),
        n => format!("Add {n} projects"),
    };
    let (height, size) = if touch { (44.0, ButtonSize::Touch) } else { (36.0, ButtonSize::Default) };
    let add = Button::new(label).size(size).disabled(count == 0).build(t).key("crew-projects-add-go").min_h(height);
    let add = pressed(add, count == 0, State::add_picked_projects);
    let close = |s: &mut State| s.close(KEY);
    let mut body = Vec::new();
    let (find, list) = list(s, t, touch);
    body.extend(find);
    body.push(list);
    match phone {
        Some(window) => phone_form(t, "crew-projects-sheet", TITLE, window, body, vec![add.w_full()], close, layer),
        None => {
            let mut dialog = Dialog::new("crew-projects-sheet", TITLE).width(520.0);
            for part in body {
                dialog = dialog.child(part);
            }
            let cancel = Button::new("Cancel").size(size).variant(ButtonVariant::Secondary).build(t).key("crew-projects-add-cancel").min_h(height);
            dialog.footer(cancel.on_press(close)).footer(add).open(true).on_close(close).build(t, layer);
        }
    }
}

/// The search over a long list, and the list with its last row, which picks a folder.
fn list(s: &State, t: &'static Tokens, touch: bool) -> (Option<El>, El) {
    let picker = &s.crew_ui.projects.picker;
    let folders = picker.folders.iter().map(|folder| Offered { id: &folder.id, name: &folder.name, path: &folder.path });
    let projects = s.projects_to_add().filter(|p| !picker.folders.iter().any(|folder| folder.id == p.id));
    let projects = projects.map(|p| Offered { id: &p.id, name: &p.name, path: p.path.as_deref().unwrap_or_default() });
    // A folder that was picked a moment ago stands first, where its tick is seen.
    let all: Vec<Offered<'_>> = folders.chain(projects).collect();
    let long = all.len() > LONG;
    let wanted = if long { picker.find.text.trim().to_lowercase() } else { String::new() };
    let found = |one: &&Offered<'_>| one.name.to_lowercase().contains(&wanted) || one.path.to_lowercase().contains(&wanted);
    let rows: Vec<El> = all.iter().filter(found).map(|one| offered_row(s, t, one, touch)).collect();
    let rows = if rows.is_empty() {
        let none = if !wanted.is_empty() {
            format!("No project matches \u{201c}{}\u{201d}.", picker.find.text.trim())
        } else if !s.session.projects.store.is_loaded {
            "Loading your projects…".to_owned()
        } else {
            "No other projects in Code. You can add a folder.".to_owned()
        };
        line(t, touch, "crew-projects-add-none", &none)
    } else {
        let list = col().key("crew-projects-add-list").role("group").label("Projects").w_full().py(4.0).children(rows);
        if touch { list } else { list.max_h(LIST).scroll(ScrollSpec { stick_bottom: false }).thin_bar(t) }
    };
    let full = s.projects_room() == 0;
    let folder = adds(t, FOLDER, "Add a folder", "Add a folder as a project", touch, full);
    let mut parts = vec![rows, picks(folder, full, PickFor::CrewProject)];
    // What is so now comes before what came of the last folder.
    let said = if full { Some(format!("That makes {MAX_PROJECTS}, as many as your crew can know.")) } else { picker.said.clone() };
    parts.extend(said.map(|said| line(t, touch, "crew-projects-add-said", &said).role("status")));
    let find = long.then(|| {
        Input::new(&picker.find)
            .label("Search your projects")
            .placeholder("Search")
            .coarse(touch)
            .build(t)
            .key("crew-projects-add-find")
            .on_edit_menu(edit_find)
    });
    (find, card(t, "crew-projects-add-card", parts))
}

fn edit_find(s: &mut State) -> &mut TextEdit {
    &mut s.crew_ui.projects.picker.find
}

/// The whole row is the tick.
fn offered_row(s: &State, t: &'static Tokens, one: &Offered<'_>, touch: bool) -> El {
    let c = &t.colors;
    let on = s.crew_ui.projects.picker.picked.iter().any(|id| id == one.id);
    let off = !on && s.projects_room() == 0;
    let about = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(text(one.name.to_owned()).font(words(touch, 500.0)).color(c.foreground).wrap())
        .child(quiet(t, touch, short_path(one.path, room(touch))).wrap());
    let id = one.id.to_owned();
    let out = row()
        .key(format!("crew-projects-pick-{}", one.id))
        .role("checkbox")
        .label(one.name.to_owned())
        .checked(on)
        .w_full()
        .min_h(44.0)
        .shrink_by(0.0)
        .px(14.0)
        .py(5.0)
        .gap(12.0)
        .items_center()
        .child(checkbox(t, on, off).a11y_hidden())
        .child(about);
    let out = if off {
        out.disabled(true).opacity(0.6)
    } else {
        out.focusable(true).focus_ring(2.0, -2.0, c.focus_ring).hover(c.row_hover).press(c.row_hover)
    };
    pressed(out, off, move |s| s.tick_project(&id))
}
