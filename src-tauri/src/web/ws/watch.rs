//! `watch` / `unwatch` handlers: subscriptions to the watches of
//! [`crate::web::watch::WatchHub`] (projects, chat-history index, agent
//! roster, project file changes, store keys, project terminal set, chat
//! activity and details, SSH events for a host-local connection, browser screencasts, and
//! the Crew record).
//! The notify watchers behind the `fs` watch live in
//! [`crate::web::fs_watcher::FsWatchHub`]; connection close releases every
//! subscription through `ConnectionCleanup`.

use super::*;
use crate::web::watch::{
    agents_state, chat_activity_state, chat_details_state, chat_history_state, fs_state,
    projects_state, store_state, terminals_state, SubscribeError, WatchKind, WatchRevision,
};

/// `watch` / `unwatch` payload: `{watch, scope?}`.
#[derive(Debug, Deserialize)]
struct WatchPayload {
    watch: String,
    #[serde(default)]
    scope: String,
}

fn parse_watch(payload: &Value, request: &str) -> Result<(WatchKind, String), String> {
    let parsed: WatchPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("malformed {request} payload (want watch, scope?): {e}"))?;
    let kind = WatchKind::parse(&parsed.watch)
        .ok_or_else(|| format!("unknown watch `{}`", parsed.watch))?;
    if !kind.accepts_scope(&parsed.scope) {
        return Err(format!(
            "watch `{}` has no scope `{}`",
            parsed.watch, parsed.scope
        ));
    }
    Ok((kind, parsed.scope))
}

