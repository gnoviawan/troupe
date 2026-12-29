#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::time::Duration;

use super::*;
use crate::crew::requests::RequestAnswer;
use crate::crew::MemberId;

const DAY: u64 = 24 * 60 * 60 * 1000;
const DRAFT: &str = "mcp__mail__create_draft";

fn registry() -> Vec<McpServerEntry> {
    crate::automation::mcp::parse_registry(&json!({ "_version": 1, "data": [
        { "id": "mail-id", "name": "mail", "command": "mail-mcp" },
    ]}))
}

/// A crew whose member `ana` has the app `mail`.
struct Crew {
    store: CrewStore,
    dir: tempfile::TempDir,
    /// The time of the newest entry.
    at: u64,
}

fn crew() -> Crew {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let mut crew = Crew { store, dir, at: 0 };
    crew.hire("ana");
    crew
}

impl Crew {
    fn hire(&mut self, id: &str) {
        let mut member = crate::crew::test_member(id);
        member.mcp_servers = vec!["mail-id".into()];
        self.store.upsert_member(member, None).unwrap();
        self.at = self.store.state().member(id).unwrap().created_at;
    }

    /// Makes `at` the time `ana` was hired: a stored member keeps it.
    fn hired(&mut self, at: u64) {
        let path = self.dir.path().join("crew.json");
        let stored = std::fs::read(&path).unwrap();
        let mut stored: serde_json::Value = serde_json::from_slice(&stored).unwrap();
        stored["members"][0]["createdAt"] = json!(at);
        std::fs::write(&path, stored.to_string()).unwrap();
        self.store = CrewStore::open(self.dir.path());
    }

    /// A request of `ana` for `tool`, answered with a plain yes.
    fn yes(&mut self, tool: &str) -> ApprovalRequest {
        self.at += 1;
        let request: ApprovalRequest = serde_json::from_value(json!({
            "requestId": format!("{tool}-{}", self.at),
            "agentId": "agent",
            "sessionId": "chat",
            "memberId": "ana",
            "createdAt": self.at,
            "toolCallId": "call",
            "kind": "edit",
            "title": "Draft an answer to Sam",
            "toolName": tool,
            "mcpServer": crate::crew::approvals::mcp_server(tool),
            "options": [
                { "kind": "allow_once", "optionId": "once" },
                { "kind": "allow_always", "optionId": "always" },
                { "kind": "reject_once", "optionId": "no" },
            ],
            "preview": "",
            "state": "answered",
            "resolvedAt": self.at,
        }))
        .unwrap();
        let answer = RequestAnswer {
            option_id: Some("once".into()),
            at: self.at,
            device_id: None,
            device_name: None,
            edited: false,
            check_at: None,
            follow_up: None,
        };
        ApprovalRequest {
            answer: Some(answer),
            ..request
        }
    }

    fn keep(&self, request: ApprovalRequest) {
        self.store.requests.insert(request).unwrap();
    }

    fn yeses(&mut self, tool: &str, count: usize) {
        for _ in 0..count {
            let request = self.yes(tool);
            self.keep(request);
        }
    }

    fn offers(&self) -> Vec<RuleOffer> {
        self.store.rule_offers(None, &registry())
    }
}

/// How one entry differs from a plain yes.
type Change = fn(&mut ApprovalRequest);

#[test]
fn five_plain_yeses_in_a_row_offer_a_rule() {
    let mut crew = crew();
    crew.yeses(DRAFT, 4);
    assert!(crew.offers().is_empty());
    crew.yeses(DRAFT, 1);
    let offers = crew.offers();
    assert_eq!(offers.len(), 1);
    assert_eq!(
        json!(offers[0]),
        json!({
            "id": offers[0].id,
            "memberId": "ana",
            "label": "Create draft",
            "toolName": DRAFT,
            "mcpServer": "mail",
            "yeses": 5,
            "lastAt": crew.at,
        })
    );
    assert_eq!(crew.store.rule_offers(Some("ana"), &registry()), offers);
    assert!(crew.store.rule_offers(Some("ben"), &registry()).is_empty());
    // Another tool counts for itself.
    crew.yeses("mcp__mail__label_mail", 4);
    assert_eq!(crew.offers(), offers);
    // An app the host does not know is no app of the member.
    assert!(crew.store.rule_offers(None, &[]).is_empty());
}

