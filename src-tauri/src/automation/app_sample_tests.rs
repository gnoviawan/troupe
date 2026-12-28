//! What a sample finds in an app's answer, and when the app is not asked.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::app_sample::{find_lists, AppSample, SampleRequest};
use super::events::{check_source, read_found, unwrap_text, AppItems, MAX_LISTED, MIN_EVERY_MS};
use super::mcp::test_support::{registry, server, tool, FakeMcp};
use super::mcp::{McpFailure, ToolResponse, ToolSchema};
use super::model::{IssueCode, Template};
use super::service::{AutomationService, ServiceError, ServiceResult};
use super::store::AutomationStore;
use super::test_support::{no_history, test_engine_with_apps, FakeChats};
use crate::crew::model::MemberId;

/// The lists found in `result`. Every key and time suggested is tried the
/// way a routine would use it.
fn lists(result: &Value) -> Value {
    let found = find_lists(result);
    for list in &found {
        for key in &list.keys {
            let times = list.times.iter().cloned().map(Some);
            for time in std::iter::once(None).chain(times) {
                let source = AppItems {
                    server_id: "srv-mail".into(),
                    tool: "search_mail".into(),
                    arguments: Vec::new(),
                    items: list.items.clone(),
                    key: key.clone(),
                    time: time.clone(),
                    every_ms: MIN_EVERY_MS,
                    active_hours: None,
                };
                let mut issues = Vec::new();
                check_source(&source, &mut issues);
                assert_eq!(issues, vec![]);
                let items = read_found(&source, result).unwrap();
                assert_eq!(items.len(), list.count);
                assert!(items.iter().all(|item| item.at.is_some() == time.is_some()));
            }
        }
    }
    serde_json::to_value(found).unwrap()
}

#[test]
fn a_list_at_the_top_is_found_with_its_key_time_and_preview() {
    let found = lists(&json!([
        { "from": "Bo", "id": "m1", "received_at": "2026-12-23T08:00:00Z", "size": 5120,
          "subject": "Refund for order 7" },
        { "from": "Bo", "id": "m2", "received_at": "2026-12-23T09:00:00Z", "size": 880,
          "subject": " " }
    ]));
    assert_eq!(
        found,
        json!([{
            "items": "{{result}}",
            "count": 2,
            "keys": ["{{item.id}}", "{{item.received_at}}", "{{item.size}}", "{{item.subject}}"],
            "times": ["{{item.received_at}}"],
            "preview": [
                { "title": "Refund for order 7", "key": "m1", "at": 1_798_012_800_000_i64 },
                { "title": "m2", "key": "m2", "at": 1_798_016_400_000_i64 }
            ]
        }])
    );
}

#[test]
fn nested_lists_are_ranked_by_how_many_items_have_an_id() {
    let named = |n: usize| -> Vec<Value> { (0..n).map(|i| json!({ "threadId": i })).collect() };
    let deep = json!({ "a": { "b": { "c": { "d": named(9), "e": { "f": named(20) } } } } });
    let found = lists(&json!({
        "data": deep,
        "labels": [{ "color": "red" }, { "color": "blue" }, { "color": "green" }],
        "inbox": { "messages": named(2) },
        "tags": ["a", "b"]
    }));
    let paths: Vec<&str> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|list| list["items"].as_str().unwrap())
        .collect();
    // `data.a.b.c.d` is five fields down.
    assert_eq!(paths, ["{{result.inbox.messages}}", "{{result.labels}}"]);
    let deep = lists(&deep);
    assert_eq!(deep[0]["items"], "{{result.a.b.c.d}}");
    assert_eq!(deep.as_array().unwrap().len(), 1);

    let many: Value = (0..8).map(|n| (format!("l{n}"), json!(named(n)))).collect();
    let found = lists(&many);
    let counts: Vec<&Value> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|list| &list["count"])
        .collect();
    assert_eq!(counts, [7, 6, 5, 4, 3_i64]);
}

#[test]
fn json_inside_text_is_read_and_other_text_has_no_list() {
    let answer = json!({ "text": "{\"messages\":[{\"id\":\"m1\"}]}" });
    let found = lists(&unwrap_text(answer));
    assert_eq!(found[0]["items"], "{{result.messages}}");
    assert_eq!(found[0]["keys"], json!(["{{item.id}}"]));
    for answer in [
        json!({ "text": "You have 3 new messages." }),
        json!({ "count": 3, "names": ["a", "b"] }),
        json!(null),
    ] {
        assert_eq!(lists(&unwrap_text(answer)), json!([]));
    }
}

#[test]
fn an_empty_list_is_found_and_has_no_keys_yet() {
    assert_eq!(
        lists(&json!({ "messages": [] })),
        json!([{ "items": "{{result.messages}}", "count": 0, "keys": [], "times": [], "preview": [] }])
    );
}

