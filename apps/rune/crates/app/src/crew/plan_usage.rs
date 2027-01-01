//! "Plan usage" on Crew's page in Code: one row for each account the teammates think with, with
//! what the menu of accounts has read of it.

use model::crew::CrewMemberView;
use model::crew_room_words::name_list;
use model::settings::account_chip::{Reading, account_for, chip_readings, config_for, find_account, provider_for_config};
use model::settings::accounts::{Meter, Provider, shows_default_pill};
use model::setup::agents::crew_name;
use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::type_::sans;

use super::about::brain_agent;
use super::code_home_view::{boxed, card_title, small};
use super::today::link_live;
use crate::State;
use crate::composer::Host;
use crate::settings_accounts::{USAGE_POLL, bar, provider_data};

/// "Weekly limit 100%" over the bar.
fn level_width(phone: bool) -> f32 {
    if phone { 132.0 } else { 108.0 }
}

/// More teammates than this on one account are a number.
const NAMED: usize = 2;

struct Account<'a> {
    provider: Provider,
    id: String,
    name: String,
    users: Vec<&'a str>,
    /// The window that is used most.
    reading: Reading,
}

fn provider_of(m: &CrewMemberView) -> Option<Provider> {
    provider_for_config(brain_agent(m))
}

impl State {
    /// Reads the accounts of the teammates again as Crew's page comes on screen in Code, whatever
    /// brought it there, and as often as Settings does while it stands there. Returns the next time.
    pub(crate) fn plan_usage_tick(&mut self, now: f64, watched: bool) -> Option<f64> {
        if !(self.code_home_on() && self.crew.loaded && link_live(self)) {
            self.crew_ui.plans_due = None;
            return None;
        }
        // Behind another window it waits, and is read when somebody looks at it.
        if !watched {
            return None;
        }
        if self.crew_ui.plans_due.is_none_or(|due| due <= now) {
            let used = |p: &Provider| self.crew.members.iter().any(|m| provider_of(m) == Some(*p)) && !self.account_group(*p).refreshing;
            let providers: Vec<Provider> = Provider::ALL.into_iter().filter(used).collect();
            for provider in providers {
                self.accounts_reload(provider);
                self.accounts_usage(provider, false);
            }
            self.crew_ui.plans_due = Some(now + USAGE_POLL);
        }
        self.crew_ui.plans_due
    }
}

/// The accounts in use, in the order of the crew. One that is signed out or that nothing was read
/// of has no row.
fn accounts(s: &State) -> Vec<Account<'_>> {
    let mut out: Vec<Account<'_>> = Vec::new();
    for m in &s.crew.members {
        let Some(provider) = provider_of(m) else { continue };
        let group = s.account_group(provider);
        let Some(snapshot) = &group.snapshot else { continue };
        let project = m.chat_id.as_ref().and_then(|chat| s.project_of(&Host::Chat(chat.clone()))).unwrap_or_default();
        let Some(id) = account_for(snapshot, &project, m.chat_id.as_deref()) else { continue };
        if let Some(known) = out.iter_mut().find(|a| a.provider == provider && a.id == id) {
            known.users.push(m.name.as_str());
            continue;
        }
        let Some(account) = find_account(snapshot, &id) else { continue };
        let (readings, _) = chip_readings(provider, account, group.usage.get(&id), None, s.now * 1000.0);
        let Some(reading) = readings.into_iter().max_by_key(|r| r.percent) else { continue };
        let name = account.get("name").and_then(Value::as_str).filter(|name| shows_default_pill(name));
        let name = name.map_or_else(|| crew_name(config_for(provider), provider.name()), str::to_owned);
        out.push(Account { provider, id, name, users: vec![m.name.as_str()], reading });
    }
    out
}

/// The limit a number is of, in the words of the page with the accounts. "Weekly · Opus" has no room
/// for its model: the help has it whole.
fn limit(reading: &Reading) -> String {
    match reading.label.split(" · ").next().unwrap_or_default() {
        window @ ("5-hour" | "Weekly") => format!("{window} limit"),
        other => other.to_owned(),
    }
}

fn who(users: &[&str]) -> String {
    if users.len() > NAMED { format!("{} teammates", users.len()) } else { name_list(users) }
}

/// The card, or none while nothing is known of any account.
pub(super) fn card(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let accounts = accounts(s);
    if accounts.is_empty() {
        return None;
    }
    let rows = accounts.iter().map(|account| line(s, t, account, phone));
    Some(boxed(t, "code-crew-usage").child(card_title(t, "Plan usage", phone)).children(rows))
}

fn line(s: &State, t: &'static Tokens, account: &Account<'_>, phone: bool) -> El {
    let c = &t.colors;
    let word = |words: String, weight: f32, ink: rune::Color| {
        text(words).font(sans(small(phone), weight, if phone { 20.0 } else { 16.0 })).color(ink).single_line().truncate()
    };
    let users = who(&account.users);
    let percent = account.reading.percent;
    let used = account.reading.spoken(account.provider);
    let meter = Meter { label: account.reading.label.clone(), percent: percent as f64, resets_at: None, length_mins: None };
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .child(word(account.name.clone(), 500.0, c.foreground))
        .child(word(users.clone(), 400.0, c.muted_foreground));
    let number = row()
        .w_full()
        .gap(4.0)
        .justify_end()
        .child(word(limit(&account.reading), 400.0, c.muted_foreground).shrink().min_w(0.0))
        .child(word(format!("{percent}%"), 400.0, c.foreground).shrink_by(0.0));
    let level = col()
        .w(level_width(phone))
        .shrink_by(0.0)
        .gap(6.0)
        .child(number)
        .child(bar(t, &meter));
    row()
        .key(format!("code-crew-usage-{}-{}", account.provider.id(), account.id))
        .role("group")
        .label(format!("{}, {users}: {used}", account.name))
        .help(used)
        .w_full()
        .min_h(52.0)
        .px(16.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(crate::agent_icons::glyph(s, t, &provider_data(account.provider), 16.0))
        .child(names)
        .child(level)
}

#[cfg(test)]
#[path = "plan_usage_tests.rs"]
mod tests;
