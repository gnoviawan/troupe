//! Scenes of the files on a request's card, for the snapshot runner. Every address in them is made up
//! and leads nowhere.

use std::sync::Arc;

use model::crew_sources::Source;
use model::workspace::{CrewTab, Direction, Event, Tab};
use serde_json::{Value, json};
use ui::viewers::PdfDoc;

use super::approval_picture::Coming;
use super::approval_scenes::{request, today_waiting_scene, waiting};
use super::group_file_scenes::{here, reading};
use super::group_picture_scenes::SHELF;
use crate::State;

const LABEL: &[u8] = include_bytes!("scene-label.png");
const CAPTION: &str = "This weekend: 20% off Gayo Wine, roasted on Thursday. Only 80 bags, so first come, first served. Order through the link in our bio.";

pub(super) fn file(id: &str, state: &str) -> Value {
    json!({"id": id, "name": format!("{id}.png"), "kind": "picture", "state": state, "size": 482_304})
}

/// Mia wants to post these pictures.
pub(super) fn post(files: &Value) -> Value {
    let title = "Post the weekend promo on Instagram";
    let mut post = request("perm-mia", "mia", "crew-mia", 1, title, "mcp__instagram__publish_post", "instagram", Some(CAPTION), Some("public_posting"));
    post["preview"] = json!(r#"[{"fieldBytes":7,"value":"[text: 131 bytes]"},{"fieldBytes":5,"value":"[text: 48 bytes]"},{"hidden":0}]"#);
    post["files"] = files.clone();
    post["needsScreen"] = json!(true);
    post
}

/// Her chat with the request.
fn asks(s: &mut State, files: &Value) {
    let names: Vec<String> = files.as_array().into_iter().flatten().map(|file| format!("Pictures/{}", file["name"].as_str().unwrap_or_default())).collect();
    let image = if names.len() == 1 { json!(names[0]) } else { json!(names) };
    waiting(s, post(files), Some(json!({"caption": CAPTION, "image": image})));
}

/// The bytes of the picture `file` of the request `of` came.
pub(super) fn came(s: &mut State, of: &str, file: &str, bytes: &[u8]) {
    here(s, &Source::Asked { request: of.to_owned(), file: file.to_owned() }.key(), Some(bytes));
}

/// `--scene crew-approval-picture`: a post, with the picture that goes out with it.
pub fn picture_scene(s: &mut State) {
    asks(s, &json!([file("weekend", "ready")]));
    came(s, "perm-mia", "weekend", SHELF);
}

/// `--scene crew-approval-picture-light`: the same in the light theme.
pub fn light_scene(s: &mut State) {
    picture_scene(s);
    s.dark = false;
}

/// `--scene crew-approval-picture-coming`: the same card in the first moment, before the picture is here.
pub fn coming_scene(s: &mut State) {
    comes(s, Coming { since: Some(f64::MAX), long: false });
}

/// `--scene crew-approval-picture-slow`: the picture takes longer than a moment.
pub fn slow_scene(s: &mut State) {
    comes(s, Coming { since: Some(0.0), long: true });
}

fn comes(s: &mut State, coming: Coming) {
    asks(s, &json!([file("weekend", "ready")]));
    reading(s, &Source::Asked { request: "perm-mia".to_owned(), file: "weekend".to_owned() }.key());
    s.crew_ui.approval.pictures.coming.get_mut().insert("weekend".to_owned(), coming);
}

/// `--scene crew-approval-picture-many`: four pictures, of which the first was seen.
pub fn many_scene(s: &mut State) {
    let ids = ["weekend", "beans", "label-front", "label-back"];
    asks(s, &json!(ids.map(|id| file(id, "ready"))));
    for (id, bytes) in ids.into_iter().zip([SHELF, SHELF, LABEL, LABEL]) {
        came(s, "perm-mia", id, bytes);
    }
}

/// `--scene crew-approval-picture-unreadable`: the computer could not read it.
pub fn unreadable_scene(s: &mut State) {
    asks(s, &json!([file("weekend", "unreadable")]));
}

/// `--scene crew-approval-picture-online`: a picture that the computer does not get by itself.
pub fn online_scene(s: &mut State) {
    let mut online = file("weekend", "online");
    online["at"] = json!("https://kopiarunika.example/weekend.png");
    asks(s, &json!([online]));
}

/// `--scene crew-approval-picture-changed`: another one was there at the yes, which did not count.
pub fn changed_scene(s: &mut State) {
    let mut new = file("weekend", "ready");
    new["changed"] = json!(true);
    asks(s, &json!([new]));
    came(s, "perm-mia", "weekend", SHELF);
}

/// `--scene crew-approval-picture-after`: it was changed after the yes, while the post went out.
pub fn after_scene(s: &mut State) {
    picture_scene(s);
    let mut entry = post(&json!([]));
    let now = crate::ids::now_ms() as u64;
    entry["state"] = json!("answered");
    entry["resolvedAt"] = json!(now);
    entry["answer"] = json!({"optionId": "allow", "at": now, "edited": false});
    entry["changedAfterYes"] = json!("The picture was changed after you said yes. Check the post.");
    s.session.chat.acp.pending_permissions.clear();
    s.crew_requests_watched(&json!({"requests": [entry]}));
}

/// `--scene crew-approval-picture-pdf`: the first page of an invoice that goes along with a mail.
pub fn pdf_scene(s: &mut State) {
    let body = "Halo Bu Sari, berikut invoice 0412. Terima kasih!";
    let mut entry = request("perm-mia", "mia", "crew-mia", 1, "Send invoice 0412 to Bu Sari", "mcp__gmail__send_email", "gmail", Some(body), None);
    entry["files"] = json!([{"id": "invoice", "name": "Invoice 0412.pdf", "kind": "pdf", "state": "ready", "size": 48_200}]);
    waiting(s, entry, Some(json!({"to": "sari@tokosari.example", "subject": "Invoice 0412", "body": body, "attachments": ["Invoices/Invoice 0412.pdf"]})));
    let doc = PdfDoc::open(super::viewer_scenes::INVOICE.to_vec()).expect("the scene's own file");
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    let page = doc.page(&cache, 0, 210.0 / doc.sizes[0].1, 2.0).expect("its first page");
    let _ = page.wait();
    let key = Source::Asked { request: "perm-mia".into(), file: "invoice".into() }.key();
    s.crew_ui.approval.pictures.pages.show(key, Some(page));
}

/// Raka's post on Today, away from his chat.
pub(super) fn on_today(s: &mut State, change: impl Fn(&mut Value)) {
    today_waiting_scene(s);
    let mut entry = post(&json!([file("weekend", "ready")]));
    for (field, value) in [("requestId", "perm-raka"), ("memberId", "raka"), ("sessionId", "crew-raka")] {
        entry[field] = json!(value);
    }
    change(&mut entry);
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
    came(s, "perm-raka", "weekend", SHELF);
}

/// `--scene crew-approval-picture-today`: the same card on Today, where the call is not.
pub fn today_scene(s: &mut State) {
    on_today(s, |_| {});
}

/// `--scene crew-approval-picture-checks`: a card with everything: a picture, a link that looks wrong
/// and words that are cut.
pub fn checks_scene(s: &mut State) {
    on_today(s, |entry| {
        entry["preview"] = json!(r#"[{"fieldBytes":7,"value":"[text: 1900 bytes]"},{"fieldBytes":5,"value":"[text: 48 bytes]"},{"hidden":0}]"#);
        let says = "bit.ly/3kopi is a short link. It hides where it goes.";
        entry["findings"] = json!([{"kind": "short", "about": "words", "value": "bit.ly/3kopi", "says": says}]);
        entry["canCheck"] = json!(true);
    });
}

/// Raka's post in a group, under the turn that asks.
pub(super) fn in_group(s: &mut State, change: impl Fn(&mut Value)) {
    super::room_scenes::group_approval_scene(s);
    let mut entry = post(&json!([file("weekend", "ready")]));
    for (field, value) in [("requestId", "perm-raka"), ("memberId", "raka"), ("sessionId", "crew-raka"), ("turnId", "crew-t-raka")] {
        entry[field] = json!(value);
    }
    change(&mut entry);
    s.crew_ui.approvals.apply(&json!({"requests": [entry]})).expect("scene requests");
    came(s, "perm-raka", "weekend", SHELF);
}

/// `--scene crew-approval-picture-group`: the same card in a group.
pub fn group_scene(s: &mut State) {
    in_group(s, |_| {});
}

/// `--scene crew-approval-panel`: Mia's chat in a narrow pane of Code, beside another page.
pub fn panel_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, picture_scene);
    s.show_home_chat_in_code("crew-mia");
    let pane = s.session.workspace.tree().active_pane_id.clone();
    let page = CrewTab::Activity;
    let beside = Tab::CrewPage { id: page.tab_id().to_owned(), page };
    s.session.workspace.step(Event::SplitPane(pane, Direction::Horizontal, beside, None, None));
}
