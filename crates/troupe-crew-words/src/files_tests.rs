use serde_json::{Value, json};

use super::*;

fn place(key: &str, value: Value) -> Option<String> {
    named(key, &value).and_then(|named| named.place.map(str::to_owned))
}

#[test]
fn each_field_for_files_names_one() {
    let path = "/home/mia/Pictures/weekend.png";
    for thing in FILE_FIELDS {
        for ending in ["", "s", "_path", "_paths", "_url", "_urls", "Path", "Urls", "-path"] {
            let key = format!("{thing}{ending}");
            assert_eq!(place(&key, json!(path)).as_deref(), Some(path), "{key}");
        }
    }
    for shape in ["path", "file_path", "url"] {
        assert_eq!(place("image", json!({ shape: path })).as_deref(), Some(path), "{shape}");
    }
    let address = "https://kopiarunika.example/weekend.png?size=2";
    assert_eq!(place("image_url", json!(address)).as_deref(), Some(address));
    assert_eq!(place("photo", json!("file:///home/mia/My Pictures/a.png")).as_deref(), Some("file:///home/mia/My Pictures/a.png"));
    assert_eq!(place("photo", json!("My weekend.png")).as_deref(), Some("My weekend.png"));
}

#[test]
fn words_about_a_picture_are_no_file() {
    let words = [
        "A cup of coffee on a wooden table.",
        "See our menu at kopiarunika.example",
        "see https://kopiarunika.example/weekend.png",
        "auto",
        "",
        "Weekend\nweekend.png",
        "data:image/png;base64,iVBORw0KGgo=",
    ];
    for words in words {
        for key in ["image", "media", "thumbnail", "video"] {
            assert_eq!(named(key, &json!(words)), None, "{key}: {words}");
        }
    }
    for key in ["image_prompt", "image_alt", "media_type", "photographer", "filter", "caption", "text", "path", "url"] {
        assert_eq!(named(key, &json!("/home/mia/weekend.png")), None, "{key}");
    }
    assert_eq!(named("image", &json!({ "name": "A cup of coffee" })), None);
    assert_eq!(named("images", &json!(3)), None);
}

/// The file of that name in the folder may be another one.
#[test]
fn a_file_that_is_in_the_call_has_a_name_and_no_place() {
    let inside = json!({ "filename": "weekend.png", "path": "/tmp/weekend.png", "data": "iVBORw0KGgo=" });
    assert_eq!(named("attachment", &inside), Some(Named { name: "weekend.png", place: None }));
    assert_eq!(named("image", &json!({ "name": "weekend.png" })), Some(Named { name: "weekend.png", place: None }));
}

#[test]
fn the_number_of_an_upload_is_told_from_a_count() {
    for (key, id) in [("media_ids", json!("m-1")), ("image", json!(183_764_552)), ("mediaId", json!(7)), ("photo", json!("183764552"))] {
        assert!(uploaded(key, &id).is_some(), "{key}: {id}");
    }
    for (key, value) in [("images", json!(3)), ("image", json!("weekend.png")), ("file_id", json!("f-1")), ("media", json!(true)), ("media_id", json!("a picture"))] {
        assert_eq!(uploaded(key, &value), None, "{key}: {value}");
    }
}

#[test]
fn a_picture_that_is_the_field_itself_is_noticed() {
    let bytes = "iVBORw0KGgo=".repeat(100);
    for value in [json!(bytes), json!("data:image/png;base64,iVBORw0KGgo="), json!({ "data": "iVBORw0KGgo=" })] {
        assert!(holds_bytes("image", &value));
        assert_eq!(named("image", &value), None);
    }
    for (key, value) in [("image", json!("A cup of coffee")), ("image_alt", json!(bytes)), ("caption", json!(bytes)), ("attachment", json!({ "data": "SGk=" }))] {
        assert!(!holds_bytes(key, &value), "{key}");
    }
}
