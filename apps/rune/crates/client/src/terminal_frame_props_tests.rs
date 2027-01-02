//! The quick way to read a terminal message takes the same ones as the general way, and reads the
//! same in them. If it didn't, output would be lost or shown twice, with one host and not another.

use proptest::prelude::*;
use proptest::sample::{Index, select};
use serde_json::{Value, json};

use super::*;

/// JSON as it is written: a field can come twice, and a value can be one that no `Value` holds.
#[derive(Clone, Debug)]
enum Node {
    Raw(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl From<&Value> for Node {
    fn from(value: &Value) -> Self {
        match value {
            Value::Array(items) => Self::List(items.iter().map(Self::from).collect()),
            Value::Object(fields) => Self::Map(fields.iter().map(|(name, value)| (name.clone(), value.into())).collect()),
            other => Self::Raw(other.to_string()),
        }
    }
}

impl Node {
    fn text(&self) -> String {
        match self {
            Self::Raw(text) => text.clone(),
            Self::List(items) => format!("[{}]", items.iter().map(Self::text).collect::<Vec<_>>().join(",")),
            Self::Map(fields) => {
                let fields: Vec<String> = fields.iter().map(|(name, value)| format!("{}: {}", json!(name), value.text())).collect();
                format!("{{{}}}", fields.join(" ,"))
            }
        }
    }

    fn objects(&self) -> usize {
        match self {
            Self::Raw(_) => 0,
            Self::List(items) => items.iter().map(Self::objects).sum(),
            Self::Map(fields) => 1 + fields.iter().map(|(_, value)| value.objects()).sum::<usize>(),
        }
    }

    /// The object number `n` in it. It comes before those inside it.
    fn object(&mut self, n: &mut usize) -> Option<&mut Self> {
        if matches!(self, Self::Map(_)) {
            if *n == 0 {
                return Some(self);
            }
            *n -= 1;
        }
        match self {
            Self::Raw(_) => None,
            Self::List(items) => items.iter_mut().find_map(|item| item.object(n)),
            Self::Map(fields) => fields.iter_mut().find_map(|(_, value)| value.object(n)),
        }
    }
}

/// One of every kind of message, as the host writes them.
fn messages() -> Vec<Value> {
    let recorded = [
        include_str!("../../../../../crates/troupe-protocol/fixtures/terminal-frame.json"),
        include_str!("../../../../../crates/troupe-protocol/fixtures/terminal-reply.json"),
        include_str!("../../../../../crates/troupe-protocol/fixtures/terminal-control-frame.json"),
    ];
    let mut all: Vec<Value> = Vec::new();
    for file in recorded {
        let file: serde_json::Map<String, Value> = serde_json::from_str(file).expect("JSON");
        all.extend(file.into_iter().map(|(_, message)| message));
    }
    let git = json!({ "modified": 1, "staged": 2, "untracked": 3, "ahead": 4, "behind": 5, "hasChanges": true });
    let snapshot = json!({ "cwd": "/w", "gitBranch": "main", "gitStatus": git, "exitCode": -1, "exited": true });
    all.push(json!({ "type": "replay", "terminalId": "t", "chunks": [{ "seq": 3, "data": [0, 27, 255] }, { "seq": 4, "data": [] }],
        "gap": true, "reset": true, "logEpoch": "e", "latestSeq": 4, "snapshot": snapshot }));
    all.push(json!({ "type": "gap", "terminalId": "t", "lastSeq": 9 }));
    all.push(json!({ "type": "authChallenge", "payload": { "version": 2, "hostId": "h", "publicSpki": "k", "nonce": "n", "expiresAt": 1, "carrier": "terminal" } }));
    all
}

/// Names that mean something in one of the kinds, and one that means nothing in any.
const NAMES: [&str; 14] = ["type", "id", "success", "data", "error", "code", "terminalId", "seq", "lastSeq", "payload", "snapshot", "chunks", "gitStatus", "new"];

/// Values that are right somewhere, and some that JSON readers treat differently.
const VALUES: [&str; 27] = [
    "true", "false", "null", "0", "7", "256", "-1", "-0", "5.0", "1e2", "1e999", "18446744073709551615", "18446744073709551616", "\"data\"",
    "\"d\\u0061ta\"", "\"replay\"", "\"gap\"", "\"event\"", "\"none\"", "\"\\ud800\"", "\"\\n\\u00e9\"", "[]", "[1, 2]", "[256]", "[\"1\"]", "{}", "{\"x\": {}}",
];

#[derive(Clone, Debug)]
enum Change {
    Drop(Index, Index),
    /// Sets a field, or writes it a second time.
    Put(Index, &'static str, String, bool),
    Twice(Index, Index),
    Move(Index, Index, Index),
    /// The values without their names, as serde also reads a struct.
    Unnamed(Index),
    /// The message is a reply as well.
    AlsoReply(bool),
    Cut(Index),
}

fn change() -> impl Strategy<Value = Change> {
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let values: Vec<String> = VALUES.iter().map(ToString::to_string).chain([deep]).collect();
    prop_oneof![
        2 => (any::<Index>(), any::<Index>()).prop_map(|(object, at)| Change::Drop(object, at)),
        6 => (any::<Index>(), select(&NAMES[..]), select(values), any::<bool>()).prop_map(|(object, name, value, twice)| Change::Put(object, name, value, twice)),
        1 => (any::<Index>(), any::<Index>()).prop_map(|(object, at)| Change::Twice(object, at)),
        2 => (any::<Index>(), any::<Index>(), any::<Index>()).prop_map(|(object, from, to)| Change::Move(object, from, to)),
        1 => any::<Index>().prop_map(Change::Unnamed),
        1 => any::<bool>().prop_map(Change::AlsoReply),
        1 => any::<Index>().prop_map(Change::Cut),
    ]
}

/// The object a change is about: half the time the message itself.
fn pick<'a>(message: &'a mut Node, which: &Index) -> Option<&'a mut Node> {
    let objects = message.objects().max(1);
    message.object(&mut which.index(2 * objects).saturating_sub(objects))
}

fn changed(message: &Value, changes: &[Change]) -> String {
    let mut message = Node::from(message);
    let mut keep = None;
    for change in changes {
        match change {
            Change::Cut(at) => keep = Some(at),
            Change::AlsoReply(ok) => {
                if let Node::Map(fields) = &mut message {
                    fields.extend([("id".into(), Node::Raw("\"r\"".into())), ("success".into(), Node::Raw(ok.to_string()))]);
                }
            }
            Change::Drop(object, _) | Change::Put(object, ..) | Change::Twice(object, _) | Change::Move(object, ..) | Change::Unnamed(object) => {
                let Some(node) = pick(&mut message, object) else { continue };
                let Node::Map(fields) = &mut *node else { continue };
                match change {
                    Change::Put(_, name, value, twice) => {
                        let value = Node::Raw(value.clone());
                        match fields.iter_mut().find(|(known, _)| known == name) {
                            Some(field) if !twice => field.1 = value,
                            _ => fields.push(((*name).into(), value)),
                        }
                    }
                    Change::Unnamed(_) => *node = Node::List(std::mem::take(fields).into_iter().map(|(_, value)| value).collect()),
                    _ if fields.is_empty() => {}
                    Change::Drop(_, at) => drop(fields.remove(at.index(fields.len()))),
                    Change::Twice(_, at) => fields.push(fields[at.index(fields.len())].clone()),
                    Change::Move(_, from, to) => {
                        let field = fields.remove(from.index(fields.len()));
                        fields.insert(to.index(fields.len() + 1), field);
                    }
                    Change::Cut(_) | Change::AlsoReply(_) => {}
                }
            }
        }
    }
    let mut text = message.text();
    if let Some(at) = keep {
        text.truncate((0..=text.len()).rev().filter(|at| text.is_char_boundary(*at)).nth(at.index(text.len().min(12))).unwrap_or(0));
    }
    text
}

fn same(text: &str) -> Result<(), TestCaseError> {
    let general = serde_json::from_str::<WebTerminalFrame>(text);
    let quick = read(text);
    prop_assert_eq!(quick.as_ref().ok(), general.as_ref().ok(), "{}", text);
    prop_assert_eq!(quick.err().map(|e| e.to_string()), general.err().map(|e| e.to_string()));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn a_message_is_read_as_the_general_way_reads_it(message in select(messages()), changes in prop::collection::vec(change(), 0..4)) {
        same(&changed(&message, &changes))?;
    }
}

/// The messages where one of the two ways could easily take something else than the other.
#[test]
fn messages_between_two_kinds_are_read_as_before() {
    let replay = |more: &str, chunk: &str, snapshot: &str| {
        format!(r#"{{"type":"replay","terminalId":"t","chunks":[{{"seq":1,"data":[7]{chunk}}}],"gap":false,"reset":false,"logEpoch":"e","latestSeq":1,"snapshot":{{"exited":false{snapshot}}}{more}}}"#)
    };
    let deep = format!(r#","new":{}{}"#, "[".repeat(200), "]".repeat(200));
    let mut texts = vec![
        // Output that says it is an answer is one.
        r#"{"type":"data","terminalId":"t","seq":1,"data":[1],"id":"r","success":true}"#.to_owned(),
        r#"{"type":"data","terminalId":"t","seq":1,"data":[1],"id":"r"}"#.to_owned(),
        r#"{"type":"data","terminalId":"t","seq":1,"data":[1],"data":[2]}"#.to_owned(),
        r#"["data","t",1,[1,2]]"#.to_owned(),
        r#"["r",true,{}]"#.to_owned(),
        r#"["replay","t",[[1,[7]]],true,false,"e",1,["/w",null,null,null,false]]"#.to_owned(),
        replay("", "", ""),
    ];
    for odd in [deep.as_str(), r#","new":1e999"#, r#","new":"\ud800""#, r#","new":1"#] {
        texts.push(format!(r#"{{"type":"data","terminalId":"t","seq":1,"data":[1]{odd}}}"#));
        texts.extend([replay(odd, "", ""), replay("", odd, ""), replay("", "", odd)]);
        texts.push(replay("", "", &format!(r#","gitStatus":{{"modified":1,"staged":0,"untracked":0,"ahead":0,"behind":0,"hasChanges":true{odd}}}"#)));
    }
    for text in texts {
        same(&text).unwrap_or_else(|error| panic!("{text}: {error}"));
    }
}

/// What the host writes today goes the quick way. A field that is added there has to be added here
/// too, or all output is read the slow way again and nobody notices.
#[test]
fn the_hosts_output_is_read_the_quick_way() {
    let mut seen = 0;
    for message in messages() {
        // The client never took this one up.
        assert_eq!(read(&message.to_string()).is_ok(), message["type"] != "routes.changed", "{message}");
        let carries_output = ["data", "replay"].iter().any(|kind| message["type"] == *kind);
        assert_eq!(output(&message.to_string()).is_some(), carries_output, "{message}");
        seen += usize::from(carries_output);
    }
    assert_eq!(seen, 3);
}
