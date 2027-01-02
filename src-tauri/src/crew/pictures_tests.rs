#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pictures of members: what is kept of a file, what is refused, and how long
//! one stays. `web::ws::crew_pictures` has the requests.

use base64::engine::general_purpose::STANDARD;
use image::{Rgba, RgbaImage};
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::crew::model::CrewMemberEdit;
use crate::crew::{test_member, view_value};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn a_store() -> (TempDir, CrewStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ana"), None).unwrap();
    (dir, store)
}

/// A PNG of `side` pixels a side, in one colour.
fn png(width: u32, height: u32, red: u8) -> Vec<u8> {
    let pixels = RgbaImage::from_pixel(width, height, Rgba([red, 120, 40, 255]));
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    png
}

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let named = [kind.as_slice(), body].concat();
    let mut crc = flate2::Crc::new();
    crc.update(&named);
    let length = u32::try_from(body.len()).unwrap().to_be_bytes();
    [&length[..], &named, &crc.sum().to_be_bytes()].concat()
}

/// `png` with `extra` behind its first chunk, the header.
fn with(png: &[u8], extra: &[u8]) -> Vec<u8> {
    [&png[..33], extra, &png[33..]].concat()
}

fn add(store: &CrewStore, red: u8) -> String {
    store.add_picture(&STANDARD.encode(png(8, 8, red))).unwrap()
}

/// Ana as a client sends her, with `picture` when it knows the field.
fn sent(picture: Option<serde_json::Value>) -> CrewMemberEdit {
    let mut member = json!({
        "id": "ana", "name": "Ana", "avatar": "face2:fox.coral",
        "brain": { "agentId": "claude-acp" },
    });
    if let Some(picture) = picture {
        member["picture"] = picture;
    }
    serde_json::from_value(member).unwrap()
}

