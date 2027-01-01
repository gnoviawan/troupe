use serde_json::json;

use super::fold;
use crate::chat::timeline::{Row, RowKind, rows};
use model::acp::types::{ChatMessage, Object};

fn messages(list: &[(&str, &str)]) -> Vec<ChatMessage> {
    let message = |(n, (id, role)): (usize, &(&str, &str))| {
        let message = json!({"id": id, "role": role, "streaming": false, "timestamp": n + 1, "blocks": [{"type": "text", "text": id}]});
        serde_json::from_value(message).expect("a message")
    };
    list.iter().enumerate().map(message).collect()
}

fn tool(at: f64) -> Object {
    serde_json::from_value(json!({"toolCallId": "t", "title": "Read", "status": "completed", "timestamp": at})).expect("a tool")
}

fn runs(ids: &[&[&str]]) -> Vec<Vec<String>> {
    ids.iter().map(|run| run.iter().map(|id| (*id).to_owned()).collect()).collect()
}

fn keys(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.key.as_str()).collect()
}

#[test]
fn a_run_is_one_row_and_what_is_around_it_stays() {
    let said = messages(&[("u", "user"), ("a", "agent"), ("g1", "user"), ("b", "agent"), ("g2", "user"), ("c", "agent"), ("u2", "user"), ("d", "agent")]);
    // The tool ran in the second turn of the run.
    let all = rows(&said, &[tool(5.5)], &[], false);
    let folded = fold(all.clone(), &said, &runs(&[&["g1", "g2"]]));
    assert_eq!(keys(&folded), ["u", "a", "g1", "u2", "d"]);
    assert_eq!(folded[2].kind, RowKind::Fold { index: 2, active: false });
    assert_eq!(fold(all.clone(), &said, &[]), all, "nothing to fold");
}

#[test]
fn a_run_says_when_the_turn_that_goes_on_is_its_own() {
    let said = messages(&[("g1", "user"), ("a", "agent"), ("g2", "user")]);
    let ids = runs(&[&["g1", "g2"]]);
    let folded = fold(rows(&said, &[], &[], true), &said, &ids);
    assert_eq!(folded.len(), 1);
    assert_eq!(folded[0].kind, RowKind::Fold { index: 0, active: true });

    let said = messages(&[("g1", "user"), ("a", "agent"), ("u", "user")]);
    let folded = fold(rows(&said, &[], &[], true), &said, &runs(&[&["g1"]]));
    assert_eq!(folded[0].kind, RowKind::Fold { index: 0, active: false });
    assert_eq!(keys(&folded), ["g1", "u", "activity:u"], "the person's own turn keeps its work");
}

#[test]
fn two_runs_and_a_switch_of_the_agent_each_have_a_row() {
    let said = messages(&[("g1", "user"), ("a", "agent"), ("h1", "user"), ("b", "agent")]);
    let switch = json!({"id": "switch", "timestamp": 3.5});
    let folded = fold(rows(&said, &[], &[switch], false), &said, &runs(&[&["g1"], &["h1"]]));
    assert_eq!(keys(&folded), ["g1", "h1", "switch"]);
}
