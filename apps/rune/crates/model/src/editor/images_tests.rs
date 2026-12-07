use super::{Source, inside, resolve};

const FILE: &str = "/root/game/docs/workflow.md";
const ROOT: Option<&str> = Some("/root/game");

fn file(path: &str) -> Source {
    Source::File(path.to_owned())
}

#[test]
fn a_relative_image_reads_from_the_open_files_folder() {
    assert_eq!(resolve("assets/guide.png", FILE, ROOT), file("/root/game/docs/assets/guide.png"));
    assert_eq!(resolve("./assets/guide.png", FILE, ROOT), file("/root/game/docs/assets/guide.png"));
    assert_eq!(resolve("../art/tree.png", FILE, ROOT), file("/root/game/art/tree.png"));
    assert_eq!(resolve("my%20shot.png", FILE, ROOT), file("/root/game/docs/my shot.png"));
}

#[test]
fn absolute_paths_and_file_urls_inside_the_project_read() {
    assert_eq!(resolve("/root/game/a.png", FILE, ROOT), file("/root/game/a.png"));
    assert_eq!(resolve("file:///root/game/b.png", FILE, ROOT), file("/root/game/b.png"));
    assert_eq!(resolve("C:\\proj\\img\\x.png", "C:\\proj\\README.md", Some("C:\\proj")), file("C:/proj/img/x.png"));
    assert_eq!(resolve("file:///C:/proj/y.png", "C:/proj/README.md", Some("c:/proj")), file("C:/proj/y.png"));
}

#[test]
fn nothing_outside_the_project_is_read() {
    assert_eq!(resolve("../../secret.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("../../../../../../etc/x.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("/etc/passwd", FILE, ROOT), Source::None);
    assert_eq!(resolve("file:///tmp/shot.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("/root/gamer/x.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("%2e%2e/%2e%2e/x.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("assets/a.png", FILE, None), Source::None);
}

#[test]
fn shares_other_schemes_and_bad_escapes_read_nothing() {
    assert_eq!(resolve("//host/x.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("\\\\server\\share\\x.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("file://server/share/x.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("ftp://x/y.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("bad%zzescape.png", FILE, ROOT), Source::None);
    assert_eq!(resolve("  ", FILE, ROOT), Source::None);
}

#[test]
fn data_and_web_sources_are_told_apart() {
    assert_eq!(resolve("data:image/png;base64,AAAA", FILE, ROOT), Source::Data);
    assert_eq!(resolve("https://img.example/build.svg", FILE, ROOT), Source::Web);
    assert_eq!(resolve("HTTP://img.example/a.png", FILE, ROOT), Source::Web);
}

#[test]
fn a_file_at_the_filesystem_root_resolves_its_neighbours() {
    assert_eq!(resolve("logo.png", "/README.md", Some("/")), file("/logo.png"));
}

#[test]
fn inside_compares_whole_segments() {
    assert!(inside("/root/game", "/root/game/"));
    assert!(inside("/root/game/x", "/root/game"));
    assert!(!inside("/root/gamex", "/root/game"));
    assert!(inside("/anything", "/"));
}

#[test]
fn a_short_non_ascii_name_does_not_split_a_character() {
    assert_eq!(resolve("图片示例.png", FILE, ROOT), file("/root/game/docs/图片示例.png"));
    assert_eq!(resolve("été.png", FILE, ROOT), file("/root/game/docs/été.png"));
}

#[test]
fn a_tilde_is_a_folder_name_as_in_react() {
    // `resolveLocalImagePath` does not expand `~`; it is a folder beside the open file.
    assert_eq!(resolve("~/guide.png", FILE, ROOT), file("/root/game/docs/~/guide.png"));
}
