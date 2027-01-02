use super::*;
use serde_json::json;

fn peer(ip: [u8; 4]) -> SocketAddr {
    SocketAddr::from((ip, 40000))
}

fn flags(allow_remote_writes: bool, shared_live_writes_denied: bool) -> WriteFlags {
    WriteFlags {
        allow_remote_writes,
        shared_live_writes_denied,
    }
}

fn identity(device_id: &str) -> ClientIdentity {
    ClientIdentity {
        device_id: device_id.to_string(),
        client_instance_id: "tab-1".to_string(),
    }
}

const VIEW_ONLY: Capabilities = Capabilities::none(Carrier::Ws);
const WRITER: Capabilities = Capabilities {
    carrier: Carrier::Ws,
    write: true,
    host_local: false,
};

#[test]
fn rate_limit_peer_uses_cf_edge_address_only_for_an_active_managed_tunnel() {
    let mut headers = HeaderMap::new();
    headers.insert("cf-connecting-ip", axum::http::HeaderValue::from_static("203.0.113.9"));
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, true),
        "203.0.113.9"
    );
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, false),
        "127.0.0.1",
        "a direct loopback client can write cf-connecting-ip itself"
    );
    assert_eq!(
        rate_limit_peer(peer([192, 168, 1, 20]), &headers, true),
        "192.168.1.20",
        "a direct LAN peer cannot spoof a different rate-limit identity"
    );
}

#[test]
fn rate_limit_peer_gives_a_tagged_relay_channel_its_own_key_and_ignores_forgeries() {
    let header = crate::remote::relay_channel_tag::RELAY_CHANNEL_HEADER;
    let mut headers = HeaderMap::new();
    let tag = crate::remote::relay_channel_tag::header_value("chanA").unwrap();
    headers.insert(header, axum::http::HeaderValue::from_str(&tag).unwrap());
    assert_eq!(rate_limit_peer(peer([127, 0, 0, 1]), &headers, false), "relay:chanA");
    assert_eq!(
        rate_limit_peer(peer([192, 168, 1, 20]), &headers, false),
        "192.168.1.20",
        "only the in-process bridge on loopback can carry the tag"
    );
    let mut forged = HeaderMap::new();
    forged.insert(header, axum::http::HeaderValue::from_static("guess.chanA"));
    assert_eq!(rate_limit_peer(peer([127, 0, 0, 1]), &forged, false), "127.0.0.1");
}

#[test]
fn rate_limit_peer_never_trusts_x_forwarded_for() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-forwarded-for",
        axum::http::HeaderValue::from_static("198.51.100.8, 10.0.0.1"),
    );
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, true),
        "127.0.0.1"
    );
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, false),
        "127.0.0.1"
    );
}

#[test]
fn rate_limit_peer_never_trusts_x_real_ip() {
    let mut headers = HeaderMap::new();
    headers.insert("x-real-ip", axum::http::HeaderValue::from_static("198.51.100.8"));
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, true),
        "127.0.0.1"
    );
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, false),
        "127.0.0.1"
    );
}

#[test]
fn rate_limit_peer_never_trusts_forwarded() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "forwarded",
        axum::http::HeaderValue::from_static("for=203.0.113.9;proto=https"),
    );
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, true),
        "127.0.0.1"
    );
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, false),
        "127.0.0.1"
    );
}

#[test]
fn rate_limit_peer_falls_back_to_the_direct_peer_without_an_edge_header() {
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &HeaderMap::new(), true),
        "127.0.0.1"
    );
    let mut headers = HeaderMap::new();
    headers.insert("cf-connecting-ip", axum::http::HeaderValue::from_static("not-an-ip"));
    assert_eq!(
        rate_limit_peer(peer([127, 0, 0, 1]), &headers, true),
        "127.0.0.1"
    );
}

#[test]
fn write_decision_matrix() {
    let local = peer([127, 0, 0, 1]);
    let lan = peer([192, 168, 1, 50]);
    assert_eq!(
        write_decision(local, flags(false, false)),
        WriteDecision::Allowed
    );
    assert_eq!(
        write_decision(
            SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 1)),
            flags(false, false)
        ),
        WriteDecision::Allowed,
        "IPv6 loopback is local"
    );
    assert_eq!(
        write_decision(lan, flags(false, false)),
        WriteDecision::DeniedRemotePeer
    );
    assert_eq!(
        write_decision(lan, flags(true, false)),
        WriteDecision::AdmittedByOptIn
    );
    // Shared-live denies before the peer is evaluated, opt-in or not.
    assert_eq!(
        write_decision(local, flags(false, true)),
        WriteDecision::DeniedSharedLive
    );
    assert_eq!(
        write_decision(lan, flags(true, true)),
        WriteDecision::DeniedSharedLive
    );
}

