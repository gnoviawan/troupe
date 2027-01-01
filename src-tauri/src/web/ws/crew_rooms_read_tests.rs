//! Reading a group, as a client says it.

use super::*;

#[tokio::test]
async fn a_group_is_read_with_or_without_a_command_id_and_as_often_as_it_is_sent() {
    let host = host("rm-read");
    let env = &host.env;
    let group = "rm-read-group";
    let rooms = crate::crew::rooms::installed().unwrap();
    let message = json!({ "groupId": group, "text": "Go", "mentions": [] });
    let sent = ok(env, "crew_group_send", Some("read-1"), message).await;
    ended(env, group, &sent["entries"][1]["id"]).await;
    let written = rooms.store().read_mark(group).unwrap().read_rev;
    assert_eq!(json!(written), sent["entries"][0]["rev"], "by who wrote it");

    // The agent failed: there is something to read.
    let member = host.crew.state().member("rm-read").cloned().unwrap();
    let target = Target {
        member_id: member.id,
        name: member.name,
        hire: i64::try_from(member.created_at).unwrap(),
    };
    let turn = NewTurn::on_message(group, "a-message", target);
    let turn = rooms.store().queue(&turn, 1).unwrap();
    let failed = crate::crew::rooms::model::End::Failed("turn_failed");
    let queued = crate::crew::rooms::model::TurnState::Queued;
    let failed = rooms.store().finish(&turn.id, queued, failed, 2).unwrap();
    let said = failed.unwrap().said_rev.unwrap();
    assert!(rooms.store().read_mark(group).unwrap().is_unread());

    let read = |rev: i64| json!({ "groupId": group, "rev": rev });
    let marked = json!({ "groupId": group, "readRev": said });
    let mark = "crew_group_mark_read";
    assert_eq!(ok(env, mark, None, read(said)).await, marked);
    assert_eq!(ok(env, mark, Some("read-2"), read(said)).await, marked);
    assert_eq!(ok(env, mark, Some("read-2"), read(said)).await, marked);
    assert_eq!(ok(env, mark, None, read(1)).await, marked, "a late one");
    assert!(!rooms.store().read_mark(group).unwrap().is_unread());
}

#[tokio::test]
async fn a_talk_with_words_from_the_phone_is_listed_until_somebody_looked() {
    let host = host("rm-unseen");
    let env = &host.env;
    let group = "rm-unseen-group";
    let rooms = crate::crew::rooms::installed().unwrap();
    let via = crate::crew::rooms::model::Via {
        messenger: "telegram",
        written_at: 1,
    };
    let posted = rooms.send_message(crate::crew::rooms::model::Wrote {
        group,
        text: "Go",
        command: Some("unseen-1"),
        via: Some(via),
        ..Default::default()
    });
    let posted = posted.unwrap();
    let turn = json!(posted[1].id());
    ended(env, group, &turn).await;
    let listed = || crate::crew::rooms::watch::groups_value(&host.crew, rooms.store());
    let talk = listed()["unseen"][0].clone();
    assert_eq!(talk["groupId"], group);
    assert_eq!(talk["messages"], json!([posted[0].id()]));

    let rev = talk["rev"].as_i64().unwrap();
    let look = |rev: i64| json!({ "groupId": group, "rev": rev });
    let seen = "crew_talk_seen";
    let answer = |is: bool| json!({ "seen": is });
    assert_eq!(ok(env, seen, None, look(rev - 1)).await, answer(false));
    assert_eq!(listed()["unseen"][0], talk);
    assert_eq!(ok(env, seen, None, look(rev)).await, answer(true));
    assert_eq!(listed()["unseen"], json!([]));
    assert_eq!(ok(env, seen, None, look(rev)).await, answer(false), "again");
}
