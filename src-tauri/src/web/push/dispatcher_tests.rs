use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::elliptic_curve::{sec1::ToSec1Point, Generate};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::web::auth::principal::{DevicePrincipal, RemoteAuth};
use crate::web::auth::registry::{Access, Approval, Device, DeviceOrigin};
use crate::web::host_policy::RemotePolicy;

use super::dispatcher::{
    Clock, Dispatcher, DispatcherConfig, PushSender, SendRequest, EVENT_TTL_MS,
};
use super::events::{Event, Kind, PermissionDetails};
use super::payload::{Payload, MAX_PAYLOAD_BYTES};
use super::sender::{self, Outcome};
use super::subscriptions::Stored;
use super::Error;

struct FakeClock(AtomicU64);

impl FakeClock {
    fn new(now_ms: u64) -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(now_ms)))
    }

    fn advance(&self, delta_ms: u64) {
        self.0.fetch_add(delta_ms, Ordering::SeqCst);
    }

    fn set(&self, now_ms: u64) {
        self.0.store(now_ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

pub(super) struct FakeSender {
    outcomes: Mutex<VecDeque<Result<Outcome, &'static str>>>,
    sent: Mutex<Vec<SendRequest>>,
    notify: tokio::sync::Notify,
}

impl FakeSender {
    fn new(outcomes: impl IntoIterator<Item = Result<Outcome, &'static str>>) -> Arc<Self> {
        Arc::new(Self {
            outcomes: Mutex::new(outcomes.into_iter().collect()),
            sent: Mutex::new(Vec::new()),
            notify: tokio::sync::Notify::new(),
        })
    }

    pub(super) fn delivered() -> Arc<Self> {
        Self::new([])
    }

    pub(super) fn sent(&self) -> Vec<SendRequest> {
        self.sent.lock().clone()
    }
}

#[async_trait::async_trait]
impl PushSender for FakeSender {
    async fn send(&self, request: SendRequest) -> Result<Outcome, Error> {
        self.sent.lock().push(request);
        self.notify.notify_waiters();
        match self.outcomes.lock().pop_front() {
            Some(Ok(outcome)) => Ok(outcome),
            Some(Err(msg)) => Err(msg.into()),
            None => Ok(Outcome::Delivered),
        }
    }
}

pub(super) fn add_device(auth: &RemoteAuth, id: &str, access: Access, approval: Approval) {
    auth.registry
        .write()
        .upsert(
            &auth.storage_dir,
            Device {
                id: id.to_string(),
                name: format!("Device {id}"),
                platform: "web".to_string(),
                first_seen: 1,
                last_seen: 1,
                can_approve: None,
                access,
                approval,
                public_spki: format!("pub-{id}"),
                credential_hash: format!("hash-{id}"),
                revoked: false,
                approval_code_hash: None,
                origin: DeviceOrigin::Paired,
                legacy_device_id: None,
            },
        )
        .unwrap();
}

pub(super) fn subscribe_device(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
    endpoint: &str,
    hide_content: bool,
) -> String {
    subscribe_for_kinds(auth, device_id, access, endpoint, hide_content, serde_json::json!({}))
}

/// `extra` holds more fields of the request, such as `{"kinds": [...]}`.
pub(super) fn subscribe_for_kinds(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
    endpoint: &str,
    hide_content: bool,
    extra: serde_json::Value,
) -> String {
    let key = p256::SecretKey::generate();
    let p256dh = B64.encode(key.public_key().to_sec1_point(false).as_bytes());
    let auth_secret = B64.encode([7u8; 16]);
    let principal = DevicePrincipal::Device {
        device_id: device_id.to_string(),
        access,
        approval: Approval::Approved,
    };
    let mut request = serde_json::json!({
        "subscription": {
            "endpoint": endpoint,
            "keys": {
                "p256dh": p256dh,
                "auth": auth_secret
            }
        },
        "origin": "https://phone.example",
        "hideContent": hide_content
    });
    request.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let payload: troupe_protocol::ws::PushSubscribePayload = serde_json::from_value(request).unwrap();
    auth.push.lock().subscribe(auth, &principal, payload).unwrap()
}

fn publish_served_origin(dir: &std::path::Path, origin: &str) {
    crate::web::auth::routes::publish_source(
        dir,
        crate::web::auth::routes::source_key(),
        vec![troupe_protocol::ws::Route {
            url: origin.to_string(),
            kind: troupe_protocol::ws::RouteKind::Tunnel,
            source: troupe_protocol::ws::RouteSource::Advertised,
        }],
    );
}

fn make_event(id: &str, kind: Kind, chat: Option<&str>, created: u64) -> Event {
    Event {
        id: id.to_string(),
        host_id: None,
        state_dir: None,
        chat: chat.map(str::to_owned),
        chat_title: Some("Deploy prod".to_string()),
        kind,
        created,
        excluded_device: None,
        permission: None,
        end: None,
    }
}

pub(super) fn policy_unrestricted() -> super::dispatcher::PolicyFn {
    Arc::new(|| RemotePolicy::Unrestricted)
}

#[tokio::test]
async fn four_event_kinds_send_once_to_each_eligible_device() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "admin-a", Access::FullControl, Approval::Approved);
    add_device(&auth, "viewer-b", Access::ViewOnly, Approval::Approved);
    add_device(&auth, "new-admin", Access::FullControl, Approval::Approved);

    subscribe_device(
        &auth,
        "admin-a",
        Access::FullControl,
        "https://8.8.8.8/admin-a",
        true,
    );
    subscribe_device(
        &auth,
        "viewer-b",
        Access::ViewOnly,
        "https://8.8.8.8/viewer-b",
        true,
    );
    subscribe_device(
        &auth,
        "new-admin",
        Access::FullControl,
        "https://8.8.8.8/new-admin",
        true,
    );

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("e-turn", Kind::TurnFinished, Some("c1"), 10_000));
    dispatcher.enqueue(make_event("e-perm", Kind::PermissionNeeded, Some("c1"), 10_000));
    dispatcher.enqueue(make_event("e-q", Kind::QuestionWaiting, Some("c1"), 10_000));
    dispatcher.enqueue(Event {
        id: "e-paired".to_string(),
        host_id: Some(auth.host().id.clone()),
        state_dir: None,
        chat: None,
        chat_title: None,
        kind: Kind::DevicePaired,
        created: 10_000,
        excluded_device: Some("new-admin".to_string()),
        permission: None,
        end: None,
    });

    assert_eq!(dispatcher.process_due().await, 10);
    let sent = sender.sent();
    assert_eq!(sent.len(), 10);

    let count = |event_id: &str, device_id: &str| -> usize {
        sent.iter()
            .filter(|req| {
                let p: Payload = serde_json::from_slice(&req.payload).unwrap();
                p.event_id == event_id && req.device_id == device_id
            })
            .count()
    };

    for event_id in ["e-turn", "e-perm", "e-q"] {
        assert_eq!(count(event_id, "admin-a"), 1);
        assert_eq!(count(event_id, "viewer-b"), 1);
        assert_eq!(count(event_id, "new-admin"), 1);
    }
    // device-paired goes only to approved FullControl administrators other than the newly paired device.
    assert_eq!(count("e-paired", "admin-a"), 1);
    assert_eq!(count("e-paired", "viewer-b"), 0);
    assert_eq!(count("e-paired", "new-admin"), 0);
}