#[test]
fn administrator_view_only_requires_host_local_proof_even_on_loopback() {
    let local = peer([127, 0, 0, 1]);
    assert_eq!(
        write_decision_with_policy(
            local,
            flags(true, false),
            crate::web::host_policy::RemotePolicy::ViewOnly,
            false,
        ),
        WriteDecision::DeniedAdminPolicy,
        "the remote bearer token does not turn a reverse-proxied loopback peer into the desktop"
    );
    assert_eq!(
        write_decision_with_policy(
            local,
            flags(true, false),
            crate::web::host_policy::RemotePolicy::ViewOnly,
            true,
        ),
        WriteDecision::Allowed,
        "the verified host-local desktop credential keeps local writes working"
    );
    assert_eq!(
        write_decision_with_policy(
            peer([192, 168, 1, 50]),
            flags(true, false),
            crate::web::host_policy::RemotePolicy::ViewOnly,
            true,
        ),
        WriteDecision::DeniedAdminPolicy,
        "host-local proof never admits a non-loopback peer"
    );
}

#[test]
fn host_local_credential_unblocks_writes_but_not_ssh_privilege_off_ws() {
    let policy = CapabilityPolicy {
        carrier: Carrier::Ws,
        peer: peer([127, 0, 0, 1]),
        flags: flags(true, false),
        token_gated: true,
        proxied: false,
        remote_policy: crate::web::host_policy::RemotePolicy::Unrestricted,
    };
    let remote_token = policy.resolve_with_policy(
        false,
        crate::web::host_policy::RemotePolicy::ViewOnly,
    );
    assert!(!remote_token.write);
    assert!(!remote_token.host_local);

    let desktop = policy.resolve_with_policy(true, crate::web::host_policy::RemotePolicy::ViewOnly);
    assert!(desktop.write);
    assert!(desktop.host_local);

    let terminal = CapabilityPolicy {
        carrier: Carrier::TerminalWs,
        ..policy
    }
    .resolve_with_policy(true, crate::web::host_policy::RemotePolicy::ViewOnly);
    assert!(terminal.write, "the desktop terminal socket may write");
    assert!(
        !terminal.host_local,
        "host-credential operations stay exclusive to /ws"
    );

    let proxied = CapabilityPolicy {
        proxied: true,
        ..policy
    }
    .resolve_with_policy(true, crate::web::host_policy::RemotePolicy::ViewOnly);
    assert!(!proxied.write);
    assert!(!proxied.host_local);
}

#[test]
fn capabilities_follow_the_write_decision() {
    let lan = peer([10, 0, 0, 9]);
    assert!(Capabilities::resolve(Carrier::Ws, peer([127, 0, 0, 1]), flags(false, false)).write);
    assert!(!Capabilities::resolve(Carrier::Ws, lan, flags(false, false)).write);
    assert!(Capabilities::resolve(Carrier::TerminalWs, lan, flags(true, false)).write);
    let shared_live =
        Capabilities::resolve(Carrier::TerminalWs, peer([127, 0, 0, 1]), flags(true, true));
    assert!(!shared_live.write);
    assert_eq!(shared_live.carrier, Carrier::TerminalWs);
}

