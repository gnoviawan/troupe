//! Chat link chips: bare-URL detection, the renderer-session preview cache and
//! the label fallbacks of `lib/chat-links.ts`, `lib/link-preview-api.ts` and
//! `LinkChip.tsx`. No fetching lives here; the app carries the host route.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

/// `LinkPreview` (`shared/types/ipc.types.ts`), the `data` of `POST /link/preview`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreview {
    /// The final URL after redirects.
    pub url: String,
    /// `og:title`, else `twitter:title`, else `<title>`.
    #[serde(default)]
    pub title: Option<String>,
    /// `og:site_name` when the page sets it.
    #[serde(default)]
    pub site_name: Option<String>,
    /// `data:<mime>;base64,…` favicon.
    #[serde(default)]
    pub icon_data_uri: Option<String>,
}

/// What the session cache knows for one URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peek<'a> {
    /// Nothing was asked yet. Visually this is the loading state.
    Unknown,
    /// Asked, not settled.
    Loading,
    /// The host resolved a preview.
    Ready(&'a LinkPreview),
    /// The host or transport failed, or the page had no preview: show the plain link.
    Miss,
}

/// The renderer-session cache of `loadLinkPreview`: settled entries are capped
/// at 300 in first-settled order; requests in flight are de-duplicated outside it.
#[derive(Clone, Debug, Default)]
pub struct LinkPreviews {
    settled: BTreeMap<String, Option<LinkPreview>>,
    order: VecDeque<String>,
    /// Requests waiting for an inflight slot, in first-seen order.
    queued: VecDeque<String>,
    queued_set: BTreeSet<String>,
    inflight: BTreeSet<String>,
    /// Every URL this session already asked for. Eviction keeps the mark until
    /// the app reports the chip unmounted; a still-rendered chip can therefore
    /// not enter an evict/refetch loop.
    attempted: BTreeSet<String>,
}

impl LinkPreviews {
    pub const MAX_ENTRIES: usize = 300;

    /// Adds `url` to the fetch queue unless this session already asked for it.
    pub fn enqueue(&mut self, url: &str) -> bool {
        if self.settled.contains_key(url)
            || self.inflight.contains(url)
            || self.queued_set.contains(url)
            || self.attempted.contains(url)
        {
            return false;
        }
        if self.queued_set.insert(url.to_owned()) {
            self.queued.push_back(url.to_owned());
            return true;
        }
        false
    }

    /// Starts queued requests up to `cap` total inflight, in first-seen order.
    pub fn start_queued(&mut self, cap: usize) -> Vec<String> {
        let mut out = Vec::new();
        while self.inflight.len() < cap {
            let Some(url) = self.queued.pop_front() else {
                break;
            };
            self.queued_set.remove(&url);
            self.attempted.insert(url.clone());
            self.inflight.insert(url.clone());
            out.push(url);
        }
        out
    }

    /// Puts reads whose transport was replaced back at the front of the queue.
    /// Their completions can no longer arrive, so they must not keep the cap.
    pub fn requeue_inflight(&mut self) {
        let lost: Vec<_> = std::mem::take(&mut self.inflight).into_iter().collect();
        for url in lost.into_iter().rev() {
            self.attempted.remove(&url);
            if self.queued_set.insert(url.clone()) {
                self.queued.push_front(url);
            }
        }
    }

    /// Marks `url` requested. True only when this call should send the request.
    pub fn begin(&mut self, url: &str) -> bool {
        if self.settled.contains_key(url)
            || self.inflight.contains(url)
            || self.attempted.contains(url)
            || self.queued_set.contains(url)
        {
            return false;
        }
        self.attempted.insert(url.to_owned());
        self.inflight.insert(url.to_owned())
    }

    /// Settles one request; every failure is the `None` miss, as in React.
    /// Returns the entries eviction removed. Their attempt marks stay until
    /// the caller knows whether those chips are still rendered.
    pub fn settle(&mut self, url: &str, preview: Option<LinkPreview>) -> Vec<String> {
        self.inflight.remove(url);
        let mut evicted = Vec::new();
        if !self.settled.contains_key(url) {
            while self.settled.len() >= Self::MAX_ENTRIES {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.settled.remove(&oldest);
                evicted.push(oldest);
            }
            self.order.push_back(url.to_owned());
        }
        self.settled.insert(url.to_owned(), preview);
        evicted
    }

    /// Lets an unmounted URL resolve again when it is newly reported. URLs
    /// still in the settled cache, queue, or inflight set remain de-duplicated.
    pub fn release_attempt(&mut self, url: &str) {
        self.attempted.remove(url);
    }

