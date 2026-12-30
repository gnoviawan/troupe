use super::*;
use std::time::Duration;
use serde_json::Value;
use crate::web::auth::WebAuthToken;

use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::json;
use tempfile::TempDir;

use crate::web::auth::identity::HostIdentity;
use crate::web::auth::registry::{Credential, Device, DeviceOrigin};
use crate::web::server_config_file::{ServerAdminContext, ServerSetupAnswers};
use crate::web::ws::harness::wire::Wire;
use crate::web::ws::AppState;

const PUBLIC_KEY_SECRET: &str = "fixture-public-key-secret";
const CREDENTIAL_HASH_SECRET: &str = "fixture-credential-hash-secret";
const APPROVAL_HASH_SECRET: &str = "fixture-approval-code-hash-secret";
const CONTROL_CREDENTIAL: &str = "server-devices-control-credential";

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_string()).collect()
}

fn fixture_device() -> Device {
    Device {
        id: "dev-one".into(),
        name: "Alice phone".into(),
        platform: "ios".into(),
        first_seen: 1_700_000_001,
        last_seen: 1_700_000_002,
        access: Access::ViewOnly,
        approval: Approval::Pending,
        public_spki: PUBLIC_KEY_SECRET.into(),
        credential_hash: CREDENTIAL_HASH_SECRET.into(),
        revoked: false,
        can_approve: None,
        approval_code_hash: Some(APPROVAL_HASH_SECRET.into()),
        origin: DeviceOrigin::Paired,
        legacy_device_id: None,
    }
}

fn fixture_dir() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices = vec![fixture_device()];
    registry.save(dir.path()).unwrap();
    dir
}

fn run_cli(words: &[&str]) -> (ExitCode, String, String) {
    let argv = args(words);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_io(&argv, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn assert_no_secret_material(output: &str) {
    for (index, secret) in [
        PUBLIC_KEY_SECRET,
        CREDENTIAL_HASH_SECRET,
        APPROVAL_HASH_SECRET,
        CONTROL_CREDENTIAL,
        "publicSpki",
        "credentialHash",
        "approvalCodeHash",
        "123456",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(!output.contains(secret), "output leaked forbidden value #{index}");
    }
}

#[test]
fn offline_list_text_output_for_fixture_registry_is_literal() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["list", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(err, "");
    assert_eq!(
        out,
        "ID                                   NAME                     PLATFORM   ACCESS        APPROVAL   ORIGIN           REQUEST  CAN APPROVE  REVOKED  LAST SEEN\n\
         dev-one                              Alice phone              ios        view-only     pending    paired           pending  false        false    1700000002\n"
    );
    assert_no_secret_material(&out);
}

#[test]
fn offline_list_json_output_for_fixture_registry_is_literal() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["list", "--json", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(err, "");
    assert_eq!(
        out,
        r#"[
  {
    "id": "dev-one",
    "name": "Alice phone",
    "platform": "ios",
    "access": "view-only",
    "approval": "pending",
    "origin": "paired",
    "request": "pending",
    "canApprove": false,
    "revoked": false,
    "lastSeen": 1700000002
  }
]
"#
    );
    assert_no_secret_material(&out);
}

#[test]
fn offline_mutation_with_lock_held_fails_with_literal_message() {
    let dir = fixture_dir();
    let mut held = DataLocks::new();
    held.lock_dir(&dir.path().join("remote")).unwrap();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["approve", "dev-one", "--state-dir", &state]);
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(out, "");
    assert_eq!(err, "cannot mutate devices offline: another process holds the device registry lock; stop the other Troupe host and retry\n");
    assert_no_secret_material(&err);
}

#[test]
fn reset_without_confirmation_refuses_with_exit_two() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["reset", "--state-dir", &state]);
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(out, "");
    assert_eq!(
        err,
        format!("refusing to destroy all devices without {CONFIRM_RESET_FLAG}\n")
    );
    assert!(err.contains(CONFIRM_RESET_FLAG));
}

#[test]
fn reset_with_confirmation_clears_devices_and_bumps_generation() {
    let dir = fixture_dir();
    let before = HostIdentity::load_existing(dir.path()).unwrap();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&[
        "reset",
        CONFIRM_RESET_FLAG,
        "--state-dir",
        &state,
    ]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(err, "");
    assert_eq!(out, "reset all devices; host identity generation advanced\n");
    let after = HostIdentity::load_existing(dir.path()).unwrap();
    assert_eq!(after.generation, before.generation + 1);
    let registry = DeviceRegistry::load_existing(dir.path()).unwrap();
    assert!(registry.devices.is_empty());
    assert_eq!(registry.identity_generation, after.generation);
    assert_no_secret_material(&out);
}