#[test]
fn only_a_field_that_tells_every_item_apart_is_a_key() {
    let found = lists(&json!([
        { "id": "same", "url": "https://a.example/1", "order.id": 1, "with space": 1, "n": 1 },
        { "id": "same", "url": "https://a.example/2", "order.id": 2, "with space": 2, "n": "1" }
    ]));
    assert_eq!(found[0]["keys"], json!(["{{item.url}}"]));

    // One item lacks it, one has too long a value, one has neither text nor number.
    for odd in [
        json!({}),
        json!({ "id": "x".repeat(201) }),
        json!({ "id": true }),
    ] {
        let found = lists(&json!([{ "id": 1 }, odd]));
        assert_eq!(found[0]["count"], 2);
        assert_eq!(found[0]["keys"], json!([]));
    }

    let named = |n: i32| json!({ "zeta": n, "link_url": n, "apiKey": n, "ID": n, "messageId": n, "uid": n });
    let found = lists(&json!([named(1), named(2)]));
    let keys = found[0]["keys"].as_array().unwrap();
    assert_eq!(keys[0], "{{item.ID}}");
    assert_eq!(
        keys[3..],
        [
            json!("{{item.apiKey}}"),
            json!("{{item.link_url}}"),
            json!("{{item.zeta}}")
        ]
    );
}

/// One item says nothing about which of its fields stay different.
#[test]
fn only_a_name_of_an_id_is_a_key_of_a_single_item() {
    let found = lists(&json!([{ "status": "open", "title": "A" }]));
    assert_eq!(found[0]["count"], 1);
    assert_eq!(found[0]["keys"], json!([]));
    let found = lists(&json!([{ "id": 7, "status": "open", "title": "A" }]));
    assert_eq!(found[0]["keys"], json!(["{{item.id}}"]));
}

#[test]
fn an_id_is_no_time_and_the_time_of_arrival_comes_first() {
    let times = |item: Value| lists(&json!([item]))[0]["times"].clone();
    let day = "2026-12-23T08:00:00Z";
    assert_eq!(
        times(json!({ "id": 1_534_567_890, "threadId": "1534567890", "created_at": day })),
        json!(["{{item.created_at}}"])
    );
    assert_eq!(times(json!({ "id": 1_534_567_890 })), json!([]));
    assert_eq!(
        times(json!({ "at": day, "due_at": day, "endDate": day, "receivedAt": day })),
        json!([
            "{{item.receivedAt}}",
            "{{item.at}}",
            "{{item.due_at}}",
            "{{item.endDate}}"
        ])
    );
    assert_eq!(
        times(json!({ "due_at": day, "created_at": day })),
        json!(["{{item.created_at}}", "{{item.due_at}}"])
    );
}

#[test]
fn a_list_a_check_would_refuse_as_too_long_has_no_keys() {
    let items: Vec<Value> = (0..201).map(|n| json!({ "id": n })).collect();
    let found = lists(&json!({ "messages": items }));
    assert_eq!(found[0]["count"], 201);
    assert_eq!(found[0]["keys"], json!([]));
    assert_eq!(found[0]["preview"].as_array().unwrap().len(), 5);
}

#[test]
fn a_secret_is_not_shown_and_a_long_title_is_cut() {
    let secret = "ghp_0123456789abcdefghij";
    let found = lists(&json!([
        { "id": secret, "title": format!("Key {secret} leaked") },
        { "id": "2", "name": "word ".repeat(40) }
    ]));
    assert_eq!(
        found[0]["preview"][0],
        json!({ "title": "Key [redacted] leaked" })
    );
    let title = found[0]["preview"][1]["title"].as_str().unwrap();
    assert_eq!(title.chars().count(), 80);
    assert!(title.ends_with('…'));
}

#[test]
fn a_uuid_is_shown_as_the_key_and_in_place_of_a_title() {
    let id = "3f2b8c1e-9d47-4a6b-8e05-7c1d2f9a4b63";
    let found = lists(&json!([{ "id": id }, { "id": "ghp_0123456789abcdefghij" }]));
    assert_eq!(
        found[0]["preview"],
        json!([{ "title": id, "key": id }, { "title": "[redacted]" }])
    );
}

struct Host {
    service: AutomationService,
    app: Arc<FakeMcp>,
}

fn ana() -> MemberId {
    MemberId::parse("ana").unwrap()
}

fn mail_tool(read_only: bool) -> ToolSchema {
    ToolSchema {
        read_only,
        ..tool(
            "search_mail",
            json!({ "type": "object", "properties": { "limit": { "type": "integer" } } }),
            None,
        )
    }
}

