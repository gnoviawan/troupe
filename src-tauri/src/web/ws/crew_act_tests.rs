//! Ideas a member starts by itself, from its rules to its chat for them.

use super::*;
use crate::automation::initiative::KeptIdea;
use crate::crew::place::Place;
use crate::crew::requests::ApprovalRequest;
use crate::crew::routine_chat::HostMemberChats;

/// A request of `member` for `tool`, in the turn `turn`.
fn asked(member: &str, tool: &str, turn: Option<&str>) -> ApprovalRequest {
    let created_at = crate::crew::installed_for_test()
        .state()
        .member(member)
        .unwrap()
        .created_at;
    serde_json::from_value(json!({
        "requestId": format!("{member}-{tool}-{}", turn.unwrap_or_default()),
        "agentId": format!("{member}-agent"),
        "sessionId": format!("{member}-chat"),
        "turnId": turn,
        "memberId": member,
        "createdAt": created_at,
        "toolCallId": "call",
        "kind": "edit",
        "title": "Edit notes",
        "toolName": tool,
        "options": [
            { "kind": "allow_once", "optionId": "yes" },
            { "kind": "reject_once", "optionId": "no" },
        ],
        "preview": "",
        "state": "pending",
    }))
    .unwrap()
}

fn kept(id: &str, rules: &[&str]) -> KeptIdea {
    KeptIdea {
        id: id.to_string(),
        rules: rules.iter().map(|rule| (*rule).to_string()).collect(),
    }
}

impl Host {
    /// The id of a new rule that lets `member` use `tool`.
    pub(in super::super) fn rule(&self, member: &str, tool: &str) -> String {
        let request = asked(member, tool, None);
        let rule = self.crew.rule_from_request(&request, None, None);
        rule.unwrap().id
    }

    pub(in super::super) async fn set_level(&self, member: &str, level: &str) {
        let revision = self.view(member).await["members"][0]["revision"].clone();
        let set = json!({ "memberId": member, "baseRevision": revision, "level": level });
        let command = format!("{member}-{level}-{revision}");
        self.ok("crew_initiative_set", Some(&command), set).await;
    }

    /// `ideas` are what a look of `member` just left. Answers once the member
    /// started one, or none.
    pub(in super::super) async fn acts(&self, member: &str, ideas: Vec<KeptIdea>) {
        let hire = hired(&self.crew, &MemberId::parse(member).unwrap()).unwrap();
        let chats = HostMemberChats::new(self.env.acp.clone(), self.env.relay.clone());
        chats.act(hire, ideas).await;
    }

    /// A member that may act, with an idea for each of `titles`.
    async fn acting(&self, member: &str, titles: &[&str]) -> Vec<String> {
        self.set_level(member, "act").await;
        let look = json!({ "memberId": member, "source": source() });
        let command = format!("{member}-look");
        let saved = self.ok("crew_look_save", Some(&command), look).await;
        let id = AutomationId::from(saved["look"]["id"].as_str().unwrap().to_string());
        let look = self.te.store.get(&id).unwrap().unwrap();
        let now = self.te.engine.now_ms();
        let run = look_run(&look, now);
        self.te.store.insert_run(&run).unwrap();
        let drafts = titles.iter().map(|title| Draft {
            title: (*title).to_string(),
            text: "Use the rule you have for it".to_string(),
            why: String::new(),
            topic: "notes".to_string(),
            rules: Vec::new(),
        });
        let hire = hired(&self.crew, &MemberId::parse(member).unwrap()).unwrap();
        let kept = self
            .te
            .store
            .finish_look(&hire, &id, &run.id, drafts.collect(), now)
            .unwrap();
        assert_eq!(kept.len(), titles.len());
        kept.into_iter().map(|idea| idea.id).collect()
    }

    /// The chat `member` has for its own ideas.
    pub(in super::super) fn ideas_chat(&self, member: &str) -> String {
        let chat = format!("{member}-ideas");
        if self.crew.place_of(&chat).is_none() {
            self.crew.chat_in_place(member, &Place::Initiative, &chat);
        }
        chat
    }

    /// The agent of `member` takes every turn in its chat for ideas.
    fn answers(&self, member: &str) -> Arc<parking_lot::Mutex<Vec<Value>>> {
        let chat = self.ideas_chat(member);
        self.crew.chat_offers(&chat, "claude-acp", "default");
        let agent = AgentId(format!("{member}-agent"));
        self.env.acp.install_approval_test_agent(agent, &chat)
    }
}

#[tokio::test]
async fn a_member_starts_the_first_idea_its_rules_cover() {
    let host = host("act-one");
    let ideas = host.acting("act-one", &["One", "Two", "Three"]).await;
    let prompts = host.answers("act-one");
    let rule = host.rule("act-one", "Edit");
    let left = vec![
        kept(&ideas[0], &[]),
        kept(&ideas[1], &[&rule]),
        kept(&ideas[2], &[&rule]),
    ];
    host.acts("act-one", left.clone()).await;
    host.acts("act-one", left[..2].to_vec()).await;
    let sent = prompts.lock().clone();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].to_string().contains("Idea · Two"));

    let view = host.view("act-one").await;
    let shown = view["ideas"].as_array().unwrap();
    for (id, state) in ideas.iter().zip(["new", "started", "new"]) {
        let idea = shown.iter().find(|idea| idea["id"] == id.as_str()).unwrap();
        assert_eq!(idea["state"], state);
        assert_eq!(idea["byMember"] == true, state == "started");
    }
}