#[test]
fn offline_list_is_read_only_for_an_absent_registry() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["list", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "no devices registered\n");
    assert_eq!(err, "");
    assert!(
        !dir.path().join("remote").exists(),
        "read-only list must not create remote state"
    );
}


#[test]
fn parse_rejects_unknown_access_before_touching_state() {
    assert_eq!(
        parse_devices_args(&args(&["approve", "dev-one", "--access", "owner"])),
        Err(DevicesCliParseError::Message(
            "invalid --access 'owner': expected view-only or full-control".to_string()
        ))
    );
}

fn admin_context(state_dir: &Path, credential: WebAuthToken) -> ServerAdminContext {
    ServerAdminContext {
        state_dir: state_dir.to_path_buf(),
        apply_in_flight: Arc::new(AtomicBool::new(false)),
        host_local_credential: Some(credential),
        current: ServerSetupAnswers {
            host: "127.0.0.1".to_string(),
            port: 8080,
            sessions_dir: state_dir.join("sessions"),
            projects_file: state_dir.join("projects.json"),
            allow_remote_writes: false,
            update_channel: None,
            update_interval_secs: 21600,
            telemetry: None,
        },
    }
}

fn install_control_credential(state_dir: &Path) -> WebAuthToken {
    let credential = WebAuthToken::new(CONTROL_CREDENTIAL).unwrap();
    crate::web::auth::persist_token(
        &state_dir.join(crate::web::host_local::HOST_LOCAL_TOKEN_FILE),
        &credential,
    )
    .unwrap();
    credential
}

async fn start_control_server(state: AppState) -> (u16, tokio::task::JoinHandle<()>) {
    let app = axum::Router::new()
        .route("/server/devices", axum::routing::get(control_devices_list))
        .route("/server/devices/approve", axum::routing::post(control_devices_approve))
        .route("/server/devices/reject", axum::routing::post(control_devices_reject))
        .route("/server/devices/revoke", axum::routing::post(control_devices_revoke))
        .route("/server/devices/access", axum::routing::post(control_devices_access))
        .route("/server/devices/can-approve", axum::routing::post(control_devices_can_approve))
        .route("/server/devices/approve-code", axum::routing::post(control_devices_approve_code))
        .route(
            "/server/devices/approval",
            axum::routing::get(control_devices_approval_get).post(control_devices_approval_post),
        )
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    (port, task)
}

fn control_host(dir: &TempDir) -> crate::web::ws::harness::Host {
    let mut host = crate::web::ws::harness::Host::new(|_, _| {});
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let credential = install_control_credential(dir.path());
    host.state.server_admin = Some(admin_context(dir.path(), credential));
    host
}

async fn execute_with_state(state_dir: &Path, command: DevicesCommand) -> Result<CommandOutcome, String> {
    execute(&DevicesCli {
        state_dir: Some(state_dir.to_path_buf()),
        command,
    })
    .await
}

#[tokio::test]
async fn running_server_list_approve_and_reject_use_loopback_control() {
    let dir = tempfile::tempdir().unwrap();
    let host = control_host(&dir);
    crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(),
        "approve-target",
        "approve-credential",
        Approval::Pending,
        Access::ViewOnly,
    );
    crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(),
        "reject-target",
        "reject-credential",
        Approval::Pending,
        Access::FullControl,
    );
    assert!(host.state.connections.remote_auth().is_some());
    let (port, server) = start_control_server(host.state.clone()).await;
    write_control_discovery(dir.path(), port).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.path().join(CONTROL_DISCOVERY_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    // The in-memory RemoteAuth is the only copy of the registry now. If the
    // CLI silently fell back to the offline path it would see an empty new
    // registry and fail, so success below proves the loopback control path.
    std::fs::remove_file(dir.path().join("remote/devices.json")).unwrap();

    let listed = execute_with_state(dir.path(), DevicesCommand::List { json: false })
        .await
        .unwrap();
    let CommandOutcome::Devices(devices) = listed else {
        panic!("list returned the wrong outcome");
    };
    assert_eq!(
        devices.iter().map(|device| device.id.as_str()).collect::<Vec<_>>(),
        vec!["approve-target", "reject-target"]
    );

    let approved = execute_with_state(
        dir.path(),
        DevicesCommand::Approve {
            device_id: "approve-target".into(),
            access: None,
        },
    )
    .await
    .unwrap();
    let CommandOutcome::Approved(device) = approved else {
        panic!("approve returned the wrong outcome");
    };
    assert_eq!(device.approval, troupe_protocol::ws::DeviceApproval::Approved);
    assert_eq!(device.access, DeviceAccess::ViewOnly);

    let rejected = execute_with_state(
        dir.path(),
        DevicesCommand::Reject {
            device_id: "reject-target".into(),
        },
    )
    .await
    .unwrap();
    assert!(matches!(rejected, CommandOutcome::Rejected(id) if id == "reject-target"));

    let registry = DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(
        registry.devices.iter().find(|device| device.id == "approve-target").unwrap().approval.clone(),
        Approval::Approved
    );
    assert_eq!(
        registry.devices.iter().find(|device| device.id == "reject-target").unwrap().approval.clone(),
        Approval::Rejected
    );
    server.abort();
}

