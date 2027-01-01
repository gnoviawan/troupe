#![allow(clippy::unwrap_used)]
use serde_json::{json, Value};

use super::{has_more_than_words, shows_who};

fn map(arguments: &Value) -> &serde_json::Map<String, Value> {
    arguments.as_object().unwrap()
}

#[test]
fn a_name_or_an_address_shows_who_gets_it_and_an_id_does_not() {
    for shows in [
        json!({ "to": "Budi" }),
        json!({ "to": { "name": "Budi", "id": "7" } }),
        json!({ "recipients": ["sari@shop.example"] }),
        json!({ "phone": "+62 812 1111 2222" }),
        json!({ "message": { "to": [{ "email": "sari@shop.example" }] } }),
        json!({ "headers": [{ "name": "To", "value": "sari@shop.example" }] }),
        json!({ "arguments": "{\"to\":\"sari@shop.example\"}" }),
        json!({ "thread_id": "18c2f", "to": "sari@shop.example" }),
    ] {
        assert!(shows_who(map(&shows)), "{shows}");
    }
    for hides in [
        json!({}),
        json!({ "channel_id": "C0123456789", "text": "We are open" }),
        json!({ "channel": "#orders", "text": "We are open" }),
        json!({ "chat_id": 987_654_321, "text": "We are open" }),
        json!({ "thread_id": "18c2f", "body": "Yes" }),
        json!({ "to": "U1234567890", "text": "We are open" }),
        json!({ "to": "", "text": "We are open" }),
        json!({ "channel_id": "C1", "text": "Write to sari@shop.example" }),
        json!({ "from": "sari@shop.example", "text": "Yes" }),
        json!({ "userId": "orders@shop.example", "messageId": "18c2f", "body": { "comment": "Yes" } }),
    ] {
        assert!(!shows_who(map(&hides)), "{hides}");
    }
}

#[test]
fn files_go_along_by_field_by_path_by_id_and_whole() {
    for has in [
        json!({ "document": "orders.pdf" }),
        json!({ "media_url": "https://shop.example/bag.jpg" }),
        json!({ "attachment_ids": ["a1"] }),
        json!({ "mediaIds": [71] }),
        json!({ "upload": { "id": "7" } }),
        json!({ "extra": "/home/dina/orders.pdf" }),
        json!({ "extra": "@/home/dina/orders.pdf" }),
        json!({ "extra": "C:\\orders" }),
        json!({ "extra": "orders/december.pdf" }),
        json!({ "extra": ["file:///home/dina/orders"] }),
        json!({ "html": "<img src=\"data:image/png;base64,AAAA\">" }),
        json!({ "params": "{\"photo\":\"p1\"}" }),
        json!({ "blocks": [{ "type": "image", "image_url": "https://shop.example/a" }] }),
    ] {
        assert!(has_more_than_words(map(&has)), "{has}");
    }
    for words in [
        json!({ "to": "Budi", "body": "We take 20 kg and/or 10 kg.\nThe data: 20, 10" }),
        json!({ "attachments": [], "media": null, "has_files": false, "file": "" }),
        json!({ "content_type": "text/html", "timezone": "Asia/Jakarta" }),
        json!({ "body": "See https://shop.example/menu.pdf" }),
        json!({ "thread_id": "18c2f", "subject": "Order 12/2026" }),
    ] {
        assert!(!has_more_than_words(map(&words)), "{words}");
    }
}
