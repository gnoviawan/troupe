use serde_json::{Value, json};

use super::*;

fn stored() -> Value {
    json!({
        "kind": "app_items", "server_id": "mail", "tool": "search_mail",
        "arguments": [{"name": "folder", "value": "INBOX"}, {"name": "unread", "value": "true"}],
        "items": "{{result.messages}}", "key": "{{item.id}}", "time": "{{item.received_at}}",
        "every_ms": 600_000, "active_hours": {"from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"},
        "later": {"kept": true},
    })
}

#[test]
fn a_source_written_back_leaves_every_other_field_alone() {
    let mut out = stored();
    let source = AppSource::parse(&out).expect("a source");
    source.write(out.as_object_mut().expect("an object"));
    assert_eq!(out, stored());
    let other = AppSource { tool: "list_drafts".into(), time: None, ..source };
    other.write(out.as_object_mut().expect("an object"));
    assert_eq!(out["tool"], "list_drafts");
    assert!(out.get("time").is_none());
    assert_eq!((&out["every_ms"], &out["later"]), (&json!(600_000), &json!({"kept": true})));
}

#[test]
fn names_of_tools_read_as_words() {
    for (name, words) in [
        ("search_mail", "Search mail"),
        ("list-messages", "List messages"),
        ("listMessages", "List messages"),
        ("GMAIL_SEARCH", "Gmail search"),
        ("getURLList", "Get url list"),
        ("mail.search__all ", "Mail search all"),
        ("top10Items", "Top10 items"),
        ("検索", "検索"),
        ("__", "__"),
    ] {
        assert_eq!(readable(name), words);
    }
}

#[test]
fn paths_read_back_as_the_host_wrote_them() {
    for (root, path, short) in [
        (RESULT, "{{result.messages}}", "messages"),
        (RESULT, "{{result.data.rows}}", "data.rows"),
        (RESULT, "{{result}}", "result"),
        (ITEM, "{{item.id}}", "id"),
        // `item` alone means the whole item, so a field of that name keeps its braces.
        (ITEM, "{{item.item}}", "{{item.item}}"),
        (ITEM, "{{ item.id }}", "{{ item.id }}"),
        (ITEM, "{{item.a}}-{{item.b}}", "{{item.a}}-{{item.b}}"),
        (ITEM, "", ""),
    ] {
        assert_eq!(short_path(root, path), short);
        assert_eq!(full_path(root, short), path);
    }
    assert_eq!(full_path(ITEM, " received_at "), "{{item.received_at}}");
    // Written with its root already.
    assert_eq!(full_path(ITEM, "item.id"), "{{item.id}}");
    assert_eq!(full_path(RESULT, "result.messages"), "{{result.messages}}");
    assert_eq!(short_path(ITEM, "{{item.item.id}}"), "{{item.item.id}}");
}

#[test]
fn an_apps_words_cannot_turn_the_words_around_them() {
    assert_eq!(plain("Paid\u{202E}liam\u{202C}\tnow"), "Paidliam now");
    assert_eq!(plain("طلب 12, café"), "طلب 12, café");
}

fn tool(schema: Value) -> CheckableTool {
    serde_json::from_value(json!({"name": "search", "inputSchema": schema})).expect("a tool")
}

#[test]
fn a_tool_says_what_it_wants_that_it_wants_nothing_or_nothing_at_all() {
    let fields = tool(json!({"type": "object", "properties": {"q": {"type": "string"}}})).details();
    assert!(matches!(fields, Details::Fields(fields) if fields[0].name == "q"));
    assert_eq!(tool(json!({"type": "object", "properties": {}})).details(), Details::Nothing);
    assert_eq!(tool(json!({"type": "object"})).details(), Details::Unknown);
    let bare: CheckableTool = serde_json::from_value(json!({"name": "search"})).expect("a tool");
    assert_eq!(bare.details(), Details::Unknown);
}

#[test]
fn details_are_checked_before_the_app_is_asked() {
    let schema = json!({
        "type": "object",
        "properties": {
            "in_folder": {"type": "string"},
            "limit": {"type": "integer"},
            "ratio": {"type": "number"},
            "status": {"enum": ["open", "closed"]},
            "filter": {"type": "object"},
            "either": {"type": ["string", "array"]},
        },
        "required": ["in_folder", "status"],
    });
    let Details::Fields(fields) = tool(schema).details() else { panic!("fields") };
    let check = |name: &str, value: &str| {
        detail_error(fields.iter().find(|f| f.name == name).expect("a field"), value)
    };
    assert_eq!(check("in_folder", " ").as_deref(), Some("Fill in In folder."));
    assert_eq!(check("in_folder", "INBOX"), None);
    assert_eq!(check("limit", ""), None);
    assert_eq!(check("limit", "2.5").as_deref(), Some("Limit needs a whole number."));
    assert_eq!(check("limit", "{{item.n}}"), None);
    assert_eq!(check("ratio", "2.5"), None);
    assert_eq!(check("ratio", "NaN").as_deref(), Some("Ratio needs a number."));
    assert_eq!(check("status", "gone").as_deref(), Some("Pick one of the choices for Status."));
    assert_eq!(check("status", "open"), None);
    assert_eq!(check("filter", "{\"a\": 1}"), None);
    assert_eq!(check("filter", "a = 1").as_deref(), Some("Filter isn't valid JSON."));
    assert_eq!(check("either", "plain words"), None);
}

#[test]
fn apps_that_cannot_be_read_do_not_hide_the_others() {
    let apps = parse_apps(&json!({"apps": [
        {"serverId": "mail", "name": "Mail", "status": "ready", "tools": [{"name": "search_mail"}], "notCheckable": 4},
        {"name": "no id"},
        {"serverId": "shop", "name": "Shop", "status": "asleep", "tools": [], "notCheckable": 0},
        {"serverId": "docs", "name": "Docs", "status": "sign_in_needed", "tools": [], "notCheckable": 0},
    ]}));
    let seen: Vec<_> = apps.iter().map(|app| (app.name.as_str(), app.status)).collect();
    assert_eq!(
        seen,
        [("Mail", AppStatus::Ready), ("Shop", AppStatus::Unavailable), ("Docs", AppStatus::SignInNeeded)]
    );
}

#[test]
fn the_best_list_is_the_first_whose_items_can_be_told_apart() {
    let lists = parse_lists(&json!({"lists": [
        {"items": "{{result.labels}}", "count": 3, "keys": [], "times": [], "preview": []},
        {"items": "{{result.messages}}", "count": 12, "keys": ["{{item.id}}"], "times": ["{{item.at}}"],
         "preview": [{"title": "Hello", "at": 5}]},
    ]}));
    let list = best(&lists).expect("a list");
    assert_eq!((list.count, list.preview[0].title.as_str()), (12, "Hello"));
    let mut source = AppSource { items: list.items.clone(), key: "{{item.id}}".into(), ..AppSource::default() };
    assert!(list.reads(&source));
    source.time = Some("{{item.due}}".into());
    assert!(!list.reads(&source), "no item has that time");
    assert_eq!(best(&lists[..1]).map(|list| list.count), Some(3));
    assert!(parse_lists(&json!({})).is_empty());
}
