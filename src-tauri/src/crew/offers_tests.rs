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
        ("a message in the arguments", |r| r.sends = true),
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
    ] {
        crew.yeses(tool, 5);
        assert!(crew.offers().is_empty(), "{tool}");
    }
    // A rule for a shell would cover every command.
    for _ in 0..5 {
        let mut command = crew.yes("Bash");
        command.kind = Some("execute".into());
        crew.keep(command);
    }
    assert!(crew.offers().is_empty());
    crew.yeses("Edit", 5);
    assert_eq!(crew.offers()[0].label, "Edit");
}

#[test]
fn an_offer_is_made_once_and_becomes_a_rule_with_a_plain_name() {
    let mut crew = crew();
    crew.yeses(DRAFT, 5);
    let offer = crew.offers().remove(0);
    let rule = crew
        .store
        .accept_offer(&offer, Some("phone".into()))
        .unwrap();
    assert_eq!(
        (rule.label.as_str(), rule.member_id.as_str()),
        ("Create draft", "ana")
    );
    assert_eq!(rule.created_by_device.as_deref(), Some("phone"));
    assert!(rule.enabled && rule.matcher.covers(&crew.yes(DRAFT)));
    assert!(crew.offers().is_empty());

    // One that is off was a choice too.
    crew.store.change_rule(&rule.id, Some(false)).unwrap();
    crew.yeses(DRAFT, 5);
    assert!(crew.offers().is_empty());

    // Once it is gone, the yeses from before it do not bring it back.
    crew.store.change_rule(&rule.id, None).unwrap();
    assert!(crew.offers().is_empty());
    crew.yeses(DRAFT, 5);
    assert_eq!(crew.offers()[0].yeses, 10);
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
    let rule = crew.store.accept_offer(&offer, None).unwrap();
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
    // Hired long ago: a stored member keeps the day it was hired.
    let now = crew.at;
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(crew.dir.path().join("crew.json")).unwrap()).unwrap();
    stored["members"][0]["createdAt"] = json!(now - 30 * DAY);
    std::fs::write(crew.dir.path().join("crew.json"), stored.to_string()).unwrap();
    crew.store = CrewStore::open(crew.dir.path());
    for ago in [8 * DAY, 6 * DAY] {
        crew.at = now - ago;
        let mut entry = crew.yes("Edit");
        (entry.state, entry.answer) = (RequestState::AutoAllowed, None);
        crew.keep(entry);
    }
    let done = crew.store.done_alone(None, 0);
    assert_eq!((done.total, done.groups[0].last_at), (1, crew.at));
}
