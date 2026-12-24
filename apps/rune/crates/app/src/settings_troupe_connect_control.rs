//! Troupe Connect control-plane replies: meta, fleet, repositories, sign-in, approval,
//! removal, and grant/token minting (`#2386`). Split from `settings_troupe_connect`.

use model::connect::{
    ConnectEntitlement, ConnectFleetReply, ConnectMetaReply, ConnectRemoteRepo, ConnectSession,
    ConnectUserSummary, normalize_connect_url,
};
use serde_json::Value;

use crate::State;
use crate::settings_troupe_connect_api::{
    ConnectApiError, ConnectControlAsk, OAUTH_POLL_INTERVAL_S, OAUTH_POLL_MAX_S, OAUTH_TIMEOUT,
    OAuthPollState, encode_component, save_persisted_session,
};

const OAUTH_TICKET_EXPIRED_MESSAGE: &str =
    "The GitHub sign-in ticket expired before the browser opened. Try signing in again.";

impl State {
    /// A sign-in finished: replies still out for any earlier session (its fleet, its
    /// repositories, its token's 401) are dropped from here on.
    pub(crate) fn troupe_connect_adopt_session(
        &mut self,
        session: ConnectSession,
        entitlement: Option<ConnectEntitlement>,
    ) {
        self.troupe_connect.model.bump_sign_in_generation();
        save_persisted_session(&session);
        self.troupe_connect.model.session = Some(session);
        if let Some(ent) = entitlement {
            self.troupe_connect.model.entitlement = Some(ent);
        }
        self.troupe_connect.model.clear_error();
        self.troupe_connect_sync_relay_auth();
        self.troupe_connect_refresh();
    }

    /// The Connect edge answered 401 for the current session's token: the session ends, and
    /// what is still in flight for it is dropped.
    pub(crate) fn troupe_connect_session_expired(&mut self) {
        self.troupe_connect.model.bump_sign_in_generation();
        self.troupe_connect_clear_session_state();
    }