#[tokio::test]
async fn same_event_id_twice_produces_one_send() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("evt-dup", Kind::TurnFinished, Some("c1"), 10_000));
    dispatcher.enqueue(make_event("evt-dup", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(sender.sent().len(), 1);
    assert_eq!(dispatcher.stats().deduped, 1);
}

#[tokio::test]
async fn three_permission_updates_for_one_chat_collapse_into_one_send() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("perm-1", Kind::PermissionNeeded, Some("chat-1"), 10_000));
    dispatcher.enqueue(make_event("perm-2", Kind::PermissionNeeded, Some("chat-1"), 10_000));
    dispatcher.enqueue(make_event("perm-3", Kind::PermissionNeeded, Some("chat-1"), 10_000));
    dispatcher.enqueue(make_event("perm-other", Kind::PermissionNeeded, Some("chat-2"), 10_000));

    assert_eq!(dispatcher.queue_len(), 2);
    assert_eq!(dispatcher.process_due().await, 2);
    let sent = sender.sent();
    assert_eq!(sent.len(), 2);
    let p0: Payload = serde_json::from_slice(&sent[0].payload).unwrap();
    let p1: Payload = serde_json::from_slice(&sent[1].payload).unwrap();
    assert_eq!(p0.event_id, "perm-3");
    assert_eq!(p0.chat_id.as_deref(), Some("chat-1"));
    assert_eq!(p1.event_id, "perm-other");
    assert_eq!(p1.chat_id.as_deref(), Some("chat-2"));
    assert_eq!(dispatcher.stats().collapsed, 2);
}

#[tokio::test]
async fn retry_after_503_schedules_retry_at_exact_plus_7_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let outcome_503 = sender::classify(503, Some("7"));
    assert_eq!(outcome_503, Outcome::RetryAfter(Duration::from_secs(7)));

    let sender = FakeSender::new([Ok(outcome_503), Ok(Outcome::Delivered)]);
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("evt-retry", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), Some(17_000));
    assert_eq!(dispatcher.stats().retried, 1);

    clock.set(16_999);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 1);

    clock.set(17_000);
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(sender.sent().len(), 2);
    assert_eq!(dispatcher.next_wakeup_ms(), None);
    assert_eq!(dispatcher.stats().delivered, 1);
}

#[tokio::test]
async fn exponential_backoff_on_503_without_retry_after() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::new([
        Ok(sender::classify(503, None)),
        Ok(sender::classify(503, None)),
        Ok(Outcome::Delivered),
    ]);
    let clock = FakeClock::new(1_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig {
            initial_backoff_ms: 1_000,
            max_backoff_ms: 60_000,
            ..DispatcherConfig::default()
        },
    );

    dispatcher.enqueue(make_event("evt-exp", Kind::QuestionWaiting, Some("c1"), 1_000));
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), Some(2_000));

    clock.set(2_000);
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), Some(4_000));

    clock.set(4_000);
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), None);
    assert_eq!(dispatcher.stats().delivered, 1);
}