#[test]
fn anything_but_a_plain_yes_ends_the_row() {
    let changes: [(&str, Change); 7] = [
        ("an edit", |r| {
            let answer = r.answer.as_mut().unwrap();
            (answer.edited, answer.option_id) = (true, Some("no".into()));
        }),
        ("a refusal", |r| {
            r.answer.as_mut().unwrap().option_id = Some("no".into());
        }),
        ("an answer without a choice", |r| {
            r.answer.as_mut().unwrap().option_id = None;
        }),
        ("always, which the agent keeps", |r| {
            r.answer.as_mut().unwrap().option_id = Some("always".into());
        }),
        ("one that ran out", |r| {
            (r.state, r.answer) = (RequestState::Expired, None);
        }),
        ("a guard", |r| r.always_asks = Some("payments".into())),
        ("a file outside the folder", |r| r.beyond_offer = true),
    ];
    for (name, change) in changes {
        let mut crew = crew();
        crew.yeses(DRAFT, 4);
        let mut between = crew.yes(DRAFT);
        change(&mut between);
        crew.keep(between);
        crew.yeses(DRAFT, 4);
        assert!(crew.offers().is_empty(), "{name}");
        crew.yeses(DRAFT, 1);
        assert_eq!(crew.offers()[0].yeses, 5, "{name}");
    }

    // Nobody was asked, so these say nothing.
    let mut crew = crew();
    crew.yeses(DRAFT, 4);
    for state in [RequestState::AutoAllowed, RequestState::Pending] {
        let mut entry = crew.yes(DRAFT);
        (entry.state, entry.answer) = (state, None);
        crew.keep(entry);
    }
    crew.yeses(DRAFT, 1);
    assert_eq!(crew.offers()[0].yeses, 5);
}

#[test]
fn what_no_rule_should_cover_is_not_offered() {
    let mut crew = crew();
    for tool in [
        "mcp__mail__send_mail",
        "mcp__mail__reply",
        "mcp__mail__forward_mail",
        "mcp__mail__delete_draft",
        "mcp__mail__create_invoice",
        "mcp__other__create_draft",
        // Their arguments say what they do, or they run commands. Entries of
        // older hosts have only the name to tell.
        "mcp__mail__run_tool",
        "mcp__mail__MULTI_EXECUTE_TOOL",
        "mcp__mail__manage_messages",
        "mcp__mail__run_command",
        "mcp__mail__start_process",
        "mcp__mail__browser_click",
        "mcp__mail__query",
        // The host does not know these.
        "mcp__mail__deploy",
        "mcp__mail__kirim_pesan",
        "mcp__mail__write_file",
        "NotebookEdit",
    ] {
        crew.yeses(tool, 5);
        assert!(crew.offers().is_empty(), "{tool}");
    }
    // A rule for these would cover every command and every address.
    for (tool, kind) in [("Bash", "execute"), ("WebFetch", "fetch")] {
        for _ in 0..5 {
            let mut request = crew.yes(tool);
            request.kind = Some(kind.into());
            crew.keep(request);
        }
        assert!(crew.offers().is_empty(), "{tool}");
    }
}

#[test]
fn an_offer_for_files_says_that_it_covers_all_in_the_folder() {
    let mut crew = crew();
    for (tool, in_folder) in [
        ("Edit", true),
        ("Write", true),
        // Its documents are in no folder of the chat.
        ("mcp__mail__create_document", false),
        ("mcp__mail__label_mail", false),
    ] {
        crew.yeses(tool, 5);
        let offers = crew.offers();
        let offer = offers.iter().find(|o| o.tool_name.as_deref() == Some(tool));
        let shown = json!(offer.unwrap());
        assert_eq!(shown["allFilesInFolder"] == true, in_folder, "{tool}");
        assert_eq!(shown.get("allFilesInFolder").is_some(), in_folder, "{tool}");
    }
}

#[test]
fn yeses_older_than_seven_days_count_for_nothing() {
    let mut crew = crew();
    let now = crew.at;
    crew.hired(now - 30 * DAY);
    crew.at = now - 8 * DAY;
    crew.yeses(DRAFT, 4);
    crew.at = now - 6 * DAY;
    crew.yeses(DRAFT, 4);
    assert!(crew.offers().is_empty());
    crew.yeses(DRAFT, 1);
    assert_eq!(crew.offers()[0].yeses, 5);
}

#[test]
fn an_offer_is_made_once_and_becomes_a_rule_with_a_plain_name() {
    let mut crew = crew();
    crew.yeses(DRAFT, 5);
    let offer = crew.offers().remove(0);
    let rule = crew
        .store
        .accept_offer(&offer.id, &registry(), Some("phone".into()))
        .unwrap()
        .unwrap();
    assert_eq!(
        (rule.label.as_str(), rule.member_id.as_str()),
        ("Create draft", "ana")
    );
    assert_eq!(rule.created_by_device.as_deref(), Some("phone"));
    assert!(rule.enabled && rule.offered && rule.matcher.covers(&crew.yes(DRAFT)));
    assert!(crew.offers().is_empty());

    // One that is off was a choice too.
    crew.store.change_rule(&rule.id, Some(false)).unwrap();
    crew.yeses(DRAFT, 5);
    assert!(crew.offers().is_empty());
    // A late accept from another device does not turn it on again.
    let late = crew.store.accept_offer(&offer.id, &registry(), None);
    assert_eq!(late.unwrap(), None);
    let stored = CrewStore::open(crew.dir.path()).state().rules[0].clone();
    assert!(!stored.enabled && stored.offered);

    // Once it is gone, the yeses from before that do not bring it back.
    crew.store.change_rule(&rule.id, None).unwrap();
    crew.yeses(DRAFT, 9);
    assert!(crew.offers().is_empty());
    crew.yeses(DRAFT, 1);
    assert_eq!(crew.offers()[0].yeses, 10);
}