#[test]
fn view_only_may_read_but_not_mutate() {
    let id = identity("device-a");
    for read in [
        "authenticate",
        "ping",
        "subscribe",
        "watch",
        "unwatch",
        "list_persisted_sessions",
        "open_persisted_session",
        "get_session_payload",
        "get_session_payload_tail",
        "get_session_payload_before",
        "recover_session_snapshot",
        "get_session_cursor",
        "list_sessions",
        "list_agents",
        "list_acp_catalog",
        "fetch_acp_registry_snapshot",
        "get_acp_agent_overlay",
        "search_mcp_catalog",
        "describe_mcp_install",
        "get_mcp_catalog_status",
        "get_mcp_catalog_icon",
        "list_claude_accounts",
        "list_claude_usage",
        "list_codex_accounts",
        "list_codex_usage",
        "list_token_usage",
        "list_antigravity_accounts",
        "list_antigravity_usage",
        "subagent_settings_get",
        "get_chat_mcp_servers",
        "store_read",
        "mark_chat_read",
        "crew_group_mark_read",
    ] {
        assert!(
            ws_request_permitted(read, &json!({}), VIEW_ONLY, Some(&id)),
            "{read} must stay available to a view-only connection"
        );
    }
    for mutation in [
        "store_migrate_legacy_device",
        "crew_talk_seen",
        "spawn_agent",
        "kill_agent",
        "create_session",
        "fork_session",
        "load_session",
        "resume_session",
        "close_session",
        "dispose_ephemeral_session",
        "promote_session",
        "register_discovered_session",
        "delete_session",
        "send_prompt",
        "cancel_prompt",
        "set_mode",
        "set_model",
        "set_config_option",
        "respond_permission",
        "answer_question",
        "add_project",
        "update_project",
        "remove_project",
        "set_default_project",
        "subagent_settings_set",
        "set_chat_mcp_servers",
        // Reads that start a member's apps and show what is in them.
        "crew_app_checks",
        "crew_app_sample",
        "crew_page_try",
        "crew_page_look",
        "set_default_claude_account",
        "set_project_claude_account",
        "set_chat_claude_account",
        "set_claude_auto_switch",
        "set_claude_resume",
        "set_default_codex_account",
        "set_project_codex_account",
        "set_chat_codex_account",
        "set_codex_auto_switch",
        "set_codex_resume",
        "add_codex_account",
        "rename_codex_account",
        "remove_codex_account",
        "start_codex_account_login",
        "set_default_antigravity_account",
        "set_project_antigravity_account",
        "set_chat_antigravity_account",
        "set_antigravity_auto_switch",
        "set_antigravity_resume",
        "add_antigravity_account",
        "rename_antigravity_account",
        "remove_antigravity_account",
        "start_antigravity_account_login",
        "check_antigravity_usage",
        "switch_project",
        "set_catalog_opt_in",
        "plan_mcp_install",
        "commit_mcp_install",
        "cancel_mcp_install",
        "set_mcp_catalog_sync",
        "install_acp_agent",
        "authenticate_agent",
        "logout_agent",
        "delete_agent_session",
        "respond_elicitation",
        "acp_deliver_auth_redirect",
        "record_agent_switch",
        // Unknown types are guarded by default.
        "some_future_mutation",
    ] {
        assert!(
            !ws_request_permitted(mutation, &json!({}), VIEW_ONLY, Some(&id)),
            "{mutation} must be refused for a view-only connection"
        );
        assert!(
            ws_request_permitted(mutation, &json!({}), WRITER, Some(&id)),
            "{mutation} must be allowed for a write-capable connection"
        );
    }
}

#[test]
fn view_only_store_writes_are_confined_to_the_device_namespace() {
    let id = identity("device-a");
    for kind in ["store_write", "store_delete"] {
        let allowed =
            |key: &str| ws_request_permitted(kind, &json!({ "key": key }), VIEW_ONLY, Some(&id));
        assert!(allowed("device/device-a/layout"));
        assert!(allowed("device/device-a/nested/key"));
        assert!(
            !allowed("device/device-b/layout"),
            "another device's namespace"
        );
        assert!(!allowed("device/device-a"), "the bare prefix is not a key");
        assert!(!allowed("device/device-a/"), "an empty suffix is not a key");
        assert!(
            !allowed("device/device-ab/x"),
            "prefix must end at a path segment"
        );
        assert!(!allowed("settings/theme"), "a global key");
        assert!(!allowed("../device/device-a/x"));
        // A payload without a string key, or a connection without identity.
        assert!(!ws_request_permitted(
            kind,
            &json!({}),
            VIEW_ONLY,
            Some(&id)
        ));
        assert!(!ws_request_permitted(
            kind,
            &json!({ "key": "device/device-a/x" }),
            VIEW_ONLY,
            None
        ));
        // A writer is unrestricted.
        assert!(ws_request_permitted(
            kind,
            &json!({ "key": "settings/theme" }),
            WRITER,
            Some(&id)
        ));
    }
}

#[test]
fn a_device_id_containing_a_slash_gets_no_private_namespace() {
    // `device/a/b/x` would belong to device `a/b` AND be reachable by device `a`.
    assert_eq!(device_store_prefix("a/b"), None);
    assert_eq!(device_store_prefix("a"), Some("device/a/".to_string()));
    let slashed = identity("a/b");
    assert!(!ws_request_permitted(
        "store_write",
        &json!({ "key": "device/a/b/x" }),
        VIEW_ONLY,
        Some(&slashed)
    ));
}