/// `watch{watch, scope?}`: subscribe this connection to a watch. The
/// full-state frame (`reset`, revision `n = 1`) is queued before the reply, so
/// the client holds the state when the reply arrives; deltas follow under
/// `n + 1`. Watching again replaces the subscription and sends fresh state.
/// An `fs` watch of an unknown, archived or unwatchable project is `not_found`;
/// a `store` watch on a host without a store is `STORE_UNAVAILABLE`.
pub(super) fn handle_watch(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (kind, scope) = match parse_watch(payload, "watch") {
        Ok(parsed) => parsed,
        Err(message) => return WsReply::err(id, WsErrorCode::Unsupported, message),
    };
    let relay = &env.relay;
    let hub = relay.watches();
    let subscribed = match kind {
        WatchKind::Projects
        | WatchKind::ChatHistory
        | WatchKind::Agents
        | WatchKind::ChatActivity => hub.subscribe(kind, &scope, &env.out_tx, || match kind {
            WatchKind::Projects => projects_state(&env.registry),
            WatchKind::ChatHistory => chat_history_state(relay, env.history_mode),
            WatchKind::ChatActivity => chat_activity_state(relay),
            _ => agents_state(&env.acp),
        }),
        WatchKind::ChatDetails => {
            WsRelaySink::pace_chat_details(relay);
            hub.subscribe(kind, &scope, &env.out_tx, || chat_details_state(relay))
        }
        WatchKind::Terminals => hub.subscribe(kind, &scope, &env.out_tx, || {
            terminals_state(&env.pty, &scope)
        }),
        WatchKind::Store => {
            let Some(store) = env.store.as_ref() else {
                return WsReply::err_with_code(
                    id,
                    "STORE_UNAVAILABLE",
                    "server store is unavailable",
                );
            };
            let Some(identity) = env.identity.get() else {
                return WsReply::err(
                    id,
                    WsErrorCode::Unauthorized,
                    "a store watch needs an authenticated connection",
                );
            };
            // The key must be one this device may read: shared, or its own
            // device partition.
            if let Err(violation) = crate::web::store::classify(&scope, &identity.device_id) {
                return WsReply::err_with_code(id, "STORE_KEY_SCOPE", violation.0);
            }
            hub.subscribe(kind, &scope, &env.out_tx, || {
                store_state(store, &scope, identity)
            })
        }
        WatchKind::Ssh => {
            // The capability check already admitted only a host-local
            // connection (`ws_request_requirement`).
            let Some(ssh) = relay.ssh() else {
                return WsReply::err(id, WsErrorCode::Unsupported, "this host does not serve SSH");
            };
            let Some(owner) = super::ssh::ssh_owner(env) else {
                return WsReply::err(
                    id,
                    WsErrorCode::Unauthorized,
                    "SSH requires an authenticated principal",
                );
            };
            hub.subscribe(kind, &owner, &env.out_tx, || {
                crate::web::desktop_mode::ssh_state_for(&ssh, &owner)
            })
        }
        WatchKind::BrowserScreencast => {
            let host = match super::browser_pane::screencast_watch_allowed(&id, &scope, env) {
                Ok(host) => host,
                Err(reply) => return *reply,
            };
            let subscribed = hub.subscribe(kind, &scope, &env.out_tx, || json!({ "tabId": scope }));
            if subscribed.is_ok() {
                let label = scope.clone();
                tokio::spawn(async move {
                    if let Err(e) = host.watcher_joined(&label).await {
                        log::info!("[ws] browser screencast did not start: {e}");
                    }
                });
            }
            subscribed
        }
        WatchKind::Crew => {
            let Some(crew) = crate::crew::installed() else {
                return WsReply::err(
                    id,
                    WsErrorCode::Unsupported,
                    "Crew is not available on this host",
                );
            };
            let group = crate::crew::rooms::watch::scope_group(&scope);
            if group.is_some() || scope == crate::crew::rooms::watch::GROUPS_SCOPE {
                return watch_rooms(id, &scope, group, &crew, env);
            }
            if scope == crate::crew::rooms::works::WORKS_SCOPE {
                return super::crew_works::watch_works(id, env);
            }
            if scope == crate::crew::teams::TEAMS_SCOPE {
                return super::crew_teams::watch_teams(id, &crew, env);
            }
            if scope == crate::crew::messenger::link::SCOPE {
                return super::crew_messenger::watch_messenger(id, env);
            }
            let of_automations = [
                crate::crew::routine_watch::ROUTINES_SCOPE,
                crate::crew::initiative::INITIATIVE_SCOPE,
            ];
            let service = if of_automations.contains(&scope.as_str()) {
                let Some(service) = crate::automation::service::installed() else {
                    return super::crew_routines::unavailable(id);
                };
                Some(service)
            } else {
                None
            };
            if scope == crate::crew::skills::SKILLS_SCOPE {
                // What it finds comes as a delta, or is in the state already.
                let crew = Arc::clone(&crew);
                tokio::task::spawn_blocking(move || crew.look_at_skill_files());
            }
            if scope == crate::crew::made::MADE_SCOPE {
                crew.look_at_made();
            }
            let subscribed = hub.try_subscribe(kind, &scope, &env.out_tx, || {
                let read = match &service {
                    Some(service) if scope == crate::crew::initiative::INITIATIVE_SCOPE => {
                        crate::crew::initiative::watch_value(service, &crew)
                    }
                    Some(service) => {
                        crate::crew::routine_watch::watch_value(service, &crew.state())
                    }
                    None if scope == "requests" => Ok(crew.requests.view()),
                    None if scope == crate::crew::remembered::REMEMBERED_SCOPE => {
                        Ok(crew.remembered.value())
                    }
                    None if scope == crate::crew::skills::SKILLS_SCOPE => Ok(crew.skills.value()),
                    None if scope == crate::crew::made::MADE_SCOPE => Ok(crew.made.value()),
                    None => Ok(crate::crew::view_value(&crew.view())),
                };
                read.inspect_err(|error| log::warn!("[ws] watch crew could not be read: {error}"))
                    .ok()
            });
            if scope.is_empty() {
                crew.watch_folders(relay);
            }
            subscribed
        }
        WatchKind::Fs => {
            let Some(root) = env.registry.canonical_root(&scope) else {
                log::warn!("[ws] watch fs refused: failure=not_found project_id={scope}");
                return WsReply::err(id, WsErrorCode::NotFound, "project not found");
            };
            if relay
                .fs_watches()
                .subscribe(&env.registry, hub, &scope, &env.out_tx)
                .is_err()
            {
                return WsReply::err(id, WsErrorCode::NotFound, "project not found");
            }
            let subscribed = hub.subscribe(kind, &scope, &env.out_tx, || fs_state(&root));
            if subscribed.is_err() {
                relay.fs_watches().unsubscribe(&scope, &env.out_tx);
            }
            subscribed
        }
    };
    watch_reply(id, kind, &scope, subscribed)
}

