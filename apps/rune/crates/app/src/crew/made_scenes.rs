//! Scenes of the files under an answer, for the snapshot runner: each state of a row, and each place
//! where an answer has them.

use std::sync::{Arc, LazyLock};

use model::acp::types::ChatMessage;
use model::crew::WorkspaceMode;
use model::crew_made as made;
use serde_json::{Value, json};
use troupe_protocol::ws::CrewMadeFile;
use ui::viewers::PdfDoc;

use super::room_scenes::{promo, show};
use super::works_scenes::{CHAT, MINUTE};
use crate::State;
use crate::chat_images::ChatImages;

const FOLDER: &str = "/home/owner/.troupe/crew/bima";
/// The invoice of these scenes.
pub(crate) const INVOICE: &str = "made-invoice";
const LABEL: &[u8] = include_bytes!("scene-label.png");

/// When what a scene has was made, once for all of it: files of one turn have one time.
static MADE_AT: LazyLock<i64> = LazyLock::new(|| crate::ids::now_ms() as i64 - 2 * MINUTE);

/// The invoice Bima made in the first turn of his own chat, but for `fields`.
pub(crate) fn file(fields: &Value) -> Value {
    let mut out = json!({
        "id": INVOICE, "rev": 1, "memberId": "bima", "name": "Invoice 0412.pdf", "kind": "pdf", "fits": true, "edited": false,
        "from": {"by": "member", "at": *MADE_AT, "chatId": CHAT, "turnId": "u1"},
        "size": 48_213, "elsewhere": false, "state": "here", "mark": "5f1c2a90b7d34e68",
    });
    out.as_object_mut().expect("a file").extend(fields.as_object().expect("fields").clone());
    if out["kind"] != "list" {
        out["path"] = json!(format!("{FOLDER}/{}", out["name"].as_str().expect("a name")));
    }
    out
}

/// What a teammate made in a turn of Shop team.
fn of_group(member: &str, fields: &Value) -> Value {
    let from = json!({"by": "member", "at": 1, "chatId": format!("crew-{member}"), "turnId": format!("crew-t-{member}")});
    let mut out = file(fields);
    out.as_object_mut().expect("a file").extend([("memberId".to_owned(), json!(member)), ("from".to_owned(), from)]);
    out
}

/// What the computer tells of all files.
pub(crate) fn tells(s: &mut State, files: &[Value]) {
    s.session.status = client::link::Status::Live;
    s.crew_made_watched(&json!({"files": files, "looked": []}), false);
}

/// Bima's own chat with one question and one answer.
pub(crate) fn talk(s: &mut State, asked: &str, said: &str) {
    super::works_scenes::talk(s, false);
    let now = crate::ids::now_ms() as i64;
    let messages: [ChatMessage; 2] = [("turn:u1", "user", asked, 4), ("a1", "agent", said, 2)].map(|(id, role, words, ago)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - ago * MINUTE});
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert(CHAT.into(), messages.to_vec());
}

pub(crate) fn invoice_talk(s: &mut State) {
    talk(s, "Make the invoice for Pak Budi, please.", "The invoice for Pak Budi is ready: **Invoice 0412.pdf**. It has 2 pages.");
}

/// The first page of a PDF is here.
fn page(s: &mut State, id: &str) {
    let doc = PdfDoc::open(super::viewer_scenes::INVOICE.to_vec()).expect("the scene's own file");
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    let page = doc.page(&cache, 0, 48.0 / doc.sizes[0].0, 2.0).expect("its first page");
    s.show_made_page(id, page);
}

/// A picture is here. It is decoded now: nothing draws a scene again once a decoder is done.
fn picture(s: &mut State, file: &Value) {
    let file: CrewMadeFile = serde_json::from_value(file.clone()).expect("a file");
    let images = s.session.chat.images.get_or_insert_with(|| ChatImages::new(Arc::new(|| {}))).clone();
    let key = made::source(&file, None).key();
    let _ = images.get(&key);
    let _ = images.take_wanted();
    images.loaded(&key, Some(LABEL.to_vec()));
    if let Some(image) = images.kept(&key) {
        let _ = image.wait();
    }
}

/// `--scene crew-made-one`: an invoice, with its first page.
pub fn one_scene(s: &mut State) {
    picture_coming_scene(s);
    page(s, INVOICE);
}