#[test]
fn terminal_view_allow_list_excludes_every_mutation() {
    for view in [
        "authenticate",
        "attach",
        "detach",
        "get_cwd",
        "get_git_branch",
        "get_git_status",
        "get_exit_code",
        "set_visibility",
    ] {
        assert!(terminal_request_is_view(view), "{view}");
    }
    for mutation in [
        "spawn",
        "write",
        "resize",
        "kill",
        "rotate_claim",
        "revoke_claim",
        // Re-issues the claim of every unattached terminal.
        "list_preserved",
    ] {
        assert!(!terminal_request_is_view(mutation), "{mutation}");
    }
}

#[test]
fn only_a_host_local_connection_may_watch_ssh() {
    let id = identity("dev1");
    let host_local = Capabilities {
        host_local: true,
        ..WRITER
    };
    let ssh = json!({ "watch": "ssh", "scope": "" });
    assert!(!ws_request_permitted("watch", &ssh, VIEW_ONLY, Some(&id)));
    assert!(!ws_request_permitted("watch", &ssh, WRITER, Some(&id)));
    assert!(ws_request_permitted("watch", &ssh, host_local, Some(&id)));
    assert_eq!(
        ws_request_requirement("watch", &ssh),
        Requirement::HostLocal
    );
    let projects = json!({ "watch": "projects", "scope": "" });
    assert!(ws_request_permitted("watch", &projects, VIEW_ONLY, Some(&id)));
    let details = json!({ "watch": "chat_details", "scope": "" });
    assert!(ws_request_permitted("watch", &details, VIEW_ONLY, Some(&id)));
    assert!(ws_request_permitted("unwatch", &ssh, VIEW_ONLY, Some(&id)));
}

#[test]
fn only_a_host_local_connection_may_start_the_claude_browser_sign_in() {
    let id = identity("dev1");
    let host_local = Capabilities {
        host_local: true,
        ..WRITER
    };
    let login = json!({ "accountId": "ab12" });
    // A writer that is not host-local (LAN, a tunnel, a proxied loopback page, or a
    // relay device) cannot open the sign-in page on the host's screen.
    assert!(!ws_request_permitted("claude_account_login", &login, VIEW_ONLY, Some(&id)));
    assert!(!ws_request_permitted("claude_account_login", &login, WRITER, Some(&id)));
    assert!(ws_request_permitted("claude_account_login", &login, host_local, Some(&id)));
    assert_eq!(
        ws_request_requirement("claude_account_login", &login),
        Requirement::HostLocal
    );
    // The link sign-in stays open to any writer.
    assert!(ws_request_permitted("start_claude_link_login", &login, WRITER, Some(&id)));
}

#[test]
fn forwarded_peer_write_and_enrollment_matrix() {
    use crate::web::auth::legacy::token_access;
    use crate::web::auth::registry::Access;
    let local: SocketAddr = "127.0.0.1:1234".parse().unwrap();
    for (header, opt_in, denied, allowed, access) in [
        (None, false, false, true, Access::FullControl),
        (Some("cf-connecting-ip"), false, false, false, Access::ViewOnly),
        (Some("x-forwarded-for"), false, false, false, Access::ViewOnly),
        (Some("cf-connecting-ip"), true, false, true, Access::FullControl),
        (Some("cf-connecting-ip"), true, true, false, Access::ViewOnly),
    ] {
        let mut headers = HeaderMap::new();
        if let Some(header) = header {
            headers.insert(header, "127.0.0.1".parse().unwrap());
        }
        let peer = effective_peer(local, &headers);
        let flags = flags(opt_in, denied);
        assert_eq!(write_decision_with_policy(peer, flags, RemotePolicy::Unrestricted, false).is_allowed(), allowed);
        assert_eq!(token_access(peer, flags, RemotePolicy::Unrestricted, header.is_some()), access);
        // The raw transport peer of a proxied upgrade gets the same ceiling.
        assert_eq!(token_access(local, flags, RemotePolicy::Unrestricted, header.is_some()), access);
    }
}

#[test]
fn desktop_access_controls_proxied_write_admission() {
    use crate::remote::RemoteAccess;
    let mut headers = HeaderMap::new();
    headers.insert("cf-connecting-ip", "127.0.0.1".parse().unwrap());
    let peer = effective_peer("127.0.0.1:1234".parse().unwrap(), &headers);
    for (access, expected) in [(RemoteAccess::FullControl, true), (RemoteAccess::ViewOnly, false)] {
        let flags = flags(access.allows_writes(), !access.allows_writes());
        assert_eq!(write_decision_with_policy(peer, flags, RemotePolicy::Unrestricted, false).is_allowed(), expected);
    }
}
