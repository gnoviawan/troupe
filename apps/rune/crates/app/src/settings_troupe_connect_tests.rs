use client::http::Method;
use client::ws::Output;
use model::connect::{
    ConnectEntitlement, ConnectRemoteRepo, ConnectSession, ConnectUserSummary, FleetHostRecord,
    PendingHeadlessHostRequest, QuotaExceededState,
};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    ConnectLinkStatus, Route, RouteKind, RouteSource, WsRequestType, WsWatchName,
};

use crate::chat_start::Morph;
use crate::composer::Host;
use crate::launch_claim_tests::{calls, ready, reply};
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_api::{ConnectApiError, ConnectControlAsk};
use crate::tests::{loaded, present, read_reply, runtime_with, tap};

fn redraw(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn joined_words(rt: &rune::Runtime<crate::State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn sample_host_status(connect_url: &str) -> ConnectLinkStatus {
    ConnectLinkStatus {
        linked: false,
        connect_url: connect_url.into(),
        host_id: "host-local".into(),
        display_name: "Studio Mac".into(),
        github_user_id: None,
        github_login: None,
        e2ee_only: false,
        relay_connected: false,
        managed_hostname: None,
        workspace_root: "/Users/dev/Troupe".into(),
        plan: None,
        max_hosts: None,
        active_hosts: None,
        last_error: None,
    }
}

pub(crate) fn sample_session() -> ConnectSession {
    ConnectSession {
        connect_url: "https://connect.usetroupe.dev".into(),
        session_token: "tok_1".into(),
        issuer_public_spki: "spki".into(),
        user: Some(ConnectUserSummary {
            github_user_id: 1,
            github_login: "gnoviawan".into(),
            avatar_url: None,
        }),
    }
}

pub(crate) fn sample_repo(full_name: &str) -> ConnectRemoteRepo {
    let (owner, name) = full_name.split_once('/').unwrap_or(("acme", full_name));
    ConnectRemoteRepo {
        full_name: full_name.into(),
        owner: owner.into(),
        name: name.into(),
        default_branch: "main".into(),
        is_private: true,
        description: None,
    }
}

#[test]
fn rune_troupe_connect_settings_opens_from_rail_and_toggles_advanced() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");

    assert_eq!(rt.state.troupe_connect.sent.len(), 4);
    assert_eq!(rt.state.troupe_connect.sent[0].0, ConnectFetch::HostStatus);
    assert_eq!(
        rt.state.troupe_connect.sent[1].0,
        ConnectFetch::HostGithubRepos
    );
    assert_eq!(rt.state.troupe_connect.sent[2].0, ConnectFetch::NoticePolicy);
    assert_eq!(rt.state.troupe_connect.sent[3].0, ConnectFetch::NoticeHostWrites);
    assert!(
        rt.state
            .troupe_connect
            .sent_control
            .iter()
            .any(|c| matches!(c.ask, ConnectControlAsk::Meta { .. })),
        "opening Troupe Connect also queries control-plane /v1/meta directly"
    );

    rt.state.troupe_connect.model.host_status =
        Some(sample_host_status("https://connect.usetroupe.dev"));
    redraw(&mut rt);

    let initial = joined_words(&rt);
    assert!(initial.contains("Sign in to Troupe Connect"));
    assert!(initial.contains("Sign in with GitHub"));
    assert!(present(&rt, "troupe-connect-signin"));
    assert!(!initial.contains("End-to-end encrypted relay only"));

    tap(&mut rt, "troupe-connect-advanced-toggle");
    redraw(&mut rt);
    let expanded = joined_words(&rt);
    assert!(expanded.contains("End-to-end encrypted relay only"));
    assert!(expanded.contains("Downloaded repositories folder"));
    assert!(present(&rt, "setting-troupe-connect-e2ee-only"));
}

#[test]
fn rune_troupe_connect_settings_renders_fleet_pending_code_and_quota_notice() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");

    rt.state.troupe_connect.model.session = Some(sample_session());
    rt.state.troupe_connect.model.entitlement = Some(ConnectEntitlement {
        plan: "free".into(),
        max_hosts: 3,
        active_hosts: 3,
    });
    rt.state.troupe_connect.model.fleet_hosts = vec![FleetHostRecord {
        host_id: "host-vps".into(),
        display_name: "Cloud Ubuntu VPS".into(),
        public_spki: "spki-2".into(),
        e2ee_only: true,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: None,
        routes: vec![Route {
            kind: RouteKind::Relay,
            url: "https://connect.usetroupe.dev".into(),
            source: RouteSource::Advertised,
        }],
        repos: vec![],
    }];
    rt.state.troupe_connect.model.pending_requests = vec![PendingHeadlessHostRequest {
        request_id: "req_1".into(),
        code: "482910".into(),
        host_id: "host-mini".into(),
        display_name: "Office Mac Mini".into(),
        created_at_ms: 10,
        expires_at_ms: 99_999,
    }];
    rt.state.troupe_connect.model.quota_exceeded = Some(QuotaExceededState {
        plan: "free".into(),
        max_hosts: 3,
        active_hosts: 3,
        message: "Free plan allows up to 3 linked computers".into(),
    });
    redraw(&mut rt);

    let rendered = joined_words(&rt);
    assert!(rendered.contains("Free · 3 of 3 computers"));
    assert!(rendered.contains("@gnoviawan"));
    assert!(rendered.contains("Online · Encrypted relay"));
    assert!(rendered.contains("Office Mac Mini"));
    assert!(rendered.contains("Computer limit reached (3 of 3)"));
}

#[test]
fn dirty_url_edit_is_not_overwritten_by_arriving_host_status() {
    let mut s = loaded();
    s.troupe_connect.url_edit = TextEdit::new("https://connect.selfhosted.internal/");
    s.troupe_connect.url_dirty = true;

    let status_val =
        serde_json::to_value(sample_host_status("https://connect.usetroupe.dev")).unwrap();
    s.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status_val));

    assert_eq!(
        s.troupe_connect.url_edit.text,
        "https://connect.selfhosted.internal/",
        "dirty URL draft must not be clobbered by late HostStatus reply"
    );

    s.troupe_connect.sent.clear();
    s.troupe_connect.sent_control.clear();
    s.troupe_connect_save_url();

    assert!(!s.troupe_connect.url_dirty);
    assert_eq!(
        s.troupe_connect.model.connect_url,
        "https://connect.selfhosted.internal"
    );
    assert_eq!(
        s.troupe_connect.url_edit.text,
        "https://connect.selfhosted.internal"
    );
    assert!(s.troupe_connect.sent.iter().any(|(tag, req)| {
        *tag == ConnectFetch::SaveHostSettings
            && req.body == Some(json!({ "connectUrl": "https://connect.selfhosted.internal" }))
    }));
    assert!(s.troupe_connect.sent_control.iter().any(|c| {
        c.ask
            == ConnectControlAsk::Meta {
                connect_url: "https://connect.selfhosted.internal".into(),
            }
            && c.url == "https://connect.selfhosted.internal/v1/meta"
    }));
}

