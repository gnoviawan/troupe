//! Link-chip previews (`useResolvedLinkPreviews` and `link-preview-api.ts`):
//! rendered user messages and settled agent prose report their bare web URLs,
//! each message is scanned once per content version, and at most four host
//! `/link/preview` reads run at once. The renderer never fetches the page
//! itself, and logs name only the host.

use std::collections::{BTreeMap, BTreeSet};

use client::http::{HttpError, HttpRequest, Method};
use model::acp::types::{ChatMessage, Role};
use model::link_previews::{self, LinkPreview, LinkPreviews, LinkSegment};
use serde_json::{Value, json};
use ui::chat::message_text;
use ui::markdown::bare_urls;

use crate::State;
use crate::host::Fetch;

/// The most preview reads one renderer runs at once.
pub(crate) const MAX_INFLIGHT: usize = 4;

fn request(url: &str) -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        path: "/link/preview".to_owned(),
        body: Some(json!({ "url": url })),
        command_id: None,
    }
}

fn user_urls(text: &str, out: &mut BTreeSet<String>) {
    for part in ui::composer::parse_display(text).parts {
        let ui::composer::Part::Text(text) = part else {
            continue;
        };
        for segment in link_previews::split_links(&text) {
            if let LinkSegment::Link(url) = segment {
                out.insert(url);
            }
        }
    }
}

fn message_urls(message: &ChatMessage, text: &str, out: &mut BTreeSet<String>) {
    match message.role {
        Role::User => user_urls(text, out),
        Role::Agent if !message.streaming => {
            out.extend(bare_urls(&ui::markdown::agent_prose(text, false)));
        }
        _ => {}
    }
}

/// A small FNV-1a content version. Scanning the bytes is linear and cheap; the
/// expensive Markdown parse runs only when this version changes.
fn content_version(text: &str, streaming: bool) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64 ^ u64::from(streaming);
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash ^ (text.len() as u64).rotate_left(32)
}

struct ScanEntry {
    version: u64,
    /// The URLs this content version found. Repeated row reports reuse these
    /// without parsing the message again.
    urls: BTreeSet<String>,
}

/// The links that entered or left the latest completed visible-row report.
#[derive(Default)]
pub(crate) struct RenderedLinks {
    pub(crate) entered: BTreeSet<String>,
    pub(crate) left: BTreeSet<String>,
}

/// URLs of chips rows have rendered since the last poll, plus one scan per
/// message content version. Entries key by session and message id so ids
/// cannot collide across chats, and leave with their visible rows.
#[derive(Default)]
pub(crate) struct LinkScan {
    entries: BTreeMap<(String, String), ScanEntry>,
    /// The union rendered since the last poll.
    rendered: BTreeSet<String>,
    /// Keys in the visible-row snapshot since the last poll, and how many
    /// visible messages reported it.
    rendered_keys: BTreeSet<(String, String)>,
    reports: usize,
    /// The latest rendered set. A link only starts a fetch when it enters this
    /// set, not while it merely stays on screen; an evicted link's attempt is
    /// released only after a visible-row snapshot says it left.
    active: BTreeSet<String>,
    #[cfg(test)]
    parsed: usize,
}

impl LinkScan {
    /// Records the bare links of one rendered message. A repeated call with the
    /// same id, text and streaming state is a cache hit and parses nothing, but
    /// still reports the message's links as currently rendered.
    pub(crate) fn scan_message(
        &mut self,
        session: &str,
        message: &ChatMessage,
        visible: bool,
    ) -> Vec<String> {
        let text = message_text(message);
        let version = content_version(&text, message.streaming);
        let key = (session.to_owned(), message.id.clone());
        let urls = if self
            .entries
            .get(&key)
            .is_some_and(|entry| entry.version == version)
        {
            self.entries[&key].urls.clone()
        } else {
            let mut urls = BTreeSet::new();
            message_urls(message, &text, &mut urls);
            #[cfg(test)]
            if matches!(message.role, Role::User)
                || matches!(message.role, Role::Agent if !message.streaming)
            {
                self.parsed += 1;
            }
            self.entries.insert(
                key.clone(),
                ScanEntry {
                    version,
                    urls: urls.clone(),
                },
            );
            urls
        };
        if visible {
            self.reports += 1;
            self.rendered_keys.insert(key);
        }
        self.rendered.extend(urls.iter().cloned());
        urls.into_iter().collect()
    }