#[tokio::test]
async fn an_idea_that_names_anything_but_rules_of_the_member_that_are_on_stays() {
    let host = host("act-names");
    let other = crate::crew::test_member("act-names-other");
    host.crew.upsert_member(other, None).unwrap();
    let idea = host.acting("act-names", &["One"]).await.remove(0);
    let prompts = host.answers("act-names");
    let on = host.rule("act-names", "Edit");
    let off = host.rule("act-names", "Write");
    host.crew.change_rule(&off, Some(false)).unwrap();
    let theirs = host.rule("act-names-other", "Edit");
    // These always ask in work nobody asked for.
    let shell = host.rule("act-names", "Bash");
    let sends = host.rule("act-names", "mcp__mail__send_mail");
    let clicks = host.rule("act-names", "mcp__browser__browser_click");
    let names: [&[&str]; 10] = [
        &[],
        &["r1"],
        &[&off],
        &[&theirs],
        &[&on, &off],
        &[&on, &theirs],
        &[&shell],
        &[&on, &shell],
        &[&sends],
        &[&clicks],
    ];
    for rules in names {
        host.acts("act-names", vec![kept(&idea, rules)]).await;
        assert_eq!(host.state(&idea), IdeaState::New, "{rules:?}");
    }
    assert!(prompts.lock().is_empty());
    host.acts("act-names", vec![kept(&idea, &[&on])]).await;
    assert_eq!(host.state(&idea), IdeaState::Started);
}

#[tokio::test]
async fn a_member_that_is_paused_busy_or_only_suggests_starts_nothing() {
    let host = host("act-held");
    let idea = host.acting("act-held", &["One"]).await.remove(0);
    let rule = host.rule("act-held", "Edit");
    let left = || vec![kept(&idea, &[&rule])];

    let ideas = host.ideas_chat("act-held");
    host.crew.chat_offers(&ideas, "claude-acp", "default");
    let release = host.works_in("act-held", &ideas, TurnOrigin::Host).await;
    host.acts("act-held", left()).await;
    let shown = host.view("act-held").await["ideas"][0].clone();
    assert_eq!(shown["state"], "new");
    assert!(shown.get("byMember").is_none());
    release.send(()).unwrap();

    let prompts = host.answers("act-held");
    let pause = |paused: bool| {
        let mut member = host.crew.state().member("act-held").unwrap().clone();
        member.paused = paused;
        host.crew.upsert_member(member, None).unwrap();
    };
    pause(true);
    host.acts("act-held", left()).await;
    pause(false);
    host.set_level("act-held", "suggest").await;
    host.acts("act-held", left()).await;
    assert_eq!(host.state(&idea), IdeaState::New);
    assert!(prompts.lock().is_empty(), "nothing waited for its turn");
}

#[tokio::test]
async fn the_days_limit_holds_across_looks() {
    let host = host("act-limit");
    let ideas = host.acting("act-limit", &["One", "Two"]).await;
    let set = json!({ "memberId": "act-limit", "baseRevision": 1, "maxActsPerDay": 1 });
    host.ok("crew_initiative_set", Some("act-limit-1"), set)
        .await;
    let prompts = host.answers("act-limit");
    let rule = host.rule("act-limit", "Edit");
    for id in &ideas {
        host.acts("act-limit", vec![kept(id, &[&rule])]).await;
    }
    assert_eq!(prompts.lock().len(), 1);
    assert_eq!(host.state(&ideas[1]), IdeaState::New);
}

#[tokio::test]
async fn two_refused_cards_in_a_row_leave_the_member_suggesting() {
    let host = host("act-no");
    let ideas = host.acting("act-no", &["One", "Two"]).await;
    let _prompts = host.answers("act-no");
    let rule = host.rule("act-no", "Edit");
    for (id, level) in ideas.iter().zip(["act", "suggest"]) {
        // The card of the turn, which the person refuses while it runs.
        let turn = format!("idea-{id}-self");
        let card = asked("act-no", "Write", Some(&turn));
        let card_id = card.request_id.clone();
        host.crew.requests.insert(card).unwrap();
        let no = Some("no".to_string());
        host.crew.requests.answer(&card_id, no, None, None).unwrap();
        host.acts("act-no", vec![kept(id, &[&rule])]).await;
        assert_eq!(host.state(id), IdeaState::Started);

        // Noted once the turn is over.
        let hire = hired(&host.crew, &MemberId::parse("act-no").unwrap()).unwrap();
        for _ in 0..1_000 {
            let stored = host.te.store.initiative(&hire).unwrap();
            let first = level == "act" && stored.act_refusals == 1;
            if first || stored.dropped_back_at.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let member = host.view("act-no").await["members"][0].clone();
        assert_eq!(member["level"], level);
        assert_eq!(member["droppedBack"]["at"].is_i64(), level == "suggest");
    }
}
