//! Saved remote hosts and the pure route-choice state machine.
//!
//! The store pins a host by its authenticated identity and keeps only public
//! host data beside it: addresses, labels and network hints. Credentials stay
//! in the credential unit's store; `credentials` is only an opaque reference.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{AuthHost, Route, RouteKind};
use url::Url;

pub const ADVERTISED_ROUTE_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000;
pub const NETWORK_HINT_TTL_MS: u64 = 30 * 24 * 60 * 60 * 1000;
pub const NETWORK_HINT_LIMIT: usize = 16;
pub const ROUTE_FALLBACK_DELAY_MS: u64 = 250;
pub const ROUTE_PROBE_TIMEOUT_MS: u64 = 3_000;
pub const ROUTE_STANDBY_HEALTH_MS: u64 = 10_000;
pub const ROUTE_VOLUNTARY_SWITCH_DWELL_MS: u64 = 30_000;
pub const ROUTE_MAX_CONCURRENT_PROBES: usize = 3;
pub const MIXED_CONTENT_ROUTE_REASON: &str = "LAN requires a secure address from this page";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedRouteSource {
    Advertised,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedHostRoute {
    pub url: String,
    pub kind: RouteKind,
    pub source: SavedRouteSource,
    pub first_seen_at: u64,
    pub last_seen_at: u64,
}

/// A reference to credential material owned elsewhere; never secret material.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedHostCredentialSlot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteNetworkHint {
    pub epoch: u64,
    pub route_url: String,
    pub last_success_at: u64,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedHost {
    pub id: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub custom_display_name: bool,
    pub public_spki: String,
    pub routes: Vec<SavedHostRoute>,
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<SavedHostCredentialSlot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network_hints: Vec<RouteNetworkHint>,
}

/// Canonical base URL used for route identity: scheme + host + effective port.
#[must_use]
pub fn normalize_route_url(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    if url.scheme() == "ws" {
        url.set_scheme("http").ok()?;
    } else if url.scheme() == "wss" {
        url.set_scheme("https").ok()?;
    }
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    url.set_path("");
    url.set_query(None);
    url.set_fragment(None);
    Some(url.as_str().trim_end_matches('/').to_owned())
}

/// Effective HTTP/WS base URL for a saved route (`{origin}/v1/relay/{host_id}` for `RouteKind::Relay`).
#[must_use]
pub fn route_endpoint_base(route: &SavedHostRoute, host_id: &str) -> Option<String> {
    let base = normalize_route_url(&route.url)?;
    if route.kind == RouteKind::Relay {
        Some(format!("{base}/v1/relay/{host_id}"))
    } else {
        Some(base)
    }
}

fn route_kind(kind: &RouteKind) -> bool {
    matches!(
        kind,
        RouteKind::Lan | RouteKind::Tailnet | RouteKind::Tunnel | RouteKind::Custom | RouteKind::Relay
    )
}

fn normalize_advertised(route: &Route, now: u64) -> Option<SavedHostRoute> {
    let url = normalize_route_url(&route.url)?;
    if !route_kind(&route.kind) {
        return None;
    }
    Some(SavedHostRoute {
        url,
        kind: route.kind,
        source: SavedRouteSource::Advertised,
        first_seen_at: now,
        last_seen_at: now,
    })
}

/// Merge route advertisements into an existing ordered route list.
#[must_use]
pub fn merge_advertised_routes(
    existing: &[SavedHostRoute],
    advertised: &[Route],
    now: u64,
) -> Vec<SavedHostRoute> {
    let mut incoming = HashMap::new();
    let mut incoming_order = Vec::new();
    for route in advertised {
        if let Some(normalized) = normalize_advertised(route, now) {
            if !incoming.contains_key(&normalized.url) {
                incoming_order.push(normalized.url.clone());
            }
            incoming.insert(normalized.url.clone(), normalized);
        }
    }

    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    for route in existing {
        let Some(url) = normalize_route_url(&route.url) else {
            continue;
        };
        if !seen.insert(url.clone()) {
            continue;
        }
        if let Some(advertised) = incoming.get(&url) {
            merged.push(SavedHostRoute {
                url,
                kind: advertised.kind,
                last_seen_at: now,
                ..route.clone()
            });
            continue;
        }
        if route.source == SavedRouteSource::Advertised
            && now.saturating_sub(route.last_seen_at) > ADVERTISED_ROUTE_TTL_MS
        {
            continue;
        }
        merged.push(SavedHostRoute { url, ..route.clone() });
    }
    for url in incoming_order {
        if !seen.contains(&url)
            && let Some(route) = incoming.get(&url)
        {
            merged.push(route.clone());
        }
    }
    merged
}

fn prune_hints(hints: &[RouteNetworkHint], now: u64) -> Vec<RouteNetworkHint> {
    let mut fresh: Vec<RouteNetworkHint> = hints
        .iter()
        .filter(|hint| now.saturating_sub(hint.last_success_at) <= NETWORK_HINT_TTL_MS)
        .cloned()
        .collect();
    fresh.sort_by_key(|hint| std::cmp::Reverse(hint.last_success_at));
    fresh.truncate(NETWORK_HINT_LIMIT);
    fresh
}

/// The authenticated host key changed under a saved host id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKeyChanged {
    pub host_id: String,
}

