//! Group scenes for the snapshot runner: the new group form, About this group, and a rail with
//! no groups yet.

use model::crew::CrewPage;
use rune::TextEdit;
use serde_json::{Value, json};

use crate::State;

pub(super) fn crew(s: &mut State, groups: Value) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    let member = |id: &str, name: &str, job: &str, face: &str| {
        json!({"id": id, "name": name, "title": job, "avatar": format!("face2:{face}"), "brain": {"agentId": "assistant"}, "chatId": format!("crew-{id}")})
    };
    s.crew
        .apply_watch(json!({
            "members": [
                member("nina", "Nina", "Chief of staff", "0.0.1.1.1"),
                member("raka", "Raka", "Instagram", "4.2.1.0.2"),
                member("mia", "Mia", "Customer chat", "1.3.0.0.4"),
                member("bima", "Bima", "Bookkeeping", "3.1.0.2.0"),
                member("leo", "Leo", "Inbox", "2.6.0.0.3"),
            ],
            "groups": groups,
        }))
        .expect("scene crew");
}

pub(super) fn groups() -> Value {
    json!([
        {"id": "shop-team", "name": "Shop team", "members": ["nina", "raka", "mia", "bima"], "lead": "nina",
         "brief": "We roast on Tuesday and Thursday. Gayo Wine is Rp 145.000 per 150 g. Promos are never more than 25% off. Regulars are the WhatsApp label \"Langganan\".",
         "hopCap": 3, "approvals": "ask", "archived": false},
        {"id": "month-end", "name": "Month-end", "members": ["bima", "leo"], "lead": "bima", "brief": "", "hopCap": 3,
         "approvals": "ask", "archived": false},
        {"id": "launch", "name": "Launch", "members": ["mia", "raka"], "lead": null, "brief": "", "hopCap": 3,
         "approvals": "ask", "archived": true},
    ])
}

/// `--scene crew-group-new`: the form with four members picked.
pub fn group_new_scene(s: &mut State) {
    crew(s, groups());
    s.new_group();
    let draft = s.crew_ui.groups.draft.as_mut().expect("the form opened");
    draft.name = TextEdit::new("Shop team");
    for id in ["nina", "raka", "mia", "bima"] {
        draft.toggle(id);
    }
}

/// `--scene crew-group-new-phone`: the same form, for a narrow window.
pub fn group_new_phone_scene(s: &mut State) {
    group_new_scene(s);
}

/// `--scene crew-group-about`: About Shop team.
pub fn group_about_scene(s: &mut State) {
    crew(s, groups());
    s.crew.open_page(CrewPage::Group { id: "shop-team".into() });
    s.open_group_about("shop-team");
}

/// `--scene crew-group-about-phone`: the same page, for a narrow window.
pub fn group_about_phone_scene(s: &mut State) {
    group_about_scene(s);
}

/// `--scene crew-group-empty-rail`: a crew with no groups yet.
pub fn group_empty_rail_scene(s: &mut State) {
    crew(s, json!([]));
}
