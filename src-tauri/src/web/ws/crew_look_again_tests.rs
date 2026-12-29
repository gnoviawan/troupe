#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Ask Mia to check" as a device sends it.
use super::*;
use crate::acp::AgentId;
use crate::crew::check::one_to_check;
use crate::crew::requests::ApprovalRequest;
use crate::web::auth::principal::DevicePrincipal;
use crate::web::permissions::PermissionRendezvous;
use crate::web::ws::tests::{test_env, test_outbound};

struct Host {
    store: Arc<CrewStore>,
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    rendezvous: Arc<PermissionRendezvous>,
    /// What the agent got, in its order.
    got: Arc<parking_lot::Mutex<Vec<Value>>>,
}

/// A chat `id` of a member `id`, whose request `id` waits. The agent takes an
/// answer and does not tell the ledger, as the real one does.
fn host(id: &str) -> Host {
    let store = crate::crew::installed_for_test();
    store
        .upsert_member(crate::crew::test_member(id), None)
        .unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let got = acp.install_approval_test_agent(AgentId(id.into()), id);
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let options = json!([
        {"optionId": "yes", "kind": "allow_once"},
        {"optionId": "no", "kind": "reject_once"},
    ]);
    let mut request: ApprovalRequest = serde_json::from_value(json!({
        "requestId": id, "agentId": id, "sessionId": id, "memberId": id, "createdAt": 1,
        "toolCallId": "call", "title": "Send email", "options": options, "preview": "",
        "state": "pending",
    }))
    .unwrap();
    request.found = one_to_check();
    store.requests.insert(request).unwrap();
    rendezvous.register_event(&json!({
        "requestId": id, "agentId": id, "sessionId": id,
        "toolCall": {"toolCallId": "call"}, "options": options,
    }));
    Host {
        store,
        acp,
        relay,
        rendezvous,
        got,
    }
}

impl Host {
    async fn press(&self, id: &str, device: &str) -> WsReply {
        let registry = Arc::new(ProjectRegistry::new());
        let (tx, _rx) = test_outbound();
        let subs = Arc::new(Subscriptions::default());
        let env = test_env(&self.acp, &self.relay, &registry, &tx, &subs);
        let device = DevicePrincipal::HostLocal {
            device_id: device.into(),
        };
        env.principal.set(device).unwrap();
        let payload = json!({ "requestId": id });
        handle_crew_approvals("check".into(), "crew_request_check", &payload, &env).await
    }

    fn entry(&self, id: &str) -> Value {
        let view = self.store.requests.view();
        let requests = view["requests"].as_array().unwrap();
        requests
            .iter()
            .find(|r| r["requestId"] == id)
            .unwrap()
            .clone()
    }

    async fn is_asked(&self, id: &str) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while self.entry(id)["answer"]["followUp"] != "delivered" {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the member is asked");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    fn turns(&self) -> usize {
        self.got
            .lock()
            .iter()
            .filter(|got| got.get("prompt").is_some())
            .count()
    }
}

#[tokio::test]
async fn two_devices_at_once_make_one_no_and_one_turn() {
    let id = "look-twice";
    let host = host(id);
    let (phone, desk) = tokio::join!(host.press(id, "phone"), host.press(id, "desk"));
    assert!(phone.ok && desk.ok, "{phone:?} {desk:?}");
    host.is_asked(id).await;
    let late = host.press(id, "phone").await;
    assert!(late.ok, "{late:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let got = host.got.lock().clone();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0]["permission"]["optionId"], "no");
    let text = got[1]["prompt"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("The user has not allowed this yet. Check this first: "));
    let answer = host.entry(id)["answer"].clone();
    assert_eq!(answer["optionId"], "no");
    assert_eq!(answer["edited"], false);
    let device = answer["deviceId"].as_str().unwrap();
    assert!(["phone", "desk"].contains(&device));
}

/// Another device was first by a moment, and the ledger does not have it yet.
#[tokio::test]
async fn a_no_from_elsewhere_in_that_moment_is_the_no_of_the_check_and_a_yes_is_not() {
    for (id, option) in [("look-other-no", "no"), ("look-other-yes", "yes")] {
        let host = host(id);
        let first = host
            .rendezvous
            .try_respond_as(ClientId::new(), id, Some(option), None)
            .await;
        assert!(first.is_ok());
        let noted = async {
            tokio::time::sleep(Duration::from_millis(60)).await;
            host.store.answered(id, Some(option.into())).unwrap();
        };
        let (reply, ()) = tokio::join!(host.press(id, "desk"), noted);
        if option == "no" {
            assert!(reply.ok, "{reply:?}");
            host.is_asked(id).await;
            assert_eq!(host.turns(), 1);
        } else {
            assert_eq!(reply.err.unwrap().code, "already_resolved");
            assert_eq!(host.entry(id)["answer"]["followUp"], Value::Null);
            assert_eq!(host.turns(), 0);
        }
    }
}

#[tokio::test]
async fn nobody_is_asked_who_left_and_no_is_not_given_then() {
    let id = "look-left";
    let host = host(id);
    host.store.let_go(id).unwrap();
    let reply = host.press(id, "desk").await;
    assert_eq!(reply.err.unwrap().code, "VALIDATION_ERROR");
    assert!(host.store.requests.pending(id).is_ok());
    assert!(host.got.lock().is_empty());
}

/// The permission is not there any more, so there is no no to give, and a later
/// answer is only that.
#[tokio::test]
async fn a_no_that_cannot_be_given_leaves_no_wish_behind() {
    let id = "look-stale";
    let host = host(id);
    host.relay
        .set_rendezvous(Arc::new(PermissionRendezvous::new(host.acp.clone())));
    let reply = host.press(id, "desk").await;
    assert_eq!(reply.err.unwrap().code, "stale");
    host.store.answered(id, Some("no".into())).unwrap();
    assert_eq!(host.entry(id)["answer"]["checkAt"], Value::Null);
}