impl std::fmt::Display for HostKeyChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pinned key changed for host {}; reset and pair again", self.host_id)
    }
}

impl std::error::Error for HostKeyChanged {}

/// Saved hosts keyed by host id. Pure state; the app persists its serialization.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedHosts {
    #[serde(default)]
    hosts: BTreeMap<String, SavedHost>,
}

impl SavedHosts {
    #[must_use]
    pub fn hosts(&self) -> Vec<SavedHost> {
        self.hosts.values().cloned().collect()
    }

    #[must_use]
    pub fn get(&self, id: &str, now: u64) -> Option<SavedHost> {
        self.hosts.get(id).map(|host| self.pruned(host, now))
    }

    #[must_use]
    pub fn find_by_url(&self, raw_url: &str, now: u64) -> Option<SavedHost> {
        if let Ok(parsed) = Url::parse(raw_url)
            && let Some(rest) = parsed.path().strip_prefix("/v1/relay/")
            && let Some(host_id) = rest.split('/').next().filter(|id| !id.is_empty())
        {
            return self.get(host_id, now).filter(|h| !h.archived);
        }
        let url = normalize_route_url(raw_url)?;
        self.hosts
            .values()
            .find(|host| {
                !host.archived
                    && host
                        .routes
                        .iter()
                        .any(|route| {
                            route.kind != RouteKind::Relay
                                && normalize_route_url(&route.url).as_deref() == Some(url.as_str())
                        })
            })
            .or_else(|| {
                self.hosts.values().find(|host| {
                    !host.archived
                        && host.routes.iter().any(|route| {
                            normalize_route_url(&route.url).as_deref() == Some(url.as_str())
                        })
                })
            })
            .map(|host| self.pruned(&host.clone(), now))
    }

    /// Create or refresh a host from an authenticated host identity.
    pub fn upsert_host(&mut self, identity: &AuthHost, advertised: &[Route], now: u64) -> Result<SavedHost, HostKeyChanged> {
        let existing = self.get(&identity.id, now);
        if existing.as_ref().is_some_and(|host| host.public_spki != identity.public_spki) {
            return Err(HostKeyChanged { host_id: identity.id.clone() });
        }
        let keep_custom_name = existing.as_ref().is_some_and(|h| h.custom_display_name);
        let display_name = if keep_custom_name {
            existing.as_ref().map_or_else(|| identity.display_name.clone(), |h| h.display_name.clone())
        } else {
            identity.display_name.clone()
        };
        let host = SavedHost {
            id: identity.id.clone(),
            display_name,
            custom_display_name: keep_custom_name,
            public_spki: identity.public_spki.clone(),
            routes: merge_advertised_routes(existing.as_ref().map_or(&[], |h| h.routes.as_slice()), advertised, now),
            archived: existing.as_ref().is_some_and(|h| h.archived),
            credentials: existing.as_ref().and_then(|h| h.credentials.clone()),
            network_hints: existing.as_ref().map_or_else(Vec::new, |h| h.network_hints.clone()),
        };
        self.hosts.insert(host.id.clone(), host.clone());
        Ok(host)
    }