#[test]
fn approve_and_disconnect_dispatch_real_control_plane_calls_and_only_mutate_on_ok() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    rt.state.troupe_connect.model.session = Some(sample_session());
    rt.state.troupe_connect.model.fleet_hosts = vec![FleetHostRecord {
        host_id: "host-vps".into(),
        display_name: "Cloud Ubuntu VPS".into(),
        public_spki: "spki-2".into(),
        e2ee_only: true,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: None,
        routes: vec![],
        repos: vec![],
    }];
    rt.state.troupe_connect.model.composer_target_host_id = Some("host-vps".into());
    rt.state.troupe_connect.model.pending_requests = vec![PendingHeadlessHostRequest {
        request_id: "req_1".into(),
        code: String::new(),
        host_id: "host-mini".into(),
        display_name: "Office Mac Mini".into(),
        created_at_ms: 10,
        expires_at_ms: 99_999,
    }];
    rt.state
        .troupe_connect
        .approval_codes
        .insert("req_1".into(), TextEdit::new("482910"));

    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");
    rt.state.troupe_connect.sent_control.clear();
    redraw(&mut rt);

    // 1. Approve dispatches POST /v1/host-requests/req_1/approve and keeps row until Ok.
    tap(&mut rt, "approve-btn-req_1");
    assert_eq!(rt.state.troupe_connect.model.pending_requests.len(), 1);
    let approve_req = rt
        .state
        .troupe_connect
        .sent_control
        .last()
        .expect("approve HTTP call sent");
    assert_eq!(approve_req.method, Method::Post);
    assert_eq!(
        approve_req.url,
        "https://connect.usetroupe.dev/v1/host-requests/req_1/approve"
    );
    assert_eq!(approve_req.body, Some(json!({ "code": "482910" })));

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::ApproveHostRequest {
            request_id: "req_1".into(),
        },
        Err(ConnectApiError {
            status: 403,
            code: Some("HOST_LIMIT_EXCEEDED".into()),
            message: "Free plan allows up to 3 computers".into(),
            details: Some(json!({"plan": "free", "maxHosts": 3, "activeHosts": 3})),
        }),
    );
    assert_eq!(
        rt.state.troupe_connect.model.pending_requests.len(),
        1,
        "failed approval keeps pending request visible"
    );
    assert!(rt.state.troupe_connect.model.quota_exceeded.is_some());

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::ApproveHostRequest {
            request_id: "req_1".into(),
        },
        Ok(json!({ "approved": true })),
    );
    assert!(rt.state.troupe_connect.model.pending_requests.is_empty());

    // 2. Disconnect dispatches DELETE /v1/hosts/host-vps and clears composer_target_host_id on Ok.
    rt.state.troupe_connect.sent_control.clear();
    redraw(&mut rt);
    tap(&mut rt, "fleet-disconnect-host-vps");
    assert_eq!(rt.state.troupe_connect.model.fleet_hosts.len(), 1);
    let del_req = rt
        .state
        .troupe_connect
        .sent_control
        .last()
        .expect("delete host HTTP call sent");
    assert_eq!(del_req.method, Method::Delete);
    assert_eq!(
        del_req.url,
        "https://connect.usetroupe.dev/v1/hosts/host-vps"
    );

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::RemoveFleetHost {
            host_id: "host-vps".into(),
        },
        Err(ConnectApiError {
            status: 500,
            code: None,
            message: "upstream error".into(),
            details: None,
        }),
    );
    assert_eq!(rt.state.troupe_connect.model.fleet_hosts.len(), 1);
    assert_eq!(
        rt.state.troupe_connect.model.error.as_deref(),
        Some("upstream error")
    );

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::RemoveFleetHost {
            host_id: "host-vps".into(),
        },
        Ok(json!({ "deleted": true })),
    );
    assert!(rt.state.troupe_connect.model.fleet_hosts.is_empty());
    assert!(
        rt.state
            .troupe_connect
            .model
            .composer_target_host_id
            .is_none(),
        "removing selected target computer clears composer_target_host_id"
    );
}

#[test]
fn native_oauth_poll_uses_poll_ticket_and_poll_secret_header_and_persists_session() {
    let tmp = std::env::temp_dir().join(format!(
        "troupe-connect-test-{}-{}",
        std::process::id(),
        crate::ids::uuid()
    ));
    let client_file = tmp.join("remote").join("client.json");
    crate::remote_hosts::override_test_file(Some(client_file));

    let mut s = loaded();
    s.now = 10.0;
    s.troupe_connect_sign_in_oauth();
    let start_call = s
        .troupe_connect
        .sent_control
        .last()
        .expect("POST /v1/auth/poll");
    assert_eq!(start_call.method, Method::Post);
    assert_eq!(start_call.url, "https://connect.usetroupe.dev/v1/auth/poll");

    s.troupe_connect_control_replied(
        ConnectControlAsk::StartOAuthPoll {
            connect_url: "https://connect.usetroupe.dev".into(),
            generation: s.troupe_connect.model.sign_in_generation,
        },
        Ok(json!({
            "pollId": "poll_abc",
            "pollSecret": "secret_xyz",
            "startTicket": "ticket_123",
            "expiresAtMs": (crate::ids::now_ms() as u64) + 120_000,
        })),
    );
    assert_eq!(
        s.troupe_connect.pending_open_url.as_deref(),
        Some("https://connect.usetroupe.dev/v1/auth/github/start?poll_ticket=ticket_123")
    );

    s.troupe_connect.sent_control.clear();
    s.now = 11.6;
    s.troupe_connect_poll_oauth_tick(11.6);
    let check_call = s
        .troupe_connect
        .sent_control
        .last()
        .expect("GET /v1/auth/poll/poll_abc");
    assert_eq!(check_call.method, Method::Get);
    assert_eq!(
        check_call.url,
        "https://connect.usetroupe.dev/v1/auth/poll/poll_abc"
    );
    assert!(
        check_call
            .headers
            .contains(&("X-Troupe-Poll-Secret".into(), "secret_xyz".into())),
        "poll check must authenticate with X-Troupe-Poll-Secret header"
    );

    // HTTP 410 immediately halts polling and surfaces the error.
    s.troupe_connect_control_replied(
        ConnectControlAsk::CheckOAuthPoll {
            poll_id: "poll_abc".into(),
        },
        Err(ConnectApiError {
            status: 410,
            code: Some("POLL_EXPIRED".into()),
            message: "Sign-in request expired.".into(),
            details: None,
        }),
    );
    assert!(s.troupe_connect.oauth_poll.is_none());
    assert_eq!(
        s.troupe_connect.model.error.as_deref(),
        Some("Sign-in request expired.")
    );

    // Second sign-in succeeds and persists connect-session.json with 0600 permissions.
    s.troupe_connect_sign_in_oauth();
    s.troupe_connect_control_replied(
        ConnectControlAsk::StartOAuthPoll {
            connect_url: "https://connect.usetroupe.dev".into(),
            generation: s.troupe_connect.model.sign_in_generation,
        },
        Ok(json!({
            "pollId": "poll_ok",
            "pollSecret": "secret_ok",
            "startTicket": "ticket_ok",
        })),
    );
    s.troupe_connect_control_replied(
        ConnectControlAsk::CheckOAuthPoll {
            poll_id: "poll_ok".into(),
        },
        Ok(json!({
            "status": "authenticated",
            "sessionToken": "sess_tok_live",
            "issuerPublicSpki": "issuer_spki_1",
            "user": { "githubUserId": 7, "githubLogin": "gnoviawan" },
            "entitlement": { "plan": "pro", "maxHosts": 15, "activeHosts": 2 },
        })),
    );
    assert!(s.troupe_connect.oauth_poll.is_none());
    assert_eq!(
        s.troupe_connect
            .model
            .session
            .as_ref()
            .map(|sess| sess.session_token.as_str()),
        Some("sess_tok_live")
    );
    let session_file = tmp.join("remote").join("connect-session.json");
    assert!(session_file.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&session_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Fresh State restores persisted session on boot.
    let mut booted = crate::State::default();
    let cleaned = booted.troupe_connect_boot("#/c/chat-42");
    assert_eq!(cleaned, "#/c/chat-42");
    assert_eq!(
        booted
            .troupe_connect
            .model
            .session
            .as_ref()
            .map(|sess| sess.session_token.as_str()),
        Some("sess_tok_live")
    );

    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn repo_prep_launch_from_project_a_to_project_b_preserves_prompt_blocks_duplicates_and_waits_for_workspace() {
    let mut s = ready();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/new-service"));

    let host_a = Host::Launcher("p-a".into());
    s.draft_mut(&host_a).edit.insert("scaffold the API endpoint");
    s.composer_send(&host_a);

    assert!(
        s.composer.launching.is_some(),
        "launching locks immediately while repo prep runs"
    );
    assert!(s.composer_locked(&host_a));
    let seq = s.composer.launch_seq;

    // Duplicate Send while repo prep is pending is blocked and emits no duplicate token request.
    let control_count = s.troupe_connect.sent_control.len();
    s.composer_send(&host_a);
    assert_eq!(s.troupe_connect.sent_control.len(), control_count);

    // 1. Control plane mints ephemeral clone token -> forwards to /projects/ensure-repo.
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintRepoToken {
            seq,
            repo_full_name: "acme/new-service".into(),
            base_branch: Some("main".into()),
        },
        Ok(json!({ "token": "ghs_ephemeral_clone_1" })),
    );
    let (tag, ensure_req) = s.troupe_connect.sent.last().expect("ensure-repo request");
    assert_eq!(*tag, ConnectFetch::EnsureRepoLaunch { seq });
    assert_eq!(
        ensure_req.body,
        Some(json!({
            "repoFullName": "acme/new-service",
            "baseBranch": "main",
            "createWorktree": false,
            "ephemeralCloneToken": "ghs_ephemeral_clone_1",
        }))
    );

    // 2. Stale EnsureRepoLaunch reply from an older seq is ignored.
    s.troupe_connect_fetched(
        ConnectFetch::EnsureRepoLaunch {
            seq: seq.wrapping_sub(1),
        },
        Ok(json!({
            "projectId": "p-stale",
            "projectName": "stale",
            "projectPath": "/w/stale",
            "cloned": false,
            "defaultBranch": "main",
        })),
    );
    assert_eq!(
        s.composer.launching.as_ref().map(|l| l.project_id.as_str()),
        Some("p-a")
    );

    // 3. Real EnsureRepoLaunch succeeds for unlisted project "p-new": waits for Projects watch + workspace activation!
    s.troupe_connect_fetched(
        ConnectFetch::EnsureRepoLaunch { seq },
        Ok(json!({
            "projectId": "p-new",
            "projectName": "new-service",
            "projectPath": "/w/new-service",
            "cloned": true,
            "defaultBranch": "main",
        })),
    );
    assert!(
        calls(&s, WsRequestType::SpawnAgent).is_empty(),
        "must not spawn before p-new is listed and its workspace activates"
    );
    assert_eq!(s.sync.select_when_listed.as_deref(), Some("p-new"));

    // 4. Projects watch delivers p-new -> triggers ReadWorkspace("p-new") + ReadTerminals("p-new").
    s.apply(Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({
            "projects": [
                { "id": "p-a", "name": "Alpha", "color": "#5b8def", "path": "/w/alpha" },
                { "id": "p-new", "name": "new-service", "color": "#5b8def", "path": "/w/new-service" },
            ],
            "defaultProjectId": "p-a",
        }),
    });
    assert!(
        calls(&s, WsRequestType::SpawnAgent).is_empty(),
        "workspace record read is still in flight"
    );
    let ws_read_call = calls(&s, WsRequestType::StoreRead)
        .last()
        .expect("ReadWorkspace StoreRead")
        .0;
    s.apply(read_reply(ws_read_call, Value::Null));
    let term_read_call = calls(&s, WsRequestType::StoreRead)
        .last()
        .expect("ReadTerminals StoreRead")
        .0;
    s.apply(read_reply(term_read_call, Value::Null));

    // 5. Workspace for p-new is now active -> SpawnAgent fires automatically for p-new!
    assert_eq!(s.workspace.project(), Some("p-new"));
    let spawns = calls(&s, WsRequestType::SpawnAgent);
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].1["projectId"], json!("p-new"));

    reply(
        &mut s,
        WsRequestType::SpawnAgent,
        json!({ "agentId": "agent-new" }),
    );
    reply(
        &mut s,
        WsRequestType::CreateSession,
        json!({ "sessionId": "sess-new" }),
    );

    assert!(
        s.draft(&host_a).unwrap().edit.text.is_empty(),
        "originating Project A's draft is cleared when the chat opens in Project B"
    );
    let prompts = calls(&s, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].1["sessionId"], json!("sess-new"));
    assert_eq!(
        prompts[0].1["content"][0]["text"],
        json!("scaffold the API endpoint")
    );
    let tabs_in_new: Vec<String> = model::workspace::leaves(s.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(tabs_in_new, vec!["sess-new".to_owned()]);
}

