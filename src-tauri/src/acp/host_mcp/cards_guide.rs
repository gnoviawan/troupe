//! How an agent writes cards: the `openui` blocks of a reply that Troupe draws
//! as tables, charts, inputs and forms. Served by `read_cards_guide` in
//! every chat, because cards can be turned on while one is running. Only the
//! instructions of a chat with cards on tell the agent to use it.
//!
//! The Markdown lives in `resources/cards-guide/`. Its component and function
//! lists come from OpenUI (MIT, `LICENSE-openui.txt` there) and must name what
//! the client draws, which a test of the client checks (`cards/guide_tests.rs`
//! of the Rune `ui` crate).

use rmcp::schemars;
use serde::{Deserialize, Serialize};

/// The app setting that turns cards on.
const SETTING: &str = "openUiCards";

/// Names the tool, for a chat with cards on. Part of the instructions' budget.
pub const INSTRUCTIONS: &str = "Cards: an `openui` code block in your reply draws as a live card. \
For data, a comparison, a calculation, a choice or a form, call `read_cards_guide`, then write \
one without being asked. Otherwise answer in Markdown.";

pub const DESCRIPTION: &str = "Only when Troupe says cards are on. How to write a card in your reply: a fenced `openui` block that \
Troupe draws with charts, tables, inputs, forms and drawings. Call it with no topic before your \
first card in a session: it returns the language, the rules and the list of topics. Then read \
`tool` for a card the user works with, or `report` for one that shows findings, and `functions` \
or `data` when you need them. Returns Markdown.";

const INDEX: &str = include_str!("../../../resources/cards-guide/SKILL.md");

const TOPICS: [(&str, &str); 4] = [
    ("tool", include_str!("../../../resources/cards-guide/tool.md")),
    ("report", include_str!("../../../resources/cards-guide/report.md")),
    ("functions", include_str!("../../../resources/cards-guide/functions.md")),
    ("data", include_str!("../../../resources/cards-guide/data.md")),
];

/// Arguments of `read_cards_guide`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ReadCardsGuideInput {
    /// The topic to read: "tool", "report", "functions" or "data". Leave it
    /// out to get the language, the rules and the list of topics.
    #[serde(default)]
    pub topic: Option<String>,
}

pub fn read_guide(topic: Option<&str>) -> Result<&'static str, String> {
    let Some(topic) = topic.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(INDEX);
    };
    TOPICS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(topic))
        .map(|(_, text)| *text)
        .ok_or_else(|| format!("unknown cards guide topic `{topic}`; topics: tool, report, functions, data"))
}

/// Whether the user has cards on now.
pub(crate) fn enabled() -> bool {
    crate::acp::app_setting::read(SETTING).is_some_and(|on| on == true)
}

#[cfg(test)]
#[path = "cards_guide_tests.rs"]
mod tests;