fn has(store: &CrewStore, mark: &str) -> bool {
    match store.picture(mark) {
        Ok(_) => true,
        Err(CrewError::UnknownPicture) => false,
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn only_the_pixels_of_a_picture_are_kept() {
    let (_dir, store) = a_store();
    let plain = png(8, 8, 200);
    let place = chunk(b"tEXt", b"Comment\0taken at 6.2S 106.8E");
    let camera = chunk(b"eXIf", b"MM\0\x2a\0\0\0\x08camera 4711");
    let behind = b"and a file behind it";
    let photo = [with(&plain, &[place, camera].concat()), behind.to_vec()].concat();

    let mark = store.add_picture(&STANDARD.encode(&photo)).unwrap();
    let kept = store.picture(&mark).unwrap();
    for secret in [&b"106.8E"[..], b"camera", b"behind"] {
        let is_in = |bytes: &[u8]| bytes.windows(secret.len()).any(|at| at == secret);
        assert!(is_in(&photo) && !is_in(&kept), "{secret:?}");
    }
    let pixels = image::load_from_memory(&kept).unwrap().into_rgba8();
    assert_eq!(pixels.dimensions(), (8, 8));
    assert_eq!(pixels.get_pixel(3, 3), &Rgba([200, 120, 40, 255]));
    // The same picture, whatever came with it, is there once.
    assert_eq!(store.add_picture(&STANDARD.encode(&plain)).unwrap(), mark);
    assert_eq!(fs::read_dir(&store.pictures.folder).unwrap().count(), 1);
}

#[test]
fn what_is_no_small_square_png_is_refused_and_not_stored() {
    let (_dir, store) = a_store();
    let header = |side: u32| {
        let sides = [side.to_be_bytes(), side.to_be_bytes()].concat();
        chunk(b"IHDR", &[sides, vec![8, 6, 0, 0, 0]].concat())
    };
    // 60,000 a side would be 14 GB of pixels.
    let huge = [PNG, &header(60_000), &chunk(b"IDAT", &[0; 9])].concat();
    let cut = png(64, 64, 1)[..60].to_vec();
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
    jpeg.extend([0; 64]);
    for (what, bytes) in [
        (
            "a page",
            b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
        ),
        ("a photo as it is", jpeg),
        (
            "a page that says it is a PNG",
            [PNG, b"<html><script>"].concat(),
        ),
        ("huge in pixels", huge),
        ("too many pixels", png(513, 513, 1)),
        ("not square", png(20, 10, 1)),
        ("half of one", cut),
        ("nothing", Vec::new()),
    ] {
        let refused = store.add_picture(&STANDARD.encode(bytes)).unwrap_err();
        assert_eq!(refused.code(), "VALIDATION_ERROR", "{what}");
    }
    let heavy = STANDARD.encode([PNG, &vec![0; MAX_BYTES]].concat());
    for data in [heavy.as_str(), "no base64!"] {
        assert_eq!(
            store.add_picture(data).unwrap_err().code(),
            "VALIDATION_ERROR"
        );
    }
    assert!(!store.pictures.folder.exists());
}

#[test]
fn a_client_that_knows_no_pictures_takes_none_away() {
    let (dir, store) = a_store();
    let mark = add(&store, 1);
    store.upsert_member(sent(Some(json!(mark))), None).unwrap();
    store.upsert_member(sent(None), None).unwrap();
    for store in [&store, &CrewStore::open(dir.path())] {
        let view = view_value(&store.view());
        assert_eq!(view["takesPictures"], true);
        assert_eq!(view["members"][0]["picture"], json!(mark));
        assert!(has(store, &mark));
    }

    store.upsert_member(sent(Some(json!(null))), None).unwrap();
    let ana = &view_value(&store.view())["members"][0];
    assert_eq!(
        (ana.get("picture"), &ana["avatar"]),
        (None, &json!("face2:fox.coral"))
    );
}

#[test]
fn a_member_gets_only_a_picture_that_is_here() {
    let (_dir, store) = a_store();
    for nowhere in ["0".repeat(64), "../crew.json".to_string(), String::new()] {
        let refused = store.upsert_member(sent(Some(json!(nowhere))), None);
        assert_eq!(refused.unwrap_err().code(), "not_found");
        assert!(!has(&store, &nowhere));
    }
    assert_eq!(
        store.state().members[0].name,
        "Member ana",
        "nothing was saved"
    );
}

#[test]
fn a_picture_goes_a_week_after_nobody_uses_it() {
    let (_dir, store) = a_store();
    let (old, new) = (add(&store, 1), add(&store, 2));
    store.upsert_member(sent(Some(json!(old))), None).unwrap();
    // It is long there when Ana gets another one, and that begins its week.
    let path = store.pictures.folder.join(&old);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - 30 * DAY).unwrap();
    store.upsert_member(sent(Some(json!(new))), None).unwrap();

    let tidy = |days: u32| {
        store
            .pictures
            .tidy(&store.state(), SystemTime::now() + days * DAY)
    };
    tidy(0);
    tidy(6);
    assert!(has(&store, &old) && has(&store, &new));
    tidy(8);
    assert!(!has(&store, &old) && has(&store, &new));
    assert_eq!(store.state().members[0].picture, Some(new));
}

#[test]
fn a_picture_begins_its_week_before_the_record_lets_go_of_it() {
    let (dir, store) = a_store();
    let old = add(&store, 1);
    store.upsert_member(sent(Some(json!(old))), None).unwrap();
    let file = store.pictures.folder.join(&old);
    let open = fs::File::options().write(true).open(&file).unwrap();
    open.set_modified(SystemTime::now() - 30 * DAY).unwrap();

    // The record cannot land, which is as far as a crash right before it gets.
    let record = dir.path().join(crate::crew::store::FILE_NAME);
    fs::remove_file(&record).unwrap();
    fs::create_dir(&record).unwrap();
    assert!(store.upsert_member(sent(Some(json!(null))), None).is_err());

    let age = fs::metadata(&file).unwrap().modified().unwrap().elapsed();
    assert!(age.unwrap() < DAY);
}

#[test]
fn who_left_keeps_the_picture_in_the_chats_that_stay() {
    let (_dir, store) = a_store();
    let mark = add(&store, 1);
    store.upsert_member(sent(Some(json!(mark))), None).unwrap();
    let hire = store.state().members[0].created_at;
    let ana = crate::crew::MemberId::parse("ana").unwrap();
    store.set_member_chat(&ana, hire, Some("chat-ana")).unwrap();
    store.let_go("ana").unwrap();

    store
        .pictures
        .tidy(&store.state(), SystemTime::now() + 30 * DAY);
    let kept = &view_value(&store.view())["retainedChats"][0];
    assert_eq!(
        (&kept["picture"], &kept["avatar"]),
        (&json!(mark), &json!("face2:fox.coral"))
    );
    assert!(has(&store, &mark));
}

#[test]
fn no_more_than_two_hundred_wait_unused() {
    let (_dir, store) = a_store();
    let used = add(&store, 0);
    store.upsert_member(sent(Some(json!(used))), None).unwrap();
    for at in 0..MAX_UNUSED {
        let file = store.pictures.folder.join(format!("{at:064x}"));
        fs::write(&file, "x").unwrap();
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(SystemTime::now() - DAY).unwrap();
    }
    let new = add(&store, 1);
    assert_eq!(
        fs::read_dir(&store.pictures.folder).unwrap().count(),
        MAX_UNUSED + 1
    );
    assert!(has(&store, &used) && has(&store, &new));
}

#[test]
fn a_new_picture_stays_beside_two_hundred_from_a_clock_that_was_ahead() {
    let (_dir, store) = a_store();
    fs::create_dir_all(&store.pictures.folder).unwrap();
    for at in 0..MAX_UNUSED {
        let file = store.pictures.folder.join(format!("{at:064x}"));
        fs::write(&file, "x").unwrap();
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(SystemTime::now() + DAY).unwrap();
    }
    // Its name sorts after all of theirs, as they are numbers with zeros before them.
    let new = add(&store, 1);
    assert!(has(&store, &new));
    let left = fs::read_dir(&store.pictures.folder).unwrap().count();
    assert_eq!(left, MAX_UNUSED);
}