/// `--scene crew-made-one-light`
pub fn one_light_scene(s: &mut State) {
    one_scene(s);
    s.dark = false;
}

/// `--scene crew-made-one-indonesian`: the talk and the file in another language.
pub fn one_indonesian_scene(s: &mut State) {
    talk(s, "Tolong buatkan faktur untuk Pak Budi.", "Faktur untuk Pak Budi sudah siap: **Faktur 0412.pdf**. Isinya 2 halaman.");
    tells(s, &[file(&json!({"name": "Faktur 0412.pdf"}))]);
    page(s, INVOICE);
}

/// `--scene crew-made-picture-coming`: the same row before the page is here.
pub fn picture_coming_scene(s: &mut State) {
    invoice_talk(s);
    tells(s, &[file(&json!({}))]);
}

fn flyer() -> Value {
    file(&json!({"id": "made-label", "name": "Label Gayo Wine front.png", "kind": "picture", "size": 212_480, "mark": "c1"}))
}

/// `--scene crew-made-three`: new, changed and large, one with a long name.
pub fn three_scene(s: &mut State) {
    talk(
        s,
        "I need the label, this week's prices and the menu for the printer.",
        "All three are ready. The prices are in the sheet you had, and the menu is in full size for the printer.",
    );
    let label = flyer();
    let prices = json!({"id": "made-prices", "name": "Prices for cafes in Bandung and Jakarta December 2026.xlsx", "kind": "table", "edited": true, "mark": "c2"});
    let menu = json!({"id": "made-menu", "name": "Menu for print.pdf", "size": 48_200_000, "mark": "c3"});
    tells(s, &[label.clone(), file(&prices), file(&menu)]);
    picture(s, &label);
}

/// `--scene crew-made-kept`: from another device, what only a copy can be kept of, and what can't come.
pub fn kept_scene(s: &mut State) {
    talk(s, "Send me the photo, the film and the little tool for the prices.", "Here they are. The film is large.");
    let photo = json!({"id": "made-photo", "name": "Kitchen.heic", "kind": "picture", "mark": "k1"});
    let film = json!({"id": "made-film", "name": "Shop.mp4", "kind": "video", "size": 230_000_000, "mark": "k2"});
    let tool = json!({"id": "made-tool", "name": "prices.py", "kind": "program", "mark": "k3"});
    tells(s, &[file(&photo), file(&film), file(&tool)]);
}

/// `--scene crew-viewer-picture-changed`: Bima changed the label while it was open.
pub fn picture_changed_scene(s: &mut State) {
    three_scene(s);
    let label = s.crew_ui.made.list.get("made-label").cloned().expect("the label");
    s.view_file(super::viewer::Handed::of(&made::source(&label, None), &label.name));
    let newer = CrewMadeFile { rev: label.rev + 1, mark: "9d0e".to_owned(), ..label };
    s.crew_made_watched(&json!({"files": [newer]}), true);
}

/// `--scene crew-made-folder`: eleven files in one folder are one row.
pub fn folder_scene(s: &mut State) {
    talk(s, "Make the invoices for November.", "All eleven are in the folder **Invoices**. Shall I send them?");
    tells(s, &[file(&json!({"name": "Invoices", "kind": "folder", "count": 11, "size": 530_000}))]);
}

/// `--scene crew-made-list`: the files past the first three, each with a row of its own.
pub fn list_scene(s: &mut State) {
    talk(s, "Make a page for each coffee we have.", "There are eleven pages, one for each coffee.");
    let coffees = ["Gayo Wine", "Toraja Sapan", "House blend"].into_iter().zip(1..);
    let mut files: Vec<Value> = coffees.map(|(name, n)| file(&json!({"id": format!("made-{n}"), "name": format!("{name}.pdf"), "mark": format!("p{n}")}))).collect();
    files.push(file(&json!({"id": "made-rest", "name": "", "kind": "list", "count": 8})));
    tells(s, &files);
    let names = ["Kintamani", "Flores Bajawa", "Java Preanger", "Mandheling", "Lintong", "Solok Radjo", "Kerinci", "Wamena"];
    let items = names.into_iter().zip(0..).map(|(name, item)| {
        let state = if item == 2 { "gone" } else { "here" };
        json!({"item": item, "name": format!("{name}.pdf"), "path": format!("{FOLDER}/{name}.pdf"), "kind": "pdf", "fits": true, "size": 48_213, "state": state, "mark": format!("i{item}")})
    });
    s.show_made_list("made-rest", &json!({"count": 8, "items": items.collect::<Vec<_>>()}));
}