#[test]
fn empty_chat_first_send_replaces_across_projects_and_cross_host_enrolls_via_dpop_grant() {
    // Part A: Empty chat in Project A targeting a repo in Project B replaces cleanly across projects.
    let mut s = ready();
    s.install_chat(
        "chat-old",
        json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }),
    );
    s.composer.namespaces.insert("chat-old".into(), "config:cfg-a".into());
    s.composer.launched.insert(
        "chat-old".into(),
        crate::composer::Launched {
            project_id: "p-a".into(),
            cwd: "/w/alpha".into(),
        },
    );
    s.workspace
        .step(model::workspace::Event::AddAgentChatTab("chat-old".into(), None));
    s.chat
        .start_morph
        .borrow_mut()
        .insert("chat-old".into(), Morph::Start);

    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/beta"));
    let chat_host = Host::Chat("chat-old".into());
    s.draft_mut(&chat_host).edit = TextEdit::new("hello beta");
    s.composer_send(&chat_host);

    let seq = s.composer.launch_seq;
    assert!(s.restart_pending("chat-old"));
    // p-b is already listed in showing_alpha!
    s.troupe_connect_fetched(
        ConnectFetch::EnsureRepoLaunch { seq },
        Ok(json!({
            "projectId": "p-b",
            "projectName": "Beta",
            "projectPath": "/w/beta",
            "cloned": false,
            "defaultBranch": "main",
        })),
    );
    // Finish ReadWorkspace + ReadTerminals for p-b.
    let ws_call = calls(&s, WsRequestType::StoreRead)
        .last()
        .expect("ReadWorkspace StoreRead")
        .0;
    s.apply(read_reply(ws_call, Value::Null));
    let term_call = calls(&s, WsRequestType::StoreRead)
        .last()
        .expect("ReadTerminals StoreRead")
        .0;
    s.apply(read_reply(term_call, Value::Null));

    reply(
        &mut s,
        WsRequestType::SpawnAgent,
        json!({ "agentId": "agent-b" }),
    );
    reply(
        &mut s,
        WsRequestType::CreateSession,
        json!({ "sessionId": "chat-beta" }),
    );

    assert_eq!(s.workspace.project(), Some("p-b"));
    let active_tabs: Vec<String> = model::workspace::leaves(s.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(active_tabs, vec!["chat-beta".to_owned()]);
    assert!(!calls(&s, WsRequestType::CloseSession).is_empty());

    // Switch back to p-a and verify chat-old was removed from p-a's parked tree too!
    s.select_project("p-a");
    let parked_a_tabs: Vec<String> = model::workspace::leaves(s.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect();
    assert!(!parked_a_tabs.contains(&"chat-old".to_owned()));

    // Part B: Cross-computer launch blocks local FileRef attachments, then mints DPoP grant when removed.
    let dev_key = client::device::generate_device_key().unwrap();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.host_status = Some(sample_host_status("https://connect.usetroupe.dev"));
    s.troupe_connect.model.fleet_hosts = vec![FleetHostRecord {
        host_id: "host-remote-2".into(),
        display_name: "Remote Box".into(),
        public_spki: dev_key.public_spki,
        e2ee_only: true,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: None,
        routes: vec![Route {
            kind: RouteKind::Relay,
            url: "https://connect.usetroupe.dev".into(),
            source: RouteSource::Advertised,
        }],
        repos: vec![],
    }];
    s.troupe_connect.model.composer_target_host_id = Some("host-remote-2".into());

    let host_a = Host::Launcher("p-a".into());
    {
        let draft = s.draft_mut(&host_a);
        draft.edit = TextEdit::new("deploy on remote");
        draft.attachments.push(ui::composer::Attachment::FileRef {
            id: "f1".into(),
            name: "local.txt".into(),
            mime_type: "text/plain".into(),
            path: "/tmp/local.txt".into(),
            preview_url: None,
            app_owned_temp: false,
        });
    }
    s.troupe_connect.sent_control.clear();
    s.composer_send(&host_a);
    assert!(
        s.troupe_connect.cross_host_intent.is_none(),
        "local file attachment must block cross-computer switch and preserve draft"
    );
    assert_eq!(s.draft(&host_a).unwrap().edit.text, "deploy on remote");

    // Remove local file attachment and send again -> mints DPoP grant and switches host!
    s.draft_mut(&host_a).attachments.clear();
    s.composer_send(&host_a);
    assert!(s.troupe_connect.cross_host_intent.is_some());
    let grant_call = s
        .troupe_connect
        .sent_control
        .last()
        .expect("POST /v1/grants sent");
    assert_eq!(grant_call.method, Method::Post);
    assert_eq!(grant_call.url, "https://connect.usetroupe.dev/v1/grants");
    assert!(
        grant_call
            .headers
            .iter()
            .any(|(k, v)| k == "X-Troupe-Dpop" && v.contains('.')),
        "grant request carries compact signed X-Troupe-Dpop header"
    );

    let switch_seq = s.troupe_connect.switch_seq;
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant {
            seq: switch_seq,
            host_id: "host-remote-2".into(),
            generation: s.troupe_connect.model.sign_in_generation,
        },
        Ok(json!({ "grant": "connect_grant_jwt_1" })),
    );
    assert_eq!(
        s.remote_host.as_ref().map(|h| h.id.as_str()),
        Some("host-remote-2")
    );
    assert_eq!(
        s.server,
        "https://connect.usetroupe.dev/v1/relay/host-remote-2"
    );
    let cfg = s.first_run.config.clone().expect("remote config built");
    assert!(
        s.route_race_config_for(Some("host-remote-2"), &cfg)
            .is_some(),
        "1-route E2EE relay host with connectGrant enables RacingWsClient"
    );
}

