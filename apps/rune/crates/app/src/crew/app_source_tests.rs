//! Picking what to check, without a host or a routine: what each answer leaves on screen, and
//! what may be used.

use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::*;
use crate::crew::routine_event_scenes::{apps, sample};

fn stored() -> AppSource {
    AppSource {
        server_id: "gmail".into(),
        tool: "search_mail".into(),
        arguments: vec![
            NamedTemplate { name: "unread_only".into(), value: "true".into() },
            NamedTemplate { name: "folder".into(), value: "INBOX".into() },
            NamedTemplate { name: "gone".into(), value: "kept".into() },
        ],
        items: "{{result.messages}}".into(),
        key: "{{item.id}}".into(),
        time: Some("{{item.received_at}}".into()),
    }
}

fn picker() -> Picker {
    let mut picker = Picker::new("mia");
    picker.checks_read(Ok(apps()));
    picker
}

/// A picker on Gmail's search, with what it requires filled in.
fn ready() -> Picker {
    let mut picker = picker();
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.fill("folder", "INBOX");
    picker
}

fn refused(code: &str, message: &str) -> WsError {
    WsError { code: code.into(), message: message.into(), details: None }
}

fn part(picker: &Picker) -> Option<Part> {
    picker.error.as_ref().map(|(part, _)| *part)
}

#[test]
fn a_new_source_needs_an_app_a_tool_its_details_and_a_look_that_found_a_list() {
    let mut picker = picker();
    let needs = |picker: &Picker| picker.source().expect_err("not yet").0;
    assert_eq!(needs(&picker), Part::App);
    picker.pick_app("gmail");
    assert_eq!(needs(&picker), Part::Tool);
    picker.pick_tool("search_mail");
    assert_eq!(picker.source().expect_err("a folder").1, "Fill in Folder.");
    picker.fill("folder", "INBOX");
    assert_eq!(needs(&picker), Part::Look);
    picker.sample_read(Ok(sample()));
    let source = picker.source().expect("a source");
    assert_eq!(source.arguments, [NamedTemplate { name: "folder".into(), value: "INBOX".into() }]);
    assert_eq!((source.items.as_str(), source.key.as_str()), ("{{result.messages}}", "{{item.id}}"));
    assert_eq!(source.time.as_deref(), Some("{{item.received_at}}"));
    assert_eq!(picker.found_words("Mia").as_deref(), Some("12 there now. Only new ones count."));
    picker.fill("folder", "Orders");
    assert_eq!(needs(&picker), Part::Look, "another folder has other items");
}

#[test]
fn a_stored_source_comes_back_the_same_before_and_after_the_app_is_listed() {
    let mut picker = Picker::new("mia");
    picker.load(stored(), Some("Gmail"));
    assert_eq!((picker.source(), picker.differs()), (Ok(stored()), false));
    assert_eq!(picker.app_name(), Some("Gmail"));
    picker.checks_read(Ok(apps()));
    assert_eq!((picker.source(), picker.differs()), (Ok(stored()), false));
    // Its tool is gone, or its member lost the app: still the stored one.
    picker.checks_read(Ok(json!({"apps": []})));
    assert_eq!(picker.source(), Ok(stored()));
}

#[test]
fn going_back_to_the_stored_app_and_tool_brings_the_stored_details_back() {
    let mut picker = Picker::new("mia");
    picker.load(stored(), None);
    picker.checks_read(Ok(apps()));
    picker.pick_tool("list_labels");
    assert!(picker.differs() && picker.source().is_err());
    picker.pick_tool("search_mail");
    assert_eq!(picker.source(), Ok(stored()));
    picker.pick_app("shopee");
    assert!(picker.tool.is_none());
    picker.pick_app("gmail");
    assert_eq!(picker.source(), Ok(stored()));
}

#[test]
fn stored_paths_are_good_for_other_details_of_the_same_tool() {
    let mut picker = Picker::new("mia");
    picker.load(stored(), None);
    picker.checks_read(Ok(apps()));
    picker.fill("folder", "Orders");
    let source = picker.source().expect("the paths are stored");
    assert_eq!(source.arguments[1].value, "Orders");
    assert!(picker.differs());
    picker.fill("limit", "ten");
    assert_eq!(picker.source().expect_err("a number").1, "Limit needs a whole number.");
}

