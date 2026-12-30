//! Property test for reading the host's chat list, from 139eb3ec7 (#2185) and ff10afd85
//! (#2208) (#3012, P1.2d).

use proptest::prelude::*;
use serde_json::{Value, json};

use super::Chat;

/// A chat row's title: a string, `null` (nobody prompted the chat yet) or absent.
#[derive(Clone, Debug)]
enum Title {
    Named(String),
    Null,
    Missing,
}

fn row() -> impl Strategy<Value = (Value, Title)> {
    (
        "[a-z0-9-]{1,12}",
        prop_oneof![
            "[A-Za-z ]{1,16}".prop_map(Title::Named),
            Just(Title::Null),
            Just(Title::Missing),
        ],
    )
        .prop_map(|(id, title)| {
            let mut row = json!({ "sessionId": id, "lastActivityAt": 1.0 });
            match &title {
                Title::Named(name) => row["title"] = json!(name),
                Title::Null => row["title"] = Value::Null,
                Title::Missing => {}
            }
            (row, title)
        })
}

proptest! {
    /// From 139eb3ec7 (#2185) and ff10afd85 (#2208): one chat with a `null` or missing title
    /// used to fail the whole reply, so the rail listed no chats at all. Every row reads, and
    /// such a title reads as "Untitled Chat".
    #[test]
    fn every_chat_in_the_list_reads_whatever_its_title(rows in proptest::collection::vec(row(), 1..8)) {
        let (values, titles): (Vec<Value>, Vec<Title>) = rows.into_iter().unzip();
        let chats: Vec<Chat> = serde_json::from_value(Value::Array(values.clone()))
            .map_err(|e| TestCaseError::fail(format!("{e}: {values:?}")))?;
        prop_assert_eq!(chats.len(), titles.len());
        for (chat, title) in chats.iter().zip(&titles) {
            let want = match title {
                Title::Named(name) => name.as_str(),
                Title::Null | Title::Missing => "Untitled Chat",
            };
            prop_assert_eq!(chat.title.as_str(), want);
        }
    }
}
