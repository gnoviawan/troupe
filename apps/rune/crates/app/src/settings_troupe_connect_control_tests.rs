//! Control-plane replies tied to the sign-in generation, fleet verdicts on a live relay, and
//! the OAuth fragment keeping the saved session's issuer details.

use serde_json::json;

use crate::host_plaintext::PlaintextHttp;
use crate::settings_troupe_connect_api::{ConnectApiError, ConnectControlAsk};
use crate::settings_troupe_connect_tests::{fleet_reply, on_relay_of, sample_session};
use crate::tests::loaded;

fn unauthorized() -> ConnectApiError {
    ConnectApiError {
        status: 401,
        code: Some("UNAUTHORIZED".into()),
        message: "session expired".into(),
        details: None,
    }
}

fn last_ask(s: &crate::State, fleet: bool) -> ConnectControlAsk {
    s.troupe_connect
        .sent_control
        .iter()
        .rev()
        .map(|c| c.ask.clone())
        .find(|a| {
            if fleet {
                matches!(a, ConnectControlAsk::Fleet { .. })
            } else {
                matches!(a, ConnectControlAsk::GithubRepos { .. })
            }
        })
        .expect("ask sent")
}

fn with_temp_session_file() -> std::path::PathBuf {
    let tmp = std::env::temp_dir().join(format!(
        "troupe-connect-test-{}-{}",
        std::process::id(),
        crate::ids::uuid()
    ));
    crate::remote_hosts::override_test_file(Some(tmp.join("remote").join("client.json")));
    tmp
}

