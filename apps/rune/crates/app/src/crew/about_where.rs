//! "Where Bima works" on About's Job tab: the teammate's own folder, the projects and the folders a
//! person gave, and what it means that they are here. A computer that takes no folders has the older
//! card of `about_job`.

use model::crew::CrewMemberView;
use model::crew_asks::acts_unasked;
use model::crew_folders::{CrewFolder, FULL, FileChanges, MAX_FOLDERS, folder_name, short_path, what_it_means};
use model::new_project::picker::host_os;
use rune::{El, el, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::job::{home_row, project_open, shared};
use super::rows::{part, says};
use super::where_rows::{self as rows, Place, plus, quiet, room};
use super::{folder_actions_offered, folder_label};
use crate::State;
use crate::crew::projects::UNNAMED;
use crate::explorer_host;
use crate::new_project::PickFor;

/// Overlay key of the "+ Project" menu.
const PROJECT_MENU: &str = "crew-about-project-menu";
const ADD_PROJECT: &str = "crew-about-project-add";
const ADD_FOLDER: &str = "crew-about-folder-add";
const NOT_THERE: &str = "Not there right now";

pub(super) fn section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> El {
    // What the whole crew knows, this teammate knows too, so it stands here once.
    let everyones = s.everyones_projects();
    let mut projects = shared(m);
    projects.retain(|id| !everyones.contains(id));
    let folders = s.folders_of(&m.id);
    let coming = s.folder_coming(&m.id);
    let given = !everyones.is_empty() || !projects.is_empty() || !folders.is_empty();
    let mut out = vec![home_row(s, t, m, phone)];
    out.extend(everyones.iter().map(|id| project(s, t, m, id, true, phone, layer)));
    out.extend(projects.iter().map(|id| project(s, t, m, id, false, phone, layer)));
    out.extend(folders.iter().map(|folder| given_folder(s, t, m, folder, phone, layer)));
    let new = coming.filter(|coming| coming.at.is_none()).map(|coming| {
        let status = if asks_first(s) { "Adding… Your computer may ask you first." } else { "Adding…" };
        // As wide as the ✕ that a refusal has here.
        let no_way_out = el().w(if phone { 44.0 } else { 24.0 }).shrink_by(0.0).a11y_hidden();
        new_row(coming.path).status(status).tail(no_way_out).row(t, phone)
    });
    out.extend(new.or_else(|| refused_row(s, t, m, phone)));
    let known: Vec<String> = everyones.into_iter().chain(projects).collect();
    out.extend(add_rows(s, t, m, &known, folders.len(), phone));
    if s.overlays.is_open(PROJECT_MENU) {
        let id = m.id.clone();
        rows::project_menu(s, t, PROJECT_MENU, ADD_PROJECT, &known, phone, layer, move |s, project| {
            s.toggle_member_list(&id, "worksIn", project, true);
        });
    }
    let means = what_it_means(&m.name, given, changes_files(s, m), rows::computer(s));
    let means = text(means)
        .key("crew-about-where-means")
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 22.0 } else { 18.0 }))
        .color(t.colors.muted_foreground)
        .wrap();
    part(t, phone, "crew-about-where", &format!("Where {} works", m.name), "", "", vec![card(t, "crew-about-works-card", out), means])
}

/// What the teammate does with a file there. "Just do it" and a rule are the person's own word.
fn changes_files(s: &State, m: &CrewMemberView) -> FileChanges {
    let rules = &s.crew_ui.approval_settings.rules;
    if m.just_does_it() || rules.iter().any(|rule| rule.member_id == m.id && rule.changes_files_anywhere()) {
        FileChanges::AsYouChose
    } else if acts_unasked(s.crew.asks.as_ref(), m) {
        FileChanges::Unasked
    } else {
        FileChanges::AskedFirst
    }
}

/// Whether the teammate may change a file in such a place without a question.
pub(in crate::crew) fn does_not_ask(s: &State, m: &CrewMemberView) -> bool {
    changes_files(s, m) != FileChanges::AskedFirst
}

/// Whether the crew's computer asks the person at it before a program opens some of the folders.
fn asks_first(s: &State) -> bool {
    s.session.composer.selector.acp_catalog.as_ref().and_then(host_os) == Some("macos")
}

fn new_row(path: &str) -> Place {
    Place::new("crew-about-folder-new".to_owned(), &folder_name(path)).path(path).holds_a_refusal()
}

