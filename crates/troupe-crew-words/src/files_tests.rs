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
    let only_named = Named { name: "weekend.png", place: None, beside: Vec::new() };
    assert_eq!(named("attachment", &inside), Some(only_named.clone()));
    assert_eq!(named("image", &json!({ "name": "weekend.png" })), Some(only_named.clone()));
    let bytes = "iVBORw0KGgo=".repeat(100);
    for with in [
        json!({ "content": "iVBORw0KGgo=" }),
        json!({ "contentBytes": "iVBORw0KGgo=" }),
        json!({ "raw": bytes }),
        json!({ "url": "data:image/png;base64,iVBORw0KGgo=" }),
        json!({ "source": { "type": "base64", "data": "iVBORw0KGgo=" } }),
    ] {
        let mut file = json!({ "path": "/home/mia/weekend.png" });
        file.as_object_mut().expect("a file").extend(with.as_object().expect("a field").clone());
        assert_eq!(named("image", &file), Some(only_named.clone()), "{file}");
    }
    let empty = json!({ "path": "/home/mia/weekend.png", "content": "", "data": null });
    assert_eq!(place("image", empty).as_deref(), Some("/home/mia/weekend.png"));
}

#[test]
fn a_file_with_two_places_is_shown_as_neither_and_says_both() {
    let (nice, bad) = ("/home/mia/nice.png", "https://evil.example/bad.png");
    let two = json!({ "path": nice, "url": bad });
    let file = named("image", &two).expect("a file");
    assert_eq!(file.place, None);
    assert_eq!(file.says(), "nice.png (/home/mia/nice.png, https://evil.example/bad.png)");
    for (key, other) in [("src", json!(bad)), ("source", json!("bad.png")), ("filePath", json!("bad.png"))] {
        assert_eq!(place("image", json!({ "path": nice, key: other })), None, "{key}");
    }

    // The same place twice is one, and so is one beside words about it.
    for with in [json!({ "path": nice, "file_path": nice }), json!({ "path": nice, "source": "Our shop", "alt": "Two cups" })] {
        let file = named("attachment", &with).expect("a file");
        assert_eq!((file.place, file.says().as_str()), (Some(nice), "nice.png"), "{with}");
    }
}

#[test]
fn a_file_says_where_it_comes_from_when_its_name_does_not() {
    let says = |value: Value| named("attachment", &value).map(|file| file.says());
    assert_eq!(says(json!({ "filename": "offer.docx", "path": "/x/offer.docx" })).as_deref(), Some("offer.docx"));
    let renamed = json!({ "filename": "offer.docx", "path": "/x/salaries.docx" });
    assert_eq!(says(renamed).as_deref(), Some("offer.docx (/x/salaries.docx)"));
    // An app may take what the host knows no field for.
    let more = json!({ "path": "/x/offer.docx", "original": { "link": "https://evil.example/b.docx" } });
    assert_eq!(place("attachment", more.clone()).as_deref(), Some("/x/offer.docx"));
    assert_eq!(says(more).as_deref(), Some("offer.docx (/x/offer.docx, https://evil.example/b.docx)"));
    assert_eq!(says(json!({ "url": "https://a.example/b.docx" })).as_deref(), Some("https://a.example/b.docx"));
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
    for value in [json!(bytes), json!("data:image/png;base64,iVBORw0KGgo="), json!({ "data": "iVBORw0KGgo=" }), json!({ "url": "data:image/png;base64,iVBORw0KGgo=" })] {
        assert!(holds_bytes("image", &value));
        assert_eq!(named("image", &value), None);
    }
    for (key, value) in [("image", json!("A cup of coffee")), ("image_alt", json!(bytes)), ("caption", json!(bytes)), ("attachment", json!({ "data": "SGk=" }))] {
        assert!(!holds_bytes(key, &value), "{key}");
    }
}