fn host() -> Host {
    let app = FakeMcp::new();
    app.lists("Mail", Ok(vec![mail_tool(true)]));
    let te = test_engine_with_apps(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        FakeChats::delivering(),
        registry(vec![server("srv-mail", "Mail")]),
        app.clone(),
    );
    let host = Host {
        service: AutomationService::new(te.engine, no_history()),
        app,
    };
    host.answers(json!({ "messages": [{ "id": "m1", "at": 1_798_012_800 }] }));
    host
}

fn request() -> SampleRequest {
    SampleRequest {
        server_id: "srv-mail".into(),
        tool: "search_mail".into(),
        arguments: serde_json::from_value(json!([{ "name": "limit", "value": "5" }])).unwrap(),
        items: None,
        key: None,
        time: None,
    }
}

fn template(source: &str) -> Option<Template> {
    Some(Template(source.into()))
}

fn issue(answered: ServiceResult<AppSample>) -> (IssueCode, String) {
    match answered {
        Err(ServiceError::HasIssues(issues)) => (issues[0].code, issues[0].message.clone()),
        other => panic!("{other:?}"),
    }
}

impl Host {
    fn answers(&self, structured: Value) {
        self.responds(Some(structured), String::new(), false);
    }

    fn responds(&self, structured: Option<Value>, text: String, is_error: bool) {
        self.app.answers(
            "search_mail",
            ToolResponse::Complete {
                structured,
                text,
                is_error,
            },
        );
    }

    async fn sample(&self, request: SampleRequest) -> ServiceResult<AppSample> {
        self.service.app_sample(&ana(), request).await
    }

    fn calls(&self) -> usize {
        self.app.calls.lock().len()
    }
}

#[tokio::test]
async fn a_sample_calls_the_tool_once_with_its_typed_arguments() {
    let host = host();
    let sampled = host.sample(request()).await.unwrap();
    assert_eq!(sampled.lists[0].items.as_str(), "{{result.messages}}");
    assert_eq!(sampled.lists[0].preview[0].at, Some(1_798_012_800_000));
    let calls = host.app.calls.lock();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments["limit"], json!(5));
}

#[tokio::test]
async fn a_call_that_cannot_be_made_is_refused_before_the_app_is_called() {
    let host = host();
    let mut elsewhere = request();
    elsewhere.server_id = "srv-other".into();
    let mut unknown = request();
    unknown.tool = "read_mail".into();
    let mut untyped = request();
    untyped.arguments[0].value.0 = "many".into();
    let mut secret = request();
    secret.arguments[0].value.0 = "{{secrets.KEY}}".into();
    let mut pathless = request();
    pathless.key = template("{{item.id}}");
    let mut dotted = request();
    dotted.items = template("{{result.my list}}");
    for (request, code) in [
        (elsewhere, IssueCode::UnknownMcpServer),
        (unknown, IssueCode::UnknownMcpTool),
        (untyped, IssueCode::InvalidMcpArguments),
        (secret, IssueCode::InvalidTemplate),
        (pathless, IssueCode::InvalidTemplate),
        (dotted, IssueCode::InvalidTemplate),
    ] {
        assert_eq!(issue(host.sample(request).await).0, code);
    }

    host.app.lists("Mail", Ok(vec![mail_tool(false)]));
    let refused = issue(host.sample(request()).await).0;
    assert_eq!(refused, IssueCode::McpToolNotReadOnly);
    host.app.lists("Mail", Err(McpFailure::AuthRequired));
    let (code, message) = issue(host.sample(request()).await);
    assert_eq!(code, IssueCode::McpServerUnavailable);
    assert!(message.contains("sign-in"), "{message}");
    assert_eq!(host.calls(), 0);
}

#[tokio::test]
async fn an_answer_that_cannot_be_read_is_refused_without_its_words() {
    let host = host();
    let big = "x".repeat(256 * 1024 + 1);
    let cut = format!("[{{\"id\":\"{big}\"}}]");
    for (structured, text, is_error) in [
        (None, "no access to vault 9".to_string(), true),
        (
            Some(json!({ "messages": [{ "id": big }] })),
            String::new(),
            false,
        ),
        (None, cut, false),
    ] {
        host.responds(structured, text, is_error);
        let (code, message) = issue(host.sample(request()).await);
        assert_eq!(code, IssueCode::AppCheckFailed);
        assert!(message.starts_with("Mail gave no answer"), "{message}");
    }

    // An app's own fields of these names do not mean that text was cut.
    host.answers(json!({ "text": [{ "id": "m1" }], "truncated": true }));
    let sampled = host.sample(request()).await.unwrap();
    assert_eq!(sampled.lists[0].items.as_str(), "{{result.text}}");
}

