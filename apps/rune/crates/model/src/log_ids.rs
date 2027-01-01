//! Chat ids in the log. The log's end goes into public bug reports, and an id comes from the agent, which may put
//! something private in it: a log line only ever gets the start of one, enough to tell chats apart.

/// The first 8 characters of `id`, as the host's `redact_session_id` keeps them.
#[must_use]
pub fn redact_session_id(id: impl AsRef<str>) -> String {
    let id = id.as_ref();
    match id.char_indices().nth(8) {
        Some((end, _)) => format!("{}…", &id[..end]),
        None => id.to_owned(),
    }
}

/// `text`, an error of the host or the agent, with every `id` in it cut like that.
#[must_use]
pub fn redact_in(text: &str, id: impl AsRef<str>) -> String {
    match id.as_ref() {
        "" => text.to_owned(),
        id => text.replace(id, &redact_session_id(id)),
    }
}

#[cfg(test)]
#[path = "log_ids_tests.rs"]
mod tests;
