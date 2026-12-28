//! Why a teammate's AI failed, when there is a place to put that right: trying again does not help
//! somebody who is not signed in, or whose model is gone.

use serde_json::Value;

use crate::acp::agents::AUTH_REQUIRED_RPC_CODE;
use crate::acp::host_error::HostError;
use crate::acp::setup_error::{setup_category, SetupCategory};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    SignedOut,
    ModelGone,
}

/// What AIs say about a model they do not have, on one line with the word "model".
const GONE: [&str; 13] = [
    "not found",
    "not_found",
    "notfound",
    "does not exist",
    "doesn't exist",
    "may not exist",
    "no longer",
    "model is not available",
    "model is not supported",
    "unknown model",
    "invalid model",
    "deprecated",
    "retired",
];

/// Names that have "model" in them, and are about something else.
const NO_MODEL: [&str; 2] = ["modelcontextprotocol", "method not found"];

/// None for a failure that may be over at the next try. `data` is what came with the error: the
/// error itself often says no more than "Internal error".
#[must_use]
pub fn trouble(raw: &str, code: Option<f64>, data: Option<&Value>) -> Option<Trouble> {
    let all = match data {
        Some(data) => format!("{raw}\n{data}"),
        None => raw.to_owned(),
    };
    if is_model_gone(&all) {
        return Some(Trouble::ModelGone);
    }
    let category = setup_category(&HostError::new(all, None), None);
    let signed_out = code == Some(AUTH_REQUIRED_RPC_CODE)
        || matches!(category, SetupCategory::Auth | SetupCategory::MultiAuth);
    signed_out.then_some(Trouble::SignedOut)
}

fn is_model_gone(text: &str) -> bool {
    text.to_lowercase().lines().any(|line| {
        let line = NO_MODEL
            .iter()
            .fold(line.to_owned(), |line, name| line.replace(name, ""));
        line.contains("model") && GONE.iter().any(|words| line.contains(words))
    })
}

#[cfg(test)]
#[path = "crew_trouble_tests.rs"]
mod tests;