#[test]
fn deleting_a_rule_made_by_hand_holds_its_offer_back_too() {
    let mut crew = crew();
    crew.yeses(DRAFT, 5);
    crew.yeses("mcp__mail__label_mail", 5);
    let offer = |crew: &Crew, tool: &str| {
        let offers = crew.offers();
        offers
            .into_iter()
            .find(|o| o.tool_name.as_deref() == Some(tool))
    };
    let request = crew.yes(DRAFT);
    let rule = crew.store.rule_from_request(&request, None, None).unwrap();
    assert!(!rule.offered);
    assert_eq!(offer(&crew, DRAFT), None);
    crew.store.change_rule(&rule.id, None).unwrap();
    crew.yeses(DRAFT, 9);
    assert_eq!(offer(&crew, DRAFT), None);
    assert_eq!(offer(&crew, "mcp__mail__label_mail").unwrap().yeses, 5);
    crew.yeses(DRAFT, 1);
    assert_eq!(offer(&crew, DRAFT).unwrap().yeses, 10);
}

#[test]
fn keep_asking_holds_the_offer_back_for_ten_more_yeses() {
    let mut crew = crew();
    crew.yeses(DRAFT, 6);
    let offer = crew.offers().remove(0);
    crew.store.keep_asking(&offer).unwrap();
    assert!(crew.store.state().rules.is_empty());
    crew.yeses(DRAFT, 9);
    assert!(crew.offers().is_empty());
    // The answer outlives a restart.
    crew.store = CrewStore::open(crew.dir.path());
    assert!(crew.offers().is_empty());
    crew.yeses(DRAFT, 1);
    let again = crew.offers().remove(0);
    assert_eq!((&again.id, again.yeses), (&offer.id, 10));
}

#[test]
fn a_member_hired_again_starts_over() {
    let mut crew = crew();
    crew.yeses(DRAFT, 5);
    let before = crew.offers().remove(0);
    // A parked folder would keep the id from being hired again.
    let home = crew
        .store
        .homes()
        .home_dir(&MemberId::parse("ana").unwrap());
    std::fs::remove_dir_all(home).unwrap();
    crew.store.let_go("ana").unwrap();
    assert!(crew.offers().is_empty());
    // Later than every entry of the first time.
    std::thread::sleep(Duration::from_millis(20));
    crew.hire("ana");
    assert!(crew.offers().is_empty());
    crew.yeses(DRAFT, 5);
    assert_ne!(crew.offers()[0].id, before.id);
}

#[test]
fn what_was_done_alone_is_counted_by_rule_and_else_by_tool() {
    let mut crew = crew();
    crew.yeses(DRAFT, 5);
    let offer = crew.offers().remove(0);
    let made = crew.store.accept_offer(&offer.id, &registry(), None);
    let rule = made.unwrap().unwrap();
    let start = crew.at;
    let mut alone = |tool: &str, rule: Option<&str>| {
        let mut entry = crew.yes(tool);
        (entry.state, entry.answer) = (RequestState::AutoAllowed, None);
        entry.rule_id = rule.map(str::to_string);
        crew.keep(entry);
    };
    alone(DRAFT, Some(&rule.id));
    alone("Edit", None);
    alone(DRAFT, Some(&rule.id));
    alone("mcp__mail__label_mail", Some("deleted-rule"));
    alone("Edit", None);

    let done = crew.store.done_alone(None, 0);
    assert_eq!(
        json!(done),
        json!({ "total": 5, "groups": [
            { "memberId": "ana", "label": "Edit", "count": 2, "lastAt": start + 5 },
            { "memberId": "ana", "ruleId": "deleted-rule", "label": "Label mail", "count": 1,
              "lastAt": start + 4 },
            { "memberId": "ana", "ruleId": rule.id, "label": "Create draft", "count": 2,
              "lastAt": start + 3 },
        ]})
    );
    assert_eq!(crew.store.done_alone(Some("ana"), 0), done);
    assert_eq!(crew.store.done_alone(Some("ben"), 0).total, 0);
    assert_eq!(crew.store.done_alone(None, start + 4).total, 2);
}

#[test]
fn done_alone_looks_back_seven_days_at_most() {
    let mut crew = crew();
    let now = crew.at;
    crew.hired(now - 30 * DAY);
    for ago in [8 * DAY, 6 * DAY] {
        crew.at = now - ago;
        let mut entry = crew.yes("Edit");
        (entry.state, entry.answer) = (RequestState::AutoAllowed, None);
        crew.keep(entry);
    }
    let done = crew.store.done_alone(None, 0);
    assert_eq!((done.total, done.groups[0].last_at), (1, crew.at));
}