    /// The cached state of `url`.
    pub fn peek(&self, url: &str) -> Peek<'_> {
        match self.settled.get(url) {
            Some(Some(preview)) => Peek::Ready(preview),
            Some(None) => Peek::Miss,
            None if self.inflight.contains(url) || self.queued_set.contains(url) => Peek::Loading,
            None => Peek::Unknown,
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.settled.len()
    }

    /// Reads actually on the wire, not the ones still waiting in the queue.
    pub fn inflight_len(&self) -> usize {
        self.inflight.len()
    }

    /// Requests waiting for an inflight slot.
    pub fn queued_len(&self) -> usize {
        self.queued.len()
    }
}

/// One plain-text or bare-link segment (`LinkSegment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkSegment {
    Text(String),
    Link(String),
}

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn stop(c: char) -> bool {
    c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`' | '\u{E000}'..='\u{E00F}')
}

fn http_at(text: &str, at: usize) -> bool {
    let rest = text.get(at..).unwrap_or("");
    rest.len() >= "http://".len()
        && (rest
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
            || rest
                .get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("https://")))
}

/// `trimUrlCandidate`: trailing sentence punctuation and unbalanced closing
/// brackets stay outside the link, in one linear pass.
pub fn trim_url_candidate(raw: &str) -> String {
    let mut counts: BTreeMap<char, usize> = BTreeMap::new();
    for c in raw.chars() {
        if matches!(c, ')' | ']' | '}' | '(' | '[' | '{') {
            *counts.entry(c).or_insert(0) += 1;
        }
    }
    let mut end = raw.len();
    while end > 0 {
        let last = raw[..end].chars().next_back().expect("nonempty slice");
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '…') {
            end -= last.len_utf8();
            continue;
        }
        let open = match last {
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => None,
        };
        if let Some(open) = open
            && counts.get(&last).copied().unwrap_or(0) > counts.get(&open).copied().unwrap_or(0)
        {
            *counts.get_mut(&last).expect("counted closer") -= 1;
            end -= last.len_utf8();
            continue;
        }
        break;
    }
    raw[..end].to_owned()
}

/// A string that parses as an `http(s)` URL with a host (`isHttpUrl`).
pub fn is_http_url(text: &str) -> bool {
    url::Url::parse(text).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !host.is_empty())
    })
}

/// `splitLinks`: text and bare `http(s)` URL segments, in order.
pub fn split_links(text: &str) -> Vec<LinkSegment> {
    let mut out = Vec::new();
    let mut last = 0;
    let mut scan = 0;
    while scan < text.len() {
        let Some((at, c)) = text[scan..]
            .char_indices()
            .next()
            .map(|(i, c)| (scan + i, c))
        else {
            break;
        };
        scan = at + c.len_utf8();
        if c != 'h' && c != 'H' {
            continue;
        }
        if !http_at(text, at) {
            continue;
        }
        let boundary = text[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !word(before));
        if !boundary {
            continue;
        }
        let mut end = text.len();
        for (i, ch) in text[at..].char_indices() {
            if stop(ch) {
                end = at + i;
                break;
            }
        }
        let raw_end = end;
        let raw = &text[at..raw_end];
        scan = raw_end.max(scan);
        let url = trim_url_candidate(raw);
        if !is_http_url(&url) || url.len() <= "https://".len() {
            continue;
        }
        if at > last {
            out.push(LinkSegment::Text(text[last..at].to_owned()));
        }
        out.push(LinkSegment::Link(url.clone()));
        last = at + url.len();
    }
    if last < text.len() {
        out.push(LinkSegment::Text(text[last..].to_owned()));
    }
    out
}

/// The parsed hostname, when `url` has one.
pub fn link_host(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    (!host.is_empty()).then(|| host.to_owned())
}

/// The hostname without a leading `www.`, the chip label before a title loads.
pub fn link_host_label(url: &str) -> String {
    let Some(host) = link_host(url) else {
        return url.to_owned();
    };
    host.strip_prefix("www.").unwrap_or(&host).to_owned()
}

/// `LinkChip`'s label: page title, then site name; a settled miss (or a link
/// still streaming) falls back to the URL, while a loading one shows its host.
pub fn chip_label(url: &str, peek: Peek<'_>, resolve: bool) -> String {
    if let Peek::Ready(preview) = peek {
        if let Some(title) = &preview.title {
            return title.clone();
        }
        if let Some(site) = &preview.site_name {
            return site.clone();
        }
    }
    if matches!(peek, Peek::Miss) || !resolve {
        url.to_owned()
    } else {
        link_host_label(url)
    }
}

#[cfg(test)]
#[path = "link_previews_tests.rs"]
mod tests;