#[tokio::test]
async fn paths_that_are_sent_are_tried_on_the_answer() {
    let host = host();
    host.answers(json!({
        "messages": [{ "at": 1_798_012_800, "id": "m1", "thread": 1 },
                     { "at": "soon", "id": "m2", "thread": 2 }],
        "labels": [{ "id": 1 }, { "id": 2 }, { "id": 3 }]
    }));
    let sent = |items: &str, key: Option<Template>, time: Option<Template>| SampleRequest {
        items: template(items),
        key,
        time,
        ..request()
    };
    let chosen = sent(
        "{{result.messages}}",
        template("{{item.thread}}-{{item.id}}"),
        template("{{item.at}}"),
    );
    let sampled = host.sample(chosen).await.unwrap();
    assert_eq!(
        serde_json::to_value(sampled).unwrap(),
        json!({ "lists": [{
            "items": "{{result.messages}}",
            "count": 2,
            "keys": ["{{item.thread}}-{{item.id}}", "{{item.id}}", "{{item.at}}", "{{item.thread}}"],
            "times": ["{{item.at}}"],
            "preview": [{ "title": "1-m1", "key": "1-m1", "at": 1_798_012_800_000_i64 },
                        { "title": "2-m2", "key": "2-m2" }]
        }] })
    );
    let sampled = host.sample(sent("{{result.messages}}", None, None)).await;
    assert_eq!(sampled.unwrap().lists[0].keys[0].as_str(), "{{item.id}}");

    for wrong in [
        sent("{{result.inbox}}", None, None),
        sent("{{result.messages}}", template("{{item.uid}}"), None),
        sent("{{result.messages}}", None, template("{{item.received}}")),
    ] {
        let refused = issue(host.sample(wrong).await).0;
        assert_eq!(refused, IssueCode::AppItemsInvalid);
    }
}

#[tokio::test]
async fn a_chosen_time_is_tried_on_a_list_without_a_key() {
    let host = host();
    host.answers(json!([{ "received": 1_798_012_800, "status": "open" }]));
    let timed = |time: &str| SampleRequest {
        items: template("{{result}}"),
        time: template(time),
        ..request()
    };
    let sampled = host.sample(timed("{{item.received}}")).await.unwrap();
    assert_eq!(sampled.lists[0].keys, vec![]);
    assert_eq!(sampled.lists[0].preview[0].at, Some(1_798_012_800_000));
    let refused = issue(host.sample(timed("{{item.recieved}}")).await).0;
    assert_eq!(refused, IssueCode::AppItemsInvalid);

    host.answers(json!([]));
    assert!(host.sample(timed("{{item.recieved}}")).await.is_ok());
}

/// The code is the one for paths that do not fit, so the editor tells the two
/// apart by how this message ends.
#[tokio::test]
async fn too_many_items_says_to_ask_for_fewer() {
    let host = host();
    let item = |at: usize| json!({ "id": format!("m{at}") });
    host.answers(json!((0..=MAX_LISTED).map(item).collect::<Vec<_>>()));
    let chosen = SampleRequest {
        items: template("{{result}}"),
        ..request()
    };
    let (code, message) = issue(host.sample(chosen).await);
    assert_eq!(code, IssueCode::AppItemsInvalid);
    assert!(message.ends_with("; ask it for fewer"), "{message}");
}

/// Someone may want one run per thread.
#[tokio::test]
async fn a_chosen_key_may_repeat() {
    let host = host();
    host.answers(json!([{ "id": "m1", "thread": "t1" }, { "id": "m2", "thread": "t1" }]));
    let chosen = SampleRequest {
        items: template("{{result}}"),
        key: template("{{item.thread}}"),
        ..request()
    };
    let sampled = host.sample(chosen).await.unwrap();
    let list = &sampled.lists[0];
    assert_eq!(list.keys[0].as_str(), "{{item.thread}}");
    assert!(list
        .preview
        .iter()
        .all(|item| item.key.as_deref() == Some("t1")));
}

#[tokio::test(start_paused = true)]
async fn a_member_has_one_sample_at_a_time() {
    let host = host();
    *host.app.call_delay.lock() = Some(Duration::from_secs(3));
    let (one, two) = tokio::join!(host.sample(request()), host.sample(request()));
    assert!(one.is_ok() && two.is_ok(), "the second waits for the first");

    *host.app.call_delay.lock() = Some(Duration::from_secs(20));
    let (one, two) = tokio::join!(host.sample(request()), host.sample(request()));
    assert!(one.is_ok());
    assert!(matches!(two, Err(ServiceError::InvalidInput(_))), "{two:?}");
    assert_eq!(host.calls(), 3);

    *host.app.call_delay.lock() = Some(Duration::from_secs(61));
    let refused = issue(host.sample(request()).await).0;
    assert_eq!(refused, IssueCode::McpServerUnavailable);
}
