//! Snapshot scenes of the rules Today offers, of what was done under them, and of a member's own
//! rules (mockups 73, 74 and 77).

use serde_json::{Value, json};

use super::offers::Stand;
use super::{ideas_scene, initiative_scene};
use crate::State;

const MIN: i64 = 60_000;

fn now() -> i64 {
    crate::ids::now_ms() as i64
}

fn mail() -> Value {
    json!({"id": "mail", "memberId": "leo", "label": "Label mail", "toolName": "mcp__gmail__label_mail",
        "mcpServer": "gmail", "yeses": 5, "lastAt": now()})
}

fn files() -> Value {
    json!({"id": "files", "memberId": "bima", "label": "Edit", "toolName": "Edit", "allFilesInFolder": true,
        "yeses": 7, "lastAt": now()})
}

/// Today with one idea and these offers under it.
fn today(s: &mut State, offers: &[Value]) {
    ideas_scene(s);
    let idea = json!({
        "id": "gayo", "memberId": "raka", "title": "Post a \"last 30 bags\" story at 16:00?", "text": "Post it at 16:00.",
        "why": "", "topic": "scene", "source": "Shop · list_items", "createdAt": now() - 10 * MIN,
        "expiresAt": now() + 4_000 * MIN, "state": "new",
    });
    s.crew_initiative_watched(&json!({"members": [], "ideas": [idea], "offers": offers}));
}

fn rules() -> Value {
    let rule = |id: &str, member: &str, label: &str, tool: &str, server: Option<&str>, uses: u64, ago: i64| {
        json!({"id": id, "memberId": member, "label": label, "uses": uses, "enabled": true, "offered": true,
            "createdAt": now() - 9 * 1_440 * MIN, "lastUsedAt": now() - ago * MIN,
            "match": {"toolName": tool, "mcpServer": server, "kind": "other"}})
    };
    json!({"rules": [
        rule("label", "leo", "Label mail", "mcp__gmail__label_mail", Some("gmail"), 31, 12),
        rule("edit", "leo", "Edit", "Edit", None, 8, 40),
        json!({"id": "tests", "memberId": "leo", "label": "npm test -- auth", "uses": 2, "enabled": false,
            "createdAt": now() - 3 * 1_440 * MIN, "match": {"toolName": "Bash", "kind": "execute"}}),
        rule("rows", "bima", "Update task", "mcp__sheets__update_task", Some("sheets"), 18, 90),
    ]})
}

/// `--scene crew-offers`: one for an app and one for files, under an idea.
pub fn offers_scene(s: &mut State) {
    today(s, &[mail(), files()]);
}

/// `--scene crew-offers-view-only`: a device that may not approve.
pub fn offers_view_only_scene(s: &mut State) {
    offers_scene(s);
    s.crew_ui.approvals.view_only = true;
}

/// `--scene crew-offers-answered`: a yes, and a "keep asking" the link lost.
pub fn offers_answered_scene(s: &mut State) {
    offers_scene(s);
    let rows = &mut s.crew_ui.offers.rows;
    rows[0].stand = Stand::Allowed;
    rows[1].stand = Stand::Open { lost: None, error: Some(super::initiative::NOT_ANSWERED.to_owned()) };
}

/// `--scene crew-done-alone`: what went without asking today.
pub fn done_alone_scene(s: &mut State) {
    today(s, &[]);
    s.crew_rules_learned(&rules());
    let group = |member: &str, rule: Option<&str>, label: &str, count: u64, ago: i64| {
        json!({"memberId": member, "ruleId": rule, "label": label, "count": count, "lastAt": now() - ago * MIN})
    };
    s.crew_ui.done.fill(&json!({"groups": [
        group("leo", Some("label"), "Label mail", 31, 12),
        group("leo", Some("edit"), "Edit", 8, 40),
        group("raka", None, "List comments", 12, 65),
        group("bima", Some("rows"), "Update task", 18, 90),
        group("bima", None, "Read", 1, 200),
    ]}));
}

/// `--scene crew-done-alone-menu`: what a row's menu offers.
pub fn done_menu_scene(s: &mut State) {
    done_alone_scene(s);
    s.crew_ui.done.menu = Some("label".into());
}

/// `--scene crew-done-alone-page`: the phone's page. A desktop window keeps Today.
pub fn done_page_scene(s: &mut State) {
    done_alone_scene(s);
    s.show_done_page(true);
}

/// `--scene crew-initiative-own`: a member's rules in About → Initiative.
pub fn own_rules_scene(s: &mut State) {
    initiative_scene(s);
    s.crew_rules_learned(&rules());
}