#[tokio::test]
async fn gone_410_deletes_subscription_and_does_not_retry() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/gone", true);

    let sender = FakeSender::new([Ok(sender::classify(410, None))]);
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("evt-gone", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), None);
    assert_eq!(dispatcher.stats().gone_deleted, 1);

    let stored = Stored::load(&auth.storage_dir, auth.host().generation).unwrap();
    assert_eq!(stored.subscriptions.len(), 0);

    clock.advance(60_000);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 1);
}

#[tokio::test]
async fn event_older_than_5_minutes_is_dropped_and_never_retried_past_ttl() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::new([Ok(Outcome::RetryAfter(Duration::from_secs(60)))]);
    let clock = FakeClock::new(1_000 + EVENT_TTL_MS + 1);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    // Older than 5 minutes at enqueue time -> dropped immediately.
    dispatcher.enqueue(make_event("evt-stale", Kind::TurnFinished, Some("c1"), 1_000));
    assert_eq!(dispatcher.queue_len(), 0);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
    assert_eq!(dispatcher.stats().dropped_expired, 1);

    // Retry whose scheduled time exceeds created + 5 minutes -> dropped, not requeued.
    clock.set(1_000 + EVENT_TTL_MS - 30_000);
    dispatcher.enqueue(make_event("evt-near-ttl", Kind::TurnFinished, Some("c1"), 1_000));
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), None);
    assert_eq!(dispatcher.queue_len(), 0);
    assert_eq!(dispatcher.stats().dropped_expired, 2);
}

#[tokio::test]
async fn device_revoked_or_generation_changed_while_queued_produces_zero_sends() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "dev-a", Access::FullControl, Approval::Approved);
    add_device(&auth, "dev-b", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "dev-a", Access::FullControl, "https://8.8.8.8/a", true);
    subscribe_device(&auth, "dev-b", Access::FullControl, "https://8.8.8.8/b", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("evt-rev", Kind::PermissionNeeded, Some("c1"), 10_000));
    assert_eq!(dispatcher.queue_len(), 2);

    // Live re-check before send catches revocation even if queue cancellation didn't run.
    auth.registry.write().revoke(&auth.storage_dir, "dev-a").unwrap();
    // Explicit cancellation purges queued sends for dev-b.
    auth.revoke("dev-b").unwrap();
    dispatcher.cancel_device(&auth.host().id, "dev-b");

    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
    assert_eq!(dispatcher.stats().dropped_revoked, 2);

    // Identity generation bump while queued must also drop the queued send.
    add_device(&auth, "dev-c", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "dev-c", Access::FullControl, "https://8.8.8.8/c", true);
    dispatcher.enqueue(make_event("evt-gen", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.queue_len(), 1);
    auth.registry.write().identity_generation += 1;
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
    assert_eq!(dispatcher.stats().dropped_revoked, 3);
}