    /// Merge one `routes.changed` set for a host already pinned by identity.
    pub fn merge_routes(&mut self, host_id: &str, advertised: &[Route], now: u64) -> Option<SavedHost> {
        let existing = self.get(host_id, now)?;
        let mut host = existing.clone();
        host.routes = merge_advertised_routes(&existing.routes, advertised, now);
        self.hosts.insert(host.id.clone(), host.clone());
        Some(host)
    }

    /// Add or refresh a caller-supplied route. Manual routes never expire.
    pub fn add_manual_route(
        &mut self,
        host_id: &str,
        raw_url: &str,
        kind: RouteKind,
        now: u64,
    ) -> Option<SavedHost> {
        let url = normalize_route_url(raw_url)?;
        let existing = self.get(host_id, now)?;
        let mut host = existing.clone();
        let index = host.routes.iter().position(|route| route.url == url);
        let manual = SavedHostRoute {
            url: url.clone(),
            kind,
            source: SavedRouteSource::Manual,
            first_seen_at: index.map_or(now, |at| host.routes[at].first_seen_at),
            last_seen_at: now,
        };
        if let Some(at) = index {
            host.routes[at] = manual;
        } else {
            host.routes.push(manual);
        }
        self.hosts.insert(host.id.clone(), host.clone());
        Some(host)
    }

    /// Remember which route authenticated on this connectivity epoch.
    pub fn record_route_success(
        &mut self,
        host_id: &str,
        raw_url: &str,
        epoch: u64,
        now: u64,
    ) -> Option<SavedHost> {
        let url = normalize_route_url(raw_url)?;
        let existing = self.get(host_id, now)?;
        let mut host = existing.clone();
        let mut hints: Vec<RouteNetworkHint> = prune_hints(&host.network_hints, now)
            .into_iter()
            .filter(|hint| !(hint.epoch == epoch && hint.route_url == url))
            .collect();
        hints.insert(
            0,
            RouteNetworkHint {
                epoch,
                route_url: url,
                last_success_at: now,
            },
        );
        host.network_hints = prune_hints(&hints, now);
        self.hosts.insert(host.id.clone(), host.clone());
        Some(host)
    }

    pub fn set_archived(&mut self, host_id: &str, archived: bool, now: u64) -> Option<SavedHost> {
        let mut host = self.get(host_id, now)?;
        host.archived = archived;
        self.hosts.insert(host.id.clone(), host.clone());
        Some(host)
    }

    /// Rename a saved host locally on this device; preserved across reconnects.
    pub fn rename_host(&mut self, host_id: &str, display_name: &str, now: u64) -> Option<SavedHost> {
        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut host = self.get(host_id, now)?;
        host.display_name = trimmed.to_owned();
        host.custom_display_name = true;
        self.hosts.insert(host.id.clone(), host.clone());
        Some(host)
    }

    /// Saved computers that came from the Connect server at `connect_url` and are not in
    /// `listed`. Only Connect advertises a relay route, so an advertised one names the server
    /// a computer came from. A manual route means the user paired it directly, and it stays.
    /// Reads the stored routes, not the pruned ones: an entry left behind for longer than the
    /// route TTL still has to be recognized.
    #[must_use]
    pub fn hosts_off_account(&self, connect_url: &str, listed: &HashSet<String>) -> Vec<SavedHost> {
        let Some(origin) = normalize_route_url(connect_url) else { return Vec::new() };
        let from_account = |route: &SavedHostRoute| {
            route.source == SavedRouteSource::Advertised && route.kind == RouteKind::Relay && route.url == origin
        };
        self.hosts
            .values()
            .filter(|host| {
                !listed.contains(&host.id)
                    && host.routes.iter().any(from_account)
                    && !host.routes.iter().any(|route| route.source == SavedRouteSource::Manual)
            })
            .cloned()
            .collect()
    }

