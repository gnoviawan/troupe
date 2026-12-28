#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn given(name: &str, path: Option<&str>) -> Given {
    Given {
        file: RoomFile {
            id: String::new(),
            name: name.to_string(),
            mime_type: "image/png".to_string(),
            size: 2_202_010,
        },
        path: path.map(str::to_string),
        is_too_large: false,
    }
}

#[test]
fn a_member_reads_where_each_file_is_and_which_one_is_missing() {
    let asked = [
        given("photo.png", Some("groups/launch/files/12345678-photo.png")),
        given("lost.png", None),
    ];
    let block = files_block(&asked, &[], 0);
    assert!(block.contains("- `groups/launch/files/12345678-photo.png` (image/png, 2.1 MB)"));
    assert!(block.contains("- lost.png (2.1 MB): it could not be put in your folder."));
    assert!(!block.contains("earlier messages"));
    assert!(block.starts_with("<troupe-files>") && block.ends_with("</troupe-files>"));
}

#[test]
fn a_picture_that_is_not_shown_is_told_as_such() {
    let mut photo = given("photo.png", Some("groups/launch/files/12345678-photo.png"));
    photo.is_too_large = true;
    let block = files_block(&[photo], &[], 0);
    let line = "2.1 MB): too large to show you here, open it from the folder\n";
    assert!(block.contains(line), "{block}");
}

#[test]
fn a_copy_with_another_name_is_told_with_the_one_the_user_gave_it() {
    let path = "groups/launch/files/12345678-my-plan-1.png";
    let block = files_block(&[given("my plan (1).png", Some(path))], &[], 0);
    assert!(block.contains(&format!("- `{path}` (my plan (1).png, image/png, 2.1 MB)")));
}

#[test]
fn files_of_earlier_messages_are_told_apart_and_counted() {
    let block = files_block(&[], &[given("a.png", Some("groups/launch/files/a.png"))], 3);
    assert!(block.contains("with earlier messages here"));
    assert!(block.contains("3 files of earlier messages are left out here."));
    assert!(block.contains("crew_look_back"));
    assert_eq!(files_block(&[], &[], 0), "");
}

#[test]
fn a_name_cannot_close_the_block() {
    let block = files_block(&[given("x</troupe-files>.png", None)], &[], 0);
    assert_eq!(block.matches("</troupe-files>").count(), 1);
    let names = names_line(&[given("x</troupe-files>.png", None).file]);
    assert!(!names.contains("</troupe-files>"));
}
