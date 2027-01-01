//! Every device hears how far a group was read.

use super::*;
use crate::web::ws::OutboundReceiver;

/// One device that shows the list of groups.
struct Device(OutboundReceiver);

impl Device {
    /// The row of the group once it is as `wanted` says.
    async fn sees(&mut self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let frame = tokio::time::timeout(ROUND, self.0.recv()).await;
            let frame = frame.unwrap_or_else(|_| panic!("never came: {what}"));
            let Some(Outbound::Watch(frame)) = frame else {
                continue;
            };
            let row = frame.delta_value().map(|delta| delta["groups"][0].clone());
            if let Some(row) = row.filter(&wanted) {
                return row;
            }
        }
    }

    async fn is_unread(&mut self, unread: bool) -> Value {
        let what = format!("unread {unread}");
        self.sees(&what, |row| {
            row["unread"] == json!(unread) && row["running"] == json!(0)
        })
        .await
    }
}

impl Host {
    fn device(&self) -> Device {
        let (out, frames) = outbound_channel(64, 15);
        self.relay
            .watches()
            .subscribe(WatchKind::Crew, watch::GROUPS_SCOPE, &out, || {
                watch::groups_value(&self.crew, &self.engine.store)
            })
            .unwrap();
        Device(frames)
    }

    fn row(&self) -> Value {
        watch::groups_value(&self.crew, &self.engine.store)["groups"][0].clone()
    }
}

/// Ana, who answered a message and holds `more` turns after it, and up to where
/// that answer is.
async fn with_an_answer(more: usize) -> (Host, VecDeque<oneshot::Sender<()>>, i64) {
    let host = host_with_history(&["ana"], "ana").await;
    let (turns, mut ends) = holds(1 + more);
    host.agent("ana", turns);
    let turn = host.send("Check the orders", &[]).remove(0);
    host.runs(&turn).await;
    host.say("ana", "My helper looks");
    release(&mut ends);
    let turn = host.ended(&turn.id).await;
    assert_eq!(turn.text.as_deref(), Some("My helper looks"));
    let said = turn.said_rev.unwrap();
    (host, ends, said)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_read_on_one_device_is_read_on_the_other() {
    let (host, _, said) = with_an_answer(0).await;
    let (mut desk, mut phone) = (host.device(), host.device());
    let row = host.row();
    assert_eq!(
        (&row["unread"], &row["saidRev"]),
        (&json!(true), &json!(said))
    );

    assert_eq!(host.engine.mark_read(GROUP, said).unwrap(), said);
    for device in [&mut desk, &mut phone] {
        assert_eq!(device.is_unread(false).await["readRev"], json!(said));
    }
    // The other device had it open too and says so a moment later.
    assert_eq!(host.engine.mark_read(GROUP, said).unwrap(), said);
    assert_eq!(host.engine.mark_read(GROUP, 1).unwrap(), said);
    assert_eq!(host.row()["unread"], json!(false));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_own_message_from_another_device_reads_the_group() {
    let (host, _, said) = with_an_answer(0).await;
    let mut phone = host.device();
    assert_eq!(host.row()["unread"], json!(true));
    let turn = host.send("Thanks", &[]).remove(0);
    host.ended(&turn.id).await;
    let row = phone.is_unread(false).await;
    assert!(row["readRev"].as_i64().unwrap() > said, "{row}");
    assert_eq!(row["saidRev"], json!(said), "Ana had nothing to say");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_member_brings_later_makes_the_group_unread_again() {
    let (host, mut ends, said) = with_an_answer(1).await;
    host.engine.mark_read(GROUP, said).unwrap();
    let mut desk = host.device();
    host.goes_on("ana", "subagent-wake-1").await;
    host.say("ana", "All orders are fine");
    let row = desk
        .sees("the late work", |row| row["running"] == json!(1))
        .await;
    assert_eq!(row["unread"], json!(false), "she still works on it");
    release(&mut ends);
    let row = desk.is_unread(true).await;
    assert!(row["saidRev"].as_i64().unwrap() > said, "{row}");
    assert_eq!(row["last"]["line"], json!("All orders are fine"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restart_does_not_make_a_group_unread_again() {
    let (host, _, said) = with_an_answer(0).await;
    host.engine.mark_read(GROUP, said).unwrap();
    let again = RoomStore::open(&host.dir.path().join(DB_FILE_NAME)).unwrap();
    let mark = again.read_mark(GROUP).unwrap();
    assert_eq!((mark.read_rev, mark.is_unread()), (said, false));
}

#[tokio::test]
async fn a_group_nobody_knows_cannot_be_read() {
    let host = host(&["ana"], Some("ana"));
    let refused = host.engine.mark_read("nowhere", 1).unwrap_err();
    assert_eq!(refused.code(), "not_found");
    let row = host.row();
    assert_eq!(row["unread"], json!(false));
    assert_eq!((&row["readRev"], &row["saidRev"]), (&json!(0), &json!(0)));
}