#[tokio::test]
async fn pending_and_rejected_devices_produce_zero_sends() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    auth.registry.write().devices[0].approval = Approval::Pending;
    dispatcher.enqueue(make_event("evt-pending", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);

    auth.registry.write().devices[0].approval = Approval::Rejected;
    dispatcher.enqueue(make_event("evt-rejected", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
}

#[tokio::test]
async fn policy_off_suppresses_all_push() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let policy_flag = Arc::new(AtomicU8::new(2)); // 2 = Off, 0 = Unrestricted
    let flag_reader = Arc::clone(&policy_flag);
    let policy_fn: super::dispatcher::PolicyFn = Arc::new(move || match flag_reader.load(Ordering::SeqCst) {
        2 => RemotePolicy::Off,
        1 => RemotePolicy::ViewOnly,
        _ => RemotePolicy::Unrestricted,
    });

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_fn,
        DispatcherConfig::default(),
    );

    // Enqueue while policy is Off -> dropped immediately.
    dispatcher.enqueue(make_event("evt-off-1", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
    assert_eq!(dispatcher.stats().dropped_policy_off, 1);

    // Enqueue while Unrestricted, flip to Off before send -> live re-check drops it.
    policy_flag.store(0, Ordering::SeqCst);
    dispatcher.enqueue(make_event("evt-off-2", Kind::PermissionNeeded, Some("c1"), 10_000));
    assert_eq!(dispatcher.queue_len(), 1);
    policy_flag.store(2, Ordering::SeqCst);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
    assert_eq!(dispatcher.stats().dropped_policy_off, 2);
}

#[tokio::test]
async fn hide_content_payload_sent_equals_literal_json_without_chat_title() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let host_id = auth.host().id.clone();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(Event {
        id: "evt-priv".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Secret /etc/shadow prompt".to_string()),
        kind: Kind::PermissionNeeded,
        created: 10_000,
        excluded_device: None,
        permission: None,
        end: None,
    });
    assert_eq!(dispatcher.process_due().await, 1);
    let sent = sender.sent();
    assert_eq!(
        String::from_utf8(sent[0].payload.clone()).unwrap(),
        format!(
            r#"{{"v":1,"eventId":"evt-priv","hostId":"{host_id}","chatId":"chat-1","kind":"permission-needed","url":"/?chat=chat-1","title":"Troupe","body":"An agent needs you"}}"#
        )
    );
}

/// One phone shows what is said and one hides it.
#[tokio::test]
async fn a_turn_without_words_is_told_by_what_it_made_once_that_is_known() {
    const MIA: &str = "mia-on-a-push";
    let crew = crate::crew::installed_for_test();
    let id = crate::crew::MemberId::parse(MIA).unwrap();
    let mut mia = crate::crew::test_member(MIA);
    mia.name = "Mia".to_string();
    let view = crew.upsert_member(mia, None).unwrap();
    let hire = view.state.member(MIA).unwrap().created_at;
    crew.set_member_chat(&id, hire, Some(MIA)).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    for (phone, hides) in [("shows", false), ("hides", true)] {
        add_device(&auth, phone, Access::FullControl, Approval::Approved);
        let endpoint = format!("https://8.8.8.8/{phone}");
        subscribe_device(&auth, phone, Access::FullControl, &endpoint, hides);
    }
    let (sender, clock) = (FakeSender::delivered(), FakeClock::new(10_000));
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    let said = || {
        let sent = sender.sent().into_iter();
        let mut said: Vec<(String, String)> = sent
            .map(|sent| {
                let payload: Payload = serde_json::from_slice(&sent.payload).unwrap();
                (sent.device_id, payload.body)
            })
            .collect();
        said.sort();
        said
    };

    let looking = crate::crew::made::looks_for_test(&crew, MIA, MIA, "turn-1", "");
    dispatcher.enqueue(make_event("turn-1", Kind::TurnFinished, Some(MIA), 10_000));
    assert_eq!(dispatcher.process_due().await, 0);
    let home = crew.homes().checked_home(&id).unwrap();
    std::fs::write(home.join("invoice-0412.txt"), "Rp 90").unwrap();
    crate::crew::made::answers_for_test(&crew, MIA, MIA, "turn-1", "invoice-0412.txt");
    drop(looking);
    clock.advance(200);
    assert_eq!(dispatcher.process_due().await, 2);
    let expected = [
        ("hides", "Mia made a file."),
        ("shows", "Mia made invoice-0412.txt"),
    ];
    let expected = expected.map(|(phone, body)| (phone.to_string(), body.to_string()));
    assert_eq!(said(), expected);

    // A look that hangs holds nothing up for long.
    let _looking = crate::crew::made::looks_for_test(&crew, MIA, MIA, "turn-2", "");
    dispatcher.enqueue(make_event("turn-2", Kind::TurnFinished, Some(MIA), 10_200));
    clock.advance(1_900);
    assert_eq!(dispatcher.process_due().await, 0);
    clock.advance(100);
    assert_eq!(dispatcher.process_due().await, 2);
    let bodies: Vec<String> = said().into_iter().map(|(_, body)| body).collect();
    // Nobody knows yet that it made nothing.
    assert_eq!(bodies.iter().filter(|body| *body == "Mia is done.").count(), 2);

    // The words are looked up when the push goes.
    let words = "# Done\n\nThe *invoice* is paid.";
    drop(crate::crew::made::looks_for_test(&crew, MIA, MIA, "turn-3", words));
    dispatcher.enqueue(make_event("turn-3", Kind::TurnFinished, Some(MIA), 12_200));
    assert_eq!(dispatcher.process_due().await, 2);
    let bodies: Vec<String> = said().into_iter().map(|(_, body)| body).collect();
    for answer in ["Done: The invoice is paid.", "Mia answered."] {
        assert_eq!(bodies.iter().filter(|body| *body == answer).count(), 1);
    }
}

#[tokio::test]
async fn oversized_visible_payload_stays_within_3072_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", false);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(Event {
        id: "evt-big".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Z".repeat(5_000)),
        kind: Kind::TurnFinished,
        created: 10_000,
        excluded_device: None,
        permission: None,
        end: None,
    });
    assert_eq!(dispatcher.process_due().await, 1);
    let sent = sender.sent();
    assert!(sent[0].payload.len() <= MAX_PAYLOAD_BYTES);
    assert!(super::crypto::encrypt(&sent[0].payload, &sent[0].p256dh, &sent[0].auth).is_ok());
}

#[tokio::test]
async fn queue_full_drops_oldest_and_increments_counter() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig {
            max_queue_len: 2,
            ..DispatcherConfig::default()
        },
    );

    dispatcher.enqueue(make_event("evt-1", Kind::TurnFinished, Some("c1"), 10_000));
    dispatcher.enqueue(make_event("evt-2", Kind::TurnFinished, Some("c2"), 10_000));
    dispatcher.enqueue(make_event("evt-3", Kind::TurnFinished, Some("c3"), 10_000));

    assert_eq!(dispatcher.queue_len(), 2);
    assert_eq!(dispatcher.stats().dropped_full, 1);
    assert_eq!(dispatcher.process_due().await, 2);

    let ids: Vec<String> = sender
        .sent()
        .iter()
        .map(|req| serde_json::from_slice::<Payload>(&req.payload).unwrap().event_id)
        .collect();
    assert_eq!(ids, vec!["evt-2".to_string(), "evt-3".to_string()]);
}