fn done_with(tmp: std::path::PathBuf) {
    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_fleet_reply_in_flight_at_sign_out_is_dropped() {
    let tmp = with_temp_session_file();
    let mut s = loaded();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect_fetch_control_plane();
    let fleet = last_ask(&s, true);
    let repos = last_ask(&s, false);

    s.troupe_connect_sign_out();
    s.troupe_connect_control_replied(fleet, Ok(fleet_reply(&["host-a"])));
    s.troupe_connect_control_replied(
        repos,
        Ok(json!({ "repos": [{ "fullName": "acme/api", "owner": "acme", "name": "api", "defaultBranch": "main" }] })),
    );
    assert!(s.troupe_connect.model.fleet_hosts.is_empty(), "the signed-out fleet is not shown");
    assert!(s.troupe_connect.model.entitlement.is_none());
    assert!(s.troupe_connect.remote_connect_repos.is_empty());
    done_with(tmp);
}

#[test]
fn an_old_tokens_401_after_signing_in_again_keeps_the_new_session() {
    let tmp = with_temp_session_file();
    let mut s = loaded();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect_fetch_control_plane();
    let old_fleet = last_ask(&s, true);
    let old_repos = last_ask(&s, false);

    // Signed in again without signing out first: the old token's reads are still out.
    s.troupe_connect_start_token_login(json!({ "githubToken": "ghp_y" }));
    let login = s.troupe_connect.sent_control.last().expect("token-login").ask.clone();
    s.troupe_connect_control_replied(
        login,
        Ok(json!({ "sessionToken": "fresh_tok", "issuerPublicSpki": "spki" })),
    );
    s.troupe_connect_control_replied(old_fleet, Err(unauthorized()));
    s.troupe_connect_control_replied(old_repos, Err(unauthorized()));
    assert_eq!(
        s.troupe_connect.model.session.as_ref().map(|x| x.session_token.as_str()),
        Some("fresh_tok"),
        "an old token's 401 does not clear the new session"
    );

    // The new session's own 401 still ends it.
    let new_fleet = last_ask(&s, true);
    s.troupe_connect_control_replied(new_fleet, Err(unauthorized()));
    assert!(s.troupe_connect.model.session.is_none());
    done_with(tmp);
}

#[test]
fn a_fleet_refresh_never_lifts_the_relays_own_e2ee_only_refusal() {
    let mut s = loaded();
    on_relay_of(&mut s, false);
    s.connect(crate::host::Host::quiet());
    let host = s.session.host.as_mut().expect("host");
    let _ = host.fetched();
    host.request(
        client::http::HttpRequest::get("/connect/status"),
        crate::host::Fetch::TroupeConnect(crate::settings_troupe_connect::ConnectFetch::HostStatus),
    );
    let tag = host.probe_tag();
    host.answer((
        tag,
        Err(client::http::HttpError::Refused {
            status: 403,
            code: "E2EE_ONLY".into(),
            message: "E2EE only".into(),
        }),
    ));
    let _ = host.fetched();
    let _ = host.fetched();
    assert_eq!(host.plaintext_http(), PlaintextHttp::Refused);

    // The fleet still lists the computer without E2EE-only (read before the switch).
    let mut listed = s.troupe_connect.model.fleet_hosts[0].clone();
    listed.e2ee_only = false;
    let fleet = json!({
        "user": { "githubUserId": 1, "githubLogin": "gnoviawan", "avatarUrl": null },
        "entitlement": { "plan": "free", "maxHosts": 3, "activeHosts": 1 },
        "issuerPublicSpki": "spki",
        "hosts": [serde_json::to_value(&listed).unwrap()],
    });
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let generation = s.troupe_connect.model.sign_in_generation;
    s.troupe_connect_control_replied(
        ConnectControlAsk::Fleet { connect_url, seq: s.troupe_connect.fleet_seq, generation },
        Ok(fleet),
    );
    assert_eq!(
        s.session.host.as_ref().expect("host").plaintext_http(),
        PlaintextHttp::Refused,
        "the edge's refusal stands over the fleet list"
    );
}

#[test]
fn the_oauth_fragment_keeps_the_saved_sessions_issuer_key_and_account() {
    let tmp = with_temp_session_file();
    crate::settings_troupe_connect_api::save_persisted_session(&sample_session());

    let mut s = crate::State::default();
    s.troupe_connect_boot_with(
        "#connect_session=tok_new&connect_url=https%3A%2F%2Fconnect.usetroupe.dev",
        Some("https://connect.usetroupe.dev"),
    );
    let session = s.troupe_connect.model.session.as_ref().expect("signed in");
    assert_eq!(session.session_token, "tok_new");
    assert_eq!(session.issuer_public_spki, "spki", "same issuer: its key carries over");
    assert_eq!(
        session.user.as_ref().map(|u| u.github_login.as_str()),
        Some("gnoviawan")
    );
    done_with(tmp);
}

fn image() -> ui::composer::Attachment {
    ui::composer::Attachment::Image {
        id: "img-1".into(),
        name: "shot.png".into(),
        mime_type: "image/png".into(),
        base64: "AAAA".into(),
    }
}

/// A Send handed to another computer whose grant is still being minted.
fn pending_handoff(s: &mut crate::State) -> crate::composer::Host {
    let host = crate::composer::Host::Launcher("p-a".into());
    let mut edit = rune::TextEdit::new("");
    edit.insert("ship it");
    s.troupe_connect.cross_host_intent = Some(crate::settings_troupe_connect::CrossHostLaunchIntent {
        target_host_id: "host-remote-2".into(),
        send: ui::composer::Send::Text { text: "ship it".into() },
        source: Some(crate::settings_troupe_connect::SourceDraft {
            computer: s.host_switcher.active_host_id.clone(),
            host: host.clone(),
            edit,
            attachments: vec![image()],
        }),
        repo: None,
        preferred_agent_id: None,
        preferred_agent_name: None,
        make_worktree: false,
        base_branch: None,
        expires_at: 1.0e9,
    });
    s.troupe_connect.switch_seq += 1;
    host
}

#[test]
fn a_failed_enrollment_puts_the_send_back_in_its_composer() {
    let mut s = crate::launch_claim_tests::ready();
    s.troupe_connect.model.session = Some(sample_session());
    let host = pending_handoff(&mut s);
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant {
            seq: s.troupe_connect.switch_seq,
            host_id: "host-remote-2".into(),
            generation: s.troupe_connect.model.sign_in_generation,
        },
        Err(ConnectApiError { status: 403, code: Some("FORBIDDEN".into()), message: "no".into(), details: None }),
    );
    assert!(s.troupe_connect.cross_host_intent.is_none());
    let draft = s.draft(&host).expect("draft");
    assert_eq!(draft.edit.text, "ship it");
    assert_eq!(draft.attachments, vec![image()], "attachments come back too");
}

