//! Where on the routine form an error stands, from the host's reasons too.

use model::crew_routine_page as pages;
use troupe_protocol::ws::CrewPageProblem;

use super::super::app_source::{Issue, Part};
use super::super::routine_event::Event;

/// A part of the page's side of the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PagePart {
    /// The address, and what is there.
    Address,
    /// When to tell, and the price a person waits for.
    Tell,
    /// Nobody has looked there yet, so there is nothing to see before it is turned on.
    Look,
}

/// Where an error is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    /// Who answers in its group.
    Who,
    When,
    /// A part of what an app is checked for.
    Source(Part),
    /// A part of which page is looked at.
    Page(PagePart),
    What,
    /// Above the buttons.
    Form,
}

impl Field {
    /// The field one of the host's reasons is about, and what to say there. The code decides; None
    /// for one that only its words place. `event` is the app's side, when that is what is saved.
    pub(in crate::crew) fn of_reason(issue: &Issue, event: Option<&Event>) -> Option<(Field, String)> {
        match issue.code.as_str() {
            "event_cadence_out_of_range" => {
                let what = if event.is_some() { "An app can be checked every 5" } else { "A page can be looked at every 15" };
                Some((Field::When, format!("{what} minutes to 24 hours.")))
            }
            "invalid_active_hours" => Some((Field::When, "Pick two different times, like 08:00 and 20:00.".to_owned())),
            _ => {
                let source = event.and_then(|event| event.picker.fault(issue));
                source.map(|(part, why)| (Field::Source(part), why)).or_else(|| {
                    // The host reads the message as a template too, and names the field first.
                    let braces = [
                        "invalid_template",
                        "unknown_node_reference",
                        "non_ancestor_reference",
                        "loop_item_outside_body",
                        "secret_not_allowed",
                    ];
                    if !braces.contains(&issue.code.as_str()) {
                        return None;
                    }
                    let why = issue.message.strip_prefix("message")?;
                    let why = why.strip_prefix(':').or_else(|| why.strip_prefix(' '))?;
                    Some((Field::What, format!("Troupe can't use what is between the braces: {}", why.trim())))
                })
            }
        }
    }

    /// The part of the form a problem with a page is about, and the sentence for there.
    pub(in crate::crew) fn of_page(problem: CrewPageProblem) -> (Field, String) {
        let words = pages::problem_words(problem);
        match problem {
            CrewPageProblem::AlreadyUnder => (Field::Page(PagePart::Tell), format!("{words}. Enter a lower one.")),
            CrewPageProblem::PriceUnclear => (Field::Page(PagePart::Address), "Pick the price to watch.".to_owned()),
            _ => (Field::Page(PagePart::Address), format!("{words}.")),
        }
    }

    /// The field a host validation message is about.
    pub fn of_issue(message: &str) -> Field {
        let message = message.to_lowercase();
        let about = |words: &[&str]| words.iter().any(|word| message.contains(word));
        if about(&["who answers"]) {
            Field::Who
        } else if about(&["schedule", "cron", "timezone", "every_ms", "when", "trigger"]) {
            Field::When
        } else if message.starts_with("name ") {
            Field::Name
        } else if about(&["message", "name", "template"]) {
            Field::What
        } else {
            Field::Form
        }
    }
}