#[test]
fn connect_http_response_parser_and_async_inbox_round_trip() {
    use crate::settings_troupe_connect_api::{
        ConnectInbox, drain_inbox, parse_connect_response, push_inbox,
    };

    let ok = parse_connect_response(200, br#"{"success":true,"data":{"ok":1}}"#).unwrap();
    assert_eq!(ok, json!({ "ok": 1 }));

    let quota_err = parse_connect_response(
        403,
        br#"{"error":{"code":"quota_exceeded","message":"Fleet full","details":{"plan":"free","maxHosts":2,"activeHosts":2}}}"#,
    )
    .unwrap_err();
    assert_eq!(quota_err.status, 403);
    assert_eq!(quota_err.code.as_deref(), Some("quota_exceeded"));
    assert_eq!(quota_err.message, "Fleet full");
    assert_eq!(quota_err.details.unwrap()["maxHosts"], json!(2));

    let inbox = ConnectInbox::default();
    let ask = ConnectControlAsk::Meta {
        connect_url: "https://connect.usetroupe.dev".into(),
    };
    push_inbox(
        &inbox,
        None,
        (ask.clone(), Ok(json!({ "devAuthEnabled": false }))),
    );
    let drained = drain_inbox(&inbox);
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].0, ask);
    assert!(drain_inbox(&inbox).is_empty());
}

#[test]
fn a_search_jump_to_this_computer_scrolls_again_when_the_host_status_arrives() {
    let mut s = loaded();
    s.now = 10.0;
    s.settings_ui.target = Some(("troupe-connect-this-computer", s.now + 2.0));
    let status_val =
        serde_json::to_value(sample_host_status("https://connect.usetroupe.dev")).unwrap();
    s.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status_val.clone()));
    assert!(s.settings_ui.rescroll, "the row draws only now, so the jump scrolls to it again");

    // Without a live jump mark a late host status scrolls nothing.
    s.settings_ui.rescroll = false;
    s.now = 20.0;
    s.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status_val));
    assert!(!s.settings_ui.rescroll);
}

#[test]
fn a_late_row_gets_the_full_mark_and_a_refresh_does_not_scroll_again() {
    let mut s = loaded();
    s.now = 10.0;
    s.settings_ui.target = Some(("troupe-connect-this-computer", s.now + 2.0));
    s.now = 11.5;
    let status_val =
        serde_json::to_value(sample_host_status("https://connect.usetroupe.dev")).unwrap();
    s.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status_val.clone()));
    assert_eq!(s.settings_ui.target, Some(("troupe-connect-this-computer", 13.5)), "the mark lasts two seconds from the row's arrival");

    s.settings_ui.rescroll = false;
    s.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status_val));
    assert!(!s.settings_ui.rescroll, "the row was already drawn, so a refresh does not scroll");
}

#[test]
fn picking_another_settings_page_drops_a_pending_search_jump() {
    let mut s = loaded();
    s.now = 10.0;
    s.settings_ui.target = Some(("troupe-connect-this-computer", s.now + 2.0));
    s.pick_page(crate::settings_view::Window::App, "preferences");
    assert_eq!(s.settings_ui.target, None);
    let status_val =
        serde_json::to_value(sample_host_status("https://connect.usetroupe.dev")).unwrap();
    s.troupe_connect_fetched(ConnectFetch::HostStatus, Ok(status_val));
    assert!(!s.settings_ui.rescroll, "a jump the user left does not scroll the row it waited for");
}

fn oauth_poll_at(started_at: f64, expires_at: f64) -> crate::settings_troupe_connect_api::OAuthPollState {
    crate::settings_troupe_connect_api::OAuthPollState {
        connect_url: "https://connect.usetroupe.dev".into(),
        poll_id: "poll_slow".into(),
        poll_secret: "secret_slow".into(),
        started_at,
        expires_at,
        next_poll_at: started_at + 1.5,
        in_flight: false,
        generation: 0,
    }
}

#[test]
fn oauth_poll_in_flight_still_times_out_at_the_deadline_and_drops_the_late_reply() {
    let mut s = loaded();
    s.now = 10.0;
    s.troupe_connect.oauth_poll = Some(oauth_poll_at(10.0, 130.0));

    s.now = 12.0;
    assert_eq!(s.troupe_connect_poll_oauth_tick(12.0), Some(130.0));
    assert_eq!(s.troupe_connect.sent_control.len(), 1, "the poll request went out");

    // The request never answers: the tick still wakes at the deadline instead of going idle.
    s.now = 100.0;
    assert_eq!(s.troupe_connect_poll_oauth_tick(100.0), Some(130.0));
    assert_eq!(s.troupe_connect.sent_control.len(), 1, "no second request while one is out");

    s.now = 130.0;
    assert_eq!(s.troupe_connect_poll_oauth_tick(130.0), None);
    assert!(s.troupe_connect.oauth_poll.is_none());
    assert_eq!(
        s.troupe_connect.model.error.as_deref(),
        Some("GitHub sign-in timed out in browser.")
    );

    // The stalled request finally answers: too late, it signs nobody in.
    s.troupe_connect_control_replied(
        ConnectControlAsk::CheckOAuthPoll { poll_id: "poll_slow".into() },
        Ok(json!({ "status": "authenticated", "sessionToken": "late_tok" })),
    );
    assert!(s.troupe_connect.model.session.is_none());
}

#[test]
fn oauth_poll_reply_landing_after_the_deadline_times_out_instead_of_signing_in() {
    let mut s = loaded();
    s.now = 10.0;
    let mut poll = oauth_poll_at(10.0, 130.0);
    poll.in_flight = true;
    s.troupe_connect.oauth_poll = Some(poll);

    // The reply is drained before the tick that would have timed the poll out.
    s.now = 131.0;
    s.troupe_connect_control_replied(
        ConnectControlAsk::CheckOAuthPoll { poll_id: "poll_slow".into() },
        Ok(json!({ "status": "authenticated", "sessionToken": "late_tok" })),
    );
    assert!(s.troupe_connect.model.session.is_none());
    assert!(s.troupe_connect.oauth_poll.is_none());
    assert_eq!(
        s.troupe_connect.model.error.as_deref(),
        Some("GitHub sign-in timed out in browser.")
    );
}

fn pick_new_worktree_on_alpha(s: &mut crate::State, base: &str) {
    s.worktrees.picks.insert(
        "p-a".into(),
        crate::worktree_launch::LaunchPick {
            touched: true,
            mode: ui::composer::view::Mode::New,
            base: Some(base.into()),
            ..Default::default()
        },
    );
}

pub(crate) fn with_remote_fleet_target(s: &mut crate::State) {
    let dev_key = client::device::generate_device_key().unwrap();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.fleet_hosts = vec![FleetHostRecord {
        host_id: "host-remote-3".into(),
        display_name: "Remote Box".into(),
        public_spki: dev_key.public_spki,
        e2ee_only: true,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: None,
        routes: vec![Route {
            kind: RouteKind::Relay,
            url: "https://connect.usetroupe.dev".into(),
            source: RouteSource::Advertised,
        }],
        repos: vec![],
    }];
    s.troupe_connect.model.composer_target_host_id = Some("host-remote-3".into());
}

