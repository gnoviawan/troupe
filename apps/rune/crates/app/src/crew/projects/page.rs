//! Crew Settings → Projects: what the whole crew knows, with what goes on there.

use model::crew_folders::short_path;
use model::crew_projects::{FULL, MAX_PROJECTS, what_it_means};
use model::workspace::canonical_path;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::settings::card;
use ui::type_::sans;
use ui::{ButtonSize, ThinBar as _};

use super::{Chats, sheet};
use crate::State;
use crate::crew::about::does_not_ask;
use crate::crew::about::where_rows::{adds, drops, room};
use crate::crew::apps_view::{quiet, words};
use crate::crew::approval_settings_view::line;
use crate::crew::form_rows::pressed;
use crate::crew::member_view::{how_to_update, older_words};
use crate::crew::page::Page;

/// What the crew calls a project that is on no list any more. The computer has only its id.
pub(in crate::crew) const UNNAMED: &str = "A project you picked";
const NONE: &str = "None yet. Your crew doesn't know what goes on in Code.";
const WHAT: &str = "Your crew knows what goes on in these.";

/// One project as its rows say it.
pub(super) struct Known {
    pub name: String,
    pub path: Option<String>,
    pub now: Option<String>,
    /// Something there waits for the person.
    pub waits: bool,
    /// Whether Code can open it.
    pub opens: bool,
}

pub(super) fn known(s: &State, id: &str, chats: Option<&Chats>) -> Known {
    let projects = &s.session.projects.store;
    let coming = !s.crew_knows(id);
    let adding = || Some("Adding…".to_owned());
    if let Some(p) = projects.projects.iter().find(|p| p.id == id) {
        let archived = p.is_archived == Some(true);
        let now = match (coming, archived) {
            (true, _) => adding(),
            (false, true) => Some("Archived in Code".to_owned()),
            (false, false) if p.path.is_none() => Some("It has no folder here".to_owned()),
            (false, false) => s.project_now_words(chats),
        };
        let waits = !coming && !archived && chats.is_some_and(|chats| chats.goes.needs_you > 0);
        return Known { name: p.name.clone(), path: p.path.as_deref().map(canonical_path), now, waits, opens: !archived };
    }
    if let Some(folder) = s.crew_ui.projects.making.iter().find(|folder| folder.id == id) {
        let now = if coming { adding() } else { s.project_now_words(chats) };
        return Known { name: folder.name.clone(), path: Some(canonical_path(&folder.path)), now, waits: false, opens: false };
    }
    let gone = if projects.is_loaded { "Not in Troupe any more" } else { "Loading…" };
    Known { name: UNNAMED.to_owned(), path: None, now: Some(gone.to_owned()), waits: false, opens: false }
}