#[tokio::test]
async fn running_server_revoke_drops_the_devices_socket() {
    let dir = tempfile::tempdir().unwrap();
    let host = control_host(&dir);
    let device = crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(),
        "revoke-target",
        "revoke-credential",
        Approval::Approved,
        Access::FullControl,
    );
    let mut peer = crate::web::ws::harness::carrier::Peer::open(&host);
    let challenge = peer.wait_event("authChallenge").await;
    peer.send_json(&json!({
        "id": "auth",
        "type": "authenticate",
        "payload": device.payload(&challenge["payload"]),
    }));
    let reply = peer.wait_reply("auth").await;
    assert_eq!(reply["ok"], true, "{reply}");

    let (port, server) = start_control_server(host.state.clone()).await;
    write_control_discovery(dir.path(), port).unwrap();
    // Same proof as the list/approve test: the offline path cannot know this
    // device once the durable file is absent, so the successful mutation must
    // have gone through the running server's RemoteAuth.
    std::fs::remove_file(dir.path().join("remote/devices.json")).unwrap();

    let revoked = execute_with_state(
        dir.path(),
        DevicesCommand::Revoke {
            device_id: "revoke-target".into(),
        },
    )
    .await
    .unwrap();
    assert!(matches!(revoked, CommandOutcome::Revoked(id) if id == "revoke-target"));
    let close = tokio::time::timeout(Duration::from_secs(2), peer.wait_close())
        .await
        .expect("revoked device socket did not close within two seconds");
    assert_eq!(close, Some((4001, "DEVICE_REVOKED".to_string())));
    let registry = DeviceRegistry::load(dir.path()).unwrap();
    assert!(registry
        .devices
        .iter()
        .find(|device| device.id == "revoke-target")
        .unwrap()
        .revoked);
    server.abort();
}

