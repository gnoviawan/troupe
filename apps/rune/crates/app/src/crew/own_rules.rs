//! "On Leo's own" in About → Initiative (mockup 74): what this member does without asking, with
//! the rule rows of Crew Settings → Approvals, so a switch here is the switch there.

use model::crew::CrewMemberView;
use model::crew_rules::Support;
use rune::El;
use theme::Tokens;
use ui::settings::card;
use ui::{Button, ButtonSize, ButtonVariant};

use super::about::section_meta;
use super::about_tab::AboutTab;
use super::approval_settings_view::{line, retry, rule_row};
use super::form_rows;
use crate::State;

const FAILED: &str = "Could not load this.";

/// The section, or None on a host without rules.
pub(super) fn section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> Option<El> {
    let name = &m.name;
    let ui = &s.crew_ui.approval_settings;
    let mut count = String::new();
    let mut rows = match ui.rules_support {
        Support::No => return None,
        Support::Unknown if ui.rules_failed => {
            vec![retry(t, phone, "crew-own-failed", FAILED, State::retry_done_alone)]
        }
        Support::Unknown => vec![line(t, phone, "crew-own-loading", "Loading…")],
        Support::Yes => {
            let own: Vec<El> = ui
                .shown_rules()
                .filter(|(rule, _)| rule.member_id == m.id)
                .map(|(rule, on)| rule_row(s, t, phone, rule, on, false))
                .collect();
            if own.is_empty() && m.just_does_it() {
                Vec::new()
            } else if own.is_empty() {
                let words = format!("Nothing yet. After the same yes 5 times, Today may ask if {name} should just do it.");
                vec![line(t, phone, "crew-own-empty", &words)]
            } else {
                count = own.len().to_string();
                own
            }
        }
    };
    let button = |label: &'static str, key: &'static str, open: fn(&mut State)| {
        Button::new(label)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key(key)
            .min_h(if phone { 44.0 } else { 28.0 })
            .on_press(move |s: &mut State| open(s))
    };
    let mut note = format!("What {name} does without asking. Turn one off and they ask again next time.");
    if m.just_does_it() {
        note = format!(
            "What {name} does without asking. Turn one off and {name} asks again in groups that ask first. Elsewhere \"Just do it\" still lets them act."
        );
        let words = format!("\"Just do it\" lets {name} act without asking, except in groups that ask first");
        let brain = button("Open Brain", "crew-own-brain", |s| s.select_about_tab(AboutTab::Brain));
        rows.insert(0, form_rows::line(t, &words, phone).key("crew-own-just-do-it").child(brain));
    }
    let all = button("Open Approvals", "crew-own-all", State::open_crew_approvals);
    let all = form_rows::line(t, "Everyone's rules, and what always asks", phone).key("crew-own-link").child(all);
    rows.push(all);
    Some(section_meta(
        t,
        "crew-own",
        &format!("On {name}'s own"),
        &count,
        &note,
        vec![card(t, "crew-own-card", rows)],
    ))
}