pub(in crate::crew) fn pane(s: &State, t: &'static Tokens, phone: bool) -> Page {
    let c = &t.colors;
    let mut page = col().w_full().max_w(900.0).gap(if phone { 12.0 } else { 16.0 });
    // An older computer tells the crew of none.
    let what = (s.crew.takes.projects.taken || !s.crew.loaded).then(|| quiet(t, phone, WHAT).wrap());
    if phone {
        page = page.mt(16.0).children(what);
    } else {
        let title = text("Projects").font(sans(22.0, 500.0, 28.0).tracking(-0.2)).color(c.foreground).role("heading");
        page = page.child(col().w_full().gap(4.0).child(title).children(what));
    }
    let scroller = col()
        .key("crew-projects-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(if phone { 16.0 } else { 56.0 })
        .pt(if phone { 0.0 } else { 24.0 })
        .pb(40.0)
        .child(page.children(body(s, t, phone)))
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .thin_bar(t);
    let page = Page::new("crew-projects-page").child(scroller);
    if phone { page } else { page.bar(crate::crew::settings_rail::top_bar(t)) }
}

fn body(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    if let Some(reason) = &s.crew.unavailable {
        return vec![crate::crew::member_view::unavailable(s, t, reason, phone)];
    }
    if !s.crew.loaded {
        return vec![card(t, "crew-projects-loading", vec![line(t, phone, "crew-projects-loading-line", "Loading your crew…")])];
    }
    if !s.crew.takes.projects.taken {
        let said = quiet(t, phone, older_words(s, "let your crew know your projects")).wrap();
        let how = how_to_update(t, if phone { ButtonSize::Touch } else { ButtonSize::Xs });
        let older = col().key("crew-projects-older").w_full().px(14.0).py(12.0).gap(8.0).items_start().child(said).child(how);
        return vec![card(t, "crew-projects-list", vec![older])];
    }
    let ids = s.crew_projects();
    let chats = s.project_chats();
    let mut rows: Vec<El> = ids.iter().map(|id| project_row(s, t, id, chats.get(id), phone)).collect();
    if ids.is_empty() {
        rows.push(line(t, phone, "crew-projects-none", NONE));
    }
    rows.extend(last_row(s, t, ids.len(), phone));
    let mut out = vec![card(t, "crew-projects-list", rows)];
    if !ids.is_empty() {
        out.push(means(s, t, phone));
    }
    out
}

/// What it is to be on the list, in one line.
fn means(s: &State, t: &'static Tokens, phone: bool) -> El {
    let free: Vec<&str> = s.crew.members.iter().filter(|m| does_not_ask(s, m)).map(|m| m.name.as_str()).collect();
    let everyone = free.len() == s.crew.members.len();
    // In a group that need not ask, its members do not.
    let groups = s.crew.groups.iter().filter(|group| !group.archived && group.approvals.as_deref() == Some("allowAll"));
    let unasked: Vec<&str> = free.into_iter().chain(groups.map(|group| group.name.as_str())).collect();
    let words_ = what_it_means(&unasked, everyone && !unasked.is_empty());
    quiet(t, phone, words_).wrap().key("crew-projects-means").px(if phone { 0.0 } else { 14.0 })
}

/// The way to add some, or why there is none here.
fn last_row(s: &State, t: &'static Tokens, have: usize, phone: bool) -> Option<El> {
    if s.crew.read_only {
        return None;
    }
    if let Some(why) = s.projects_from_elsewhere() {
        return Some(line(t, phone, "crew-projects-cannot", why));
    }
    if have >= MAX_PROJECTS {
        return Some(line(t, phone, "crew-projects-full", FULL));
    }
    let off = !s.can_add_projects();
    Some(pressed(adds(t, sheet::ADD, "Add projects", "Add projects your crew should know", phone, off), off, State::pick_crew_projects))
}

/// A press on the words opens the project in Code, and the ✕ takes it off the list.
fn project_row(s: &State, t: &'static Tokens, id: &str, chats: Option<&Chats>, phone: bool) -> El {
    let c = &t.colors;
    let Known { name, path, now, waits, opens } = known(s, id, chats);
    let side = if phone { 14.0 } else { 16.0 };
    let ink = if waits { c.foreground } else { c.muted_foreground };
    let label = format!("Open {name} in Code{}", now.as_deref().map(|now| format!(". {now}")).unwrap_or_default());
    let status = now.map(|now| text(now).key("now").font(words(phone, 400.0)).color(ink).role("status"));
    let about = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(name.clone()).font(words(phone, 500.0)).color(c.foreground).wrap())
        .children(path.as_deref().map(|path| quiet(t, phone, short_path(path, room(phone))).wrap()));
    let (about, beside) = if phone { (about.children(status.map(El::wrap)), None) } else { (about, status) };
    let about = match path {
        Some(path) => about.help(path),
        None => about,
    };
    let open = row()
        .key(format!("crew-project-open-{id}"))
        .grow(1.0)
        .min_w(0.0)
        .min_h(if phone { 60.0 } else { 50.0 })
        .pl(side)
        .pr(8.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(icon(&i::FOLDER, 16.0).color(c.muted_foreground).a11y_hidden())
        .child(about)
        .children(beside.map(|beside| beside.single_line().shrink_by(0.0)));
    let open = if opens {
        let project = id.to_owned();
        open.role("button")
            .label(label)
            .focusable(true)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .hover(c.row_hover)
            .press(c.row_hover)
            .on_press(move |s: &mut State| s.open_crew_project(&project))
    } else {
        open
    };
    let project = id.to_owned();
    let take = (!s.folders_locked()).then(|| {
        drops(t, &format!("crew-project-take-{id}"), &format!("Take {name} away"), phone, false)
            .on_press(move |s: &mut State| s.take_crew_project(&project))
    });
    row().key(format!("crew-project-{id}")).w_full().items_center().pr(if phone { 4.0 } else { 10.0 }).child(open).children(take)
}