/// A folder that was picked and that the computer would not take. The person puts it away.
fn refused_row(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Option<El> {
    let refused = s.crew_ui.folders.refused(&m.id).filter(|refused| refused.at.is_none())?;
    let away = rows::drops(t, "crew-about-folder-put-away", "Put this away", phone, false);
    let away = away.on_press(|s: &mut State| s.crew_ui.folders.put_away());
    Some(new_row(&refused.path).status(&refused.words).refused().tail(away).row(t, phone))
}

fn given_folder(s: &State, t: &'static Tokens, m: &CrewMemberView, folder: &CrewFolder, phone: bool, layer: &mut Vec<El>) -> El {
    let ui = &s.crew_ui.folders;
    let coming = s.folder_coming(&m.id).is_some_and(|coming| coming.at == Some(folder.id.as_str()));
    let refused = ui.refused(&m.id).filter(|refused| refused.at.as_deref() == Some(folder.id.as_str()));
    let path = short_path(&folder.path, room(phone));
    let mut place = Place::new(format!("crew-about-folder-{}", folder.id), &folder.name).path(&folder.path);
    if coming || ui.is_last(&m.id, &folder.id) {
        place = place.holds_a_refusal();
    }
    place = if coming {
        place.detail(path).status("Adding…")
    } else if let Some(refused) = refused {
        place.status(&refused.words).refused()
    } else if folder.missing {
        place.detail(path).status(NOT_THERE)
    } else if ui.found(&m.id, &folder.id) {
        place.status(&format!("Already one of {}'s folders", m.name))
    } else {
        place.detail(path)
    };
    let mut items = Vec::new();
    if folder.missing && s.folders_from_elsewhere().is_none() && !s.folders_locked() {
        let pick_for = PickFor::TeammateFolder { member: m.id.clone(), instead: Some(folder.id.clone()) };
        let free = s.folder_coming(&m.id).is_none();
        items.push((MenuItem::new("Choose again").icon(&i::FOLDER_INPUT).disabled(!free), Does::Pick(pick_for)));
    }
    if !folder.missing && folder_actions_offered(s) {
        items.push((MenuItem::new(folder_label()).icon(&i::FOLDER_OPEN), Does::Show(folder.path.clone())));
    }
    if !phone {
        items.push((MenuItem::new("Copy path").icon(&i::COPY), Does::Copy(folder.path.clone())));
    }
    if !s.folders_locked() {
        let (member, id) = (m.id.clone(), folder.id.clone());
        items.push((MenuItem::new("Take away").icon(&i::CIRCLE_MINUS).disabled(coming), Does::TakeFolder(member, id)));
    }
    place.tail_if(more(s, t, &folder.id, &folder.name, items, phone, layer)).row(t, phone)
}

/// One of the person's projects. Its own page of folders is in Code, so "Open" stays beside the menu.
/// One of `everyone` is changed on the page that has those.
fn project(s: &State, t: &'static Tokens, m: &CrewMemberView, id: &str, everyone: bool, phone: bool, layer: &mut Vec<El>) -> El {
    let project = s.session.projects.store.projects.iter().find(|p| p.id == id);
    let path = project.and_then(|p| p.path.as_deref()).map(model::workspace::canonical_path);
    let name = if everyone && project.is_none() { UNNAMED.to_owned() } else { rows::project_name(s, id) };
    let mut place = Place::new(format!("crew-about-work-{id}"), &name);
    let detail = match (&path, project) {
        (Some(path), _) => short_path(path, room(phone)),
        (None, Some(_)) => "This project has no folder here".to_owned(),
        (None, None) if everyone && s.session.projects.store.is_loaded => "Not in Troupe any more".to_owned(),
        (None, None) => "Not on your computer".to_owned(),
    };
    if let Some(path) = &path {
        place = place.path(path);
    }
    place = place.detail(if everyone { format!("Everyone{}{detail}", if phone { "\n" } else { " · " }) } else { detail });
    let mut items = Vec::new();
    if let Some(path) = path.clone().filter(|_| !phone) {
        items.push((MenuItem::new("Copy path").icon(&i::COPY), Does::Copy(path)));
    }
    if everyone {
        items.push((MenuItem::new(s.app_words("Open Projects")).icon(&i::USERS), Does::Everyones));
    } else if !s.folders_locked() {
        let take = MenuItem::new("Take away").icon(&i::CIRCLE_MINUS).disabled(s.crew_ui.mutation_pending);
        items.push((take, Does::TakeProject(m.id.clone(), id.to_owned())));
    }
    let open = path.map(|path| project_open(s, t, id, path, phone));
    place.tail_if(open).tail_if(more(s, t, id, &name, items, phone, layer)).row(t, phone)
}

/// What a row of the "⋯" menu does.
#[derive(Clone)]
enum Does {
    Pick(PickFor),
    Show(String),
    Copy(String),
    TakeFolder(String, String),
    TakeProject(String, String),
    /// The page with what the whole crew knows.
    Everyones,
}

/// "⋯" and its menu. None when there is nothing to do.
fn more(s: &State, t: &'static Tokens, id: &str, name: &str, items: Vec<(MenuItem, Does)>, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if items.is_empty() {
        return None;
    }
    let key = format!("crew-about-where-menu-{id}");
    let anchor = format!("crew-about-where-more-{id}");
    if s.overlays.is_open(&key) {
        let close = key.clone();
        let mut menu = Menu::new(key.clone())
            .name(name)
            .touch(phone)
            .open(true)
            .placement(Placement::BottomEnd)
            .on_close(move |s: &mut State| s.close(&close));
        for (item, does) in items {
            let close = key.clone();
            menu = menu.item(item.on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
                s.close(&close);
                match does.clone() {
                    Does::Pick(pick_for) => s.browse_folder(pick_for, tx),
                    Does::Show(path) => explorer_host::reveal(s, &path),
                    // The menu closes, so no button is left to show the tick.
                    Does::Copy(path) => {
                        tx.copy(path.clone());
                        s.toasts.push(s.now, ui::overlay::ToastKind::Success, "Path copied", Some(&path));
                    }
                    Does::TakeFolder(member, id) => s.take_folder_away(&member, &id),
                    Does::TakeProject(member, id) => s.take_project_away(&member, &id),
                    Does::Everyones => s.open_crew_projects(),
                }
            }));
        }
        menu.overlay(t, layer, &anchor);
    }
    let button = Button::icon_only(&i::MORE_HORIZONTAL, format!("More for {name}"), if phone { ButtonSize::IconLg } else { ButtonSize::IconXs })
        .variant(ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .build(t)
        .key(anchor)
        .shrink_by(0.0)
        .on_press(move |s: &mut State| s.overlays.open(key.clone()));
    Some(button)
}