#[tokio::test]
async fn per_device_send_rate_limit_defers_excess_sends() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(1_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig {
            device_rate_limit: 2,
            device_rate_window_ms: 60_000,
            ..DispatcherConfig::default()
        },
    );

    dispatcher.enqueue(make_event("r1", Kind::TurnFinished, Some("c1"), 1_000));
    dispatcher.enqueue(make_event("r2", Kind::TurnFinished, Some("c2"), 1_000));
    dispatcher.enqueue(make_event("r3", Kind::TurnFinished, Some("c3"), 1_000));

    assert_eq!(dispatcher.process_due().await, 2);
    assert_eq!(sender.sent().len(), 2);
    assert_eq!(dispatcher.stats().rate_limited, 1);
    assert_eq!(dispatcher.next_wakeup_ms(), Some(61_000));

    clock.set(60_999);
    assert_eq!(dispatcher.process_due().await, 0);

    clock.set(61_000);
    assert_eq!(dispatcher.process_due().await, 1);
    assert_eq!(sender.sent().len(), 3);
}

#[tokio::test]
async fn no_subscriptions_does_zero_work_and_creates_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Dispatcher::for_state_dir(dir.path().to_path_buf());
    dispatcher.enqueue(make_event("evt-noop", Kind::TurnFinished, Some("c1"), super::events::now()));
    assert_eq!(dispatcher.queue_len(), 0);
    assert!(!dir.path().join("remote").exists());
}

#[tokio::test]
async fn worker_loop_cancels_cleanly_on_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true);

    let sender = FakeSender::new([Ok(Outcome::RetryAfter(Duration::from_secs(30)))]);
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    let cancel = CancellationToken::new();
    let task = tokio::spawn(Arc::clone(&dispatcher).run(cancel.clone()));
    let notified = sender.notify.notified();
    dispatcher.enqueue(make_event("evt-stop", Kind::TurnFinished, Some("c1"), 10_000));
    tokio::time::timeout(Duration::from_secs(2), notified)
        .await
        .expect("initial send observed");

    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("worker stopped promptly on cancellation")
        .expect("worker exited cleanly");
    assert_eq!(sender.sent().len(), 1);
    let debug = format!("{:?}", sender.sent()[0]);
    assert!(debug.contains("[REDACTED]"));
    assert!(!debug.contains("https://8.8.8.8/p"));
}

#[tokio::test]
async fn unsubscribed_while_queued_produces_zero_sends() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    let sub_id = subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/u", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("evt-unsub", Kind::TurnFinished, Some("c1"), 10_000));
    assert_eq!(dispatcher.queue_len(), 1);

    let principal = DevicePrincipal::Device {
        device_id: "phone".to_string(),
        access: Access::FullControl,
        approval: Approval::Approved,
    };
    auth.push.lock().unsubscribe(&auth, &principal, &sub_id).unwrap();

    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
    assert_eq!(dispatcher.stats().dropped_revoked, 1);
}

#[tokio::test]
async fn hide_content_opt_out_while_queued_hides_chat_title_on_send() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/opt", false);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    dispatcher.enqueue(make_event("evt-optout", Kind::PermissionNeeded, Some("c1"), 10_000));
    // Re-subscribe the same canonical endpoint with hideContent: true before send.
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/opt", true);

    assert_eq!(dispatcher.process_due().await, 1);
    let payload: Payload = serde_json::from_slice(&sender.sent()[0].payload).unwrap();
    assert_eq!(payload.title, "Troupe");
    assert_eq!(payload.body, "An agent needs you");
}

#[tokio::test]
async fn cross_host_state_dir_event_is_ignored() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let auth_a = RemoteAuth::shared(dir_a.path().to_path_buf()).unwrap();
    add_device(&auth_a, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth_a, "phone", Access::FullControl, "https://8.8.8.8/a", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth_a,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    let mut foreign = make_event("evt-foreign", Kind::TurnFinished, Some("c1"), 10_000);
    foreign.state_dir = Some(dir_b.path().to_path_buf());
    dispatcher.enqueue(foreign);
    assert_eq!(dispatcher.queue_len(), 0);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(sender.sent().len(), 0);
}

#[tokio::test]
async fn device_sends_map_removes_entries_after_rate_window_passes() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone-a", Access::FullControl, Approval::Approved);
    add_device(&auth, "phone-b", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone-a", Access::FullControl, "https://8.8.8.8/a", true);
    subscribe_device(&auth, "phone-b", Access::FullControl, "https://8.8.8.8/b", true);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(1_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender,
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig {
            device_rate_limit: 5,
            device_rate_window_ms: 60_000,
            ..DispatcherConfig::default()
        },
    );

    dispatcher.enqueue(make_event("e1", Kind::TurnFinished, Some("c1"), 1_000));
    assert_eq!(dispatcher.process_due().await, 2);
    assert_eq!(dispatcher.device_sends_len(), 2);

    // Still inside the rate window -> entries remain tracked.
    clock.set(60_999);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(dispatcher.device_sends_len(), 2);

    // Once the rate window passes, empty deques are removed from device_sends.
    clock.set(61_000);
    assert_eq!(dispatcher.process_due().await, 0);
    assert_eq!(dispatcher.device_sends_len(), 0);
}

