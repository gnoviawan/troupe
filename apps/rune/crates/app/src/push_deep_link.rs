//! Push notification deep links for Rune:
//! - Builds Rune-owned `/rune/?host=<hostId>&chat=<chatId>` URLs so clicks load Rune directly
//!   and never lose query parameters across the `/` → `/rune/` redirect.
//! - Resolves target hosts against live authenticated identity, navigates to another saved host's
//!   best route (`/rune/?host=...&chat=...`) when distinct, and falls back to an already-cached
//!   chat within a bounded 3-second window when the host is offline or unreachable.

use std::collections::{HashMap, HashSet};

use client::link::Status;
use model::remote::{SavedHost, SavedHostRoute, normalize_route_url};
use troupe_protocol::ws::RouteKind;

use crate::push_platform::{DeepLink, bridge, build_deep_link, parse_deep_link};
use crate::push_storage;
use crate::{Route, State};

/// Bounded wait before opening an already-cached chat when the host cannot be reached.
pub const DEEP_LINK_FALLBACK_TIMEOUT_SECS: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PendingDeepLink {
    pub target: DeepLink,
    pub from_initial_url: bool,
    pub armed_at: Option<f64>,
    pub offline_fallback_applied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeepLinkOutcome {
    OpenedChat,
    OpenedHostHome,
    OpenedCached,
    SwitchedHost,
    HostMismatch,
    PendingHost,
    NoTarget,
}

/// Pick the best navigable route origin for `host` that differs from `exclude_origin`.
/// Mirrors React `p3`'s `pickSavedHostRouteUrl`: prefers HTTPS, then most recent successful
/// network hint, then direct (`Tailnet`/`Lan`) routes, then most recently seen route.
pub fn pick_saved_host_route_url(host: &SavedHost, exclude_origin: &str) -> Option<String> {
    if host.archived {
        return None;
    }
    let excluded = normalize_route_url(exclude_origin);
    let mut seen = HashSet::new();
    let mut candidates: Vec<SavedHostRoute> = Vec::new();
    for route in &host.routes {
        let Some(normalized) = normalize_route_url(&route.url) else {
            continue;
        };
        if excluded.as_deref() == Some(normalized.as_str()) || !seen.insert(normalized.clone()) {
            continue;
        }
        let mut copy = route.clone();
        copy.url = normalized;
        candidates.push(copy);
    }
    if candidates.is_empty() {
        return None;
    }

    let mut hint_rank: HashMap<String, usize> = HashMap::new();
    for hint in &host.network_hints {
        if let Some(normalized) = normalize_route_url(&hint.route_url) {
            let next_rank = hint_rank.len();
            hint_rank.entry(normalized).or_insert(next_rank);
        }
    }

    candidates.sort_by(|a, b| {
        let a_https = u8::from(!a.url.starts_with("https:"));
        let b_https = u8::from(!b.url.starts_with("https:"));
        a_https
            .cmp(&b_https)
            .then_with(|| {
                let a_hint = hint_rank.get(&a.url).copied().unwrap_or(usize::MAX);
                let b_hint = hint_rank.get(&b.url).copied().unwrap_or(usize::MAX);
                a_hint.cmp(&b_hint)
            })
            .then_with(|| {
                let a_direct = u8::from(!matches!(a.kind, RouteKind::Tailnet | RouteKind::Lan));
                let b_direct = u8::from(!matches!(b.kind, RouteKind::Tailnet | RouteKind::Lan));
                a_direct.cmp(&b_direct)
            })
            .then_with(|| b.last_seen_at.cmp(&a.last_seen_at))
    });

    candidates.into_iter().next().map(|r| r.url)
}

/// Build a validated Rune deep-link URL on a saved host's normalized route origin.
pub fn build_saved_host_deep_link_url(
    route_origin: &str,
    host_id: &str,
    chat_id: Option<&str>,
) -> Option<String> {
    if host_id.is_empty() {
        return None;
    }
    let normalized = normalize_route_url(route_origin)?;
    let relative = build_deep_link(host_id, chat_id);
    Some(format!("{normalized}{relative}"))
}

fn is_host_unreachable(status: &Status) -> bool {
    // `Stopped` is the pre-connect boot state (`connection::Channel::from_link` maps it to
    // "connecting"), so a cold launch must wait for the connect attempt or its bounded
    // budget before treating a deep link as offline. Only a real failure counts here.
    matches!(status, Status::HostOffline | Status::Halted { .. })
}

impl State {
    fn push_current_origin(&self) -> String {
        if !self.push.env.origin.is_empty() {
            return self.push.env.origin.clone();
        }
        self.session.server.clone()
    }

    fn has_loaded_in_memory_chat(&self, chat_id: &str) -> bool {
        if !self.session.chats.is_loaded || !self.session.chat.loaded.contains(chat_id) {
            return false;
        }
        self.session.chat.acp.sessions.contains_key(chat_id)
    }

    fn stored_host_id_for_current_origin(&self) -> Option<String> {
        if let Some(stored) = push_storage::load_last_host_id(self.push.store.as_ref()) {
            return Some(stored);
        }
        let origin = self.push_current_origin();
        if origin.is_empty() {
            return None;
        }
        let now_ms = crate::ids::now_ms() as u64;
        self.remote_hosts.find_by_url(&origin, now_ms).map(|host| host.id)
    }

    /// Parse a launch query string and queue its deep link.
    pub fn push_deep_link_start(&mut self, search: &str) {
        let Some(target) = parse_deep_link(search) else {
            return;
        };
        log::info!("[push] launch deep link captured");
        self.push.pending_deep_link = Some(PendingDeepLink {
            target,
            from_initial_url: true,
            armed_at: None,
            offline_fallback_applied: false,
        });
        let now = self.now;
        self.resolve_deep_link_at(now);
    }

    /// Queue a deep link received in-place from `public/sw.js` (`troupe:push-navigate`).
    pub fn push_deep_link_receive(&mut self, target: DeepLink, now: f64) -> DeepLinkOutcome {
        log::info!("[push] in-place push-navigate deep link received");
        self.push.pending_deep_link = Some(PendingDeepLink {
            target,
            from_initial_url: false,
            armed_at: None,
            offline_fallback_applied: false,
        });
        self.resolve_deep_link_at(now)
    }

    /// Convenience wrapper using `self.now`.
    pub fn resolve_deep_link(&mut self) -> DeepLinkOutcome {
        let now = self.now;
        self.resolve_deep_link_at(now)
    }

    /// Resolve a pending deep link at timestamp `now` (seconds).
    pub fn resolve_deep_link_at(&mut self, now: f64) -> DeepLinkOutcome {
        let Some(pending) = self.push.pending_deep_link.clone() else {
            return DeepLinkOutcome::NoTarget;
        };
        let target = &pending.target;
        if target.host_id.is_none() && target.chat_id.is_none() {
            self.push.pending_deep_link = None;
            return DeepLinkOutcome::NoTarget;
        }

        if let Some(target_host) = target.host_id.as_deref() {
            if let Some(current_host) = self.session.remote_host.as_ref().map(|h| h.id.clone()) {
                if current_host != target_host {
                    let origin = self.push_current_origin();
                    let now_ms = crate::ids::now_ms() as u64;
                    let saved = self.remote_hosts.get(target_host, now_ms);
                    let destination = saved
                        .as_ref()
                        .and_then(|host| pick_saved_host_route_url(host, &origin))
                        .and_then(|route| {
                            build_saved_host_deep_link_url(
                                &route,
                                target_host,
                                target.chat_id.as_deref(),
                            )
                        });
                    self.push.pending_deep_link = None;
                    if let Some(url) = destination {
                        log::info!("[push] deep link targets saved host; navigating to saved route");
                        self.push.last_navigation = Some(url.clone());
                        bridge::navigate_to(&url);
                        return DeepLinkOutcome::SwitchedHost;
                    }
                    log::warn!(
                        "[push] deep link targets another host without a distinct saved route; refusing to open"
                    );
                    return DeepLinkOutcome::HostMismatch;
                }

                // Authenticated host matches `target_host`.
                self.push.pending_deep_link = None;
                if pending.from_initial_url {
                    bridge::clear_deep_link_query();
                }
                if pending.offline_fallback_applied {
                    return DeepLinkOutcome::OpenedCached;
                }
                return self.open_deep_link_target(target.chat_id.as_deref());
            }

            // Host not yet authenticated: arm bounded fallback timer.
            let armed_at = pending.armed_at.unwrap_or(now);
            if let Some(slot) = self.push.pending_deep_link.as_mut() {
                slot.armed_at = Some(armed_at);
            }
            if !pending.offline_fallback_applied
                && (is_host_unreachable(&self.session.status)
                    || now - armed_at >= DEEP_LINK_FALLBACK_TIMEOUT_SECS)
            {
                return self.try_offline_cached_fallback(target_host, target.chat_id.as_deref());
            }
            return DeepLinkOutcome::PendingHost;
        }

        // Hostless deep link (`?chat=<id>`).
        self.push.pending_deep_link = None;
        if pending.from_initial_url {
            bridge::clear_deep_link_query();
        }
        self.open_deep_link_target(target.chat_id.as_deref())
    }

    fn open_deep_link_target(&mut self, chat_id: Option<&str>) -> DeepLinkOutcome {
        self.route = Route::Workspace;
        if let Some(chat_id) = chat_id.filter(|id| !id.is_empty()) {
            self.chat_open_asked(chat_id);
            self.session.chat_route.pending = Some(chat_id.to_owned());
            log::info!("[push] opening deep-linked chat");
            DeepLinkOutcome::OpenedChat
        } else {
            self.session.chat_route.pending = None;
            log::info!("[push] opening deep-linked host workspace");
            DeepLinkOutcome::OpenedHostHome
        }
    }

    fn try_offline_cached_fallback(
        &mut self,
        target_host: &str,
        chat_id: Option<&str>,
    ) -> DeepLinkOutcome {
        let Some(chat_id) = chat_id.filter(|id| !id.is_empty()) else {
            return DeepLinkOutcome::PendingHost;
        };
        let Some(stored_host) = self.stored_host_id_for_current_origin() else {
            return DeepLinkOutcome::PendingHost;
        };
        if stored_host != target_host {
            log::warn!(
                "[push] offline fallback refused: stored host does not match deep-link target"
            );
            return DeepLinkOutcome::PendingHost;
        }
        let available = self.has_loaded_in_memory_chat(chat_id)
            || self.hydrate_offline_cached_chat(target_host, chat_id);
        if !available {
            return DeepLinkOutcome::PendingHost;
        }
        if let Some(slot) = self.push.pending_deep_link.as_mut() {
            slot.offline_fallback_applied = true;
        }
        self.chat_open_asked(chat_id);
        self.route = Route::Workspace;
        if self.session.workspace.ready {
            self.session.chat_route.pending = Some(chat_id.to_owned());
        } else {
            // Cold offline boot without a live workspace: open the hydrated cached chat directly
            // in the quick-chat view so the user can read it immediately. Crew would cover it.
            self.leave_crew_for_code();
            self.session.chat_route.pending = None;
            self.new_chat.quick = Some(crate::new_chat::QuickView::Chat(chat_id.to_owned()));
        }
        log::info!("[push] host unreachable; opening cached chat from persistent offline cache");
        DeepLinkOutcome::OpenedCached
    }

    /// Poll the bounded offline deep-link fallback timer; returns `(changed, next_wake)`.
    pub(crate) fn deep_link_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let Some(pending) = self.push.pending_deep_link.clone() else {
            return (false, None);
        };
        if self.session.remote_host.is_some() {
            let outcome = self.resolve_deep_link_at(now);
            return (outcome != DeepLinkOutcome::PendingHost, None);
        }
        if pending.offline_fallback_applied {
            return (false, None);
        }
        let armed_at = match pending.armed_at {
            Some(at) => at,
            None => {
                if let Some(slot) = self.push.pending_deep_link.as_mut() {
                    slot.armed_at = Some(now);
                }
                now
            }
        };
        let deadline = armed_at + DEEP_LINK_FALLBACK_TIMEOUT_SECS;
        if is_host_unreachable(&self.session.status) || now >= deadline {
            let outcome = self.resolve_deep_link_at(now);
            return (outcome == DeepLinkOutcome::OpenedCached, None);
        }
        (false, Some(deadline))
    }
}