    /// Remove only `host_id` from the saved-host map.
    pub fn remove_host(&mut self, host_id: &str) -> bool {
        self.hosts.remove(host_id).is_some()
    }

    fn pruned(&self, host: &SavedHost, now: u64) -> SavedHost {
        SavedHost {
            routes: merge_advertised_routes(&host.routes, &[], now),
            network_hints: prune_hints(&host.network_hints, now),
            ..host.clone()
        }
    }
}

/// Most recent timestamp across a host's routes and network hints, if any.
#[must_use]
pub fn saved_host_last_seen_at(host: &SavedHost) -> Option<u64> {
    host.routes
        .iter()
        .map(|route| route.last_seen_at)
        .chain(host.network_hints.iter().map(|hint| hint.last_success_at))
        .max()
}

/// The newest successful route hint for this connectivity epoch.
#[must_use]
pub fn last_successful_route_url(host: &SavedHost, epoch: u64) -> Option<String> {
    host.network_hints
        .iter()
        .find(|hint| hint.epoch == epoch)
        .map(|hint| hint.route_url.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRoute {
    pub route: SavedHostRoute,
    pub delayed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedRoute {
    pub route: SavedHostRoute,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RouteRacePlan {
    pub candidates: Vec<PlannedRoute>,
    pub blocked: Vec<BlockedRoute>,
}

fn is_direct(route: &SavedHostRoute) -> bool {
    matches!(route.kind, RouteKind::Lan | RouteKind::Tailnet)
}

fn normalized_saved(route: &SavedHostRoute) -> Option<SavedHostRoute> {
    let url = normalize_route_url(&route.url)?;
    Some(SavedHostRoute { url, ..route.clone() })
}

/// Filter mixed-content-forbidden routes and order the rest. The network hint
/// changes order only; it never relaxes authentication or host pinning.
#[must_use]
pub fn plan_route_race(
    routes: &[SavedHostRoute],
    page_protocol: Option<&str>,
    last_successful_url: Option<&str>,
) -> RouteRacePlan {
    let mut blocked = Vec::new();
    let mut permitted = Vec::new();
    let secure_page = page_protocol == Some("https:");
    for original in routes {
        let Some(route) = normalized_saved(original) else {
            continue;
        };
        if secure_page && route.url.starts_with("http:") {
            blocked.push(BlockedRoute {
                route,
                reason: MIXED_CONTENT_ROUTE_REASON.to_owned(),
            });
            continue;
        }
        permitted.push(route);
    }

    let last_url = last_successful_url.and_then(normalize_route_url);
    let last = last_url
        .as_ref()
        .and_then(|url| permitted.iter().find(|route| route.url == *url).cloned());
    let direct: Vec<SavedHostRoute> = permitted
        .iter()
        .filter(|route| Some(&route.url) != last_url.as_ref() && is_direct(route))
        .cloned()
        .collect();
    let mut fallback: Vec<SavedHostRoute> = permitted
        .iter()
        .filter(|route| Some(&route.url) != last_url.as_ref() && !is_direct(route))
        .cloned()
        .collect();
    fallback.sort_by_key(|route| usize::from(route.kind == RouteKind::Relay));
    let mut candidates = Vec::new();
    if let Some(route) = last {
        candidates.push(PlannedRoute { route, delayed: false });
    }
    candidates.extend(direct.into_iter().map(|route| PlannedRoute { route, delayed: false }));
    candidates.extend(fallback.into_iter().map(|route| PlannedRoute { route, delayed: true }));
    RouteRacePlan { candidates, blocked }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RaceEvent {
    Tick { now: u64 },
    ProbeFailed { url: String, now: u64, error: String },
    ProbeSucceeded { url: String, now: u64, host_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RaceEffect {
    StartProbe { route: SavedHostRoute, deadline: u64 },
    CancelProbe { url: String },
    WakeAt(u64),
    Won { route: SavedHostRoute },
    Failed { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveProbe {
    route: SavedHostRoute,
    deadline: u64,
}

/// The route race as a pure state machine: callers start probes for
/// [`RaceEffect::StartProbe`], report their outcome, and cancel losers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteRacer {
    host_id: String,
    plan: RouteRacePlan,
    next_index: usize,
    active: BTreeMap<String, ActiveProbe>,
    fallback_open: bool,
    fallback_due: Option<u64>,
    completed: usize,
    settled: bool,
    max_concurrent: usize,
    probe_timeout_ms: u64,
}

impl RouteRacer {
    #[must_use]
    pub fn start(
        host_id: &str,
        routes: &[SavedHostRoute],
        page_protocol: Option<&str>,
        last_successful_url: Option<&str>,
        now: u64,
    ) -> (Self, Vec<RaceEffect>) {
        Self::start_with_limits(
            host_id,
            routes,
            page_protocol,
            last_successful_url,
            now,
            ROUTE_MAX_CONCURRENT_PROBES,
            ROUTE_FALLBACK_DELAY_MS,
            ROUTE_PROBE_TIMEOUT_MS,
        )
    }

    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_limits(
        host_id: &str,
        routes: &[SavedHostRoute],
        page_protocol: Option<&str>,
        last_successful_url: Option<&str>,
        now: u64,
        max_concurrent: usize,
        fallback_delay_ms: u64,
        probe_timeout_ms: u64,
    ) -> (Self, Vec<RaceEffect>) {
        let plan = plan_route_race(routes, page_protocol, last_successful_url);
        let max_concurrent = max_concurrent.clamp(1, ROUTE_MAX_CONCURRENT_PROBES);
        let mut racer = Self {
            host_id: host_id.to_owned(),
            fallback_due: plan
                .candidates
                .iter()
                .any(|planned| planned.delayed)
                .then_some(now + fallback_delay_ms),
            plan,
            next_index: 0,
            active: BTreeMap::new(),
            fallback_open: false,
            completed: 0,
            settled: false,
            max_concurrent,
            probe_timeout_ms,
        };
        let mut fx = Vec::new();
        if racer.plan.candidates.is_empty() {
            racer.settled = true;
            fx.push(RaceEffect::Failed {
                message: "no usable routes for host".to_owned(),
            });
            return (racer, fx);
        }
        if let Some(due) = racer.fallback_due {
            fx.push(RaceEffect::WakeAt(due));
        }
        racer.pump(now, &mut fx);
        (racer, fx)
    }

    #[must_use]
    pub fn plan(&self) -> &RouteRacePlan {
        &self.plan
    }

    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn step(&mut self, event: RaceEvent) -> Vec<RaceEffect> {
        let mut fx = Vec::new();
        match event {
            RaceEvent::Tick { now } => {
                if self.settled {
                    return fx;
                }
                if self.fallback_due.is_some_and(|due| now >= due) {
                    self.fallback_due = None;
                    self.fallback_open = true;
                }
                let expired: Vec<(String, u64)> = self
                    .active
                    .iter()
                    .filter(|(_, probe)| now >= probe.deadline)
                    .map(|(url, probe)| (url.clone(), probe.deadline))
                    .collect();
                for (url, _deadline) in expired {
                    self.fail(
                        &url,
                        now,
                        format!("route probe timed out after {}ms", self.probe_timeout_ms),
                        &mut fx,
                    );
                }
                self.pump(now, &mut fx);
            }
            RaceEvent::ProbeFailed { url, now, error } => self.fail(&url, now, error, &mut fx),
            RaceEvent::ProbeSucceeded { url, now, host_id } => {
                if host_id != self.host_id {
                    self.fail(&url, now, "route authenticated as a different host".to_owned(), &mut fx);
                    return fx;
                }
                let Some(probe) = self.active.remove(&url) else {
                    return fx;
                };
                self.settled = true;
                let losers: Vec<String> = self.active.keys().cloned().collect();
                self.active.clear();
                for loser in losers {
                    fx.push(RaceEffect::CancelProbe { url: loser });
                }
                fx.push(RaceEffect::Won { route: probe.route });
            }
        }
        fx
    }

    fn fail(&mut self, url: &str, now: u64, error: String, fx: &mut Vec<RaceEffect>) {
        if self.settled || self.active.remove(url).is_none() {
            return;
        }
        let _ = error;
        self.completed += 1;
        if self.completed == self.plan.candidates.len() {
            self.settled = true;
            fx.push(RaceEffect::Failed {
                message: format!("no route authenticated as host {}", self.host_id),
            });
            return;
        }
        self.pump(now, fx);
    }

    fn pump(&mut self, now: u64, fx: &mut Vec<RaceEffect>) {
        if self.settled {
            return;
        }
        while self.active.len() < self.max_concurrent && self.next_index < self.plan.candidates.len() {
            if let Some(offset) = self.plan.candidates[self.next_index..].iter().position(|p| p.delayed)
                && self.active.len() >= self.max_concurrent - 1
            {
                if !self.fallback_open { return; }
                let fallback = self.plan.candidates.remove(self.next_index + offset);
                self.plan.candidates.insert(self.next_index, fallback);
            }
            let planned = self.plan.candidates[self.next_index].clone();
            if planned.delayed && !self.fallback_open {
                return;
            }
            self.next_index += 1;
            let deadline = now + self.probe_timeout_ms;
            self.active.insert(
                planned.route.url.clone(),
                ActiveProbe {
                    route: planned.route.clone(),
                    deadline,
                },
            );
            fx.push(RaceEffect::StartProbe {
                route: planned.route,
                deadline,
            });
        }
    }
}

/// Session-scoped connectivity epoch. Native callers may replace the seed with
/// a locally salted network fingerprint; browsers bump it on connectivity changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectivityEpoch {
    value: u64,
}

impl ConnectivityEpoch {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { value: seed }
    }

    pub fn bump(&mut self) {
        self.value += 1;
    }

    #[must_use]
    pub fn current(&self) -> u64 {
        self.value
    }
}

/// Flap prevention for standby direct routes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteSwitchPolicy {
    healthy_since: HashMap<String, u64>,
    last_voluntary_switch_at: Option<u64>,
}

impl RouteSwitchPolicy {
    pub fn note_healthy(&mut self, route_url: &str, now: u64) {
        if let Some(url) = normalize_route_url(route_url) {
            self.healthy_since.entry(url).or_insert(now);
        }
    }

    pub fn note_unhealthy(&mut self, route_url: &str) {
        if let Some(url) = normalize_route_url(route_url) {
            self.healthy_since.remove(&url);
        }
    }

    pub fn note_voluntary_switch(&mut self, now: u64) {
        self.last_voluntary_switch_at = Some(now);
    }

    #[must_use]
    pub fn should_switch(
        &self,
        current: &SavedHostRoute,
        candidate: &SavedHostRoute,
        current_failed: bool,
        now: u64,
    ) -> bool {
        if current_failed {
            return true;
        }
        if !is_direct(candidate)
            || !matches!(
                current.kind,
                RouteKind::Tunnel | RouteKind::Custom | RouteKind::Relay
            )
        {
            return false;
        }
        let current_url = normalize_route_url(&current.url);
        let Some(candidate_url) = normalize_route_url(&candidate.url) else {
            return false;
        };
        if Some(&candidate_url) == current_url.as_ref() {
            return false;
        }
        let Some(since) = self.healthy_since.get(&candidate_url) else {
            return false;
        };
        if now.saturating_sub(*since) < ROUTE_STANDBY_HEALTH_MS {
            return false;
        }
        self.last_voluntary_switch_at
            .is_none_or(|last| now.saturating_sub(last) >= ROUTE_VOLUNTARY_SWITCH_DWELL_MS)
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
