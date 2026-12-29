//! Scenes of the files in a group, for the snapshot runner.

use std::rc::Rc;
use std::sync::Arc;

use model::crew_group_files as files;
use rune::TextEdit;
use serde_json::{Value, json};
use ui::composer::{Attachment, base64};

use super::room_scenes::{message, show, turn};
use crate::State;
use crate::chat_images::ChatImages;
use crate::composer::Host;

pub(super) const GROUP: &str = "shop-team";
const LABEL: &[u8] = include_bytes!("scene-label.png");
const ORDERS: &str = "customer,bags,roast\nPak Budi,4,Gayo Wine\nKopi Senja,12,Toraja\nRuang Seduh,6,Gayo Wine\n";

pub(super) fn file(id: &str, name: &str, mime: &str, size: usize) -> Value {
    json!({"id": id, "name": name, "mimeType": mime, "size": size})
}

pub(super) fn with_files(mut message: Value, id: &str, seq: i64, files: &Value) -> Value {
    message["id"] = json!(id);
    message["seq"] = json!(seq);
    message["rev"] = json!(seq);
    message["files"] = files.clone();
    message
}

/// Shop team's page, on a computer that takes files.
fn conversation(s: &mut State) {
    let words = "@Raka here is the new label from two sides, and the orders of this week.";
    let label = json!([
        file("label-front", "label-front.png", "image/png", LABEL.len()),
        file("label-back", "label-back.png", "image/png", LABEL.len()),
        file("orders", "orders-this-week.csv", "text/csv", ORDERS.len()),
    ]);
    let mut alone = message("1 picture", &json!([]));
    alone["onlyFiles"] = json!(true);
    alone["at"] = json!(message("", &json!([]))["at"].as_i64().unwrap_or_default() + 240_000);
    let entries = [
        with_files(message(words, &json!(["raka"])), "m1", 1, &label),
        turn(2, "t-raka", "Raka", &json!({"text": "The front reads well. On the back the roast date is cut off at the edge, so I'd move it up."})),
        with_files(alone, "m2", 6, &json!([file("shelf", "shelf.jpg", "image/jpeg", 2_400_000)])),
    ];
    show(s, &entries, 0);
    let page = json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": true});
    s.crew_room_watched("group:shop-team", &page, false);
}

/// What the computer sent for a picture; None when it could not be read.
pub(super) fn picture(s: &mut State, file: &str, bytes: Option<&[u8]>) {
    here(s, &files::key(GROUP, file), bytes);
}

/// The picture `key` is asked for, and nobody answers. Without this a scene reads it from no computer,
/// and then it is one that could not be read.
pub(super) fn reading(s: &mut State, key: &str) -> Rc<ChatImages> {
    let images = s.session.chat.images.get_or_insert_with(|| ChatImages::new(Arc::new(|| {}))).clone();
    let _ = images.get(key);
    let _ = images.take_wanted();
    images
}

/// What the computer sent for the picture that is kept under `key`. It is decoded here: nothing draws a scene again
/// once a decoder is done.
pub(super) fn here(s: &mut State, key: &str, bytes: Option<&[u8]>) {
    let images = reading(s, key);
    images.loaded(key, bytes.map(<[u8]>::to_vec));
    if let Some(image) = images.kept(key) {
        let _ = image.wait();
    }
}

/// The same with its pictures here.
fn talked(s: &mut State) {
    conversation(s);
    for (id, bytes) in [("label-front", LABEL), ("label-back", LABEL), ("shelf", super::group_picture_scenes::SHELF)] {
        picture(s, id, Some(bytes));
    }
}

/// `--scene crew-group-files`: pictures and a file under a message, and a picture without words.
pub fn group_files_scene(s: &mut State) {
    talked(s);
}

/// `--scene crew-group-files-missing`: none of the pictures can be read.
pub fn group_files_missing_scene(s: &mut State) {
    conversation(s);
    for id in ["label-front", "label-back", "shelf"] {
        picture(s, id, None);
    }
}

/// `--scene crew-group-files-box`: what waits in the box to go with the words.
pub fn group_files_box_scene(s: &mut State) {
    talked(s);
    let image = |id: &str, name: &str| Attachment::Image {
        id: id.into(),
        name: name.into(),
        mime_type: "image/png".into(),
        base64: base64(LABEL),
    };
    let staged = vec![
        image("scene-1", "label-front.png"),
        image("scene-2", "label-back.png"),
        Attachment::FileEmbed {
            id: "scene-3".into(),
            name: "orders-this-week.csv".into(),
            mime_type: "text/csv".into(),
            text: ORDERS.into(),
            size: ORDERS.len(),
        },
    ];
    s.session.viewers.images = Some(rune::ImageCache::new(Arc::new(|| {})));
    s.restage(&Host::Group(GROUP.into()), staged);
    for thumb in s.session.composer.attach.thumbs.values() {
        let _ = thumb.wait();
    }
    s.crew_ui.rooms.group_mut(GROUP).draft = TextEdit::new("These go to the printer today.").rich();
}

/// `--scene crew-group-files-box-many`: eight files with long names, one row on a phone.
pub fn group_files_box_many_scene(s: &mut State) {
    talked(s);
    let names = ["september-wholesale-orders.csv", "price-list-for-cafes-2026.csv", "delivery-route-monday-morning.csv", "stock-count-of-the-warehouse.csv"];
    let sheet = |n: usize| Attachment::FileEmbed {
        id: format!("scene-{n}"),
        name: names[n % names.len()].into(),
        mime_type: "text/csv".into(),
        text: ORDERS.into(),
        size: ORDERS.len() * (n + 1),
    };
    s.restage(&Host::Group(GROUP.into()), (0..files::MAX_FILES).map(sheet).collect());
    s.crew_ui.rooms.group_mut(GROUP).draft = TextEdit::new("Please check these.").rich();
}

/// `--scene crew-group-files-sending`: Send was pressed a moment ago. The first file is there and
/// the second is on its way.
pub fn group_files_sending_scene(s: &mut State) {
    group_files_box_scene(s);
    s.send_group_message(GROUP);
    s.group_part_sent(GROUP, "scene-1", 1, Ok(Some(json!({"file": {}}))));
    let later = s.now + 1.0;
    let _ = s.crew_outbox_tick(later);
}
