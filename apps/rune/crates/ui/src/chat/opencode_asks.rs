//! Forms of OpenCode. The host names their fields (`acp::vendor::opencode::asks`), in order and
//! with a prefix that says what dismissing the form does.

use super::elicitation::Field;

const QUESTION: &str = "troupe_oc_q";
const SEARCH: &str = "troupe_oc_s";

pub const DISMISS: &str = "Dismiss and stop";

fn marked(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|rest| {
        let digits = rest.strip_suffix("_custom").unwrap_or(rest);
        digits.len() >= 3 && digits.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Whether the host shaped these fields for OpenCode.
pub fn shaped(fields: &[Field]) -> bool {
    !fields.is_empty() && fields.iter().all(|f| marked(&f.name, QUESTION) || marked(&f.name, SEARCH))
}

/// Whether dismissing the form ends the agent's turn.
pub fn stops(fields: &[Field]) -> bool {
    !fields.is_empty() && fields.iter().all(|f| marked(&f.name, QUESTION))
}

/// Whether question `q` must be answered. OpenCode cancels a form that skips one.
pub fn must_answer(q: &Field) -> bool {
    q.required && (marked(&q.name, QUESTION) || marked(&q.name, SEARCH))
}

/// The form's message under a question. OpenCode's own titles repeat the chip.
pub fn note(fields: &[Field], note: Option<String>) -> Option<String> {
    note.filter(|n| !(shaped(fields) && matches!(n.as_str(), "Questions" | "Web Search" | "Choose a web search provider")))
}