    /// Whether `url` was in the latest completed row report.
    pub(crate) fn active_contains(&self, url: &str) -> bool {
        self.active.contains(url)
    }

    /// Takes links that entered the rendered rows since the last report. A
    /// visible-row snapshot replaces the active set and reports what left;
    /// mounted-row scans alone only add to it, since they are not a complete
    /// snapshot. Scan entries absent from a visible snapshot are dropped.
    pub(crate) fn take_rendered(&mut self) -> RenderedLinks {
        let now = std::mem::take(&mut self.rendered);
        let entered = now.difference(&self.active).cloned().collect();
        if self.reports == 0 {
            self.active.extend(now.iter().cloned());
            return RenderedLinks {
                entered,
                left: BTreeSet::new(),
            };
        }
        self.reports = 0;
        let keys = std::mem::take(&mut self.rendered_keys);
        let left = self.active.difference(&now).cloned().collect();
        self.active = now;
        self.entries.retain(|key, _| keys.contains(key));
        RenderedLinks { entered, left }
    }

    #[cfg(test)]
    pub(crate) fn parsed(&self) -> usize {
        self.parsed
    }
}

/// Queues `urls` and starts as many as the inflight cap allows.
fn preview_sends(cache: &mut LinkPreviews, urls: &BTreeSet<String>) -> Vec<String> {
    for url in urls {
        cache.enqueue(url);
    }
    cache.start_queued(MAX_INFLIGHT)
}

impl State {
    fn send_link_previews(&mut self, sends: Vec<String>) {
        let Some(host) = &mut self.host else {
            return;
        };
        for url in sends {
            host.request(request(&url), Fetch::LinkPreview(url));
        }
    }

    /// Starts the preview reads newly rendered bare links need. The rows report
    /// the links as they render, so a poll never walks every chat transcript.
    pub(crate) fn link_previews_tick(&mut self) {
        if self.host.is_none() {
            return;
        }
        let scanned = self.chat.link_scan.borrow_mut().take_rendered();
        let sends = {
            let mut cache = self.chat.previews.borrow_mut();
            for url in &scanned.left {
                cache.release_attempt(url);
            }
            preview_sends(&mut cache, &scanned.entered)
        };
        self.send_link_previews(sends);
    }

    /// Settles one preview read; every failure is the cache's null miss.
    pub(crate) fn link_preview_fetched(&mut self, url: String, result: Result<Value, HttpError>) {
        let host = link_previews::link_host(&url).unwrap_or_else(|| "(invalid)".to_owned());
        let preview = match result {
            Ok(value) => match serde_json::from_value::<Option<LinkPreview>>(value) {
                Ok(preview) => preview,
                Err(_) => {
                    log::warn!("[chat] link preview for {host} had an unreadable body");
                    None
                }
            },
            Err(_) => {
                log::info!("[chat] link preview for {host} did not resolve");
                None
            }
        };
        let connected = self.host.is_some();
        let sends = {
            let mut cache = self.chat.previews.borrow_mut();
            let evicted = cache.settle(&url, preview);
            for old in evicted {
                if !self.chat.link_scan.borrow().active_contains(&old) {
                    cache.release_attempt(&old);
                }
            }
            if connected {
                cache.start_queued(MAX_INFLIGHT)
            } else {
                Vec::new()
            }
        };
        self.send_link_previews(sends);
    }
}

#[cfg(test)]
#[path = "link_previews_tests.rs"]
mod tests;
