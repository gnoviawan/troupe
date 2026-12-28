//! Files of a group's message over `/ws`.

use base64::Engine as _;

use super::*;

const ID: &str = "0b9f3f0a-6a55-4c6a-8a0e-2f6c1f1c9a11";

fn file(group: &str, id: &str) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nrest");
    json!({
        "groupId": group, "fileId": id, "name": "C:\\Users\\me\\photo.png",
        "mimeType": "image/png", "data": data
    })
}

#[tokio::test]
async fn a_picture_is_kept_sent_and_read_again() {
    let host = host("fay");
    let group = "fay-group";
    let kept = ok(&host.env, "crew_group_file", None, file(group, ID)).await;
    let photo = json!({ "id": ID, "name": "photo.png", "mimeType": "image/png", "size": 12 });
    assert_eq!(kept, json!({ "file": photo }));
    // Not on the thread that serves everybody.
    let rooms = crate::crew::rooms::installed().unwrap();
    let used_on = rooms.store().files().used_on.lock().clone();
    assert!(!used_on.is_empty() && !used_on.contains(&std::thread::current().id()));

    let send = json!({ "groupId": group, "text": "", "mentions": [], "files": [ID] });
    let sent = ok(&host.env, "crew_group_send", Some("send-1"), send.clone()).await;
    let message = &sent["entries"][0];
    assert_eq!(message["files"], json!([photo]));
    assert_eq!(message["onlyFiles"], true);
    assert_eq!(message["text"], "1 picture");
    // Sent again after a restart it is still one message.
    let env = without_ledger(&host.env);
    let again = ok(&env, "crew_group_send", Some("send-1"), send).await;
    assert_eq!(again["entries"][0]["id"], message["id"]);

    let page = ok(
        &host.env,
        "crew_group_messages",
        None,
        json!({ "groupId": group }),
    )
    .await;
    assert_eq!(page["entries"][0]["files"], json!([photo]));
}

#[tokio::test]
async fn a_message_without_files_looks_as_it_did() {
    let host = host("gus");
    let send = json!({ "groupId": "gus-group", "text": "Hi", "mentions": [] });
    let sent = ok(&host.env, "crew_group_send", Some("send-1"), send).await;
    let message = sent["entries"][0].as_object().unwrap();
    assert!(!message.contains_key("files") && !message.contains_key("onlyFiles"));
}

#[tokio::test]
async fn a_file_that_is_not_here_is_refused() {
    let host = host("hal");
    let send = json!({ "groupId": "hal-group", "text": "Hi", "mentions": [], "files": [ID] });
    let refused = code(&host.env, "crew_group_send", Some("send-1"), send).await;
    assert_eq!(refused, "CREW_FILE_NOT_FOUND");
    for wrong in [
        file("nowhere", ID),
        file("hal-group", "../../crew.json"),
        json!({ "groupId": "hal-group", "fileId": ID, "name": "a", "mimeType": "", "data": "%" }),
    ] {
        assert_ne!(code(&host.env, "crew_group_file", None, wrong).await, "");
    }
}