#[test]
fn a_grant_landing_after_sign_out_does_not_switch_computers() {
    let tmp = with_temp_session_file();
    let mut s = crate::launch_claim_tests::ready();
    s.troupe_connect.model.session = Some(sample_session());
    let host = pending_handoff(&mut s);
    let generation = s.troupe_connect.model.sign_in_generation;
    let seq = s.troupe_connect.switch_seq;
    s.troupe_connect_sign_out();
    assert_eq!(s.draft(&host).map(|d| d.edit.text.clone()).as_deref(), Some("ship it"), "sign-out rolls the Send back");
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant { seq, host_id: "host-remote-2".into(), generation },
        Ok(json!({ "grant": "late_grant" })),
    );
    assert!(s.session.remote_host.is_none(), "the window stays on this computer");
    done_with(tmp);
}

#[test]
fn a_sign_out_whose_local_delete_fails_keeps_the_session_until_the_server_confirms() {
    let tmp = with_temp_session_file();
    let mut s = loaded();
    s.troupe_connect.model.session = Some(sample_session());
    crate::settings_troupe_connect_api::fail_session_deletes(true);
    s.troupe_connect_sign_out();
    crate::settings_troupe_connect_api::fail_session_deletes(false);
    assert!(s.troupe_connect.model.session.is_some(), "not shown signed out while the token is kept");
    assert_eq!(
        s.troupe_connect.model.error.as_deref(),
        Some(crate::settings_troupe_connect::SIGN_OUT_NOT_SAVED)
    );
    assert!(
        s.troupe_connect.sent_control.iter().any(|c| c.ask == ConnectControlAsk::Logout),
        "the server is asked to revoke the token"
    );

    s.troupe_connect_control_replied(ConnectControlAsk::Logout, Ok(json!({})));
    assert!(s.troupe_connect.model.session.is_none(), "a confirmed logout finishes the sign-out");
    assert!(s.troupe_connect.model.error.is_none());
    done_with(tmp);
}

#[test]
fn an_oauth_ticket_that_already_expired_never_opens_the_browser() {
    let mut s = loaded();
    let generation = s.troupe_connect.model.sign_in_generation;
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let now_ms = crate::ids::now_ms() as u64;
    s.troupe_connect_control_replied(
        ConnectControlAsk::StartOAuthPoll { connect_url: connect_url.clone(), generation },
        Ok(json!({ "pollId": "p", "pollSecret": "s", "startTicket": "t", "expiresAtMs": now_ms.saturating_sub(1_000) })),
    );
    assert!(s.troupe_connect.pending_open_url.is_none());
    assert!(s.troupe_connect.oauth_poll.is_none());
    assert!(s.troupe_connect.model.error.is_some());

    // A ticket with 2 s left keeps its own deadline, not a 5 s floor.
    s.now = 50.0;
    s.troupe_connect_control_replied(
        ConnectControlAsk::StartOAuthPoll { connect_url, generation },
        Ok(json!({ "pollId": "p", "pollSecret": "s", "startTicket": "t", "expiresAtMs": now_ms + 2_000 })),
    );
    let poll = s.troupe_connect.oauth_poll.as_ref().expect("poll started");
    assert!(poll.expires_at <= 52.5, "expires_at={}", poll.expires_at);
}

#[test]
fn a_fleet_read_sent_before_an_approval_does_not_bring_the_request_back() {
    let mut s = loaded();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect_fetch_control_plane();
    let older = last_ask(&s, true);
    s.troupe_connect_control_replied(
        ConnectControlAsk::ApproveHostRequest { request_id: "req-1".into() },
        Ok(json!({})),
    );
    let mut stale = fleet_reply(&["host-a"]);
    stale["pendingRequests"] = json!([{
        "requestId": "req-1", "code": "123456", "hostId": "host-b",
        "displayName": "Box", "createdAtMs": 1, "expiresAtMs": 9_999_999_999_999u64
    }]);
    s.troupe_connect_control_replied(older, Ok(stale));
    assert!(s.troupe_connect.model.pending_requests.is_empty(), "the approved request stays gone");
}

#[test]
fn a_media_reply_refused_as_e2ee_only_keeps_later_media_off_the_relay() {
    let mut host = crate::host::Host::quiet();
    host.answer_media((
        "/w/alpha/a.png".into(),
        Err(client::http::HttpError::Refused {
            status: 403,
            code: "E2EE_ONLY".into(),
            message: "E2EE only".into(),
        }),
    ));
    let media = host.media_fetched();
    assert_eq!(media.len(), 1, "the media result still reaches the app");
    assert_eq!(media[0].0, "/w/alpha/a.png");
    assert_eq!(host.plaintext_http(), PlaintextHttp::Refused);
}
