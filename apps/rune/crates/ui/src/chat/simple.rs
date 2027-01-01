//! Simple keeps substantive user and agent messages, including narration.
use super::timeline::{self, Row, RowKind};
use model::acp::types::{ChatMessage, Role};

pub(super) fn rows(messages: &[ChatMessage]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut replies = Vec::new();
    for (index, m) in messages.iter().enumerate() {
        if !model::crew::simple_message(&m.role) {
            continue;
        }
        if model::acp::queries::opens_turn(m) {
            finish_turn(&mut rows, &mut replies);
        }
        if m.role == Role::User {
            rows.push(Row {
                key: m.id.clone(),
                kind: RowKind::User(index),
            });
        } else if timeline::has_visible_message(std::slice::from_ref(m))
            || (m.streaming && index + 1 == messages.len())
        {
            replies.push((rows.len(), index));
            rows.push(Row {
                key: m.id.clone(),
                kind: RowKind::Reply {
                    index,
                    tail: false,
                    turn: vec![index],
                },
            });
        }
    }
    finish_turn(&mut rows, &mut replies);
    rows
}

fn finish_turn(rows: &mut [Row], replies: &mut Vec<(usize, usize)>) {
    if let Some(&(row, _)) = replies.last() {
        if let RowKind::Reply { tail, turn, .. } = &mut rows[row].kind {
            *tail = true;
            *turn = replies.iter().map(|(_, index)| *index).collect();
        }
    }
    replies.clear();
}