#[test]
fn a_launch_into_a_target_repo_bases_its_new_worktree_on_the_repo_default_branch() {
    let mut s = ready();
    pick_new_worktree_on_alpha(&mut s, "feature-x");
    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/new-service"));
    let host_a = Host::Launcher("p-a".into());
    s.draft_mut(&host_a).edit.insert("scaffold the API endpoint");
    s.composer_send(&host_a);

    let prep = s.troupe_connect.pending_repo_prep.clone().expect("repo prep started");
    assert!(prep.make_worktree);
    assert_eq!(
        prep.worktree_base.as_deref(),
        Some("main"),
        "feature-x is a branch of the open project, not of acme/new-service"
    );
}

#[test]
fn a_cross_computer_launch_into_a_target_repo_hands_off_the_repo_default_branch() {
    let mut s = ready();
    pick_new_worktree_on_alpha(&mut s, "feature-x");
    with_remote_fleet_target(&mut s);
    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/new-service"));
    let host_a = Host::Launcher("p-a".into());
    s.draft_mut(&host_a).edit.insert("deploy on remote");
    s.composer_send(&host_a);

    let intent = s.troupe_connect.cross_host_intent.clone().expect("handed off");
    assert!(intent.make_worktree);
    assert_eq!(intent.base_branch.as_deref(), Some("main"));
}

#[test]
fn an_empty_chat_first_send_into_a_target_repo_bases_its_worktree_on_the_repo_default_branch() {
    let mut s = ready();
    s.install_chat(
        "chat-old",
        json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }),
    );
    s.composer.namespaces.insert("chat-old".into(), "config:cfg-a".into());
    s.composer.launched.insert(
        "chat-old".into(),
        crate::composer::Launched { project_id: "p-a".into(), cwd: "/w/alpha".into() },
    );
    s.chat.start_morph.borrow_mut().insert("chat-old".into(), Morph::Start);
    s.worktrees.start_picks.insert(
        "chat-old".into(),
        crate::chat_start_pick::StartPick {
            mode: ui::composer::view::Mode::New,
            base: Some("feature-x".into()),
            base_picked: true,
            ..Default::default()
        },
    );
    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/beta"));
    let chat_host = Host::Chat("chat-old".into());
    s.draft_mut(&chat_host).edit = TextEdit::new("hello beta");
    s.composer_send(&chat_host);

    let prep = s.troupe_connect.pending_repo_prep.clone().expect("repo prep started");
    assert!(prep.make_worktree);
    assert_eq!(prep.worktree_base.as_deref(), Some("main"));
}

#[test]
fn a_failed_repo_download_keeps_the_empty_chat_draft_its_attachments_and_target_repo() {
    let mut s = ready();
    s.install_chat(
        "chat-old",
        json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }),
    );
    s.composer.namespaces.insert("chat-old".into(), "config:cfg-a".into());
    s.composer.launched.insert(
        "chat-old".into(),
        crate::composer::Launched { project_id: "p-a".into(), cwd: "/w/alpha".into() },
    );
    s.chat.start_morph.borrow_mut().insert("chat-old".into(), Morph::Start);
    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/beta"));
    let chat_host = Host::Chat("chat-old".into());
    {
        let draft = s.draft_mut(&chat_host);
        draft.edit = TextEdit::new("hello beta");
        draft.attachments.push(ui::composer::Attachment::FileRef {
            id: "f1".into(),
            name: "notes.txt".into(),
            mime_type: "text/plain".into(),
            path: "/tmp/notes.txt".into(),
            preview_url: None,
            app_owned_temp: false,
        });
    }
    s.composer_send(&chat_host);
    let seq = s.composer.launch_seq;
    assert!(s.composer.launching.is_some());

    s.troupe_connect_fetched(
        ConnectFetch::EnsureRepoLaunch { seq },
        Err(client::http::HttpError::Refused {
            status: 502,
            code: "CLONE_FAILED".into(),
            message: "git clone failed".into(),
        }),
    );

    assert!(s.composer.launching.is_none(), "nothing opened");
    let draft = s.draft(&chat_host).expect("the empty chat's draft");
    assert_eq!(draft.edit.text, "hello beta");
    assert_eq!(draft.attachments.len(), 1, "the attachment stays with the draft");
    assert_eq!(
        s.troupe_connect.model.composer_target_repo.as_ref().map(|r| r.full_name.as_str()),
        Some("acme/beta"),
        "Send again goes to the same repository"
    );
}

pub(crate) fn intent_here(text: &str, repo: Option<ConnectRemoteRepo>, expires_at: f64) -> crate::settings_troupe_connect::CrossHostLaunchIntent {
    crate::settings_troupe_connect::CrossHostLaunchIntent {
        target_host_id: "host-here".into(),
        send: ui::composer::Send::Text { text: text.into() },
        source: None,
        repo,
        preferred_agent_id: None,
        preferred_agent_name: None,
        make_worktree: false,
        base_branch: None,
        expires_at,
    }
}

/// A window that has arrived on the intent's computer, with everything a launch waits for read.
pub(crate) fn arrived_with(s: &mut crate::State, intent: crate::settings_troupe_connect::CrossHostLaunchIntent) {
    s.troupe_connect.orig_local_host_id = Some("host-here".into());
    s.troupe_connect.cross_host_intent = Some(intent);
}

fn without_folder(s: &mut crate::State, ids: &[&str]) {
    for p in s.projects.store.projects.iter_mut().filter(|p| ids.contains(&p.id.as_str())) {
        p.path = None;
    }
}

pub(crate) fn launcher_text(s: &crate::State, project: &str) -> String {
    s.draft(&Host::Launcher(project.into())).map(|d| d.edit.text.clone()).unwrap_or_default()
}

#[test]
fn an_expired_cross_computer_launch_puts_its_prompt_back_in_the_launcher() {
    let mut s = ready();
    s.now = 200.0;
    arrived_with(&mut s, intent_here("ship the release notes", None, 120.0));
    let (changed, _) = s.troupe_connect_cross_host_tick(200.0);
    assert!(changed);
    assert!(s.troupe_connect.cross_host_intent.is_none());
    assert!(s.composer.launching.is_none(), "an expired launch starts nothing");
    assert_eq!(launcher_text(&s, "p-a"), "ship the release notes", "the prompt was kept");
}

pub(crate) fn toast_titles(s: &crate::State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn an_expired_cross_computer_launch_says_its_prompt_was_kept_only_when_it_was() {
    let mut s = ready();
    s.now = 200.0;
    arrived_with(&mut s, intent_here("ship the release notes", None, 120.0));
    s.troupe_connect_cross_host_tick(200.0);
    assert_eq!(
        toast_titles(&s),
        vec!["The chat launch timed out and was not started. Your prompt was kept.".to_owned()]
    );

    let mut s = ready();
    s.now = 200.0;
    arrived_with(&mut s, intent_here("   ", None, 120.0));
    s.troupe_connect_cross_host_tick(200.0);
    assert_eq!(
        toast_titles(&s),
        vec!["The chat launch timed out and was not started.".to_owned()],
        "an empty prompt put nothing back"
    );

    let mut s = ready();
    s.now = 200.0;
    s.draft_mut(&Host::Launcher("p-a".into())).edit.insert("my own draft");
    arrived_with(&mut s, intent_here("ship the release notes", None, 120.0));
    s.troupe_connect_cross_host_tick(200.0);
    assert_eq!(launcher_text(&s, "p-a"), "my own draft");
    assert_eq!(
        launcher_text(&s, crate::new_chat::QUICK),
        "ship the release notes",
        "the project launcher kept its own text, so the prompt went to the quick chat launcher"
    );
    assert_eq!(
        toast_titles(&s),
        vec!["The chat launch timed out and was not started. Your prompt was kept.".to_owned()]
    );
}

#[test]
fn a_cross_computer_launch_runs_in_the_first_project_with_a_folder_using_its_own_path() {
    let mut s = ready();
    without_folder(&mut s, &["p-a"]);
    arrived_with(&mut s, intent_here("fix the build", None, 1.0e9));
    s.troupe_connect_cross_host_tick(10.0);
    let launch = s.composer.launching.as_ref().expect("launch started");
    assert_eq!(
        (launch.project_id.as_str(), launch.cwd.as_str()),
        ("p-b", "/w/beta"),
        "the active project has no folder, so id and path both come from p-b"
    );
    assert_eq!(launch.spawn["projectId"], json!("p-b"));
}

#[test]
fn a_cross_computer_launch_with_no_project_folder_aborts_and_keeps_the_prompt() {
    let mut s = ready();
    without_folder(&mut s, &["p-a", "p-b", "p-c"]);
    arrived_with(&mut s, intent_here("fix the build", None, 1.0e9));
    s.troupe_connect_cross_host_tick(10.0);
    assert!(s.composer.launching.is_none(), "no quick chat starts in place of a folder");
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty());
    assert_eq!(launcher_text(&s, crate::new_chat::QUICK), "fix the build");
}