/// The `groups` scope of the `crew` watch, or the transcript of `group`.
fn watch_rooms(
    id: String,
    scope: &str,
    group: Option<&str>,
    crew: &crate::crew::CrewStore,
    env: &HandlerEnv,
) -> WsReply {
    use crate::crew::rooms::watch::groups_value;

    let Some(rooms) = crate::crew::rooms::installed() else {
        return super::crew_rooms::unavailable(id);
    };
    let is_gone = || group.is_some_and(|group| crew.state().group(group).is_none());
    if is_gone() {
        return WsReply::err(id, WsErrorCode::NotFound, "group not found");
    }
    let kind = WatchKind::Crew;
    let hub = env.relay.watches();
    let subscribed = hub.subscribe(kind, scope, &env.out_tx, || match group {
        Some(group) => rooms.group_state(group),
        None => groups_value(crew, rooms.store()),
    });
    // Again after the subscription: a group deleted from here on ends it, so
    // no watch outlives its group.
    if is_gone() {
        hub.unsubscribe(kind, scope, &env.out_tx);
        return WsReply::err(id, WsErrorCode::NotFound, "group not found");
    }
    watch_reply(id, kind, scope, subscribed)
}

pub(super) fn watch_reply(
    id: String,
    kind: WatchKind,
    scope: &str,
    subscribed: Result<WatchRevision, SubscribeError>,
) -> WsReply {
    match subscribed {
        Ok(revision) => {
            log::info!("[ws] watch subscribed watch={}", kind.as_str());
            WsReply::ok(
                id,
                Some(json!({ "watch": kind.as_str(), "scope": scope, "revision": revision })),
            )
        }
        Err(SubscribeError::QueueFull) => WsReply::err(
            id,
            WsErrorCode::RateLimited,
            "connection queue is full; retry the watch",
        ),
        Err(SubscribeError::Closed) => {
            WsReply::err(id, WsErrorCode::RateLimited, "connection is closing")
        }
        // Only the scopes of the automation service are refused for this.
        Err(SubscribeError::StateUnread) => {
            let code = if scope == crate::crew::initiative::INITIATIVE_SCOPE {
                "CREW_INITIATIVE_FAILED"
            } else {
                "CREW_ROUTINES_FAILED"
            };
            WsReply::err_with_code(id, code, "the state could not be read; retry the watch")
        }
    }
}

/// `unwatch{watch, scope?}`: release the subscription (an `fs` watch releases
/// its notify watcher on the last one). Always succeeds for a well-formed
/// request, subscribed or not: a client tearing down after the project was
/// removed must not see an error.
pub(super) fn handle_unwatch(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (kind, scope) = match parse_watch(payload, "unwatch") {
        Ok(parsed) => parsed,
        Err(message) => return WsReply::err(id, WsErrorCode::Unsupported, message),
    };
    let internal_scope = if kind == WatchKind::Ssh {
        super::ssh::ssh_owner(env).unwrap_or_default()
    } else {
        scope.clone()
    };
    let mut was_subscribed = env
        .relay
        .watches()
        .unsubscribe(kind, &internal_scope, &env.out_tx);
    if kind == WatchKind::Fs {
        was_subscribed |= env.relay.fs_watches().unsubscribe(&scope, &env.out_tx);
    }
    if kind == WatchKind::BrowserScreencast {
        if let Some(host) = crate::browser_host::installed() {
            let label = scope.clone();
            tokio::spawn(async move { host.watcher_left(&label).await });
        }
    }
    log::info!(
        "[ws] unwatch watch={} was_subscribed={was_subscribed}",
        kind.as_str()
    );
    WsReply::ok(id, Some(json!({ "watch": kind.as_str(), "scope": scope })))
}
