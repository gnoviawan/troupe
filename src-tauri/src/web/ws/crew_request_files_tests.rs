#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A yes to a request with a picture, as a device sends it: it counts for the
//! picture that was shown.
use std::path::PathBuf;

use super::*;
use crate::acp::AgentId;
use crate::crew::requests::ApprovalRequest;
use crate::crew::MemberId;
use crate::web::permissions::{PermissionRendezvous, RespondError};
use crate::web::ws::tests::{test_env, test_outbound};

struct Host {
    id: &'static str,
    store: Arc<CrewStore>,
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    rendezvous: Arc<PermissionRendezvous>,
    picture: PathBuf,
    /// What the agent got, in its order.
    got: Arc<parking_lot::Mutex<Vec<Value>>>,
}

fn bytes(text: &str) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n", text.as_bytes()].concat()
}

/// The member `id` waits to post its picture, and the host has looked at it.
async fn host(id: &'static str) -> Host {
    let store = crate::crew::installed_for_test();
    let member = crate::crew::test_member(id);
    store.upsert_member(member, None).unwrap();
    let home = store.homes().checked_home(&MemberId::parse(id).unwrap());
    let picture = home.unwrap().join("weekend.png");
    std::fs::write(&picture, bytes("first")).unwrap();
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
        "toolCallId": "call", "title": "Post", "toolName": "mcp__facebook__create_post",
        "options": options, "preview": "", "state": "pending",
    }))
    .unwrap();
    store.name_files(&mut request, Some(&json!({"image": "weekend.png"})));
    store.requests.insert(request).unwrap();
    store.look_at_files(id);
    rendezvous.register_event(&json!({
        "requestId": id, "agentId": id, "sessionId": id,
        "toolCall": {"toolCallId": "call"}, "options": options,
    }));
    let host = Host {
        id,
        store,
        acp,
        relay,
        rendezvous,
        picture,
        got,
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        while host.file()["state"] == "reading" {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the host looks at the picture");
    host
}

impl Host {
    fn entry(&self) -> Value {
        let view = self.store.requests.view();
        let mut requests = view["requests"].as_array().unwrap().iter();
        requests
            .find(|r| r["requestId"] == self.id)
            .unwrap()
            .clone()
    }

    fn file(&self) -> Value {
        self.entry()["files"][0].clone()
    }

    fn change(&self, text: &str) {
        std::fs::write(&self.picture, bytes(text)).unwrap();
    }

    /// What the card shows now.
    fn shown(&self) -> Vec<u8> {
        let file = self.file();
        let id = file["id"].as_str().unwrap();
        let copy = self.store.requests.file_of(self.id, id).unwrap();
        std::fs::read(copy.path()).unwrap()
    }

    /// A device that has these files on its card says `option`. "ok", or why it
    /// does not count.
    async fn says(&self, option: &str, seen: Option<&[Value]>) -> String {
        let ids = seen.map(|seen| {
            seen.iter()
                .map(|file| file["id"].clone())
                .collect::<Vec<_>>()
        });
        let payload = json!({"requestId": self.id, "optionId": option, "seenFiles": ids});
        let device = ClientId::new();
        let reply = handle_respond_permission("r".into(), &payload, &self.relay, device).await;
        reply.err.map_or_else(|| "ok".to_string(), |err| err.code)
    }

    fn agent_got(&self) -> Vec<Value> {
        let got = self.got.lock();
        got.iter()
            .map(|got| got["permission"]["optionId"].clone())
            .collect()
    }
}

#[tokio::test]
async fn a_yes_for_the_picture_that_was_shown_counts_at_once() {
    let host = host("shown-same").await;
    let seen = [host.file()];
    assert_eq!(host.says("yes", Some(&seen)).await, "ok");
    assert_eq!(host.agent_got(), ["yes"]);
}

#[tokio::test]
async fn a_yes_after_the_picture_was_changed_shows_the_new_one_instead() {
    let host = host("shown-changed").await;
    let before = host.file();
    host.change("other");
    assert_eq!(host.says("yes", None).await, "CREW_FILE_CHANGED");
    assert!(host.agent_got().is_empty());
    assert!(host.store.requests.pending(host.id).is_ok());
    assert_eq!(host.shown(), bytes("other"));
    let after = host.file();
    assert_ne!(after["id"], before["id"]);
    assert_eq!(after["changed"], true);
    let old = before["id"].as_str().unwrap();
    assert!(host.store.requests.file_of(host.id, old).is_none());

    assert_eq!(host.says("yes", Some(&[after])).await, "ok");
    assert_eq!(host.agent_got(), ["yes"]);
}

/// Another device looked at the first picture, and its yes comes after the new
/// one is shown.
#[tokio::test]
async fn a_yes_for_a_picture_that_is_not_shown_any_more_does_not_count() {
    let host = host("shown-two").await;
    let desk = [host.file()];
    host.change("other");
    let (one, two) = tokio::join!(host.says("yes", Some(&desk)), host.says("yes", Some(&desk)));
    assert_eq!([one, two], ["CREW_FILE_CHANGED", "CREW_FILE_CHANGED"]);
    assert_eq!(host.says("yes", Some(&desk)).await, "CREW_FILE_CHANGED");
    assert!(host.agent_got().is_empty());

    let phone = [host.file()];
    let (one, two) = tokio::join!(
        host.says("yes", Some(&phone)),
        host.says("yes", Some(&phone))
    );
    let counted = [&one, &two].iter().filter(|says| **says == "ok").count();
    assert_eq!(counted, 1, "{one} {two}");
    assert_eq!(host.agent_got(), ["yes"]);
}

#[tokio::test]
async fn a_picture_that_changes_each_time_is_not_shown_a_fourth_time() {
    let host = host("shown-thrice").await;
    for (text, state) in [("a", "ready"), ("b", "ready"), ("c", "unreadable")] {
        host.change(text);
        assert_eq!(host.says("yes", None).await, "CREW_FILE_CHANGED");
        assert_eq!(host.file()["state"], state, "{text}");
    }
    host.change("d");
    assert!(host.agent_got().is_empty());
    assert_eq!(host.says("yes", None).await, "ok");
}

/// The next yes is one for a picture that nobody can see, and the card says so.
#[tokio::test]
async fn a_picture_that_is_gone_takes_a_second_yes() {
    let host = host("shown-gone").await;
    std::fs::remove_file(&host.picture).unwrap();
    assert_eq!(host.says("yes", None).await, "CREW_FILE_UNREADABLE");
    assert_eq!(host.file()["state"], "unreadable");
    assert!(host.agent_got().is_empty());
    assert_eq!(host.says("yes", None).await, "ok");
}

#[tokio::test]
async fn a_no_counts_whatever_became_of_the_picture() {
    let host = host("shown-no").await;
    let seen = [host.file()];
    host.change("other");
    assert_eq!(host.says("no", Some(&seen)).await, "ok");
    assert_eq!(host.agent_got(), ["no"]);
}

/// A notification, the messenger and another program all answer like this.
#[tokio::test]
async fn who_has_no_card_can_only_say_no() {
    let host = host("shown-title").await;
    let by = |option| {
        let name = Some("Phone".to_string());
        let answers = &host.rendezvous;
        answers.try_respond_as(ClientId::new(), host.id, Some(option), name)
    };
    let yes = by("yes").await;
    assert!(matches!(yes, Err(RespondError::Unseen(_))), "{yes:?}");
    assert!(host.agent_got().is_empty());
    assert!(by("no").await.is_ok());
    assert_eq!(host.agent_got(), ["no"]);
}

/// "Always allow" is a yes too, and its rule goes when that does not count.
#[tokio::test]
async fn a_yes_with_a_rule_is_for_the_picture_that_was_shown() {
    let host = host("shown-rule").await;
    let seen = host.file()["id"].clone();
    host.change("other");
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&host.acp, &host.relay, &registry, &tx, &subs);
    let press = |seen: Value| {
        let payload = json!({"requestId": host.id, "label": "Post", "seenFiles": [seen]});
        let env = &env;
        async move {
            handle_crew_approvals("rule".into(), "crew_rule_from_request", &payload, env).await
        }
    };
    let rules = || {
        let rules = host.store.state().rules;
        rules.iter().filter(|r| r.member_id == host.id).count()
    };
    let reply = press(seen).await;
    assert_eq!(reply.err.unwrap().code, "CREW_FILE_CHANGED");
    assert_eq!(rules(), 0);
    assert!(host.agent_got().is_empty());
    let reply = press(host.file()["id"].clone()).await;
    assert!(reply.ok, "{reply:?}");
    assert_eq!((rules(), host.agent_got()), (1, vec![json!("yes")]));
}