#[tokio::test]
async fn queued_jobs_never_carry_oversized_chat_title_and_short_payload_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let host_id = auth.host().id.clone();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", false);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        clock,
        policy_unrestricted(),
        DispatcherConfig::default(),
    );

    // 100 KB title via event conversion -> queued job carries at most 120 chars.
    let mut converted = super::events::agent_event(
        Some("chat-big"),
        crate::acp::events::EVENT_PROMPT_COMPLETE,
        &serde_json::json!({ "stopReason": "end_turn", "turnId": "turn-100kb" }),
        Some("A".repeat(100 * 1024)),
    )
    .expect("converted event");
    converted.created = 10_000;
    dispatcher.enqueue(converted);

    // Direct 100 KB Event enqueue is also bounded before storing in the queue.
    dispatcher.enqueue(Event {
        id: "direct-100kb".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-big-2".to_string()),
        chat_title: Some("B".repeat(100 * 1024)),
        kind: Kind::TurnFinished,
        created: 10_000,
        excluded_device: None,
        permission: None,
        end: None,
    });

    // Short title via event conversion -> payload matches exact expected JSON.
    let mut short = super::events::agent_event(
        Some("chat-9"),
        crate::acp::events::EVENT_PERMISSION_REQUEST,
        &serde_json::json!({ "requestId": "perm-short" }),
        Some("  Fix\nlogin\tbug  ".to_string()),
    )
    .expect("short event");
    short.created = 10_000;
    dispatcher.enqueue(short);

    let queued_titles = dispatcher.queued_chat_titles();
    assert_eq!(queued_titles.len(), 3);
    let expected_a = format!("{}…", "A".repeat(119));
    let expected_b = format!("{}…", "B".repeat(119));
    assert_eq!(queued_titles[0].as_deref(), Some(expected_a.as_str()));
    assert_eq!(queued_titles[1].as_deref(), Some(expected_b.as_str()));
    assert_eq!(queued_titles[2].as_deref(), Some("Fix login bug"));
    for title in queued_titles.iter().flatten() {
        assert!(title.chars().count() <= 120);
    }

    assert_eq!(dispatcher.process_due().await, 3);
    let sent = sender.sent();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        String::from_utf8(sent[2].payload.clone()).unwrap(),
        format!(
            r#"{{"v":1,"eventId":"perm-short","hostId":"{host_id}","chatId":"chat-9","kind":"permission-needed","url":"/?chat=chat-9","title":"Fix login bug","body":"Approval needed"}}"#
        )
    );
}

#[tokio::test]
async fn permission_pushes_carry_per_device_answer_actions_only_when_the_device_may_approve() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "approve-phone", Access::FullControl, Approval::Approved);
    add_device(&auth, "watch-phone", Access::ViewOnly, Approval::Approved);
    add_device(&auth, "off-phone", Access::FullControl, Approval::Approved);
    auth.registry
        .write()
        .set_can_approve(auth.dir(), "off-phone", false)
        .unwrap();
    publish_served_origin(auth.dir(), "https://phone.example");
    subscribe_device(&auth, "approve-phone", Access::FullControl, "https://8.8.8.8/approve", false);
    subscribe_device(&auth, "watch-phone", Access::ViewOnly, "https://8.8.8.8/watch", false);
    subscribe_device(&auth, "off-phone", Access::FullControl, "https://8.8.8.8/off", false);

    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock.clone(),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(Event {
        id: "perm-actions".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Deploy prod".to_string()),
        kind: Kind::PermissionNeeded,
        created: 10_000,
        excluded_device: None,
        end: None,
        permission: Some(PermissionDetails {
            tool_title: Some("Run tests".to_string()),
            is_as_written: true,
            allow_once: Some("allow-1".to_string()),
            reject_once: Some("reject-1".to_string()),
            look_first: None,
        }),
    });

    assert_eq!(dispatcher.process_due().await, 3);
    let sent = sender.sent();
    let by_device = |device_id: &str| {
        let request = sent.iter().find(|request| request.device_id == device_id).unwrap();
        serde_json::from_slice::<serde_json::Value>(&request.payload).unwrap()
    };
    let approving = by_device("approve-phone");
    assert_eq!(approving["body"], "Approval needed: Run tests");
    assert_eq!(approving["actions"][0]["action"], "approve");
    assert_eq!(approving["actions"][1]["action"], "reject");
    let token = approving["answerToken"].as_str().unwrap();
    let claims = auth.push_answers.verify_at(token, 10_001).unwrap();
    assert_eq!(claims.host_id, auth.host().id);
    assert_eq!(claims.request_id, "perm-actions");
    assert_eq!(claims.device_id, "approve-phone");
    assert_eq!(claims.allow_option_id.as_deref(), Some("allow-1"));
    assert_eq!(claims.reject_option_id.as_deref(), Some("reject-1"));

    for device_id in ["watch-phone", "off-phone"] {
        let payload = by_device(device_id);
        assert!(payload.get("actions").is_none(), "{device_id}: {payload}");
        assert!(payload.get("answerToken").is_none(), "{device_id}: {payload}");
    }
}

