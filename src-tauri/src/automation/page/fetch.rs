//! Fetches the page a routine watches: one plain request over https, no
//! cookies, no login data, no proxy, nothing that the page wants besides. Each
//! step of the way is checked anew: the address, the addresses behind its name,
//! the site's `robots.txt`. No address is ever logged.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use parking_lot::Mutex;
use reqwest::header::{self, HeaderMap};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use troupe_protocol::ws::CrewPageProblem;
use url::Url;

use super::address;
use super::robots::Robots;
use crate::mcp_catalog::icon::{guarded_resolver, system_lookup, Lookup, Refused};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// All of one look: every redirect and every `robots.txt` on the way.
const LOOK_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_REDIRECTS: usize = 4;
pub(super) const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROBOTS_BYTES: usize = 256 * 1024;
/// The longest `ETag` or date that is kept to ask again with.
const MAX_MARK_BYTES: usize = 500;
const ROBOTS_FOR_MS: i64 = 24 * 60 * 60 * 1000;
/// The longest that a "come back later" is kept.
const MAX_WAIT_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Sites remembered at once. Of more, those nobody asks now are forgotten.
const MAX_SITES: usize = 500;
/// Names of one site whose rules are remembered at once.
const MAX_HOSTS: usize = 20;
/// Pages read at once.
const READINGS: usize = 2;
/// Says who asks and why, so that a site can tell and say no.
const USER_AGENT: &str = "Troupe/1.0 (looks at a page for one person; +https://usetroupe.dev)";
const ACCEPT: &str = "text/html,application/xhtml+xml";

/// Where the requests may go.
pub struct Door {
    allows: fn(IpAddr) -> bool,
    lookup: Lookup,
    /// A test's own server, which answers for every name.
    #[cfg(test)]
    local_port: Option<u16>,
}

impl Door {
    /// Public addresses outside this computer's network, over https.
    pub(crate) fn public() -> Self {
        Self {
            allows: address::is_open,
            lookup: system_lookup(),
            #[cfg(test)]
            local_port: None,
        }
    }

    /// The names that `lookup` knows, and a server on this computer at `port`.
    /// Everything but the way to that server is checked as for a real page.
    #[cfg(test)]
    pub(crate) fn to_test_server(lookup: Lookup, port: u16) -> Self {
        Self {
            allows: address::is_open_in_tests,
            lookup,
            local_port: Some(port),
        }
    }

    /// Reaches nothing at all.
    #[cfg(test)]
    pub(crate) fn shut() -> Self {
        Self {
            allows: |_| false,
            lookup: Arc::new(|_| Box::pin(async { Ok(Vec::new()) })),
            local_port: None,
        }
    }

    #[cfg(not(test))]
    fn over_https(&self) -> bool {
        true
    }

    #[cfg(test)]
    fn over_https(&self) -> bool {
        self.local_port.is_none()
    }

    #[cfg(not(test))]
    fn wire(&self, url: &Url) -> Url {
        url.clone()
    }

    #[cfg(test)]
    fn wire(&self, url: &Url) -> Url {
        let mut url = url.clone();
        if let Some(port) = self.local_port {
            url.set_scheme("http").unwrap();
            url.set_port(Some(port)).unwrap();
        }
        url
    }
}

/// What a site gives a page to be asked later whether it changed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Where it was given. It goes to no other address.
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modified: Option<String>,
}

pub(super) struct Ask<'a> {
    pub url: &'a Url,
    /// The site it has to stay on. `None` when a person only tries an address:
    /// they then see where it ended.
    pub within: Option<&'a str>,
    pub mark: Option<&'a Mark>,
    /// The page was read before. Its name in this computer's network is then that
    /// of a hotel or a train that has not let it in yet, and no answer.
    pub is_known: bool,
}

pub(super) enum Got {
    /// The site says that nothing changed since [`Ask::mark`].
    Same,
    Page(Fetched),
}

pub(super) struct Fetched {
    pub url: Url,
    pub html: String,
    pub mark: Option<Mark>,
}

/// Why there is no page, and when the site wants to be asked again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub problem: CrewPageProblem,
    pub not_before: Option<i64>,
}

impl From<CrewPageProblem> for Refusal {
    fn from(problem: CrewPageProblem) -> Self {
        Self {
            problem,
            not_before: None,
        }
    }
}

const NO_ANSWER: Refusal = Refusal {
    problem: CrewPageProblem::NoAnswer,
    not_before: None,
};

/// What is known of one site. Whoever holds it is the only one that asks there.
#[derive(Default)]
struct Site {
    /// By host, with when it was read.
    robots: HashMap<String, (i64, Robots)>,
    /// The site said to come back later.
    not_before: i64,
}

