//! Taking a message back, as a client asks for it.

use super::*;

#[tokio::test]
async fn a_message_is_taken_back_until_a_teammate_has_it() {
    let (_never, release) = tokio::sync::oneshot::channel();
    let (entered, runs) = tokio::sync::oneshot::channel();
    let host = host_with("rm-back", vec![FakeTurn::Hold { release, entered }]);
    let env = &host.env;
    let group = "rm-back-group";
    let message = |text: &str| json!({ "groupId": group, "text": text, "mentions": [] });
    let first = ok(env, "crew_group_send", Some("back-1"), message("Go")).await;
    runs.await.unwrap();
    let oops = message("Oops");
    let second = ok(env, "crew_group_send", Some("back-2"), oops.clone()).await;
    let ask = |sent: &Value| json!({ "groupId": group, "messageId": sent["entries"][0]["id"] });

    let gone = json!({ "takenBack": true, "readBy": [] });
    let take_back = "crew_message_take_back";
    assert_eq!(ok(env, take_back, Some("back-3"), ask(&second)).await, gone);
    // Another device, and after a restart.
    assert_eq!(ok(env, take_back, Some("back-4"), ask(&second)).await, gone);
    let later = without_ledger(env);
    assert_eq!(ok(&later, take_back, None, ask(&second)).await, gone);

    let read = json!({
        "takenBack": false,
        "readBy": [{ "memberId": "rm-back", "memberName": "Member rm-back" }]
    });
    assert_eq!(ok(env, take_back, None, ask(&first)).await, read);
    assert_eq!(ok(env, take_back, None, ask(&first)).await, read);

    let page = ok(
        env,
        "crew_group_messages",
        None,
        json!({ "groupId": group }),
    )
    .await;
    let ids: Vec<&Value> = page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| &entry["id"])
        .collect();
    assert_eq!(
        ids,
        [&first["entries"][0]["id"], &first["entries"][1]["id"]]
    );

    // The send that comes again after a restart does not bring it back.
    let again = ok(&later, "crew_group_send", Some("back-2"), oops).await;
    assert_eq!(again, json!({ "entries": [] }));
}