#[tokio::test]
async fn view_only_policy_sends_the_permission_push_without_answer_actions() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", false);

    let policy_fn: super::dispatcher::PolicyFn = Arc::new(|| RemotePolicy::ViewOnly);
    let sender = FakeSender::delivered();
    let clock = FakeClock::new(10_000);
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        clock,
        policy_fn,
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(Event {
        id: "perm-view-only-policy".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Deploy prod".to_string()),
        kind: Kind::PermissionNeeded,
        created: 10_000,
        excluded_device: None,
        end: None,
        permission: Some(PermissionDetails {
            tool_title: Some("Run tests".to_string()),
            is_as_written: true,
            allow_once: Some("allow-1".to_string()),
            reject_once: Some("reject-1".to_string()),
            look_first: None,
        }),
    });

    assert_eq!(dispatcher.process_due().await, 1);
    let sent = sender.sent();
    let payload: serde_json::Value = serde_json::from_slice(&sent[0].payload).unwrap();
    assert_eq!(payload["body"], "Approval needed: Run tests");
    assert!(payload.get("actions").is_none(), "{payload}");
    assert!(payload.get("answerToken").is_none(), "{payload}");
}

#[tokio::test]
async fn a_subscription_on_an_origin_this_host_does_not_serve_gets_no_answer_actions() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "hosted", Access::FullControl, Approval::Approved);
    subscribe_device(&auth, "hosted", Access::FullControl, "https://8.8.8.8/hosted", false);
    // subscribe_device records https://phone.example, which is not advertised.
    let sender = FakeSender::delivered();
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        FakeClock::new(10_000),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(Event {
        id: "perm-hosted".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Deploy prod".to_string()),
        kind: Kind::PermissionNeeded,
        created: 10_000,
        excluded_device: None,
        end: None,
        permission: Some(PermissionDetails {
            tool_title: Some("Run tests".to_string()),
            is_as_written: true,
            allow_once: Some("allow-1".to_string()),
            reject_once: Some("reject-1".to_string()),
            look_first: None,
        }),
    });
    assert_eq!(dispatcher.process_due().await, 1);
    let payload: serde_json::Value = serde_json::from_slice(&sender.sent()[0].payload).unwrap();
    assert!(payload.get("actions").is_none(), "{payload}");
    assert!(payload.get("answerToken").is_none(), "{payload}");
}

#[tokio::test]
async fn a_host_ticket_push_has_no_answer_actions() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    publish_served_origin(auth.dir(), "https://phone.example");
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/host-ticket", false);
    let sender = FakeSender::delivered();
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        FakeClock::new(10_000),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(Event {
        id: "host:00000000-0000-0000-0000-000000000001".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Browser".to_string()),
        kind: Kind::PermissionNeeded,
        created: 10_000,
        excluded_device: None,
        end: None,
        permission: Some(PermissionDetails {
            tool_title: Some("Open a page".to_string()),
            is_as_written: true,
            allow_once: Some("allow-1".to_string()),
            reject_once: Some("reject-1".to_string()),
            look_first: None,
        }),
    });
    assert_eq!(dispatcher.process_due().await, 1);
    let payload: serde_json::Value = serde_json::from_slice(&sender.sent()[0].payload).unwrap();
    assert_eq!(payload["body"], "Approval needed: Open a page");
    assert!(payload.get("actions").is_none(), "{payload}");
    assert!(payload.get("answerToken").is_none(), "{payload}");
}

#[tokio::test]
async fn hidden_content_offers_reject_without_approve() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    publish_served_origin(auth.dir(), "https://phone.example");
    subscribe_device(&auth, "phone", Access::FullControl, "https://8.8.8.8/hidden", true);
    let sender = FakeSender::delivered();
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        FakeClock::new(10_000),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(Event {
        id: "perm-hidden".to_string(),
        host_id: None,
        state_dir: None,
        chat: Some("chat-1".to_string()),
        chat_title: Some("Deploy prod".to_string()),
        kind: Kind::PermissionNeeded,
        created: 10_000,
        excluded_device: None,
        end: None,
        permission: Some(PermissionDetails {
            tool_title: Some("Run tests".to_string()),
            is_as_written: true,
            allow_once: Some("allow-1".to_string()),
            reject_once: Some("reject-1".to_string()),
            look_first: None,
        }),
    });
    assert_eq!(dispatcher.process_due().await, 1);
    let payload: serde_json::Value = serde_json::from_slice(&sender.sent()[0].payload).unwrap();
    assert_eq!(payload["body"], "An agent needs you");
    assert_eq!(payload["actions"].as_array().unwrap().len(), 1);
    assert_eq!(payload["actions"][0]["action"], "reject");
    let claims = auth
        .push_answers
        .verify_at(payload["answerToken"].as_str().unwrap(), 10_001)
        .unwrap();
    assert_eq!(claims.allow_option_id, None, "a Reject-only token cannot approve");
}

fn host_event(name: &str, payload: serde_json::Value) -> Event {
    let mut event = super::events::agent_event(Some("chat-1"), name, &payload, None).unwrap();
    event.created = 10_000;
    event
}

fn turn(id: &str, stop_reason: &str) -> Event {
    host_event(
        crate::acp::events::EVENT_PROMPT_COMPLETE,
        serde_json::json!({ "turnId": id, "stopReason": stop_reason }),
    )
}