pub struct Fetcher {
    client: reqwest::Client,
    door: Door,
    sites: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Site>>>>,
    /// Whose turn it is to be read.
    pub(super) reading: Arc<Semaphore>,
}

enum Answer {
    Same,
    Page {
        html: String,
        mark: Option<Mark>,
    },
    /// It is elsewhere.
    To(Url),
}

impl Fetcher {
    pub(crate) fn new(door: Door) -> reqwest::Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT)
            .no_proxy()
            .referer(false)
            .https_only(door.over_https())
            .dns_resolver(guarded_resolver(door.allows, door.lookup.clone()))
            // Each step is checked by `follow` before it is taken.
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            client,
            door,
            sites: Mutex::new(HashMap::new()),
            reading: Arc::new(Semaphore::new(READINGS)),
        })
    }

    pub(super) async fn fetch(&self, ask: &Ask<'_>, now_ms: i64) -> Result<Got, Refusal> {
        tokio::time::timeout(LOOK_TIMEOUT, self.follow(ask, now_ms))
            .await
            .unwrap_or(Err(NO_ANSWER))
    }

    async fn follow(&self, ask: &Ask<'_>, now_ms: i64) -> Result<Got, Refusal> {
        let not_in_yet = |refusal: Refusal| match refusal.problem {
            CrewPageProblem::AddressRefused if ask.is_known => NO_ANSWER,
            _ => refusal,
        };
        let mut url = ask.url.clone();
        for _ in 0..=MAX_REDIRECTS {
            address::check(&url)?;
            let name = address::site_of(&url);
            if ask.within.is_some_and(|site| site != name) {
                return Err(CrewPageProblem::Moved.into());
            }
            let site = self.site(&name);
            let mut site = site.lock().await;
            if site.not_before > now_ms {
                return Err(Refusal {
                    not_before: Some(site.not_before),
                    ..NO_ANSWER
                });
            }
            let may_look = self.may_look(&mut site, &url, now_ms).await;
            if !may_look.map_err(not_in_yet)? {
                return Err(CrewPageProblem::Refuses.into());
            }
            let mark = ask.mark.filter(|mark| mark.url == url.as_str());
            let answer = self.get(&url, mark, now_ms).await;
            match answer.map_err(not_in_yet) {
                Ok(Answer::Same) => return Ok(Got::Same),
                Ok(Answer::Page { html, mark }) => {
                    return Ok(Got::Page(Fetched { url, html, mark }))
                }
                Ok(Answer::To(next)) => {
                    if address::is_sign_in(&next) && !address::is_sign_in(ask.url) {
                        return Err(CrewPageProblem::SignInNeeded.into());
                    }
                    url = address::without_from_where(next);
                }
                Err(refusal) => {
                    site.not_before = refusal.not_before.unwrap_or(0);
                    return Err(refusal);
                }
            }
        }
        Err(NO_ANSWER)
    }

    fn site(&self, name: &str) -> Arc<tokio::sync::Mutex<Site>> {
        let mut sites = self.sites.lock();
        if sites.len() >= MAX_SITES {
            sites.retain(|_, site| Arc::strong_count(site) > 1);
        }
        Arc::clone(sites.entry(name.to_string()).or_default())
    }

    async fn get(&self, url: &Url, mark: Option<&Mark>, now_ms: i64) -> Result<Answer, Refusal> {
        let mut request = self
            .client
            .get(self.door.wire(url))
            .header(header::ACCEPT, ACCEPT);
        if let Some(mark) = mark {
            if let Some(etag) = &mark.etag {
                request = request.header(header::IF_NONE_MATCH, etag);
            }
            if let Some(modified) = &mark.modified {
                request = request.header(header::IF_MODIFIED_SINCE, modified);
            }
        }
        let response = request.send().await.map_err(|error| refused(&error))?;
        let (status, headers) = (response.status(), response.headers());
        if status == StatusCode::NOT_MODIFIED && mark.is_some() {
            return Ok(Answer::Same);
        }
        if status.is_redirection() {
            let next = text_of(headers, header::LOCATION).and_then(|to| url.join(&to).ok());
            return next.map(Answer::To).ok_or(NO_ANSWER);
        }
        // Some sites check whether a person asks, and say so with any status.
        if headers.contains_key("cf-mitigated") {
            return Err(CrewPageProblem::Refuses.into());
        }
        if !status.is_success() {
            return Err(refusal_of(status, headers, now_ms));
        }
        let kind = text_of(headers, header::CONTENT_TYPE).unwrap_or_default();
        let kind = kind
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let is_page = matches!(kind.as_str(), "" | "text/html" | "application/xhtml+xml");
        // Not asked for, so nobody here can read it.
        let is_packed = headers.contains_key(header::CONTENT_ENCODING);
        if !is_page || is_packed {
            return Err(CrewPageProblem::Unreadable.into());
        }
        let short = |name| text_of(headers, name).filter(|text| text.len() <= MAX_MARK_BYTES);
        let mark = Mark {
            url: url.to_string(),
            etag: short(header::ETAG),
            modified: short(header::LAST_MODIFIED),
        };
        let mark = Some(mark).filter(|mark| mark.etag.is_some() || mark.modified.is_some());
        let (body, is_whole) = read_body(response, MAX_PAGE_BYTES).await?;
        if !is_whole {
            return Err(CrewPageProblem::Unreadable.into());
        }
        let html = String::from_utf8_lossy(&body).into_owned();
        Ok(Answer::Page { html, mark })
    }

    /// Whether the site's `robots.txt` lets Troupe look at `url`. It is read
    /// once a day; while it cannot be read, nothing is fetched.
    async fn may_look(&self, site: &mut Site, url: &Url, now_ms: i64) -> Result<bool, Refusal> {
        let host = url.host_str().unwrap_or_default();
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        let is_of_today =
            |read_at: i64| (0..ROBOTS_FOR_MS).contains(&now_ms.saturating_sub(read_at));
        site.robots.retain(|_, (read_at, _)| is_of_today(*read_at));
        if let Some((_, robots)) = site.robots.get(host) {
            return Ok(robots.allows(path));
        }
        let robots = self.read_robots(url).await?;
        let allows = robots.allows(path);
        // A site may lead to another name of it at each look.
        if site.robots.len() >= MAX_HOSTS {
            site.robots.clear();
        }
        site.robots.insert(host.to_string(), (now_ms, robots));
        Ok(allows)
    }

    async fn read_robots(&self, page: &Url) -> Result<Robots, Refusal> {
        let mut url = page.join("/robots.txt").map_err(|_| NO_ANSWER)?;
        for _ in 0..=MAX_REDIRECTS {
            address::check(&url)?;
            let request = self.client.get(self.door.wire(&url));
            let response = request.send().await.map_err(|error| refused(&error))?;
            let status = response.status();
            if status.is_redirection() {
                let to = text_of(response.headers(), header::LOCATION);
                url = to.and_then(|to| url.join(&to).ok()).ok_or(NO_ANSWER)?;
                continue;
            }
            if status.is_success() {
                let (body, _) = read_body(response, MAX_ROBOTS_BYTES).await?;
                return Ok(Robots::read(&String::from_utf8_lossy(&body)));
            }
            // A site without the file has no rules.
            return if status.is_client_error() {
                Ok(Robots::default())
            } else {
                Err(NO_ANSWER)
            };
        }
        Ok(Robots::default())
    }
}