    pub(crate) fn troupe_connect_control_replied(
        &mut self,
        ask: ConnectControlAsk,
        result: Result<Value, ConnectApiError>,
    ) {
        match ask {
            ConnectControlAsk::Meta { connect_url } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                self.troupe_connect.model.loading = false;
                if let Ok(value) = result
                    && let Ok(meta) = serde_json::from_value::<ConnectMetaReply>(value)
                {
                    self.troupe_connect.model.meta = Some(meta);
                }
            }
            ConnectControlAsk::Fleet {
                connect_url,
                seq,
                generation,
            } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                // Before the 401 branch: an old token's 401 must not clear a newer session.
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped a fleet reply from an older session");
                    return;
                }
                if seq < self.troupe_connect.fleet_floor {
                    log::info!("[troupe-connect] dropped a stale fleet reply (seq={seq})");
                    return;
                }
                self.troupe_connect.fleet_floor = seq;
                self.troupe_connect.model.loading = false;
                let mut read = false;
                match result {
                    Ok(value) => {
                        if let Ok(fleet) = serde_json::from_value::<ConnectFleetReply>(value) {
                            read = true;
                            // Only a read that landed makes an empty list mean "no computers".
                            self.troupe_connect.fleet_read_generation = Some(generation);
                            let now_ms = crate::ids::now_ms() as u64;
                            let this_host_id = self.this_desktop_host_id();
                            self.troupe_connect.model.apply_fleet(
                                fleet,
                                &mut self.remote_hosts,
                                now_ms,
                                this_host_id.as_deref(),
                            );
                            // The fleet carries the computer's current E2EE-only setting: a
                            // switch made since this route connected applies from here on.
                            let verdict = self.relay_plaintext_http();
                            if let Some(host) = &mut self.session.host {
                                host.fleet_plaintext_http(verdict);
                            }
                            self.troupe_connect_sync_relay_auth();
                            // Fleet sync only upserts, so persisting each host covers native (whole file)
                            // and web (per-host IndexedDB rows).
                            for host in self.remote_hosts.hosts() {
                                crate::remote_hosts::save_host(&self.remote_hosts, &host);
                            }
                            if let Some(session) = &self.troupe_connect.model.session {
                                save_persisted_session(session);
                            }
                            // A server opened directly opens once the fleet lists it.
                            self.first_run_direct_open();
                        }
                    }
                    Err(err) if err.status == 401 => {
                        log::info!("[troupe-connect] Connect session expired (401); clearing session");
                        self.troupe_connect_session_expired();
                    }
                    Err(err) if self.troupe_connect.account_watch.quiet_seq == Some(seq) => {
                        log::info!("[troupe-connect] a background fleet read failed: status={}", err.status);
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
                self.add_computer_fleet_answered(seq, read);
                if read {
                    self.forget_hosts_off_account();
                    // A computer that just joined gets its Projects section now, not at the next launch.
                    #[cfg(not(target_arch = "wasm32"))]
                    self.connect_saved_hosts();
                }
            }
            ConnectControlAsk::GithubRepos {
                connect_url,
                generation,
            } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped a repository list from an older session");
                    return;
                }
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        let repos_val = value.get("repos").cloned().unwrap_or(value);
                        if let Ok(repos) = serde_json::from_value::<Vec<ConnectRemoteRepo>>(repos_val) {
                            self.troupe_connect.remote_connect_repos = repos.clone();
                            self.troupe_connect
                                .model
                                .merge_github_repos(repos, &self.troupe_connect.local_host_repos);
                        }
                    }
                    Err(err) if err.status == 401 => {
                        log::info!("[troupe-connect] Connect session expired (401) on the repository list");
                        self.troupe_connect_session_expired();
                    }
                    Err(_) => {}
                }
            }
            ConnectControlAsk::TokenLogin {
                connect_url,
                generation,
            } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped a token-login reply from before sign-out");
                    return;
                }
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        if let Some((session, entitlement)) =
                            extract_authenticated_session(&connect_url, &value)
                        {
                            self.troupe_connect_adopt_session(session, entitlement);
                        } else {
                            self.troupe_connect.model.error = Some(
                                "Troupe Connect login response did not include a session token."
                                    .into(),
                            );
                        }
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::Logout => {
                // Record a failure without the token or body.
                match result {
                    Err(err) => log::warn!(
                        "[troupe-connect] logout request failed: status={} code={}",
                        err.status,
                        err.code.as_deref().unwrap_or("none")
                    ),
                    Ok(_) if self.troupe_connect.sign_out_unconfirmed => {
                        // The server revoked the token: the copy this device could not delete
                        // no longer signs anyone in.
                        log::info!("[troupe-connect] logout confirmed; finishing a sign-out whose local delete failed");
                        self.troupe_connect.sign_out_unconfirmed = false;
                        self.troupe_connect_clear_session_state();
                        self.troupe_connect.model.clear_error();
                    }
                    Ok(_) => {}
                }
            }
            ConnectControlAsk::StartOAuthPoll {
                connect_url,
                generation,
            } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped an OAuth poll start from before sign-out");
                    return;
                }
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        let poll_id = value.get("pollId").and_then(Value::as_str);
                        let poll_secret = value.get("pollSecret").and_then(Value::as_str);
                        let start_ticket = value.get("startTicket").and_then(Value::as_str);
                        let Some(((poll_id, poll_secret), start_ticket)) =
                            poll_id.zip(poll_secret).zip(start_ticket)
                        else {
                            self.troupe_connect.model.error = Some(
                                "Troupe Connect server returned an incomplete OAuth poll ticket."
                                    .into(),
                            );
                            return;
                        };
                        let now_ms = crate::ids::now_ms() as u64;
                        // An absent expiry gets the client's budget; a known one is kept as
                        // is, and a ticket already expired never opens the browser.
                        let server_ttl_s = match value.get("expiresAtMs").and_then(Value::as_u64) {
                            None => OAUTH_POLL_MAX_S,
                            Some(exp) if exp <= now_ms => {
                                log::warn!("[troupe-connect] the GitHub sign-in ticket expired before the browser opened");
                                self.troupe_connect.model.record_failure(
                                    Some(OAUTH_TIMEOUT),
                                    OAUTH_TICKET_EXPIRED_MESSAGE,
                                    None,
                                );
                                return;
                            }
                            Some(exp) => ((exp - now_ms) as f64 / 1_000.0).min(OAUTH_POLL_MAX_S),
                        };
                        let base = normalize_connect_url(&connect_url);
                        self.troupe_connect.pending_open_url = Some(format!(
                            "{base}/v1/auth/github/start?poll_ticket={}",
                            encode_component(start_ticket)
                        ));
                        self.troupe_connect.oauth_poll = Some(OAuthPollState {
                            connect_url: base,
                            poll_id: poll_id.to_owned(),
                            poll_secret: poll_secret.to_owned(),
                            started_at: self.now,
                            expires_at: self.now + server_ttl_s,
                            next_poll_at: self.now + OAUTH_POLL_INTERVAL_S,
                            in_flight: false,
                            generation,
                        });
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::CheckOAuthPoll { poll_id } => {
                let Some(active) = self.troupe_connect.oauth_poll.as_mut() else {
                    return;
                };
                if active.poll_id != poll_id {
                    return;
                }
                if active.generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped an OAuth poll reply from an older sign-in");
                    self.troupe_connect.oauth_poll = None;
                    return;
                }
                if active.expired(self.now) {
                    // The deadline passed while this request was out: its answer is too late.
                    self.troupe_connect_oauth_timed_out();
                    return;
                }
                active.in_flight = false;
                let connect_url = active.connect_url.clone();
                match result {
                    Ok(value) => match value.get("status").and_then(Value::as_str).unwrap_or("pending") {
                        "pending" => {
                            if let Some(poll) = self.troupe_connect.oauth_poll.as_mut() {
                                poll.next_poll_at = self.now + OAUTH_POLL_INTERVAL_S;
                            }
                        }
                        "authenticated" => {
                            self.troupe_connect.oauth_poll = None;
                            if let Some((session, entitlement)) =
                                extract_authenticated_session(&connect_url, &value)
                            {
                                self.troupe_connect_adopt_session(session, entitlement);
                            } else {
                                self.troupe_connect.model.error = Some(
                                    "GitHub sign-in finished without returning a session token."
                                        .into(),
                                );
                            }
                        }
                        _ => {
                            self.troupe_connect.oauth_poll = None;
                            let msg = value
                                .get("message")
                                .or_else(|| value.get("error"))
                                .and_then(Value::as_str)
                                .unwrap_or("GitHub sign-in failed or expired.");
                            self.troupe_connect.model.error = Some(msg.to_owned());
                        }
                    },
                    Err(err) if (400..500).contains(&err.status) => {
                        self.troupe_connect.oauth_poll = None;
                        self.troupe_connect.model.record_failure(
                            err.code.as_deref(),
                            &err.message,
                            err.details.as_ref(),
                        );
                    }
                    Err(_) => {
                        if let Some(poll) = self.troupe_connect.oauth_poll.as_mut() {
                            poll.next_poll_at = self.now + OAUTH_POLL_INTERVAL_S;
                        }
                    }
                }
            }
            ConnectControlAsk::ApproveHostRequest { request_id } => {
                self.troupe_connect.approving_requests.remove(&request_id);
                let ok = result.is_ok();
                match result {
                    Ok(_) => {
                        self.troupe_connect
                            .model
                            .pending_requests
                            .retain(|r| r.request_id != request_id);
                        self.troupe_connect.approval_codes.remove(&request_id);
                        self.troupe_connect.model.clear_error();
                        // Fleet reads still out were taken before the approval.
                        self.troupe_connect.fleet_floor = self.troupe_connect.fleet_seq + 1;
                        self.troupe_connect_fetch_control_plane();
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
                self.add_computer_join_replied(&request_id, ok);
            }
            ConnectControlAsk::RemoveFleetHost { host_id } => {
                self.troupe_connect.removing_hosts.remove(&host_id);
                match result {
                    Ok(_) => {
                        // Fleet reads still out were taken before the removal.
                        self.troupe_connect.fleet_floor = self.troupe_connect.fleet_seq + 1;
                        self.troupe_connect
                            .model
                            .fleet_hosts
                            .retain(|h| h.host_id != host_id);
                        if self.troupe_connect.model.composer_target_host_id.as_deref()
                            == Some(host_id.as_str())
                        {
                            self.troupe_connect.model.composer_target_host_id = None;
                        }
                        self.troupe_connect.model.clear_error();
                        self.troupe_connect_fetch_control_plane();
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::MintHostGrant {
                seq,
                host_id,
                generation,
            } => {
                if seq != self.troupe_connect.switch_seq {
                    return;
                }
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped a computer grant from an ended Connect session");
                    self.troupe_connect_abort_switch("the Connect session ended");
                    return;
                }
                match result {
                    Ok(value) => {
                        let grant = value
                            .get("grant")
                            .or_else(|| value.get("connectGrant"))
                            .or_else(|| value.get("token"))
                            .and_then(Value::as_str)
                            .filter(|g| !g.is_empty());
                        let Some(grant) = grant else {
                            self.toast_error(
                                "Failed to connect to computer",
                                "Troupe Connect did not return a valid enrollment grant.",
                            );
                            self.troupe_connect_abort_switch("no grant in the reply");
                            return;
                        };
                        let expires_at_ms = value.get("expiresAtMs").and_then(Value::as_u64);
                        let device = self.troupe_connect_device_auth();
                        device.set_connect_grant_until(&host_id, Some(grant.to_owned()), expires_at_ms);
                        self.troupe_connect_finish_host_switch(&host_id, device);
                    }
                    Err(err) => {
                        self.troupe_connect.model.record_failure(
                            err.code.as_deref(),
                            &err.message,
                            err.details.as_ref(),
                        );
                        self.toast_error("Failed to connect to computer", &err.message);
                        self.troupe_connect_abort_switch("the grant request failed");
                    }
                }
            }
            ConnectControlAsk::MintRepoToken {
                seq,
                repo_full_name,
                base_branch,
            } => {
                if seq != self.session.composer.launch_seq || self.session.composer.launching.is_none() {
                    return;
                }
                let clone_token = result.ok().and_then(|v| {
                    v.get("token")
                        .or_else(|| v.get("ephemeralCloneToken"))
                        .and_then(Value::as_str)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned)
                });
                self.troupe_connect_send_ensure_repo(
                    seq,
                    &repo_full_name,
                    base_branch.as_deref(),
                    clone_token.as_deref(),
                );
            }
        }
    }
}

fn extract_authenticated_session(
    connect_url: &str,
    value: &Value,
) -> Option<(ConnectSession, Option<ConnectEntitlement>)> {
    let token = value
        .get("sessionToken")
        .or_else(|| value.get("token"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())?;
    let issuer = value
        .get("issuerPublicSpki")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let user = value
        .get("user")
        .cloned()
        .and_then(|u| serde_json::from_value::<ConnectUserSummary>(u).ok());
    let entitlement = value
        .get("entitlement")
        .cloned()
        .and_then(|e| serde_json::from_value::<ConnectEntitlement>(e).ok());
    Some((
        ConnectSession {
            connect_url: normalize_connect_url(connect_url),
            session_token: token.to_owned(),
            issuer_public_spki: issuer,
            user,
        },
        entitlement,
    ))
}
