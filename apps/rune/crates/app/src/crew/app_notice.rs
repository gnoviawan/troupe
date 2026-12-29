//! Under the last answer of a teammate's own chat: an app of theirs that needs a sign-in, with the
//! way to it. The states are the ones Abilities shows. The host is asked for one that nobody knows
//! yet, and again after a step of that app failed.

use std::collections::BTreeMap;

use model::acp::types::Object;
use model::crew::{CrewMemberView, member_string_list};
use model::settings::mcp::is_remote;
use rune::{El, col, row, text};
use serde_json::Value;
use ui::chat::tool_names::external_mcp_server;

use super::apps::AppState;
use super::apps_view::{cancel_sign_in, sign_in, sign_in_error, tile};
use super::talk::{Look, TILE};
use super::transcript::{FACE, tool_at};
use crate::State;
use crate::mcp_icons::normalize;
use crate::settings_mcp::{enabled, id_of, name_of};

/// What was asked about the apps of the teammate on screen.
#[derive(Default)]
pub(super) struct Looks {
    /// The chat, how many steps it had, and the apps, when it was looked at last.
    at: Option<(String, usize, Vec<String>)>,
    /// The apps, each with the time of the failed step it was asked about last, or 0.
    asked: BTreeMap<String, f64>,
}

impl Looks {
    /// For a scene: `id` was asked about after its step of the time `at` failed.
    pub(super) fn answered(&mut self, id: &str, at: f64) {
        self.asked.insert(id.to_owned(), at);
    }
}

/// The app of this computer that a step ran in, by the server it names or by its title: "Gmail ·
/// Search messages". None when two have the name.
pub(super) fn app_of<'a>(s: &'a State, tool: &Object) -> Option<&'a Object> {
    let titled = || Some(tool.get("title")?.as_str()?.split_once(" · ")?.0.trim().to_owned());
    let named = normalize(&external_mcp_server(tool).or_else(titled)?);
    let mut found = s.mcp_servers().iter().filter(|server| normalize(name_of(server)) == named);
    found.next().filter(|_| found.next().is_none())
}

/// The picture of the app a step ran in, when `member` has that app.
pub(super) fn step_tile(s: &State, look: Look, member: &CrewMemberView, tool: &Object) -> Option<El> {
    let app = app_of(s, tool)?;
    let theirs = member_string_list(member, "mcpServers").iter().any(|id| id == id_of(app));
    theirs.then(|| tile(s, look.t, &s.app_title(app), Some(id_of(app)), TILE))
}

/// The apps of this computer that `member` may use.
pub(super) fn apps_of<'a>(s: &'a State, member: &CrewMemberView) -> Vec<&'a Object> {
    let theirs = member_string_list(member, "mcpServers");
    s.mcp_servers().iter().filter(|server| theirs.iter().any(|id| id == id_of(server))).collect()
}

/// The steps of a chat in the app `id` that ended as `status`, the newest first.
fn steps<'a>(s: &'a State, chat: &str, id: &'a str, status: &'a str) -> impl Iterator<Item = &'a Object> {
    let tools = s.session.chat.acp.tool_calls.get(chat).map_or(&[][..], Vec::as_slice);
    let ended = move |tool: &&Object| tool.get("status").and_then(Value::as_str) == Some(status);
    tools.iter().rev().filter(ended).filter(move |tool| app_of(s, tool).is_some_and(|app| id_of(app) == id))
}

/// A row for each app of theirs that needs a sign-in. The host's answer that says so stands until a
/// newer one, so the row stays while somebody signs in and while the app is checked after that.
pub(super) fn rows(s: &State, look: Look, member: &CrewMemberView, session: &str) -> Vec<El> {
    if s.crew_home_member(session).is_none() {
        return Vec::new();
    }
    let said = &s.session.chat.acp.mcp_probe_status;
    let needs = |app: &&Object| enabled(app) && said.get(id_of(app)).and_then(Value::as_str) == Some("authRequired");
    apps_of(s, member).into_iter().filter(needs).map(|app| signed_out(s, look, session, app)).collect()
}

fn signed_out(s: &State, look: Look, session: &str, app: &Object) -> El {
    let (id, name) = (id_of(app), s.app_title(app));
    let may = s.crew_apps_view_only().is_none();
    let (words, end) = match s.app_state(app) {
        AppState::Waiting => {
            (format!("Finish signing in to {name} in your browser"), may.then(|| cancel_sign_in(look.t, id, look.phone)))
        }
        AppState::Checking => {
            let spinner = ui::Spinner::new().size(12.0).decorative().build(look.t.colors.muted_foreground, false);
            (format!("Checking if {name} works now…"), Some(spinner.shrink_by(0.0)))
        }
        _ => {
            // An app that never worked here was perhaps never signed in.
            let again = if steps(s, session, id, "completed").next().is_some() { " again" } else { "" };
            (format!("{name} needs you to sign in{again}"), may.then(|| sign_in(s, look.t, id, look.phone)))
        }
    };
    let words = text(words).font(look.body(400.0)).color(look.t.colors.foreground).wrap();
    row()
        .key(format!("crew-app-notice-{id}"))
        .role("status")
        .w_full()
        .min_h(if look.phone { 44.0 } else { 32.0 })
        .pl(FACE + 12.0)
        .gap(10.0)
        .items_center()
        .child(tile(s, look.t, &name, Some(id), 24.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(words).children(sign_in_error(s, look.t, id, look.phone)))
        .children(end)
}

impl State {
    /// Asks how the apps of the teammate on screen are, once per app and again after it failed.
    pub(super) fn app_notice_tick(&mut self) {
        let Some(chat) = self.crew_chat_session().filter(|chat| self.session.chat.loaded.contains(chat)) else { return };
        let acp = &self.session.chat.acp;
        let busy = acp.sessions.get(&chat).is_some_and(model::acp::types::Session::turn_busy);
        // Only an app with an address can need a sign-in. A device that only watches can't ask.
        let Some(member) = self.crew_home_member(&chat).filter(|_| !busy && self.crew_apps_view_only().is_none()) else { return };
        let apps: Vec<String> =
            apps_of(self, member).into_iter().filter(|app| enabled(app) && is_remote(app)).map(|app| id_of(app).to_owned()).collect();
        let steps_here = acp.tool_calls.get(&chat).map_or(0, Vec::len);
        let looks = &self.crew_ui.talk.apps;
        if looks.at.as_ref().is_some_and(|(at, steps, had)| *at == chat && *steps == steps_here && *had == apps) {
            return;
        }
        let ask = |id: &String| {
            let failed = steps(self, &chat, id, "failed").next().map_or(0.0, tool_at);
            let known = acp.mcp_probe_status.contains_key(id);
            let due = looks.asked.get(id).map_or(!known || failed > 0.0, |asked| failed > *asked);
            due.then(|| (id.clone(), failed))
        };
        let due: Vec<(String, f64)> = apps.iter().filter_map(ask).collect();
        self.crew_ui.talk.apps.at = Some((chat, steps_here, apps));
        for (id, failed) in due {
            self.crew_ui.talk.apps.asked.insert(id.clone(), failed);
            self.acp_step(model::acp::Event::ProbeMcpServer(id));
        }
    }
}

#[cfg(test)]
#[path = "app_notice_tests.rs"]
mod tests;