/// At most `limit` bytes of the body, and whether that is all of it.
async fn read_body(response: reqwest::Response, limit: usize) -> Result<(Vec<u8>, bool), Refusal> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| NO_ANSWER)?;
        let room = limit - body.len();
        if chunk.len() > room {
            body.extend_from_slice(&chunk[..room]);
            return Ok((body, false));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((body, true))
}

fn text_of(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    Some(headers.get(name)?.to_str().ok()?.to_string())
}

/// Why a request did not get through.
fn refused(error: &reqwest::Error) -> Refusal {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = source {
        if current.downcast_ref::<Refused>() == Some(&Refused::NonPublicAddress) {
            return CrewPageProblem::AddressRefused.into();
        }
        source = current.source();
    }
    NO_ANSWER
}

fn refusal_of(status: StatusCode, headers: &HeaderMap, now_ms: i64) -> Refusal {
    let not_before = text_of(headers, header::RETRY_AFTER)
        .and_then(|after| retry_at(&after, now_ms))
        .filter(|_| {
            matches!(
                status,
                StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
            )
        });
    if not_before.is_some() {
        return Refusal {
            not_before,
            ..NO_ANSWER
        };
    }
    match status {
        StatusCode::NOT_FOUND | StatusCode::GONE => CrewPageProblem::Gone.into(),
        StatusCode::UNAUTHORIZED => CrewPageProblem::SignInNeeded.into(),
        StatusCode::REQUEST_TIMEOUT => NO_ANSWER,
        status if status.is_client_error() => CrewPageProblem::Refuses.into(),
        _ => NO_ANSWER,
    }
}

/// When to ask again: `Retry-After` in seconds or as a date, a week at most.
fn retry_at(after: &str, now_ms: i64) -> Option<i64> {
    let after = after.trim();
    let at = match after.parse::<i64>() {
        Ok(seconds) => now_ms.saturating_add(seconds.saturating_mul(1_000)),
        Err(_) => chrono::DateTime::parse_from_rfc2822(after)
            .ok()?
            .timestamp_millis(),
    };
    (at > now_ms).then(|| at.min(now_ms + MAX_WAIT_MS))
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
