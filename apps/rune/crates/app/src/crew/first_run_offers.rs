//! The apps that suit the people just hired, on first run's last step: up to four of the shelf,
//! each with whom it is for and Add, over a quiet row to all apps. Add opens the dialog of the
//! Apps page over this one, and the page is still here when it closes.

use model::crew_apps::{SHELF, ShelfApp, fits};
use model::settings::mcp::Object;
use model::settings::mcp_catalog::Search;
use rune::{El, col, el, row};
use theme::Tokens;
use ui::{ButtonVariant, Spinner};

use super::about_rows::leads;
use super::app_shelf::{Standing, listing_of};
use super::apps_view::{button, tile};
use super::first_run::{Path, Step};
use super::first_run_apps::{app_row, nothing_yet};
use super::first_run_view::{named, note};
use crate::State;
use crate::mcp_install::For;

/// How many rows the step has at most.
const MOST: usize = 4;
const RULE: f32 = 0.5;

/// Whether the rows have a place on the page. A list that comes late moves no button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Room {
    /// The page opened without the list and with none on its way: it goes on without.
    #[default]
    None,
    /// The list was here when the page opened.
    Taken,
    /// It was on its way, so the page keeps the height of the rows for it.
    Kept,
}

fn row_height(phone: bool) -> f32 {
    if phone { 64.0 } else { 52.0 }
}

/// `count` rows with the lines between them.
fn height(count: usize, phone: bool) -> f32 {
    count as f32 * row_height(phone) + count.saturating_sub(1) as f32 * RULE
}

/// An app of the shelf, and the names of those whose job it suits.
type Suited = (&'static ShelfApp, String);

impl State {
    /// First run's last step is on screen.
    pub(super) fn first_run_apps_open(&self) -> bool {
        self.first_run.crew.path == Path::Crew(Step::Apps) && self.onboarding_shown()
    }

    /// The step opens: the apps are checked and the list is read, as on the Apps page.
    pub(super) fn first_run_apps_opened(&mut self) {
        self.crew_apps.shelf.opened();
        self.mcp_page_opened();
        if self.mcp_ui.catalog.search == Search::Failed {
            self.catalog_search();
        }
        self.crew_apps.room = match self.crew_shelf_standing() {
            Standing::Here => Room::Taken,
            Standing::Coming => Room::Kept,
            Standing::Away => Room::None,
        };
    }

    /// What suits the crew, in the shelf's order, whether or not this computer has it.
    fn suited_apps(&self) -> Vec<Suited> {
        let suited = SHELF.iter().filter_map(|app| {
            let whom: Vec<&str> = self.crew.members.iter().filter(|m| fits(app.listing, app.title, &m.job)).map(|m| m.name.as_str()).collect();
            (!whom.is_empty()).then(|| (app, whom.join(", ")))
        });
        suited.collect()
    }
}

/// A row of the list.
enum Slot<'a> {
    /// The app is in. It stays where its offer was.
    In(&'a Object),
    Offer(Suited),
}

/// The card's rows, or none where the step has only the apps that are in: the user had others
/// from before, or this device may add none.
pub(super) fn rows(s: &State, t: &'static Tokens, phone: bool) -> Option<Vec<El>> {
    let servers = s.mcp_servers();
    if !servers.iter().all(|server| SHELF.iter().any(|app| app.listing == listing_of(server))) {
        return None;
    }
    let suited = s.suited_apps();
    let expected = suited.len().min(MOST);
    let standing = s.crew_shelf_standing();
    let here = standing == Standing::Here && s.crew_apps.room != Room::None;
    let is_in = |app: &ShelfApp| servers.iter().find(|server| listing_of(server) == app.listing);
    let can_add = |app: &ShelfApp| here && s.crew_apps.shelf.rows.get(app.listing).is_some_and(|row| row.state == "installable");
    // An app that suits nobody here was added before, and it is shown all the same.
    let others = servers.iter().filter(|server| !suited.iter().any(|(app, _)| app.listing == listing_of(server))).map(Slot::In);
    let slots: Vec<Slot> = others
        .chain(suited.iter().filter_map(|(app, whom)| match is_in(app) {
            Some(server) => Some(Slot::In(server)),
            None => can_add(app).then(|| Slot::Offer((*app, whom.clone()))),
        }))
        .take(MOST.max(servers.len()))
        .collect();
    let kept = if s.crew_apps.room == Room::Kept { height(expected, phone) } else { 0.0 };
    if slots.is_empty() {
        let list = (kept > 0.0).then(|| no_list(s, t, standing, kept, phone));
        let compact = list.is_some();
        return Some(list.into_iter().chain([nothing_yet(t, phone, compact)]).collect());
    }
    // An app that is in has more to say than an offer, so its row can be taller.
    let left = (kept - height(slots.len(), phone)).max(0.0);
    let mut list = col().key("crew-apps-offers").w_full();
    for (at, slot) in slots.iter().enumerate() {
        if at > 0 {
            list = list.child(el().key(format!("line-{at}")).h(RULE).w_full().fill(t.colors.border).a11y_hidden());
        }
        list = list.child(match slot {
            Slot::In(server) => app_row(s, t, server, phone),
            Slot::Offer((app, whom)) => offer(s, t, app, whom, phone),
        });
    }
    Some(vec![list, all_apps(t, row_height(phone) + left, phone)])
}

/// The place of the rows while there are none.
fn no_list(s: &State, t: &'static Tokens, standing: Standing, height: f32, phone: bool) -> El {
    let line = match standing {
        Standing::Coming => "Looking for apps that suit your crew…",
        Standing::Here => "No apps to suggest for your crew right now.",
        Standing::Away => "Could not load the list of apps.",
    };
    let mut out = row().key("crew-apps-offers-none").role("status").w_full().min_h(height).px(14.0).gap(8.0).items_center();
    if standing == Standing::Coming {
        out = out.child(Spinner::new().size(12.0).decorative().build(t.colors.muted_foreground, false));
    }
    out = out.child(note(t, line, phone).grow(1.0).min_w(0.0));
    if s.mcp_ui.catalog.search == Search::Failed {
        out = out.child(button(t, "crew-apps-catalog-retry", "Try again", ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| s.catalog_search()));
    }
    out
}

fn offer(s: &State, t: &'static Tokens, app: &'static ShelfApp, whom: &str, phone: bool) -> El {
    let add = button(t, &format!("crew-app-add-{}", app.listing), "Add", ButtonVariant::Secondary, false, phone)
        .label(format!("Add {}", app.title))
        .on_press(move |s: &mut State| s.install_start_for(app.listing, For::Crew));
    row()
        .key(format!("crew-apps-offer-{}", app.listing))
        .w_full()
        .min_h(row_height(phone))
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(tile(s, t, app.title, Some(app.listing), 24.0))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .child(named(t, app.title, phone).single_line().truncate())
                .child(note(t, format!("For {whom}"), phone).single_line().truncate()),
        )
        .child(add)
}

fn all_apps(t: &'static Tokens, height: f32, phone: bool) -> El {
    let words = named(t, "All apps", phone).color(t.colors.secondary_foreground).grow(1.0).min_w(0.0);
    let out = row().key("crew-apps-all").w_full().min_h(height).px(14.0).gap(12.0).items_center().child(words);
    leads(t, out, "All apps", false, |s| s.finish_crew_for_apps())
}
