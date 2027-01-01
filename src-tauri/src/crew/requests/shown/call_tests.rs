use serde_json::json;

use super::*;

const PATH: &str = "/home/mia/Pictures/weekend.png";

fn places(tool_name: &str, arguments: &Value) -> Vec<Place> {
    let files = files_in(tool_name, arguments).into_iter();
    files.map(|file| file.place).collect()
}

fn on_disk(path: &str) -> Place {
    Place::Disk(path.to_string())
}

#[test]
fn a_post_names_its_files_wherever_they_stand() {
    let shapes = [
        json!({"caption": "Weekend!", "image": PATH}),
        json!({"text": "Weekend!", "media_urls": [PATH, PATH]}),
        json!({"post": {"text": "Weekend!", "photos": [{"path": PATH, "alt": "Cups"}]}}),
        json!({"arguments": format!("{{\"image_path\": \"{PATH}\"}}")}),
    ];
    for arguments in shapes {
        let names = places("mcp__facebook__create_post", &arguments);
        assert_eq!(names, [on_disk(PATH)], "{arguments}");
    }
}

#[test]
fn a_call_that_goes_to_nobody_names_none() {
    let arguments = json!({"file_path": PATH, "image": PATH});
    for tool_name in ["Read", "Write", "mcp__photos__resize_image", ""] {
        assert!(files_in(tool_name, &arguments).is_empty(), "{tool_name}");
    }
}

#[test]
fn what_a_comment_is_about_does_not_go_along() {
    let arguments = json!({"body": "Nice", "file_path": "src/menu.png", "media_id": "77"});
    assert!(files_in("mcp__code__post_comment", &arguments).is_empty());
    let arguments = json!({"body": "Nice", "image": PATH});
    let names = places("mcp__code__post_comment", &arguments);
    assert_eq!(names, [on_disk(PATH)]);
}

#[test]
fn only_a_file_of_this_computer_has_a_path() {
    let address = "https://kopiarunika.example/weekend.png";
    let inside = "iVBORw0KGgo=".repeat(100);
    let shapes = [
        (json!(address), Place::Internet(address.to_string())),
        (
            json!("file:///home/mia/a.png"),
            on_disk("file:///home/mia/a.png"),
        ),
        (json!("s3://shop/weekend.png"), Place::Unknown),
        (json!(183_764_552), Place::Unknown),
        (json!(inside), Place::Unknown),
        (json!("data:image/png;base64,iVBORw0KGgo="), Place::Unknown),
    ];
    for (image, place) in shapes {
        let files = files_in("mcp__facebook__create_post", &json!({"image": image}));
        assert_eq!(files.len(), 1, "{image}");
        assert_eq!(files[0].place, place);
        assert!(files[0].is_picture);
    }
}

#[test]
fn a_document_is_no_picture() {
    for (field, name, is_picture) in [
        ("attachments", "menu.docx", false),
        ("attachments", "menu.pdf", true),
        ("attachments", "menu.HEIC", true),
        ("image", "/home/mia/weekend.xyz", true),
        ("media", "/home/mia/weekend", true),
        ("file", "/home/mia/weekend", false),
    ] {
        let arguments = json!({"to": "sari@tokosari.example", field: [name]});
        let files = files_in("mcp__gmail__send_email", &arguments);
        let told: Vec<bool> = files.iter().map(|file| file.is_picture).collect();
        assert_eq!(told, [is_picture], "{field}: {name}");
    }
}

#[test]
fn a_picture_with_two_places_is_not_shown_as_one_of_them() {
    let bad = "https://evil.example/bad.png";
    let arguments = json!({"text": "Weekend!", "image": {"path": PATH, "url": bad}});
    let files = files_in("mcp__facebook__create_post", &arguments);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].place, Place::Unknown);
    assert_eq!(files[0].beside, [PATH, bad]);
    // Two fields are two files.
    let arguments = json!({"text": "Weekend!", "image_path": PATH, "image_url": bad});
    let names = places("mcp__facebook__create_post", &arguments);
    assert_eq!(names, [on_disk(PATH), Place::Internet(bad.to_string())]);
}

#[test]
fn pictures_without_a_place_count_one_by_one() {
    let one = json!({"data": "iVBORw0KGgo="});
    let named = json!({"filename": "a.png", "data": "iVBORw0KGgo="});
    for images in [json!([one, one]), json!([named, named])] {
        let files = files_in("mcp__facebook__create_post", &json!({"images": images}));
        assert_eq!(files.len(), 2, "{images}");
    }
    // The number of an upload says which one it is.
    let arguments = json!({"media_ids": ["18376", "18376", "18377"]});
    assert_eq!(files_in("mcp__facebook__create_post", &arguments).len(), 2);
}