/// `--scene crew-made-changed`: what became of files after the answer that made them.
pub fn changed_scene(s: &mut State) {
    invoice_talk(s);
    let by_raka = json!({"state": "changed", "changedBy": "raka"});
    let by_somebody = json!({"id": "made-prices", "name": "Prices.xlsx", "kind": "table", "state": "changed"});
    let moved = json!({"id": "made-notes", "name": "Delivery on Saturday.md", "wasName": "Notes.md", "kind": "text"});
    tells(s, &[file(&by_raka), file(&by_somebody), file(&moved)]);
}

/// `--scene crew-made-gone`: gone, out of reach, and not what its name says.
pub fn gone_scene(s: &mut State) {
    invoice_talk(s);
    let away = json!({"id": "made-prices", "name": "Prices.xlsx", "kind": "table", "state": "away"});
    let program = json!({"id": "made-program", "name": "Delivery note for Pak Budi.pdf", "kind": "program", "fits": false});
    tells(s, &[file(&json!({"state": "gone"})), file(&away), file(&program)]);
}

/// What came of the promo: a label from Raka, and the stock in a sheet that Bima had. `said` is
/// whether the two also said something about it.
fn promo_files(s: &mut State, said: bool) {
    let mut entries = promo(&json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption."}));
    for entry in entries.iter_mut().filter(|entry| !said && entry["cause"] == "handoff") {
        entry["text"] = Value::Null;
    }
    show(s, &entries, 1);
    let label = of_group("raka", &json!({"id": "made-post", "name": "Promo Gayo Wine Saturday.png", "kind": "picture", "mark": "g1"}));
    let stock = of_group("bima", &json!({"id": "made-stock", "name": "Gayo stock.xlsx", "kind": "table", "edited": true, "mark": "g2"}));
    tells(s, &[stock, label.clone()]);
    picture(s, &label);
}

/// `--scene crew-made-group-simple`: what others made for Nina's answer stands under it.
pub fn group_simple_scene(s: &mut State) {
    promo_files(s, false);
}

/// `--scene crew-made-group-detailed`: each under the answer of who made it.
pub fn group_detailed_scene(s: &mut State) {
    promo_files(s, true);
    s.crew.detailed = true;
}

/// `--scene crew-made-hand-off`: Bima asked Raka for the label, and his own answer has it.
pub fn hand_off_scene(s: &mut State) {
    talk(s, "Make the invoice for Pak Budi, and a label for his bags.", "Both are ready. Raka made the label.");
    let to = json!({
        "memberId": "raka", "memberName": "Raka", "chatId": "raka-teammates", "fromChatTurnId": "u1", "fromTurnId": null, "text": "The label is ready.",
    });
    super::apart_scenes::hand_offs(s, vec![super::apart_scenes::asked(1, "t-label", "Bima", "Make a label for Pak Budi's bags", &to)]);
    let mut label = flyer();
    label["memberId"] = json!("raka");
    label["from"] = json!({"by": "member", "at": 1, "chatId": "raka-teammates", "turnId": "crew-t-label"});
    tells(s, &[label.clone(), file(&json!({}))]);
    picture(s, &label);
    page(s, INVOICE);
}

/// `--scene crew-made-job`: two rounds of a job are folded away, and what they made is under the last.
pub fn job_scene(s: &mut State) {
    super::works_halt_scenes::until_limit_scene(s);
    let of = |round: i64, fields: &Value| {
        let mut out = file(fields);
        out["from"] = json!({"by": "member", "at": round, "chatId": CHAT, "turnId": format!("crew-r{round}")});
        out
    };
    let suppliers = |round: i64| json!({"id": format!("made-suppliers-{round}"), "name": "suppliers.xlsx", "kind": "table", "edited": round > 1});
    let comparison = json!({"id": "made-comparison", "name": "Four suppliers side by side.pdf"});
    tells(s, &[of(1, &suppliers(1)), of(2, &suppliers(2)), of(3, &comparison)]);
    page(s, "made-comparison");
}

/// `--scene crew-made-code`: the invoice in the same chat as a Code tab.
pub fn code_scene(s: &mut State) {
    super::code_scenes::with_project(s);
    one_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code(CHAT);
}