#[test]
fn a_switch_a_tool_requires_is_sent_as_off_and_an_optional_one_only_once_touched() {
    let schema = json!({"type": "object", "required": ["all"], "properties": {
        "all": {"type": "boolean"}, "archived": {"type": "boolean"},
    }});
    let mut picker = Picker::new("mia");
    picker.checks_read(Ok(json!({"apps": [{"serverId": "shop", "name": "Shop", "status": "ready",
        "tools": [{"name": "orders", "inputSchema": schema}]}]})));
    picker.pick_app("shop");
    assert_eq!(picker.tool.as_deref(), Some("orders"), "the only one is picked");
    let sent = |picker: &Picker| -> Vec<(String, String)> {
        picker.arguments().into_iter().map(|a| (a.name, a.value)).collect()
    };
    assert_eq!(sent(&picker), [("all".to_owned(), "false".to_owned())]);
    picker.fill("archived", "true");
    assert_eq!(sent(&picker)[1], ("archived".to_owned(), "true".to_owned()));
}

#[test]
fn what_was_found_is_said_in_words() {
    let list = |count: usize, keys: Value| json!({"lists": [{"items": "{{result.rows}}", "count": count, "keys": keys, "times": [], "preview": []}]});
    for (answer, words, unfolds) in [
        (json!({"lists": []}), "Gmail didn't answer with a list. Pick something else to check.", false),
        (
            list(0, json!([])),
            "Nothing there yet. Ask Mia to set it up in chat, or try again when something is there.",
            false,
        ),
        (
            list(3, json!([])),
            "Troupe can't tell these apart. Say how under More, or pick something else to check.",
            true,
        ),
        (list(450, json!([])), "450 there now, which is more than Troupe can keep track of. Narrow it down.", false),
    ] {
        let mut picker = ready();
        picker.sample_read(Ok(answer));
        assert_eq!(picker.found_words("Mia").as_deref(), Some(words));
        assert_eq!(picker.more, unfolds, "{words}");
        assert!(picker.source().is_err(), "{words}");
    }
}

#[test]
fn a_path_written_by_hand_has_to_be_looked_at() {
    let mut picker = ready();
    picker.sample_read(Ok(sample()));
    picker.pick_path(Place::Key, "{{item.thread_id}}");
    assert_eq!(picker.source().expect("the sample has it").key, "{{item.thread_id}}");
    picker.write_by_hand(Place::Key);
    *picker.slot(Slot::Path(Place::Key)).expect("a field") = TextEdit::new("message_id");
    picker.path_typed();
    assert_eq!(picker.source().expect_err("nobody looked").0, Part::More);
    picker.sample_read(Ok(json!({"lists": [{"items": "{{result.messages}}", "count": 1,
        "keys": ["{{item.message_id}}", "{{item.id}}"], "times": ["{{item.received_at}}"], "preview": []}]})));
    assert_eq!(picker.source().expect("found").key, "{{item.message_id}}");
    picker.drop_paths();
    assert!(picker.path(Place::List).text.is_empty());
}

#[test]
fn every_reason_of_the_host_lands_on_its_part() {
    let issue = |code: &str, message: &str| Issue { code: code.into(), message: message.into() };
    let mut picker = ready();
    for (code, message, at) in [
        ("unknown_mcp_server", "", Part::App),
        ("mcp_server_unavailable", "", Part::App),
        ("unknown_mcp_tool", "", Part::Tool),
        ("mcp_tool_not_read_only", "", Part::Tool),
        ("invalid_mcp_arguments", "tool search_mail requires argument folder", Part::Details),
        ("invalid_mcp_arguments", "argument limit of search_mail must be a number", Part::More),
        ("invalid_template", "items: must be one {{result…}}", Part::More),
        ("invalid_template", "key: unknown root", Part::More),
        ("invalid_template", "time: unknown root", Part::More),
        ("invalid_template", "arguments.folder: unknown root", Part::Details),
        ("app_items_invalid", "Gmail answered more than 200 items; ask it for fewer", Part::Details),
        ("app_check_failed", "", Part::Details),
        ("app_items_invalid", "", Part::Details),
    ] {
        let (part, why) = picker.fault(&issue(code, message)).expect(code);
        assert_eq!(part, at, "{code} {message}");
        assert!(!why.contains("search_mail") && !why.is_empty(), "{why}");
    }
    // A template of whoever uses the source, not of the source.
    assert_eq!(picker.fault(&issue("invalid_template", "message: invalid reference")), None);
    picker.path_typed();
    let place = |picker: &Picker, message: &str| picker.fault(&issue("app_items_invalid", message)).map(|(part, _)| part);
    assert_eq!(place(&picker, "Gmail answered, but not with items that these fields fit"), Some(Part::More));
    assert_eq!(place(&picker, "Gmail answered more than 200 items; ask it for fewer"), Some(Part::Details));
    picker.refuse((Part::More, "why".into()));
    assert!(picker.more, "the part with the error is unfolded");
}

