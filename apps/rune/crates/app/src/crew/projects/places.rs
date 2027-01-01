//! Where a person meets the crew's projects without looking for them: on Today, on Crew's page in Code,
//! and as a step of first run that can be left out.

use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::settings::card;

use super::page::{Known, known};
use super::{Chats, sheet};
use crate::State;
use crate::crew::apps_view::{quiet, words};
use crate::crew::code_home_view::{boxed, card_title};
use crate::crew::first_run_apps::{line, small_button};
use crate::crew::first_run_view::{named, note};
use crate::crew::today_routines::{self, button, section, under};

/// As many as Today has room for beside what comes and what is done.
const SHOWN: usize = 3;
const OFFER: &str = "Your crew doesn't know your projects yet. Pick some, and it knows what goes on there.";

/// Whether there is something to pick and nobody said "Not now".
fn offers(s: &State) -> bool {
    s.can_add_projects() && !s.crew.projects_put_away && s.projects_to_add().next().is_some()
}

/// "Projects" in Today's second column, at the end of Today on a phone.
pub(in crate::crew) fn today(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let parts = parts(s, t, phone)?;
    Some(section(t, "crew-today-projects", "Projects", 0, phone).children(parts))
}

/// The same beside the crew on its page in Code.
pub(in crate::crew) fn code_card(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let parts = parts(s, t, phone)?;
    let parts = col().w_full().px(16.0).pb(8.0).children(parts);
    Some(boxed(t, "code-crew-projects").child(card_title(t, "Projects your crew knows", phone)).child(parts))
}

fn parts(s: &State, t: &'static Tokens, phone: bool) -> Option<Vec<El>> {
    if !s.crew.takes.projects.taken {
        return None;
    }
    let ids = s.crew_projects();
    if ids.is_empty() {
        return offers(s).then(|| {
            let pick = button(t, "crew-today-projects-pick", "Pick projects", phone).on_press(State::pick_crew_projects);
            let later = button(t, "crew-today-projects-later", "Not now", phone).on_press(State::put_projects_away);
            vec![today_routines::quiet(t, OFFER, phone), under(pick, phone).child(later)]
        });
    }
    let chats = s.project_chats();
    let mut out: Vec<El> = ids.iter().take(SHOWN).map(|id| small_row(s, t, id, chats.get(id), phone)).collect();
    let all = if ids.len() > SHOWN { format!("All {} projects", ids.len()) } else { "Change projects".to_owned() };
    out.push(under(button(t, "crew-today-projects-all", &s.app_words(&all), phone).on_press(State::open_crew_projects), phone));
    Some(out)
}

/// A name and what goes on there. A press opens it in Code.
fn small_row(s: &State, t: &'static Tokens, id: &str, chats: Option<&Chats>, phone: bool) -> El {
    let c = &t.colors;
    let Known { name, now, waits, opens, .. } = known(s, id, chats);
    let ink = if waits { c.foreground } else { c.muted_foreground };
    let about = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(text(name.clone()).font(words(phone, 400.0)).color(c.secondary_foreground).single_line().truncate())
        .children(now.clone().map(|now| quiet(t, phone, now).color(ink).key("now").wrap()));
    let out = row()
        .key(format!("crew-today-project-{id}"))
        .w_full()
        .min_h(if phone { 44.0 } else { 36.0 })
        .py(4.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .child(row().w(if phone { 24.0 } else { 20.0 }).shrink_by(0.0).child(icon(&i::FOLDER, 16.0).color(c.muted_foreground).a11y_hidden()))
        .child(about);
    if !opens {
        return out;
    }
    let now = now.map(|now| format!(". {now}")).unwrap_or_default();
    let id = id.to_owned();
    out.role("button")
        .label(format!("Open {name} in Code{now}"))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .on_press(move |s: &mut State| s.open_crew_project(&id))
}

/// A line in first run's last step, when Code has projects. "Open Crew" passes it by.
pub(in crate::crew) fn first_run(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let ids = s.crew_projects();
    let some = s.can_add_projects() && (!ids.is_empty() || s.projects_to_add().next().is_some());
    if !some {
        return None;
    }
    // A sheet takes the width of the window by itself.
    let window = (0.0, s.rail.window_height.get());
    sheet::layer(s, t, phone.then_some(window), layer);
    let names: Vec<String> = ids.iter().map(|id| known(s, id, None).name).collect();
    let (under, press) = if names.is_empty() {
        ("Pick some, and your crew knows what goes on there. You can do it later too.".to_owned(), "Pick projects")
    } else {
        (names.join(", "), "Add more")
    };
    let lead = icon(&i::FOLDER, 14.0).color(t.colors.muted_foreground).a11y_hidden();
    let pick = small_button(t, "crew-first-projects-pick", press, phone, State::pick_crew_projects);
    let row = line("crew-first-projects", Some(lead), named(t, "Your projects in Code", phone).wrap(), Some(note(t, under, phone)), Some(pick), phone);
    Some(card(t, "crew-first-projects-card", vec![row]))
}