/// The last rows: the ways to add one, or why there is none here.
fn add_rows(s: &State, t: &'static Tokens, m: &CrewMemberView, projects: &[String], have: usize, phone: bool) -> Vec<El> {
    if s.crew.read_only {
        return Vec::new();
    }
    if let Some(why) = s.folders_from_elsewhere() {
        return vec![says(t, "crew-about-folders-cannot", why, phone)];
    }
    let off = s.folders_locked() || s.folder_coming(&m.id).is_some();
    let no_project = s.folders_locked() || s.crew_ui.mutation_pending;
    let some_left = !rows::projects_left(s, projects).is_empty();
    let full = have >= MAX_FOLDERS;
    let pick_for = PickFor::TeammateFolder { member: m.id.clone(), instead: None };
    if s.in_crew() {
        let project = some_left.then(|| {
            let said = format!("Add a project for {}", m.name);
            let line = rows::adds(t, ADD_PROJECT, "Add a project", &said, phone, no_project);
            rows::menu_opener(line.expanded(s.overlays.is_open(PROJECT_MENU)), PROJECT_MENU, no_project)
        });
        let folder = if full {
            says(t, "crew-about-folders-full", FULL, phone)
        } else {
            let said = format!("Add a folder for {}", m.name);
            rows::picks(rows::adds(t, ADD_FOLDER, "Add a folder", &said, phone, off), off, pick_for)
        };
        return project.into_iter().chain([folder]).collect();
    }
    let mut buttons = Vec::new();
    if some_left {
        let said = format!("Pick a project {} works in", m.name);
        let button = plus(t, ADD_PROJECT, "Project", &said, phone, no_project).expanded(s.overlays.is_open(PROJECT_MENU));
        buttons.push(rows::menu_opener(button, PROJECT_MENU, no_project));
    }
    if full {
        buttons.push(quiet(t, FULL, phone).key("crew-about-folders-full").shrink().min_w(0.0));
    } else {
        let button = plus(t, ADD_FOLDER, "Folder", &format!("Pick a folder {} works in", m.name), phone, off);
        buttons.push(rows::picks(button, off, pick_for));
    }
    vec![rows::adding("crew-about-where-add", phone, buttons)]
}

#[cfg(test)]
#[path = "about_where_tests.rs"]
mod tests;