#[test]
fn offline_mutation_success_output_is_literal_and_secret_free() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["approve", "dev-one", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "approved device dev-one (view-only)
");
    assert_no_secret_material(&out);

    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["reject", "dev-one", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "rejected device dev-one
");
    assert_no_secret_material(&out);

    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["revoke", "dev-one", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "revoked device dev-one
");
    assert_no_secret_material(&out);
}

#[test]
fn cli_output_never_contains_fixture_secret_material() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let mut combined = String::new();
    for words in [
        vec!["list", "--state-dir", state.as_str()],
        vec!["list", "--json", "--state-dir", state.as_str()],
    ] {
        let (_, out, err) = run_cli(&words);
        combined.push_str(&out);
        combined.push_str(&err);
    }
    assert_no_secret_material(&combined);
}

#[test]
fn credential_generator_is_not_needed_for_fixture_output() {
    // Keep the production secret type in scope here rather than in fixture
    // output: this assertion guards against accidentally formatting it.
    let credential = Credential::generate().unwrap();
    assert!(!format!("{credential:?}").contains(credential.expose()));
}

#[tokio::test]
async fn squatted_listener_never_receives_credential_or_client_mac() {
    use axum::{routing::get, Router};
    use axum::http::HeaderMap;
    let dir = fixture_dir();
    install_control_credential(dir.path());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = seen.clone();
    let app = Router::new().route("/server/devices", get(move |headers: HeaderMap| {
        let captured = captured.clone();
        async move {
            captured.lock().unwrap().push(headers);
            axum::Json(json!({"serverNonce": "ab".repeat(32), "serverProof": "00".repeat(32)}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    write_control_discovery(dir.path(), listener.local_addr().unwrap().port()).unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let error = execute_with_state(dir.path(), DevicesCommand::List { json: true }).await.unwrap_err();
    assert_eq!(error, "running server failed host-local authentication");
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(!format!("{:?}", requests[0]).contains("server-devices-control-credential"));
    assert!(!requests[0].contains_key("x-troupe-control-client-proof"));
    assert!(!requests[0].contains_key(troupe_protocol::HOST_LOCAL_HEADER));
    task.abort();
}

#[tokio::test]
async fn control_client_mac_is_single_use() {
    use crate::server_devices_proof as proof;
    let dir = fixture_dir();
    let host = control_host(&dir);
    let (port, task) = start_control_server(host.state.clone()).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let nonce = "cd".repeat(32);
    let url = format!("http://127.0.0.1:{port}/server/devices");
    let challenge: Value = client.get(&url).header(proof::CLIENT_NONCE, &nonce).send().await.unwrap().json().await.unwrap();
    let server = challenge["serverNonce"].as_str().unwrap();
    assert!(proof::verify(CONTROL_CREDENTIAL, "troupe-control-server", &nonce, server, challenge["serverProof"].as_str().unwrap()));
    let mac = proof::proof(CONTROL_CREDENTIAL, "troupe-control-client", server, &nonce);
    for expected in [200, 403] {
        let response = client.get(&url).header(proof::CLIENT_NONCE, &nonce)
            .header(proof::SERVER_NONCE, server).header(proof::CLIENT_PROOF, &mac).send().await.unwrap();
        assert_eq!(response.status().as_u16(), expected);
        if expected == 403 {
            let reply: Value = response.json().await.unwrap();
            assert_eq!(reply["code"], "HOST_LOCAL_REQUIRED");
        }
    }
    task.abort();
}

#[tokio::test]
async fn control_access_route_requires_proof_and_changes_an_approved_device() {
    use crate::server_devices_proof as proof;
    let dir = tempfile::tempdir().unwrap();
    let host = control_host(&dir);
    crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(),
        "access-target",
        "access-credential",
        Approval::Approved,
        Access::ViewOnly,
    );
    let (port, task) = start_control_server(host.state.clone()).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("http://127.0.0.1:{port}/server/devices/access");
    let body = json!({"deviceId": "access-target", "access": "full-control"});

    // The bearer-free request without the host-local proof is refused.
    let refused = client.post(&url).json(&body).send().await.unwrap();
    assert_eq!(refused.status().as_u16(), 403);
    let refused: Value = refused.json().await.unwrap();
    assert_eq!(refused["code"], "HOST_LOCAL_REQUIRED");
    let auth = host.state.connections.remote_auth().unwrap();
    assert_eq!(auth.device("access-target").unwrap().access, Access::ViewOnly);

    let nonce = "ef".repeat(32);
    let challenge: Value = client
        .get(format!("http://127.0.0.1:{port}/server/devices"))
        .header(proof::CLIENT_NONCE, &nonce)
        .send().await.unwrap().json().await.unwrap();
    let server = challenge["serverNonce"].as_str().unwrap();
    let mac = proof::proof(CONTROL_CREDENTIAL, "troupe-control-client", server, &nonce);
    let changed: Value = client.post(&url).json(&body)
        .header(proof::CLIENT_NONCE, &nonce)
        .header(proof::SERVER_NONCE, server)
        .header(proof::CLIENT_PROOF, &mac)
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(changed["success"], true, "{changed}");
    assert_eq!(changed["data"]["id"], "access-target");
    assert_eq!(changed["data"]["access"], "full-control");
    assert_eq!(auth.device("access-target").unwrap().access, Access::FullControl);
    task.abort();
}

async fn run_cli_async(words: &[&str]) -> (ExitCode, String, String) {
    let argv = args(words);
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with_io(&argv, &mut out, &mut err);
        let _ = tx.send((
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        ));
    });
    rx.await.unwrap()
}

fn fake_challenge_reply(headers: &axum::http::HeaderMap) -> axum::Json<Value> {
    use crate::server_devices_proof as proof;
    let client = headers
        .get(proof::CLIENT_NONCE)
        .and_then(|value| value.to_str().ok())
        .expect("client nonce header");
    assert!(proof::valid_nonce(client), "valid client nonce");
    let server = proof::challenge(client).unwrap();
    let mac = proof::proof(CONTROL_CREDENTIAL, "troupe-control-server", client, &server);
    axum::Json(json!({ "serverNonce": server, "serverProof": mac }))
}

fn assert_valid_client_proof(headers: &axum::http::HeaderMap) {
    use crate::server_devices_proof as proof;
    let client = headers
        .get(proof::CLIENT_NONCE)
        .and_then(|value| value.to_str().ok())
        .expect("client nonce header");
    let server = headers
        .get(proof::SERVER_NONCE)
        .and_then(|value| value.to_str().ok())
        .expect("server nonce header");
    let mac = headers
        .get(proof::CLIENT_PROOF)
        .and_then(|value| value.to_str().ok())
        .expect("client proof header");
    assert!(proof::consume(server, client), "challenge consumed once");
    assert!(
        proof::verify(
            CONTROL_CREDENTIAL,
            "troupe-control-client",
            server,
            client,
            mac
        ),
        "valid client proof"
    );
}

#[tokio::test]
async fn running_server_revoke_survives_1500ms_teardown_delay() {
    use std::sync::atomic::Ordering;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use axum::Router;

    let dir = fixture_dir();
    install_control_credential(dir.path());
    let revoke_seen = Arc::new(AtomicBool::new(false));
    let seen_flag = revoke_seen.clone();
    let app = Router::new()
        .route(
            "/server/devices",
            get(|headers: HeaderMap| async move { fake_challenge_reply(&headers) }),
        )
        .route(
            "/server/devices/revoke",
            post(move |headers: HeaderMap| {
                let seen_flag = seen_flag.clone();
                async move {
                    assert_valid_client_proof(&headers);
                    seen_flag.store(true, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    axum::Json(json!({
                        "success": true,
                        "data": { "deviceId": "dev-one", "revoked": true },
                    }))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    write_control_discovery(dir.path(), listener.local_addr().unwrap().port()).unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli_async(&["revoke", "dev-one", "--state-dir", &state]).await;
    task.abort();

    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "revoked device dev-one\n");
    assert_eq!(err, "");
    assert!(
        revoke_seen.load(Ordering::SeqCst),
        "fake server handled revoke"
    );
    let registry = DeviceRegistry::load_existing(dir.path()).unwrap();
    assert!(
        !registry.devices[0].revoked,
        "CLI must have used the running server instead of mutating offline"
    );
}

#[tokio::test]
async fn running_server_timeout_after_proof_reports_uncertain_outcome_without_offline_mutation() {
    use std::sync::atomic::Ordering;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use axum::Router;

    let dir = fixture_dir();
    install_control_credential(dir.path());
    let revoke_seen = Arc::new(AtomicBool::new(false));
    let seen_flag = revoke_seen.clone();
    let app = Router::new()
        .route(
            "/server/devices",
            get(|headers: HeaderMap| async move { fake_challenge_reply(&headers) }),
        )
        .route(
            "/server/devices/revoke",
            post(move |headers: HeaderMap| {
                let seen_flag = seen_flag.clone();
                async move {
                    assert_valid_client_proof(&headers);
                    seen_flag.store(true, Ordering::SeqCst);
                    std::future::pending::<axum::Json<Value>>().await
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    write_control_discovery(dir.path(), listener.local_addr().unwrap().port()).unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli_async(&["revoke", "dev-one", "--state-dir", &state]).await;
    task.abort();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(out, "");
    assert_eq!(
        err,
        "server did not give a clear answer; the change may have been applied — run `troupe-server devices list`\n"
    );
    assert_no_secret_material(&err);
    assert!(
        revoke_seen.load(Ordering::SeqCst),
        "fake server received authenticated revoke"
    );
    let registry = DeviceRegistry::load_existing(dir.path()).unwrap();
    assert!(
        !registry.devices[0].revoked,
        "timeout after server authentication must not fall through to offline mutation"
    );
}

async fn read_raw_http_request(
    stream: &mut tokio::net::TcpStream,
) -> (String, axum::http::HeaderMap) {
    use tokio::io::AsyncReadExt;

    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let read = stream.read(&mut chunk).await.expect("read request headers");
        assert!(read > 0, "client closed before sending HTTP headers");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(pos) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = std::str::from_utf8(&buffer[..header_end - 4]).expect("UTF-8 HTTP headers");
    let mut lines = head.split("\r\n");
    let request_line = lines.next().expect("HTTP request line").to_string();
    let mut headers = axum::http::HeaderMap::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let trimmed = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                content_length = trimmed.parse().expect("numeric content-length");
            }
            let lower = name.trim().to_ascii_lowercase();
            if let (Ok(header_name), Ok(header_value)) = (
                axum::http::header::HeaderName::from_bytes(lower.as_bytes()),
                axum::http::header::HeaderValue::from_str(trimmed),
            ) {
                headers.append(header_name, header_value);
            }
        }
    }
    while buffer.len() < header_end + content_length {
        let read = stream.read(&mut chunk).await.expect("read request body");
        assert!(read > 0, "client closed before sending full HTTP body");
        buffer.extend_from_slice(&chunk[..read]);
    }
    (request_line, headers)
}

async fn start_raw_post_proof_revoke_server(
    revoke_seen: Arc<AtomicBool>,
    raw_reply: Option<&'static [u8]>,
) -> (u16, tokio::task::JoinHandle<()>) {
    use std::sync::atomic::Ordering;
    use tokio::io::AsyncWriteExt;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (mut challenge_stream, _) = listener.accept().await.unwrap();
        let (request_line, headers) = read_raw_http_request(&mut challenge_stream).await;
        assert!(
            request_line.starts_with("GET /server/devices "),
            "unexpected challenge request: {request_line}"
        );
        let reply = fake_challenge_reply(&headers).0;
        let body = serde_json::to_vec(&reply).unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        challenge_stream.write_all(response.as_bytes()).await.unwrap();
        challenge_stream.write_all(&body).await.unwrap();
        challenge_stream.flush().await.unwrap();
        let _ = challenge_stream.shutdown().await;
        drop(challenge_stream);

        let (mut revoke_stream, _) = listener.accept().await.unwrap();
        let (request_line, headers) = read_raw_http_request(&mut revoke_stream).await;
        assert!(
            request_line.starts_with("POST /server/devices/revoke "),
            "unexpected revoke request: {request_line}"
        );
        assert_valid_client_proof(&headers);
        revoke_seen.store(true, Ordering::SeqCst);
        if let Some(bytes) = raw_reply {
            revoke_stream.write_all(bytes).await.unwrap();
            revoke_stream.flush().await.unwrap();
        }
        let _ = revoke_stream.shutdown().await;
        drop(revoke_stream);
    });
    (port, task)
}

#[tokio::test]
async fn running_server_close_after_proof_reports_uncertain_outcome_without_offline_mutation() {
    use std::sync::atomic::Ordering;

    let dir = fixture_dir();
    install_control_credential(dir.path());
    let before_registry = std::fs::read(dir.path().join("remote/devices.json")).unwrap();
    let revoke_seen = Arc::new(AtomicBool::new(false));
    let (port, task) = start_raw_post_proof_revoke_server(revoke_seen.clone(), None).await;
    write_control_discovery(dir.path(), port).unwrap();

    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli_async(&["revoke", "dev-one", "--state-dir", &state]).await;
    task.await.unwrap();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(out, "");
    assert_eq!(
        err,
        "server did not give a clear answer; the change may have been applied — run `troupe-server devices list`\n"
    );
    assert_no_secret_material(&err);
    assert!(
        revoke_seen.load(Ordering::SeqCst),
        "fake server received authenticated revoke"
    );
    assert_eq!(
        std::fs::read(dir.path().join("remote/devices.json")).unwrap(),
        before_registry,
        "connection close after server authentication must not mutate the registry offline"
    );
}

#[tokio::test]
async fn running_server_malformed_bytes_after_proof_reports_uncertain_outcome_without_offline_mutation() {
    use std::sync::atomic::Ordering;

    let dir = fixture_dir();
    install_control_credential(dir.path());
    let before_registry = std::fs::read(dir.path().join("remote/devices.json")).unwrap();
    let revoke_seen = Arc::new(AtomicBool::new(false));
    let (port, task) = start_raw_post_proof_revoke_server(
        revoke_seen.clone(),
        Some(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\nnot-valid-json"),
    )
    .await;
    write_control_discovery(dir.path(), port).unwrap();

    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli_async(&["revoke", "dev-one", "--state-dir", &state]).await;
    task.await.unwrap();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(out, "");
    assert_eq!(
        err,
        "server did not give a clear answer; the change may have been applied — run `troupe-server devices list`\n"
    );
    assert_no_secret_material(&err);
    assert!(
        revoke_seen.load(Ordering::SeqCst),
        "fake server received authenticated revoke"
    );
    assert_eq!(
        std::fs::read(dir.path().join("remote/devices.json")).unwrap(),
        before_registry,
        "malformed response after server authentication must not mutate the registry offline"
    );
}

#[tokio::test]
async fn running_server_unexpected_status_without_error_envelope_reports_uncertain_outcome() {
    use std::sync::atomic::Ordering;

    let dir = fixture_dir();
    install_control_credential(dir.path());
    let before_registry = std::fs::read(dir.path().join("remote/devices.json")).unwrap();
    let revoke_seen = Arc::new(AtomicBool::new(false));
    let (port, task) = start_raw_post_proof_revoke_server(
        revoke_seen.clone(),
        Some(b"HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"success\":false}"),
    )
    .await;
    write_control_discovery(dir.path(), port).unwrap();

    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli_async(&["revoke", "dev-one", "--state-dir", &state]).await;
    task.await.unwrap();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(out, "");
    assert_eq!(
        err,
        "server did not give a clear answer; the change may have been applied — run `troupe-server devices list`\n"
    );
    assert_no_secret_material(&err);
    assert!(
        revoke_seen.load(Ordering::SeqCst),
        "fake server received authenticated revoke"
    );
    assert_eq!(
        std::fs::read(dir.path().join("remote/devices.json")).unwrap(),
        before_registry,
        "unexpected status without an error envelope must not mutate the registry offline"
    );
}

#[test]
fn parse_approve_code_and_approval_commands() {
    let parse = |words: &[&str]| parse_devices_args(&args(words));
    assert_eq!(
        parse(&["approve", "--code", "012345"]).unwrap().command,
        DevicesCommand::ApproveCode { code: "012345".into(), access: None }
    );
    for bad in [
        &["approve", "--code", "12345"][..],
        &["approve", "--code", "12a456"],
        &["approve", "dev-one", "--code", "123456"],
        &["list", "--code", "123456"],
        &["approval"],
        &["approval", "maybe"],
        &["approval", "on", "--json"],
    ] {
        assert!(matches!(parse(bad), Err(DevicesCliParseError::Message(_))), "{bad:?}");
    }
    for (word, setting) in [
        ("on", ApprovalSetting::Set(true)),
        ("off", ApprovalSetting::Set(false)),
        ("status", ApprovalSetting::Status),
    ] {
        assert_eq!(parse(&["approval", word]).unwrap().command, DevicesCommand::Approval { setting });
    }
}

fn seed_waiting_device(dir: &Path, id: &str, approval: Approval, code: &str) {
    let mut registry = DeviceRegistry::load(dir).unwrap();
    registry.devices.push(Device {
        id: id.into(),
        approval,
        access: Access::ViewOnly,
        public_spki: format!("spki-{id}"),
        approval_code_hash: Some(crate::web::auth::devices::approval_code_hash(code)),
        origin: DeviceOrigin::Connect,
        ..fixture_device()
    });
    registry.save(dir).unwrap();
}

#[tokio::test]
async fn running_server_approve_code_refuses_wrong_and_ambiguous_codes() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices.clear();
    registry.save(dir.path()).unwrap();
    seed_waiting_device(dir.path(), "pending-a", Approval::Pending, "424242");
    seed_waiting_device(dir.path(), "asking-b", Approval::Approved, "424242");
    seed_waiting_device(dir.path(), "pending-c", Approval::Pending, "135790");
    let host = control_host(&dir);
    let auth = host.state.connections.remote_auth().unwrap();
    let (port, server) = start_control_server(host.state.clone()).await;
    write_control_discovery(dir.path(), port).unwrap();
    let approve = |code: &str| DevicesCommand::ApproveCode { code: code.into(), access: None };

    let wrong = execute_with_state(dir.path(), approve("000000")).await.unwrap_err();
    assert_eq!(wrong, crate::web::auth::devices::DEVICE_APPROVAL_CODE_INVALID_MESSAGE);
    let ambiguous = execute_with_state(dir.path(), approve("424242")).await.unwrap_err();
    assert_eq!(ambiguous, crate::web::auth::device_approval::DEVICE_APPROVAL_CODE_AMBIGUOUS_MESSAGE);
    for id in ["pending-a", "asking-b", "pending-c"] {
        assert_eq!(auth.device(id).unwrap().access, Access::ViewOnly, "{id} unchanged");
    }
    assert_eq!(auth.device("pending-a").unwrap().approval, Approval::Pending);

    let approved = execute_with_state(dir.path(), approve("135790")).await.unwrap();
    let CommandOutcome::Approved(device) = approved else {
        panic!("approve --code returned the wrong outcome");
    };
    assert_eq!(device.id, "pending-c");
    assert_eq!(device.approval, troupe_protocol::ws::DeviceApproval::Approved);
    assert_eq!(auth.device("pending-c").unwrap().approval, Approval::Approved);
    server.abort();
}

#[tokio::test]
async fn running_server_approval_setting_round_trips_over_loopback_control() {
    let dir = tempfile::tempdir().unwrap();
    let host = control_host(&dir);
    let auth = host.state.connections.remote_auth().unwrap();
    let (port, server) = start_control_server(host.state.clone()).await;
    write_control_discovery(dir.path(), port).unwrap();
    let approval = |setting| DevicesCommand::Approval { setting };

    let status = execute_with_state(dir.path(), approval(ApprovalSetting::Status)).await.unwrap();
    assert!(matches!(status, CommandOutcome::Approval(false)), "approval is opt-in");
    let on = execute_with_state(dir.path(), approval(ApprovalSetting::Set(true))).await.unwrap();
    assert!(matches!(on, CommandOutcome::Approval(true)));
    assert!(auth.require_approval(), "the running server changed live");
    assert!(DeviceRegistry::load(dir.path()).unwrap().require_approval);
    let off = execute_with_state(dir.path(), approval(ApprovalSetting::Set(false))).await.unwrap();
    assert!(matches!(off, CommandOutcome::Approval(false)));
    assert!(!auth.require_approval());
    server.abort();
}

#[test]
fn offline_approval_setting_uses_the_registry_and_offline_code_approval_is_refused() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let (code, out, err) = run_cli(&["approval", "on", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "approval for new devices is on: new devices wait for your approval\n");
    assert!(DeviceRegistry::load(dir.path()).unwrap().require_approval);
    let (code, out, _) = run_cli(&["approval", "status", "--state-dir", &state]);
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(out.contains("is on"), "{out}");

    seed_waiting_device(dir.path(), "dev-two", Approval::Pending, "246810");
    let (code, out, err) = run_cli(&["approve", "--code", "246810", "--state-dir", &state]);
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(out, "");
    assert_eq!(err.trim(), OFFLINE_CODE_APPROVAL_MESSAGE);
    let registry = DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(
        registry.devices.iter().find(|device| device.id == "dev-two").unwrap().approval,
        Approval::Pending,
        "offline --code changes nothing"
    );
}

#[test]
fn an_offline_write_on_a_new_install_creates_the_registry_as_the_first_start_would() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().to_string_lossy().to_string();
    let (code, _, _) = run_cli(&["revoke", "dev-missing", "--state-dir", &state]);
    assert_ne!(code, ExitCode::SUCCESS, "there is no such device");
    let registry = DeviceRegistry::load_existing(dir.path()).unwrap();
    assert!(registry.require_approval, "new devices still ask before they join");
    let host = crate::web::auth::identity::HostIdentity::load_existing(dir.path()).unwrap();
    assert_eq!(host.display_name, crate::remote::connect_service::default_host_display_name());
}

#[test]
fn parse_can_approve_needs_an_id_and_on_or_off() {
    let parse = |words: &[&str]| parse_devices_args(&args(words));
    for (word, can_approve) in [("on", true), ("off", false)] {
        assert_eq!(
            parse(&["can-approve", "dev-one", word]).unwrap().command,
            DevicesCommand::CanApprove { device_id: "dev-one".into(), can_approve }
        );
    }
    for bad in [
        &["can-approve"][..],
        &["can-approve", "dev-one"],
        &["can-approve", "dev-one", "maybe"],
        &["can-approve", "on", "dev-one"],
        &["can-approve", "dev-one", "on", "off"],
        &["can-approve", "dev-one", "on", "--json"],
        &["can-approve", "dev-one", "on", "--access", "full-control"],
    ] {
        assert!(matches!(parse(bad), Err(DevicesCliParseError::Message(_))), "{bad:?}");
    }
}

#[tokio::test]
async fn running_server_can_approve_turns_a_device_off_and_back_on() {
    let dir = tempfile::tempdir().unwrap();
    let host = control_host(&dir);
    crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(),
        "approver",
        "approver-credential",
        Approval::Approved,
        Access::FullControl,
    );
    let auth = host.state.connections.remote_auth().unwrap();
    let (port, server) = start_control_server(host.state.clone()).await;
    write_control_discovery(dir.path(), port).unwrap();

    let url = format!("http://127.0.0.1:{port}/server/devices/can-approve");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let refused = client
        .post(&url)
        .json(&json!({"deviceId": "approver", "canApprove": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status().as_u16(), 403, "the host-local proof is required");

    for can_approve in [false, true] {
        let command = DevicesCommand::CanApprove { device_id: "approver".into(), can_approve };
        let outcome = execute_with_state(dir.path(), command).await.unwrap();
        let CommandOutcome::CanApprove { device, on } = outcome else {
            panic!("can-approve returned the wrong outcome");
        };
        assert_eq!((device.can_approve, on), (can_approve, can_approve));
        assert_eq!(auth.device("approver").unwrap().can_approve, Some(can_approve), "changed live");
    }
    let missing = DevicesCommand::CanApprove { device_id: "missing".into(), can_approve: true };
    assert_eq!(
        execute_with_state(dir.path(), missing).await.unwrap_err(),
        crate::web::auth::devices::DEVICE_NOT_FOUND_MESSAGE
    );
    server.abort();
}

#[test]
fn offline_can_approve_saves_the_setting_and_refuses_a_pending_device() {
    let dir = fixture_dir();
    let state = dir.path().to_string_lossy().to_string();
    let set = |word: &str| run_cli(&["can-approve", "dev-one", word, "--state-dir", &state]);
    let stored = || DeviceRegistry::load(dir.path()).unwrap().devices[0].can_approve;

    let (code, out, err) = set("on");
    assert_eq!(code, ExitCode::from(1), "{out}");
    assert_eq!(err.trim(), crate::web::auth::devices::DEVICE_NOT_APPROVED_MESSAGE);
    assert_eq!(stored(), None);

    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices[0].approval = Approval::Approved;
    registry.devices[0].approval_code_hash = None;
    registry.save(dir.path()).unwrap();
    let (code, out, err) = set("on");
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    assert_eq!(out, "device dev-one can approve agent actions once it has full control\n");
    assert_eq!(stored(), Some(true));

    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices[0].access = Access::FullControl;
    registry.save(dir.path()).unwrap();
    for (word, text, saved) in [
        ("off", "device dev-one can no longer approve agent actions\n", false),
        ("on", "device dev-one can now approve agent actions\n", true),
    ] {
        let (code, out, err) = set(word);
        assert_eq!(code, ExitCode::SUCCESS, "{err}");
        assert_eq!(out, text);
        assert_eq!(stored(), Some(saved));
        assert_no_secret_material(&out);
    }
}