fn sent_event_ids(sender: &FakeSender, device_id: &str) -> Vec<String> {
    sender
        .sent()
        .iter()
        .filter(|request| request.device_id == device_id)
        .map(|request| {
            let payload: serde_json::Value = serde_json::from_slice(&request.payload).unwrap();
            payload["eventId"].as_str().unwrap().to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_device_gets_only_the_kinds_of_push_it_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    for (device, request) in [
        ("every-push", serde_json::json!({})),
        ("failures", serde_json::json!({ "kinds": ["permission-needed", "turn-failed"] })),
        ("newer-phone", serde_json::json!({ "kinds": ["a-later-word", "turn-finished"] })),
        ("devices", serde_json::json!({ "kinds": ["device-paired"] })),
        ("nothing", serde_json::json!({ "kinds": [] })),
    ] {
        add_device(&auth, device, Access::FullControl, Approval::Approved);
        let endpoint = format!("https://8.8.8.8/{device}");
        subscribe_for_kinds(&auth, device, Access::FullControl, &endpoint, true, request);
    }
    let sender = FakeSender::delivered();
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        FakeClock::new(10_000),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(turn("finished", "end_turn"));
    dispatcher.enqueue(turn("error", "error"));
    dispatcher.enqueue(turn("timeout", "timeout"));
    dispatcher.enqueue(turn("crashed", "crashed"));
    dispatcher.enqueue(host_event(
        crate::acp::events::EVENT_PERMISSION_REQUEST,
        serde_json::json!({ "requestId": "permission" }),
    ));
    dispatcher.enqueue(host_event(
        crate::acp::events::EVENT_QUESTION_REQUEST,
        serde_json::json!({ "questionId": "question" }),
    ));
    dispatcher.enqueue(make_event("paired", Kind::DevicePaired, None, 10_000));
    dispatcher.enqueue(make_event("changes", Kind::DeviceChangesRequested, None, 10_000));
    dispatcher.process_due().await;

    assert_eq!(
        sent_event_ids(&sender, "every-push"),
        ["finished", "error", "timeout", "crashed", "permission", "question", "paired", "changes"]
    );
    assert_eq!(sent_event_ids(&sender, "failures"), ["error", "timeout", "crashed", "permission"]);
    assert_eq!(sent_event_ids(&sender, "newer-phone"), ["finished"]);
    assert_eq!(sent_event_ids(&sender, "devices"), ["paired"]);
    assert_eq!(sent_event_ids(&sender, "nothing"), [""; 0]);
}

#[tokio::test]
async fn a_push_file_loads_from_before_the_list_and_from_a_newer_computer() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    for device in ["old", "newer"] {
        add_device(&auth, device, Access::FullControl, Approval::Approved);
    }
    subscribe_device(&auth, "old", Access::FullControl, "https://8.8.8.8/old", true);
    let old = serde_json::json!({
        "id": "sub-old",
        "deviceId": "old",
        "endpoint": "https://8.8.8.8/old",
        "p256dh": "BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU",
        "auth": "AAAAAAAAAAAAAAAAAAAAAA",
        "origin": "https://phone.example",
        "hideContent": true,
        "createdAt": 1
    });
    let mut newer = old.clone();
    newer["id"] = "sub-newer".into();
    newer["deviceId"] = "newer".into();
    newer["endpoint"] = "https://8.8.8.8/newer".into();
    newer["kinds"] = serde_json::json!(["turn-failed", "a-later-word"]);
    newer["aLaterField"] = 1.into();
    let file = serde_json::json!({
        "version": 1,
        "generation": auth.host().generation,
        "subscriptions": [old, newer]
    });
    std::fs::write(dir.path().join("remote/push.json"), file.to_string()).unwrap();
    let sender = FakeSender::delivered();
    let dispatcher = Dispatcher::with_parts(
        auth,
        sender.clone(),
        FakeClock::new(10_000),
        policy_unrestricted(),
        DispatcherConfig::default(),
    );
    dispatcher.enqueue(turn("finished", "end_turn"));
    dispatcher.enqueue(turn("failed", "error"));
    dispatcher.process_due().await;

    assert_eq!(sent_event_ids(&sender, "old"), ["finished", "failed"]);
    assert_eq!(sent_event_ids(&sender, "newer"), ["failed"]);
}

#[tokio::test]
async fn an_unwanted_push_uses_none_of_the_devices_rate_limit() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    add_device(&auth, "phone", Access::FullControl, Approval::Approved);
    let subscribe = |kinds: serde_json::Value| {
        subscribe_for_kinds(&auth, "phone", Access::FullControl, "https://8.8.8.8/p", true, kinds)
    };
    subscribe(serde_json::json!({}));
    let sender = FakeSender::delivered();
    let dispatcher = Dispatcher::with_parts(
        Arc::clone(&auth),
        sender.clone(),
        FakeClock::new(10_000),
        policy_unrestricted(),
        DispatcherConfig { device_rate_limit: 1, ..DispatcherConfig::default() },
    );
    // The phone changes its list while this one waits in the queue.
    dispatcher.enqueue(turn("queued", "end_turn"));
    subscribe(serde_json::json!({ "kinds": ["turn-failed"] }));
    dispatcher.enqueue(turn("finished", "end_turn"));
    dispatcher.enqueue(turn("failed", "error"));
    dispatcher.process_due().await;

    assert_eq!(sent_event_ids(&sender, "phone"), ["failed"]);
}