#[test]
fn only_what_an_app_needs_and_names_in_plain_words_is_asked_first() {
    let picker = ready();
    let first: Vec<String> = picker.first_fields().into_iter().map(|field| field.name).collect();
    assert_eq!(first, ["folder"], "the rest can stay as it is");
    assert!(picker.other_details().is_empty());

    // A required one under a name of the app's own waits under More, and unfolds it when it is missing.
    let schema = json!({"type": "object", "required": ["q"], "properties": {"q": {"type": "string"}}});
    let mut picker = Picker::new("mia");
    picker.checks_read(Ok(json!({"apps": [{"serverId": "shop", "name": "Shop", "status": "ready",
        "tools": [{"name": "orders", "inputSchema": schema}]}]})));
    picker.pick_app("shop");
    assert!(picker.first_fields().is_empty());
    let fault = picker.source().expect_err("it is required");
    assert_eq!(fault.0, Part::More);
    picker.refuse(fault);
    assert!(picker.more);
}

#[test]
fn an_app_that_let_the_host_down_is_read_again() {
    let mut picker = ready();
    let away = Issue { code: "mcp_server_unavailable".into(), message: String::new() };
    let listed = |status: &str| {
        let mut all = apps();
        all["apps"][0]["status"] = json!(status);
        all
    };
    for (status, stays) in [("sign_in_needed", false), ("unavailable", false), ("ready", true)] {
        let fault = picker.fault(&away).expect("about the app");
        picker.refuse(fault);
        assert_eq!((part(&picker), &picker.checks), (Some(Part::App), &Checks::Wanted));
        picker.checks_read(Ok(listed(status)));
        assert_eq!(part(&picker).is_some(), stays, "{status}");
        assert_eq!(picker.checks, Checks::Ready, "it is read once for each refusal");
    }
    let fault = picker.fault(&away).expect("about the app");
    picker.refuse(fault);
    picker.checks_read(Ok(json!({"apps": []})));
    assert_eq!((part(&picker), picker.app_name()), (None, Some("Gmail")), "the row says it is gone, by its name");
}

#[test]
fn tools_that_read_the_same_show_their_raw_names() {
    let mut picker = Picker::new("mia");
    let tool = |name: &str| json!({"name": name});
    picker.checks_read(Ok(json!({"apps": [{"serverId": "shop", "name": "Shop", "status": "ready",
        "tools": [tool("search_mail"), tool("searchMail"), tool("orders")]}]})));
    picker.pick_app("shop");
    assert_eq!(picker.label_of("search_mail"), "Search mail (search_mail)");
    assert_eq!(picker.label_of("searchMail"), "Search mail (searchMail)");
    assert_eq!(picker.label_of("orders"), "Orders");
}

#[test]
fn a_stored_value_keeps_its_spaces() {
    let mut picker = Picker::new("mia");
    let mut source = stored();
    source.arguments.push(NamedTemplate { name: "limit".into(), value: " 20 ".into() });
    picker.load(source.clone(), None);
    picker.checks_read(Ok(apps()));
    assert_eq!((picker.differs(), picker.source()), (false, Ok(source)));
}

#[test]
fn reasons_are_read_from_the_details_and_anything_else_is_skipped() {
    let details = json!({"issues": [{"node_id": null, "code": "invalid_template", "message": "key: no"}, {"message": "no code"}]});
    assert_eq!(issues_in(&details), [Issue { code: "invalid_template".into(), message: "key: no".into() }]);
    assert!(issues_in(&Value::Null).is_empty());
    assert!(issues(&refused("VALIDATION_ERROR", "no")).is_empty());
}

#[test]
fn refusals_leave_a_way_on() {
    let mut picker = ready();
    picker.sample_read(Err(refused("VALIDATION_ERROR", "Mia is already looking at an app")));
    assert_eq!(part(&picker), Some(Part::Look));
    assert_eq!(picker.look, Look::Not, "it can be pressed again");
    picker.sample_read(Err(refused(CLOSED, "")));
    assert_eq!(picker.error, Some((Part::Look, DROPPED.to_owned())));
    picker.sample_read(Err(refused("not_implemented", "`crew_app_sample` is not implemented by this server")));
    assert_eq!(picker.checks, Checks::Unsupported);
    picker.checks_read(Err(refused(CLOSED, "")));
    assert_eq!(picker.checks, Checks::Wanted, "the next link asks again");
    picker.checks_read(Err(refused("not_implemented", "`crew_app_checks` is not implemented by this server")));
    assert_eq!(picker.checks, Checks::Unsupported);
    picker.checks_read(Err(refused("internal", "")));
    assert_eq!(picker.checks, Checks::Failed("internal".into()));
}
