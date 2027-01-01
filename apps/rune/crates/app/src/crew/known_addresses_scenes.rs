//! Scenes of "Addresses Troupe knows" in Crew Settings → Approvals.

use serde_json::json;

use super::scenes::approval_settings_scene;
use crate::State;

/// `--scene crew-settings-addresses`: the first page of 212, in the two ways an address gets known, with
/// a site that a mail address keeps known and one that is of a group that keeps to itself.
pub fn scene(s: &mut State) {
    approval_settings_scene(s);
    let mut board = model::crew_groups::CrewGroupView::new("board".into(), "Board team".into(), vec!["mia".into(), "bima".into()]);
    board.rest.insert("keepsToItself".into(), json!(true));
    s.crew.groups = vec![board];
    let now = crate::ids::now_ms() as u64;
    let hour = 3_600_000;
    let ago = |hours: u64| now - hours * hour;
    let mut rows = vec![
        json!({"address": "orders@roaster.example", "how": "went", "lastAt": ago(30)}),
        json!({"address": "roaster.example", "how": "wrote", "lastAt": ago(31), "stays": true}),
        json!({"address": "nina@kopi-arunika.example", "how": "wrote", "lastAt": ago(75)}),
        json!({"address": "+62 812 5550 0134", "how": "went", "lastAt": ago(100)}),
        json!({"address": "chair@board.example", "how": "wrote", "lastAt": ago(170), "onlyIn": ["board"]}),
        json!({"address": "biji.example", "how": "wrote", "lastAt": ago(200)}),
        json!({"address": "a.very.long.name.for.the.month.end@bookkeeping-and-taxes.kopi-arunika.example", "how": "went", "lastAt": ago(260)}),
    ];
    let shops = (rows.len()..100).map(|n| json!({"address": format!("hello@shop-{n}.example"), "how": "wrote", "lastAt": ago(260 + n as u64)}));
    rows.extend(shops);
    s.crew_ui.known.show(&json!({"addresses": rows, "total": 212, "next": "1-1"}));
    s.crew_ui.known.open = true;
}

pub fn empty_scene(s: &mut State) {
    approval_settings_scene(s);
    s.crew_ui.known.show(&json!({"addresses": [], "total": 0}));
    s.crew_ui.known.open = true;
}

pub fn light_scene(s: &mut State) {
    scene(s);
    s.dark = false;
}
