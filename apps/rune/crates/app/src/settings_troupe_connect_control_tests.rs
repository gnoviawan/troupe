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
    let host = s.host.as_mut().expect("host");
    let _ = host.fetched();
    host.request(
        client::http::HttpRequest::get("/connect/status"),
        crate::host::Fetch::TroupeConnect(crate::settings_troupe_connect::ConnectFetch::HostStatus),
    );
    host.answer((
        crate::host::Fetch::RelayPlaintextProbe,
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
        s.host.as_ref().expect("host").plaintext_http(),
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
