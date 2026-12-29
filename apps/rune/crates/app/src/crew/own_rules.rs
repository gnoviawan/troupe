//! "What Leo does without asking" in About → Initiative (mockup 74), with the rule rows of Crew
//! Settings → Approvals, so a switch here is the switch there.

use model::crew::CrewMemberView;
use model::crew_rules::Support;
use rune::El;
use theme::Tokens;
use ui::settings::card;

use super::about::{button, part};
use super::about_tab::AboutTab;
use super::approval_settings_view::{line, retry, rule_row};
use super::form_rows;
use crate::State;

const FAILED: &str = "Could not load this.";

/// The section, or None on a host without rules. `quiet` leaves it out while there is nothing to
/// turn off.
pub(super) fn section(s: &State, t: &'static Tokens, m: &CrewMemberView, quiet: bool, phone: bool) -> Option<El> {
    let name = &m.name;
    let ui = &s.crew_ui.approval_settings;
    let mut count = String::new();
    let mut rows = match ui.rules_support {
        Support::No => return None,
        Support::Unknown if ui.rules_failed => {
            vec![retry(t, phone, "crew-own-failed", FAILED, State::retry_done_alone)]
        }
        Support::Unknown if quiet => return None,
        Support::Unknown => vec![line(t, phone, "crew-own-loading", "Loading…")],
        Support::Yes => {
            let own: Vec<El> = ui
                .shown_rules()
                .filter(|(rule, _)| rule.member_id == m.id)
                .map(|(rule, on)| rule_row(s, t, phone, rule, on, false))
                .collect();
            if own.is_empty() && m.just_does_it() {
                Vec::new()
            } else if own.is_empty() && quiet {
                return None;
            } else if own.is_empty() {
                let words = format!("Nothing yet. After the same yes 5 times, Today may ask if {name} can stop asking.");
                vec![line(t, phone, "crew-own-empty", &words)]
            } else {
                count = own.len().to_string();
                own
            }
        }
    };
    let note = if m.just_does_it() {
        let words = format!("\"Without asking\" is on for {name}, except in groups that ask first");
        let brain = button(t, "crew-own-brain", "Open Brain", phone, false, |s| s.select_about_tab(AboutTab::Brain));
        rows.insert(0, form_rows::line(t, &words, phone).key("crew-own-just-do-it").child(brain));
        format!("Turn one off and {name} asks again in groups that ask first. Anywhere else \"Without asking\" still counts.")
    } else {
        format!("Turn one off and {name} asks again.")
    };
    // Over the list once, because it holds for each of them.
    let note = if count.is_empty() { note } else { format!("These count in your chat and in every group. {note}") };
    let all = button(t, "crew-own-all", &s.app_words("Open Approvals"), phone, false, State::open_crew_approvals);
    rows.push(form_rows::line(t, "Everyone's rules, and what always asks", phone).key("crew-own-link").child(all));
    Some(part(
        t,
        phone,
        "crew-own",
        &format!("What {name} does without asking"),
        &count,
        &note,
        vec![card(t, "crew-own-card", rows)],
    ))
}