#[test]
fn a_cross_computer_launch_whose_repo_download_fails_puts_its_prompt_back() {
    let mut s = ready();
    arrived_with(&mut s, intent_here("scaffold the API", Some(sample_repo("acme/new-service")), 1.0e9));
    s.troupe_connect_cross_host_tick(10.0);
    let seq = s.composer.launch_seq;
    assert!(s.troupe_connect.pending_repo_prep.is_some());
    s.troupe_connect_fetched(
        ConnectFetch::EnsureRepoLaunch { seq },
        Err(client::http::HttpError::Refused {
            status: 502,
            code: "CLONE_FAILED".into(),
            message: "git clone failed".into(),
        }),
    );
    assert!(s.composer.launching.is_none());
    assert_eq!(
        launcher_text(&s, "p-a"),
        "",
        "the fallback project is unrelated to the repository and keeps its launcher"
    );
    assert_eq!(launcher_text(&s, crate::new_chat::QUICK), "scaffold the API");
    assert!(
        s.troupe_connect.model.composer_target_repo.is_none(),
        "a handed-over repo was never this computer's composer pick"
    );
}

#[test]
fn an_expired_repository_launch_never_lands_in_the_fallback_project_launcher() {
    let mut s = ready();
    s.now = 200.0;
    arrived_with(
        &mut s,
        intent_here("scaffold the API", Some(sample_repo("acme/new-service")), 120.0),
    );
    s.troupe_connect_cross_host_tick(200.0);
    assert!(s.composer.launching.is_none(), "an expired launch starts nothing");
    assert_eq!(launcher_text(&s, "p-a"), "");
    assert_eq!(launcher_text(&s, crate::new_chat::QUICK), "scaffold the API");
}

#[test]
fn the_ensure_repo_request_outlasts_the_host_clone_budget() {
    let mut s = ready();
    s.troupe_connect.model.composer_target_repo = Some(sample_repo("acme/new-service"));
    let host_a = Host::Launcher("p-a".into());
    s.draft_mut(&host_a).edit.insert("scaffold the API endpoint");
    s.composer_send(&host_a);

    let (tag, request) = s.troupe_connect.sent.last().expect("ensure-repo request");
    assert!(matches!(tag, ConnectFetch::EnsureRepoLaunch { .. }));
    assert_eq!(request.path, "/projects/ensure-repo");
    assert!(
        request.budget_ms() >= 240_000,
        "the host may spend 180 s cloning; the request must not give up at the 30 s default"
    );
    assert_eq!(client::http::HttpRequest::get("/connect/status").budget_ms(), 30_000);
}

pub(crate) fn on_relay_of(s: &mut crate::State, e2ee_only: bool) {
    with_remote_fleet_target(s);
    s.troupe_connect.model.fleet_hosts[0].e2ee_only = e2ee_only;
    s.remote_host = Some(model::remote::SavedHost {
        id: "host-remote-3".into(),
        display_name: "Remote Box".into(),
        custom_display_name: false,
        public_spki: String::new(),
        routes: vec![model::remote::SavedHostRoute {
            url: "https://connect.usetroupe.dev".into(),
            kind: RouteKind::Relay,
            source: model::remote::SavedRouteSource::Advertised,
            first_seen_at: 1,
            last_seen_at: 1,
        }],
        archived: false,
        credentials: None,
        network_hints: Vec::new(),
    });
    s.server = "https://connect.usetroupe.dev/v1/relay/host-remote-3".into();
}

#[test]
fn workspace_http_never_goes_in_plaintext_to_an_e2ee_only_relay() {
    let mut s = loaded();
    on_relay_of(&mut s, true);
    assert!(s.relay_refuses_plaintext());
    s.connect(crate::host::Host::quiet());
    let host = s.host.as_mut().expect("host");
    let _ = host.fetched();
    host.request(client::http::HttpRequest::get("/health"), crate::host::Fetch::HostHealth);
    host.request(
        client::http::HttpRequest::get("/connect/status"),
        crate::host::Fetch::TroupeConnect(ConnectFetch::HostStatus),
    );
    let fetched = host.fetched();
    assert_eq!(fetched.len(), 1, "only the bare /health probe may go; it is not refused");
    match &fetched[0] {
        (crate::host::Fetch::TroupeConnect(ConnectFetch::HostStatus), Err(client::http::HttpError::Refused { code, .. })) => {
            assert_eq!(code, "E2EE_ONLY");
        }
        other => panic!("expected an E2EE_ONLY refusal, got {other:?}"),
    }
}

#[test]
fn a_saved_relay_host_the_fleet_does_not_list_yet_is_asked_before_workspace_http() {
    use crate::host::Fetch;
    let mut s = loaded();
    on_relay_of(&mut s, false);
    s.troupe_connect.model.fleet_hosts.clear();
    assert_eq!(s.relay_plaintext_http(), crate::host_plaintext::PlaintextHttp::Unknown);
    s.connect(crate::host::Host::quiet());
    let host = s.host.as_mut().expect("host");
    let _ = host.fetched();
    host.request(
        client::http::HttpRequest::get("/connect/status"),
        Fetch::TroupeConnect(ConnectFetch::HostStatus),
    );
    assert!(host.fetched().is_empty(), "held until the relay answers the probe");
    let tag = host.probe_tag();
    host.answer((
        tag,
        Err(client::http::HttpError::Refused {
            status: 403,
            code: "E2EE_ONLY".into(),
            message: "E2EE only".into(),
        }),
    ));
    let fetched = host.fetched();
    assert!(fetched.is_empty(), "the probe's answer stays inside the host");
    assert_held_requests_refused_as_e2ee_only(&host.fetched());
}

#[test]
fn a_relay_that_forwards_plaintext_http_still_gets_workspace_http() {
    use crate::host_plaintext::PlaintextHttp;
    let mut s = loaded();
    on_relay_of(&mut s, false);
    assert!(!s.relay_refuses_plaintext());
    assert_eq!(
        s.relay_plaintext_http(),
        PlaintextHttp::Unknown,
        "a fleet listing is not lasting evidence: the relay is asked, and its answer lapses"
    );
    s.connect(crate::host::Host::quiet());
    let host = s.host.as_mut().expect("host");
    let _ = host.fetched();
    host.request(
        client::http::HttpRequest::get("/connect/status"),
        crate::host::Fetch::TroupeConnect(ConnectFetch::HostStatus),
    );
    assert!(host.fetched().is_empty(), "held for the probe, not refused");
    host.answer((host.probe_tag(), Ok(json!({ "status": "ok" }))));
    assert!(host.fetched().is_empty(), "the probe's 2xx sends the held request");
    assert_eq!(host.plaintext_http(), PlaintextHttp::Allowed);
}

pub(crate) fn fleet_host(host_id: &str) -> FleetHostRecord {
    FleetHostRecord {
        host_id: host_id.into(),
        display_name: host_id.into(),
        public_spki: format!("spki-{host_id}"),
        e2ee_only: false,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: None,
        routes: vec![],
        repos: vec![],
    }
}

pub(crate) fn fleet_reply(hosts: &[&str]) -> Value {
    json!({
        "user": { "githubUserId": 1, "githubLogin": "me", "avatarUrl": null },
        "entitlement": { "plan": "free", "maxHosts": 3, "activeHosts": hosts.len() },
        "issuerPublicSpki": "",
        "hosts": hosts.iter().map(|id| serde_json::to_value(fleet_host(id)).unwrap()).collect::<Vec<_>>(),
        "pendingRequests": [],
    })
}

