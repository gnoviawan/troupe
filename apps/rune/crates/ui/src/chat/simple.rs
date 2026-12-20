//! Simple keeps every user and agent message in arrival order, including narration.
use super::timeline::{Row, RowKind};
use model::acp::types::{ChatMessage, Role};

pub(super) fn rows(messages: &[ChatMessage]) -> Vec<Row> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| model::crew::simple_message(&m.role))
        .map(|(index, m)| Row {
            key: m.id.clone(),
            kind: if m.role == Role::User {
                RowKind::User(index)
            } else {
                RowKind::Reply {
                    index,
                    tail: true,
                    turn: vec![index],
                }
            },
        })
        .collect()
}