/// The lobby refreshes while an older fleet read is still out. A removal makes that read
/// stale: when it lands after the removal, the removed computer does not come back.
#[test]
fn a_fleet_read_sent_before_a_removal_does_not_restore_the_removed_computer() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    rt.state.troupe_connect.model.session = Some(sample_session());
    rt.state.troupe_connect.model.fleet_hosts = vec![fleet_host("host-a"), fleet_host("host-b")];
    let url = rt.state.troupe_connect.model.connect_url.clone();

    rt.state.troupe_connect_fetch_control_plane();
    let older = rt.state.troupe_connect.fleet_seq;

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::RemoveFleetHost { host_id: "host-b".into() },
        Ok(json!({ "deleted": true })),
    );
    let newer = rt.state.troupe_connect.fleet_seq;
    assert!(newer > older, "the removal reads the fleet again");

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::Fleet { connect_url: url.clone(), seq: older, generation: 0 },
        Ok(fleet_reply(&["host-a", "host-b"])),
    );
    let ids = |rt: &rune::Runtime<crate::State>| {
        rt.state.troupe_connect.model.fleet_hosts.iter().map(|h| h.host_id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(ids(&rt), vec!["host-a".to_owned()]);

    rt.state.troupe_connect_control_replied(
        ConnectControlAsk::Fleet { connect_url: url, seq: newer, generation: 0 },
        Ok(fleet_reply(&["host-a"])),
    );
    assert_eq!(ids(&rt), vec!["host-a".to_owned()]);
}

#[test]
fn e2ee_only_turned_on_in_a_fleet_refresh_keeps_workspace_http_off_the_live_relay() {
    let mut s = loaded();
    on_relay_of(&mut s, false);
    s.connect(crate::host::Host::quiet());
    let _ = s.host.as_mut().expect("host").fetched();

    let mut listed = s.troupe_connect.model.fleet_hosts[0].clone();
    listed.e2ee_only = true;
    let fleet = serde_json::json!({
        "user": { "githubUserId": 1, "githubLogin": "gnoviawan", "avatarUrl": null },
        "entitlement": { "plan": "free", "maxHosts": 3, "activeHosts": 1 },
        "issuerPublicSpki": "spki",
        "hosts": [serde_json::to_value(&listed).unwrap()],
    });
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let generation = s.troupe_connect.model.sign_in_generation;
    s.troupe_connect_control_replied(ConnectControlAsk::Fleet { connect_url, seq: s.troupe_connect.fleet_seq, generation }, Ok(fleet));

    let host = s.host.as_mut().expect("host");
    host.request(
        client::http::HttpRequest::get("/connect/status"),
        crate::host::Fetch::TroupeConnect(ConnectFetch::HostStatus),
    );
    assert_held_requests_refused_as_e2ee_only(&host.fetched());
}

#[test]
fn a_sign_in_reply_landing_after_sign_out_does_not_restore_the_session() {
    let tmp = std::env::temp_dir().join(format!(
        "troupe-connect-test-{}-{}",
        std::process::id(),
        crate::ids::uuid()
    ));
    crate::remote_hosts::override_test_file(Some(tmp.join("remote").join("client.json")));

    let mut s = loaded();
    s.troupe_connect_start_token_login(json!({ "githubToken": "ghp_x" }));
    let login = s.troupe_connect.sent_control.last().expect("token-login sent").ask.clone();
    s.troupe_connect_start_oauth_flow();
    let poll_start = s.troupe_connect.sent_control.last().expect("poll start sent").ask.clone();

    s.troupe_connect_sign_out();
    assert!(!s.troupe_connect.model.loading, "sign-out ends the pending sign-in");

    s.troupe_connect_control_replied(
        login,
        Ok(json!({ "sessionToken": "late_tok", "issuerPublicSpki": "spki" })),
    );
    assert!(s.troupe_connect.model.session.is_none());
    s.troupe_connect_control_replied(
        poll_start,
        Ok(json!({ "pollId": "poll_late", "pollSecret": "sec", "startTicket": "tick" })),
    );
    assert!(s.troupe_connect.oauth_poll.is_none(), "no poll starts for a signed-out attempt");
    assert!(s.troupe_connect.pending_open_url.is_none());
    assert!(!tmp.join("remote").join("connect-session.json").exists());

    // A sign-in started after sign-out still works.
    s.troupe_connect_start_token_login(json!({ "githubToken": "ghp_y" }));
    let login = s.troupe_connect.sent_control.last().expect("token-login sent").ask.clone();
    s.troupe_connect_control_replied(
        login,
        Ok(json!({ "sessionToken": "fresh_tok", "issuerPublicSpki": "spki" })),
    );
    assert_eq!(
        s.troupe_connect.model.session.as_ref().map(|x| x.session_token.as_str()),
        Some("fresh_tok")
    );

    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn an_oauth_poll_from_before_an_issuer_change_does_not_sign_in() {
    let mut s = loaded();
    s.now = 10.0;
    let mut poll = oauth_poll_at(10.0, 130.0);
    poll.generation = s.troupe_connect.model.sign_in_generation;
    poll.in_flight = true;
    s.troupe_connect.oauth_poll = Some(poll);
    s.troupe_connect.model.set_connect_url("https://self.example.com");

    s.troupe_connect_control_replied(
        ConnectControlAsk::CheckOAuthPoll { poll_id: "poll_slow".into() },
        Ok(json!({ "status": "authenticated", "sessionToken": "late_tok" })),
    );
    assert!(s.troupe_connect.model.session.is_none());
    assert!(s.troupe_connect.oauth_poll.is_none());
}

#[test]
fn a_web_oauth_redirect_is_accepted_only_from_the_remembered_issuer() {
    let tmp = std::env::temp_dir().join(format!(
        "troupe-connect-test-{}-{}",
        std::process::id(),
        crate::ids::uuid()
    ));
    crate::remote_hosts::override_test_file(Some(tmp.join("remote").join("client.json")));

    // Sign-in started against self.example.com; the fragment names another server.
    let mut s = crate::State::default();
    let cleaned = s.troupe_connect_boot_with(
        "#/c/chat-1&connect_session=tok_evil&connect_url=https%3A%2F%2Fevil.example.com",
        Some("https://self.example.com"),
    );
    assert_eq!(cleaned, "#/c/chat-1", "the token is stripped from the URL either way");
    assert!(s.troupe_connect.model.session.is_none());
    assert_eq!(
        s.troupe_connect.model.error.as_deref(),
        Some(model::connect::OAUTH_ISSUER_MISMATCH_MESSAGE)
    );
    assert!(!tmp.join("remote").join("connect-session.json").exists());

    // The same redirect from the remembered issuer signs in there.
    let mut s = crate::State::default();
    s.troupe_connect_boot_with(
        "#connect_session=tok_ok&connect_url=https%3A%2F%2Fself.example.com",
        Some("https://self.example.com"),
    );
    let session = s.troupe_connect.model.session.as_ref().expect("signed in");
    assert_eq!(session.session_token, "tok_ok");
    assert_eq!(session.connect_url, "https://self.example.com");
    assert!(s.troupe_connect.model.error.is_none());

    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `connect()` asks for `/shells` before the test's own request, so both are held on a relay
/// whose admission is unknown and both are refused together.
fn assert_held_requests_refused_as_e2ee_only(
    fetched: &[(crate::host::Fetch, Result<Value, client::http::HttpError>)],
) {
    let refused = |want: &crate::host::Fetch| {
        fetched.iter().any(|(tag, result)| {
            tag == want
                && matches!(result, Err(client::http::HttpError::Refused { code, .. }) if code == "E2EE_ONLY")
        })
    };
    assert!(
        refused(&crate::host::Fetch::TroupeConnect(ConnectFetch::HostStatus)),
        "the held host-status request is refused as E2EE_ONLY, got {fetched:?}"
    );
    assert!(refused(&crate::host::Fetch::Shells), "the held /shells request is refused too, got {fetched:?}");
}

// Settings > Troupe Connect warns when Connect devices can only view (React
// `TroupeConnectSettings` view-only notice).

const VIEW_ONLY_NOTICE: &str = "troupe-connect-view-only-notice";

/// The active host's connection config: this desktop's own server holds the
/// host-local credential; another computer (or a Rune web tab without it) does not.
fn host_config(host_local: bool) -> client::Config {
    client::Config {
        base_url: "http://127.0.0.1:1".into(),
        token: None,
        device_id: "d".into(),
        client_instance_id: "i".into(),
        seed: 0,
        host_local: host_local.then(|| client::HostLocalCredential::new(|| Some("host-proof".into()))),
        device: None,
    }
}

fn connect_page(policy: &str, linked: bool, host_writes: Option<bool>) -> rune::Runtime<crate::State> {
    connect_page_on(policy, linked, host_writes, true)
}

fn connect_page_on(
    policy: &str,
    linked: bool,
    host_writes: Option<bool>,
    this_desktop: bool,
) -> rune::Runtime<crate::State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some(policy.into());
    s.first_run.config = Some(host_config(this_desktop));
    let mut rt = runtime_with(s, (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");
    rt.state.troupe_connect.notice_host_writes = host_writes;
    let mut status = sample_host_status("https://connect.usetroupe.dev");
    status.linked = linked;
    status.relay_connected = linked;
    rt.state.troupe_connect.model.host_status = Some(status);
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
    rt
}

fn view_only_shows(rt: &rune::Runtime<crate::State>, literal: &str) -> bool {
    rt.elements().into_iter().filter_map(|e| e.text).any(|t| t.contains(literal))
}

#[test]
fn linked_host_without_remote_writes_warns_connect_devices_can_only_view() {
    let rt = connect_page("unrestricted", true, Some(false));
    assert!(present(&rt, VIEW_ONLY_NOTICE));
    assert!(view_only_shows(&rt, "Devices on Troupe Connect can only view"));
    assert!(view_only_shows(&rt, "Turn on Allow full control above to let them make changes."));
}

#[test]
fn view_only_notice_hides_when_unlinked_writes_allowed_unresolved_or_policy_restricts() {
    assert!(!present(&connect_page("unrestricted", false, Some(false)), VIEW_ONLY_NOTICE), "not linked");
    assert!(!present(&connect_page("unrestricted", true, Some(true)), VIEW_ONLY_NOTICE), "writes allowed");
    assert!(!present(&connect_page("unrestricted", true, None), VIEW_ONLY_NOTICE), "host writes unresolved");
    assert!(!present(&connect_page("view-only", true, Some(false)), VIEW_ONLY_NOTICE), "view-only policy");
    assert!(!present(&connect_page("off", true, Some(false)), VIEW_ONLY_NOTICE), "off policy");
}

#[test]
fn view_only_notice_uses_the_host_setting_not_this_clients_write_admission() {
    // A localhost owner is admitted to write even while the host's remote writes are off.
    let mut rt = connect_page("unrestricted", true, Some(false));
    rt.state.first_run.writes = model::setup::Writes::Admitted;
    rt.state.about.host_allows_writes = true;
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(present(&rt, VIEW_ONLY_NOTICE));
}

#[test]
fn opening_troupe_connect_loads_the_notice_inputs_without_visiting_about() {
    // A fresh launch: no policy read yet, and About never opened.
    let mut s = loaded();
    s.first_run.remote_policy = None;
    let mut rt = runtime_with(s, (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert!(sent.contains(&(ConnectFetch::NoticePolicy, "/health".to_string())), "{sent:?}");
    assert!(sent.contains(&(ConnectFetch::NoticeHostWrites, "/server/tunnel/status".to_string())), "{sent:?}");
    let mut status = sample_host_status("https://connect.usetroupe.dev");
    status.linked = true;
    status.relay_connected = true;
    rt.state.troupe_connect.model.host_status = Some(status);
    // Hidden while the inputs are unresolved.
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(!present(&rt, VIEW_ONLY_NOTICE));

    rt.state.troupe_connect_fetched(ConnectFetch::NoticePolicy, Ok(json!({"remotePolicy": "unrestricted"})));
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(!present(&rt, VIEW_ONLY_NOTICE), "host writes still unresolved");

    rt.state.troupe_connect_fetched(ConnectFetch::NoticeHostWrites, Ok(json!({"remoteWrites": false})));
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(present(&rt, VIEW_ONLY_NOTICE));

    // An unreadable host setting hides it again.
    rt.state.troupe_connect_fetched(
        ConnectFetch::NoticeHostWrites,
        Err(client::http::HttpError::Network("offline".into())),
    );
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(!present(&rt, VIEW_ONLY_NOTICE));
}

// #2840: "Allow full control" sits beside the view-only notice and changes the host live.

const FULL_CONTROL_SWITCH: &str = "troupe-connect-allow-full-control-switch";

fn full_control_requests(rt: &rune::Runtime<crate::State>) -> Vec<serde_json::Value> {
    rt.state
        .troupe_connect
        .sent
        .iter()
        .filter(|(tag, req)| *tag == ConnectFetch::SetHostWrites && req.path == "/server/remote-writes")
        .filter_map(|(_, req)| req.body.clone())
        .collect()
}

#[test]
fn allow_full_control_turns_on_host_writes_and_clears_the_notice() {
    let mut rt = connect_page("unrestricted", true, Some(false));
    assert!(view_only_shows(&rt, "Allow full control"));
    tap(&mut rt, FULL_CONTROL_SWITCH);
    assert_eq!(full_control_requests(&rt), vec![json!({ "allowWrites": true })]);

    rt.state.troupe_connect_fetched(ConnectFetch::SetHostWrites, Ok(json!({ "remoteWrites": true })));
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(!present(&rt, VIEW_ONLY_NOTICE));
    assert!(rt.state.about.host_allows_writes);
}

#[test]
fn allow_full_control_shows_the_host_refusal() {
    let mut rt = connect_page("unrestricted", true, Some(false));
    tap(&mut rt, FULL_CONTROL_SWITCH);
    rt.state.troupe_connect_fetched(
        ConnectFetch::SetHostWrites,
        Err(client::http::HttpError::Network("offline".into())),
    );
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(present(&rt, "troupe-connect-full-control-error"));
    assert!(present(&rt, VIEW_ONLY_NOTICE));
}

#[test]
fn allow_full_control_is_locked_with_the_admin_text_under_a_view_only_policy() {
    let mut rt = connect_page("view-only", true, Some(false));
    assert!(view_only_shows(&rt, "Limited to view-only by your administrator"));
    tap(&mut rt, FULL_CONTROL_SWITCH);
    assert!(full_control_requests(&rt).is_empty());
}

#[test]
fn allow_full_control_is_disabled_with_a_reason_unless_the_active_host_is_this_desktop() {
    // Another computer is active (or Rune web has no host-local credential):
    // the host would refuse the change, so the switch says why and sends nothing.
    let mut rt = connect_page_on("unrestricted", true, Some(false), false);
    assert!(view_only_shows(&rt, "Change this from Troupe on the host computer. Only Troupe running there can change it."));
    tap(&mut rt, FULL_CONTROL_SWITCH);
    assert!(full_control_requests(&rt).is_empty());
    rt.state.troupe_connect_set_full_control(true);
    assert!(full_control_requests(&rt).is_empty(), "the action is refused too, not only the switch");

    // This desktop's own server: the switch works and keeps its description.
    let mut rt = connect_page_on("unrestricted", true, Some(false), true);
    assert!(!view_only_shows(&rt, "Only Troupe running there can change it."));
    tap(&mut rt, FULL_CONTROL_SWITCH);
    assert_eq!(full_control_requests(&rt), vec![json!({ "allowWrites": true })]);
}

#[test]
fn this_computer_reads_encrypted_relay_like_your_computers() {
    let mut rt = connect_page("unrestricted", true, Some(true));
    if let Some(status) = rt.state.troupe_connect.model.host_status.as_mut() {
        status.e2ee_only = true;
    }
    rt.update_if(|_, _| true);
    rt.frame(1.0);
    assert!(view_only_shows(&rt, "Online · Encrypted relay"));
    assert!(!view_only_shows(&rt, "Online · Cloud"));
}
