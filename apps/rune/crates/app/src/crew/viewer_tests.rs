use client::link::Status;
use model::crew::WorkspaceMode;
use model::crew_group_files as group_files;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use ui::composer::encode_query;
use ui::markdown::LinkTarget;

use super::*;
use crate::crew;
use crate::crew::about_scenes::HOME;
use crate::crew::viewer_scenes::INVOICE;
use crate::crew_rooms_tests::{rect, rest, says, update, update_in_place};
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// The rows of "Files Mia made", the newest first.
const INVOICES: &str = "crew-memory-made-1";
const TEMPLATES: &str = "crew-memory-made-3";
const STOREFRONT: &str = "crew-memory-made-4";

fn ready(mut s: State) -> State {
    s.session.status = Status::Live;
    s.session.host = Some(crate::host::Host::quiet());
    s
}

/// Mia's About page with her files.
fn about() -> State {
    let mut s = State::default();
    crew::about_memory_scene(&mut s);
    ready(s)
}

/// Her page, scrolled until the row `key` is in the middle of the window.
fn at_row(s: State, size: (f32, f32), key: &str) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    for _ in 0..60 {
        let [_, y, _, h] = rect(&rt, key);
        if y > 120.0 && y + h < size.1 - 100.0 {
            return rt;
        }
        rt.wheel(size.0 / 2.0 + 60.0, size.1 / 2.0, if y <= 120.0 { 60.0 } else { -60.0 });
        rest(&mut rt);
    }
    panic!("{key} does not come into the window at {size:?}");
}

fn path(name: &str) -> String {
    format!("{HOME}/{name}")
}

fn asked(rt: &Runtime<State>, route: &str, name: &str) -> usize {
    let url = format!("/fs/{route}?path={}", encode_query(&path(name)));
    rt.state.session.host.as_ref().expect("a host").asked(&url).len()
}

fn fetched(rt: &Runtime<State>, key: &str) -> usize {
    rt.state.session.host.as_ref().expect("a host").asked(key).len()
}

fn info(size: u64, changed: f64) -> Value {
    json!({"path": "x", "type": "file", "size": size, "modifiedAt": changed, "isBinary": false})
}

fn refused(code: &str, message: &str) -> HttpError {
    HttpError::Refused { status: 400, code: code.into(), message: message.into() }
}

fn answers(rt: &mut Runtime<State>, ask: Ask, result: Result<Value, HttpError>) {
    let ticket = rt.state.crew_ui.viewer.last;
    update_in_place(rt, |s| s.viewer_answered(ticket, ask, result));
}

fn reads(rt: &mut Runtime<State>, key: &str, result: Result<Vec<u8>, (String, String)>) {
    update_in_place(rt, |s| assert!(s.viewer_read(key, result).is_none(), "the viewer waited for it"));
}

fn tick(rt: &mut Runtime<State>, now: f64) {
    rt.update(move |s, tx| {
        s.now = now;
        s.viewer_tick(now, tx);
    });
    rest(rt);
}

fn stage(rt: &Runtime<State>) -> &Stage {
    &rt.state.crew_ui.viewer.open().expect("a file is open").stage
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rest(rt);
}

/// The templates of Mia, open with these words in them.
fn templates(size: (f32, f32), words: &str) -> Runtime<State> {
    let mut rt = at_row(about(), size, TEMPLATES);
    tap(&mut rt, TEMPLATES);
    answers(&mut rt, Ask::Look, Ok(info(40, 1_000.0)));
    answers(&mut rt, Ask::Words, Ok(json!({"content": words, "size": 40, "modifiedAt": 1_000.0})));
    rt
}

/// Her invoices, on their way.
fn invoices(size: (f32, f32)) -> Runtime<State> {
    let mut rt = at_row(about(), size, INVOICES);
    tap(&mut rt, INVOICES);
    answers(&mut rt, Ask::Look, Ok(info(3_400, 1_000.0)));
    rt
}

/// Polls until the PDF was parsed, which happens on a thread of its own.
fn opened(rt: &mut Runtime<State>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while matches!(stage(rt), Stage::Coming) {
        assert!(std::time::Instant::now() < until, "the file opens");
        tick(rt, 1.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A group whose person sent `name`.
fn group(name: &str) -> State {
    let mut s = State::default();
    crew::group_empty_scene(&mut s);
    let file = json!({"id": "f1", "name": name, "mimeType": "application/octet-stream", "size": 3});
    let entry = json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "at": 1, "text": "Hi", "mentions": [], "files": [file]});
    let page = json!({"groupId": "shop-team", "entries": [entry], "hasMore": false, "canTakeBack": true, "takesFiles": true});
    s.crew_room_watched("group:shop-team", &page, false);
    ready(s)
}

#[test]
fn a_file_a_teammate_made_opens_over_her_page_and_every_way_out_leads_back_to_the_same_place() {
    type Way = (&'static str, fn(&mut Runtime<State>));
    let ways: [Way; 4] = [
        ("Escape", |rt| press(rt, Key::Escape)),
        ("the X", |rt| tap(rt, "crew-viewer-close")),
        ("back", |rt| {
            update_in_place(rt, |s| assert!(s.close_top()));
        }),
        ("beside it", |rt| {
            rt.pointer_down(20.0, 450.0);
            rt.pointer_up(20.0, 450.0);
        }),
    ];
    for size in [DESKTOP, PHONE] {
        for (way, leave) in ways {
            if way == "beside it" && size == PHONE {
                continue;
            }
            let mut rt = at_row(about(), size, TEMPLATES);
            let before = rect(&rt, TEMPLATES);
            tap(&mut rt, TEMPLATES);
            assert!(present(&rt, "crew-viewer") && rt.state.in_crew(), "{way} at {size:?}");
            assert_eq!((asked(&rt, "info", "Reply templates.md"), asked(&rt, "read", "Reply templates.md")), (1, 0));
            answers(&mut rt, Ask::Look, Ok(info(40, 1_000.0)));
            assert_eq!(asked(&rt, "read", "Reply templates.md"), 1);
            answers(&mut rt, Ask::Words, Ok(json!({"content": "We close at **five**.", "size": 40, "modifiedAt": 1_000.0})));
            assert!(says(&rt, "We close at"), "{way} at {size:?}");

            leave(&mut rt);
            rest(&mut rt);
            assert!(!present(&rt, "crew-viewer") && rt.state.crew_ui.viewer.open().is_none(), "{way} at {size:?}");
            assert!(rt.state.crew_ui.about && rt.state.in_crew());
            assert_eq!(rect(&rt, TEMPLATES), before, "nothing under it moved: {way} at {size:?}");
            assert_eq!(rt.presented_focus_key(), Some(TEMPLATES), "{way} at {size:?}");
        }
    }
}

#[test]
fn in_code_her_files_open_in_code_as_before() {
    let mut s = about();
    s.crew.mode = WorkspaceMode::Code;
    s.open_file_link_in(Some("crew-mia"), None, "Reply templates.md");
    assert!(s.crew_ui.viewer.open().is_none() && !s.overlays.is_open(VIEWER));
    assert_eq!(s.session.chat.file_links.len(), 1, "Code looks for it itself");
}

#[test]
fn a_link_in_an_answer_opens_over_the_talk_in_a_chat_and_in_a_group() {
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    let own = crate::chat_view::hooks(&about(), Some("crew-mia")).on_link;
    let shared = crew::group_transcript::hooks(&about(), t, &crate::chat_cards::CardIn::Chat("crew-mia".into()), ui::type_::TEXT_SM).on_link;
    for open in [own, shared] {
        let mut rt = runtime_with(about(), DESKTOP);
        rt.update(move |s, tx| open(s, LinkTarget::File("Reply templates.md:3".into()), tx));
        rest(&mut rt);
        assert!(present(&rt, "crew-viewer") && rt.state.in_crew());
        assert_eq!(asked(&rt, "info", "Reply templates.md"), 1);
        assert_eq!(rt.state.crew_ui.viewer.open().map(|open| (open.file.name.as_str(), open.file.by.as_deref())), Some(("Reply templates.md", Some("Mia"))));
    }
}

#[test]
fn a_link_to_a_file_that_is_not_there_says_so_in_the_viewer_and_not_beside_the_page() {
    let mut rt = runtime_with(about(), PHONE);
    update(&mut rt, |s| s.open_file_link_in(Some("crew-mia"), None, "Invoice 9.pdf"));
    answers(&mut rt, Ask::Look, Err(refused("STAT_ERROR", "No such file or directory")));
    assert!(says(&rt, "This file is not in Mia's folder."));
    assert!(rt.state.toasts.visible().is_empty());
    assert!(!present(&rt, "crew-viewer-again") && !present(&rt, "crew-viewer-save"), "neither can help");
    // Nobody has to ask the computer about a place no link may lead to.
    update(&mut rt, |s| s.open_file_link_in(Some("crew-mia"), None, "/etc/hosts"));
    assert!(says(&rt, "This file is not in Mia's folder.") && matches!(stage(&rt), Stage::Not(Trouble::Missing)));
}

#[test]
fn a_file_of_a_group_opens_over_the_conversation() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(group("orders.csv"), size);
        rt.settle_all();
        tap(&mut rt, "crew-file-f1");
        let key = group_files::key("shop-team", "f1");
        assert!(present(&rt, "crew-viewer") && fetched(&rt, &key) == 1, "{size:?}");
        reads(&mut rt, &key, Ok(b"Pak Budi,4".to_vec()));
        assert!(says(&rt, "Pak Budi,4"), "{size:?}");
        press(&mut rt, Key::Escape);
        assert!(!says(&rt, "Pak Budi,4"), "nothing stays open under the message at {size:?}");
        assert_eq!(rt.presented_focus_key(), Some("crew-file-f1"));
    }
}

#[test]
fn what_nothing_here_shows_can_be_kept_where_the_computer_gives_its_bytes() {
    let mut rt = runtime_with(group("Price list.xlsx"), PHONE);
    rt.settle_all();
    tap(&mut rt, "crew-file-f1");
    let key = group_files::key("shop-team", "f1");
    assert!(says(&rt, "Troupe can't show this kind of file.") && fetched(&rt, &key) == 0, "nothing is read before it is wanted");
    tap(&mut rt, "crew-viewer-save");
    assert_eq!(fetched(&rt, &key), 1);
    update(&mut rt, |s| assert!(s.crew_made_read(&key, &Err(("NETWORK_ERROR".into(), String::new())))));
    assert!(is_told_not_saved(&rt));

    // The same kind in a teammate's folder: no route hands it over, so no button says it does.
    let mut rt = runtime_with(about(), PHONE);
    update(&mut rt, |s| s.open_file_link_in(Some("crew-mia"), None, "Price list.xlsx"));
    answers(&mut rt, Ask::Look, Ok(info(9_000, 1_000.0)));
    assert!(says(&rt, "It is in Mia's folder on your computer.") && !present(&rt, "crew-viewer-save"));
    // One that she made is handed over as that.
    update(&mut rt, |s| crew::viewer_scenes::made_by_mia(s, "Price list.xlsx"));
    tap(&mut rt, "crew-viewer-save");
    assert_eq!(fetched(&rt, "crew-made:made-price-list/-/a1"), 1);
    assert_eq!(fetched(&rt, &path("Price list.xlsx")), 0);
}

#[test]
fn what_cannot_be_shown_has_what_its_row_has_as_buttons() {
    crate::explorer_host_tests::install_openers();
    let made = model::crew_sources::Source::Made { id: "made-1".to_owned(), mark: "a1".to_owned(), item: None };
    let ways = ["crew-viewer-save", "crew-viewer-own-app", "crew-viewer-folder"];
    let drawn = |s: State, why: Trouble, size: (f32, f32)| {
        let mut rt = runtime_with(s, size);
        update(&mut rt, |s| {
            let file = Handed { path: Some(path("Invoice.pdf")), ..Handed::of(&made, "Invoice.pdf") };
            s.stand_viewer(file, Stage::Not(why), Since::Same);
        });
        rest(&mut rt);
        ways.map(|key| present(&rt, key))
    };
    let mut here = about();
    here.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    here.host_switcher.is_local_supervised = true;
    assert_eq!(drawn(here, Trouble::Password, DESKTOP), [true, true, true], "on the computer itself");
    assert_eq!(drawn(about(), Trouble::Password, PHONE), [true, false, false], "away from it");
    assert_eq!(drawn(about(), Trouble::TooBig, PHONE), [false, false, false], "a copy would have to come here");
}

fn is_told_not_saved(rt: &Runtime<State>) -> bool {
    rt.state.toasts.visible().iter().any(|toast| toast.title == "The file was not saved")
}

/// The name in the dialog that asks where to keep a file, once the app looked again.
fn asks_where(rt: &mut Runtime<State>) -> Option<String> {
    rt.update(|s, tx| {
        s.crew_made_tick(1.0, tx);
    });
    rest(rt);
    rt.file_dialog().and_then(|(_, options)| options.file_name.clone())
}

#[test]
fn a_copy_comes_also_when_the_viewer_is_closed_meanwhile() {
    let mut rt = runtime_with(group("Price list.xlsx"), PHONE);
    rt.settle_all();
    let key = group_files::key("shop-team", "f1");
    let wanted = |rt: &mut Runtime<State>| {
        tap(rt, "crew-file-f1");
        tap(rt, "crew-viewer-save");
        tap(rt, "crew-viewer-close");
        assert!(!present(rt, "crew-viewer"));
    };
    wanted(&mut rt);
    // One that is lost with the link says so, on whatever page.
    update(&mut rt, |s| s.crew_ui.made.relink());
    asks_where(&mut rt);
    assert!(is_told_not_saved(&rt));

    wanted(&mut rt);
    let other = row("9a").key();
    update(&mut rt, |s| {
        s.keep_copy(other.clone(), "Prices.csv");
        for key in [&key, &other] {
            assert!(s.crew_made_read(key, &Ok(b"PK".to_vec())));
        }
    });
    assert_eq!(asks_where(&mut rt).as_deref(), Some("Price list.xlsx"));
    assert_eq!(asks_where(&mut rt).as_deref(), Some("Price list.xlsx"), "the next one waits for the answer");
    rt.resolve_file_dialog(None).expect("a dialog is open");
    rest(&mut rt);
    assert_eq!(asks_where(&mut rt).as_deref(), Some("Prices.csv"));
}

#[test]
fn on_the_computer_itself_its_own_app_opens_what_nothing_here_shows() {
    crate::explorer_host_tests::install_openers();
    let mut s = about();
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    let mut rt = runtime_with(s, DESKTOP);
    update(&mut rt, |s| s.open_file_link_in(Some("crew-mia"), None, "Price list.xlsx"));
    assert!(!present(&rt, "crew-viewer"), "no frame comes up only to go");
    answers(&mut rt, Ask::Look, Ok(info(9_000, 1_000.0)));
    assert!(!present(&rt, "crew-viewer") && rt.state.crew_ui.viewer.open().is_none());
    // One that is gone has to be told of.
    update(&mut rt, |s| s.open_file_link_in(Some("crew-mia"), None, "Price list.xlsx"));
    answers(&mut rt, Ask::Look, Err(refused("STAT_ERROR", "")));
    assert!(present(&rt, "crew-viewer") && says(&rt, "This file is not in Mia's folder."));
}

#[test]
fn the_frame_has_its_size_before_the_file_is_here() {
    for size in [DESKTOP, PHONE] {
        let mut rt = at_row(about(), size, TEMPLATES);
        tap(&mut rt, TEMPLATES);
        rest(&mut rt);
        let places = |rt: &Runtime<State>| ["crew-viewer", "crew-viewer-name", "crew-viewer-save", "crew-viewer-close"].map(|key| rect(rt, key));
        let before = places(&rt);
        assert!(says(&rt, "Reply templates.md"));
        answers(&mut rt, Ask::Look, Ok(info(40, 1_000.0)));
        answers(&mut rt, Ask::Words, Ok(json!({"content": "one line", "size": 40, "modifiedAt": 1_000.0})));
        assert_eq!(places(&rt), before, "{size:?}");
    }
}

#[test]
fn a_read_that_fails_can_be_asked_again() {
    let mut rt = invoices(PHONE);
    let key = path("December invoices.pdf");
    assert_eq!(fetched(&rt, &key), 1);
    reads(&mut rt, &key, Err(("READ_ERROR".into(), "Permission denied".into())));
    assert!(says(&rt, "This file can't be read right now."));
    tap(&mut rt, "crew-viewer-again");
    assert!(matches!(stage(&rt), Stage::Coming) && asked(&rt, "info", "December invoices.pdf") == 2);
}

#[test]
fn a_file_that_is_too_big_is_not_asked_for() {
    let mut rt = at_row(about(), DESKTOP, INVOICES);
    tap(&mut rt, INVOICES);
    answers(&mut rt, Ask::Look, Ok(info(80 * 1024 * 1024, 1_000.0)));
    assert!(says(&rt, "This file is too big to bring here. It is in Mia's folder on your computer."));
    assert_eq!(fetched(&rt, &path("December invoices.pdf")), 0);
}

#[test]
fn a_file_that_is_only_called_pdf_is_not_drawn() {
    let mut rt = invoices(DESKTOP);
    let key = path("December invoices.pdf");
    reads(&mut rt, &key, Ok(b"MZ\x90\0".to_vec()));
    assert!(says(&rt, "It is called PDF, but it is something else."));
    tap(&mut rt, "crew-viewer-save");
    assert_eq!(fetched(&rt, &key), 2, "its bytes can be kept all the same");
}

#[test]
fn a_file_waits_for_the_connection_and_comes_with_it() {
    let mut rt = invoices(PHONE);
    update(&mut rt, |s| s.session.status = Status::Connecting);
    tick(&mut rt, 1.0);
    assert!(says(&rt, "No connection right now. The file comes when it is back."));
    assert!(!present(&rt, "crew-viewer-again"), "it asks by itself");
    update(&mut rt, |s| s.session.status = Status::Live);
    tick(&mut rt, 2.0);
    assert!(matches!(stage(&rt), Stage::Coming) && asked(&rt, "info", "December invoices.pdf") == 2);
}

#[test]
fn what_is_shown_stays_when_the_file_changes_until_the_new_one_is_wanted() {
    let mut rt = templates(PHONE, "The old words.");
    let text = rect(&rt, "crew-viewer-body");
    tick(&mut rt, 100.0);
    assert_eq!(asked(&rt, "info", "Reply templates.md"), 2, "it looks again");
    answers(&mut rt, Ask::Again, Ok(info(40, 1_000.0)));
    assert!(!present(&rt, "crew-viewer-changed"));
    answers(&mut rt, Ask::Again, Ok(info(52, 9_000.0)));
    assert!(says(&rt, "This file has changed since you opened it.") && says(&rt, "The old words."));
    assert_eq!(rect(&rt, "crew-viewer-body"), text, "the words stay where they are");
    tap(&mut rt, "crew-viewer-show-new");
    answers(&mut rt, Ask::Look, Ok(info(52, 9_000.0)));
    answers(&mut rt, Ask::Words, Ok(json!({"content": "The new words.", "size": 52, "modifiedAt": 9_000.0})));
    assert!(says(&rt, "The new words.") && !present(&rt, "crew-viewer-changed"));
}

#[test]
fn a_device_that_may_not_ask_reads_and_is_not_told_of_changes() {
    let mut rt = at_row(about(), PHONE, TEMPLATES);
    tap(&mut rt, TEMPLATES);
    answers(&mut rt, Ask::Look, Err(refused("FORBIDDEN", "")));
    assert_eq!(asked(&rt, "read", "Reply templates.md"), 1);
    answers(&mut rt, Ask::Look, Ok(json!({"content": "Hello", "size": 5, "modifiedAt": 1_000.0})));
    assert!(says(&rt, "Hello") && asked(&rt, "read", "Reply templates.md") == 1, "it was read once");
    tick(&mut rt, 100.0);
    answers(&mut rt, Ask::Again, Err(refused("FORBIDDEN", "")));
    tick(&mut rt, 200.0);
    assert_eq!(asked(&rt, "info", "Reply templates.md"), 2, "asked once more, and never again");
}

#[test]
fn an_answer_for_a_file_that_was_closed_is_dropped() {
    let mut rt = at_row(about(), DESKTOP, TEMPLATES);
    tap(&mut rt, TEMPLATES);
    let late = rt.state.crew_ui.viewer.last;
    press(&mut rt, Key::Escape);
    tap(&mut rt, INVOICES);
    update(&mut rt, |s| s.viewer_answered(late, Ask::Words, Ok(json!({"content": "Somebody else's words"}))));
    assert!(!says(&rt, "Somebody else's words") && matches!(stage(&rt), Stage::Coming));
}

#[test]
fn a_long_text_says_that_it_is_the_beginning() {
    let rt = templates(PHONE, &"One more line of words.\n\n".repeat(3_000));
    assert!(present(&rt, "crew-viewer-rest"));
    assert!(!present(&templates(PHONE, "All of it."), "crew-viewer-rest"));
}

#[test]
fn a_pdf_shows_its_pages_and_a_long_one_only_those_near_the_window() {
    for size in [DESKTOP, PHONE] {
        let mut rt = invoices(size);
        reads(&mut rt, &path("December invoices.pdf"), Ok(INVOICE.to_vec()));
        opened(&mut rt);
        assert!(says(&rt, "1 / 2") && present(&rt, "pdf-page-1"), "{size:?}");

        let mut rt = invoices(size);
        reads(&mut rt, &path("December invoices.pdf"), Ok(blank(40)));
        opened(&mut rt);
        let built = (1..=40).filter(|n| present(&rt, &format!("pdf-page-{n}"))).count();
        assert!(says(&rt, "1 / 40") && (1..=8).contains(&built), "{built} pages at {size:?}");
    }
}

/// A PDF of so many blank pages.
fn blank(pages: usize) -> Vec<u8> {
    let kids: Vec<String> = (0..pages).map(|n| format!("{} 0 R", n + 3)).collect();
    let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_owned(), format!("<< /Type /Pages /Kids [{}] /Count {pages} >>", kids.join(" "))];
    objects.extend((0..pages).map(|_| "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>".to_owned()));
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut starts = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        starts.push(out.len());
        out.extend(format!("{} 0 obj\n{object}\nendobj\n", n + 1).bytes());
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for start in starts {
        out.extend(format!("{start:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1).bytes());
    out
}

#[test]
fn a_picture_opens_in_the_picture_viewer_and_one_that_is_gone_is_told_of_here() {
    let mut s = about();
    s.session.chat.images = Some(crate::chat_images::ChatImages::new(std::sync::Arc::new(|| {})));
    let mut rt = at_row(s, PHONE, STOREFRONT);
    tap(&mut rt, STOREFRONT);
    assert!(rt.state.overlays.is_open(LIGHTBOX) && !present(&rt, "crew-viewer") && rt.state.in_crew());
    assert!(present(&rt, "crew-viewer-picture-coming"), "its name is there while it comes");
    let key = path("Storefront.png");
    update(&mut rt, |s| {
        let result = s.viewer_read(&key, Err(("NOT_FOUND".into(), String::new())));
        assert!(result.is_some(), "the store of the pictures hears of it too");
    });
    assert!(!rt.state.overlays.is_open(LIGHTBOX) && says(&rt, "This file is not in Mia's folder."));
}

#[test]
fn tab_stays_in_the_open_file() {
    let mut rt = templates(DESKTOP, "Some words.");
    let [left, top, wide, high] = rect(&rt, "crew-viewer");
    for _ in 0..12 {
        press(&mut rt, Key::Tab);
        let key = rt.presented_focus_key().expect("the focus is somewhere").to_owned();
        let [x, y, w, h] = rect(&rt, &key);
        assert!(x >= left && y >= top && x + w <= left + wide && y + h <= top + high, "{key} is not in the viewer");
    }
}

#[test]
fn another_page_takes_the_open_file_with_it() {
    let mut rt = templates(DESKTOP, "Some words.");
    update(&mut rt, |s| s.open_crew_member("bima"));
    tick(&mut rt, 1.0);
    assert!(!present(&rt, "crew-viewer") && !rt.state.overlays.is_open(VIEWER));
}

#[test]
fn on_the_narrowest_phone_the_ending_of_the_name_and_the_buttons_are_in_sight() {
    let mut s = State::default();
    crew::viewer_scenes::coming_scene(&mut s);
    let rt = runtime_with(s, (320.0, 640.0));
    let all = rt.elements();
    let name = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-viewer-name")).expect("the name");
    let save = rect(&rt, "crew-viewer-save");
    let close = rect(&rt, "crew-viewer-close");
    let [left, _, wide, _] = name.rect;
    // Its middle goes, and "…0412.pdf" needs about 80.
    assert!(name.text_cut && wide >= 100.0, "{:?} has no room for the ending", name.rect);
    assert!(left >= 0.0 && left + wide <= save[0], "{:?} beside {save:?}", name.rect);
    assert_eq!((save[2], close[2]), (44.0, 44.0));
    assert!(close[0] + close[2] <= 320.0);
}

/// The row of `name` under an answer of Mia, whose bytes are those of `mark`.
fn row(mark: &str) -> Source {
    Source::Made { id: "made-1".into(), mark: mark.into(), item: None }
}

#[test]
fn a_file_that_was_made_opens_by_its_ids_and_the_new_one_only_when_it_is_wanted() {
    let mut rt = runtime_with(about(), PHONE);
    let given = |mark: &str| Handed { by: Some("Mia".into()), ..Handed::of(&row(mark), "orders.csv") };
    let first = given("9a");
    update(&mut rt, |s| s.view_file(first));
    assert_eq!((fetched(&rt, &row("9a").key()), asked(&rt, "info", "orders.csv")), (1, 0), "nobody asks for a path");
    reads(&mut rt, &row("9a").key(), Ok(b"Pak Budi,4".to_vec()));
    assert!(says(&rt, "Pak Budi,4") && !present(&rt, "crew-viewer-changed"));

    let now = given("9b");
    update(&mut rt, |s| s.viewed_file_changed(&row("9a"), Some(now)));
    assert!(says(&rt, "Pak Budi,4") && says(&rt, "This file has changed since you opened it."));
    tap(&mut rt, "crew-viewer-show-new");
    reads(&mut rt, &row("9b").key(), Ok(b"Pak Budi,6".to_vec()));
    assert!(says(&rt, "Pak Budi,6") && !present(&rt, "crew-viewer-changed"));

    update(&mut rt, |s| s.viewed_file_changed(&row("9b"), None));
    assert!(says(&rt, "Pak Budi,6") && says(&rt, "This file is not there any more. You see it as it was."));
}

#[test]
fn a_file_that_is_another_one_by_now_is_not_shown_for_the_one_that_was_pressed() {
    let mut rt = runtime_with(about(), PHONE);
    update(&mut rt, |s| s.view_file(Handed::of(&row("9a"), "orders.csv")));
    reads(&mut rt, &row("9a").key(), Err(("CREW_FILE_CHANGED".into(), String::new())));
    assert!(says(&rt, "This file has changed since.") && !present(&rt, "crew-viewer-show-new"), "nobody told what it is now");
    update(&mut rt, |s| s.viewed_file_changed(&row("9a"), Some(Handed::of(&row("9b"), "orders.csv"))));
    tap(&mut rt, "crew-viewer-show-new");
    assert_eq!(fetched(&rt, &row("9b").key()), 1);
}

#[test]
fn a_file_that_came_back_is_there_again() {
    let mut rt = runtime_with(about(), PHONE);
    let given = |mark: &str| Handed::of(&row(mark), "orders.csv");
    let (first, again) = (given("9a"), given("9a"));
    update(&mut rt, |s| s.view_file(first));
    reads(&mut rt, &row("9a").key(), Ok(b"Pak Budi,4".to_vec()));
    update(&mut rt, |s| s.viewed_file_changed(&row("9a"), None));
    assert!(says(&rt, "This file is not there any more."));
    update(&mut rt, |s| s.viewed_file_changed(&row("9a"), Some(again)));
    assert!(says(&rt, "Pak Budi,4") && !present(&rt, "crew-viewer-changed"));

    // One that could not be read while it was away from its place is read now.
    let (first, again) = (given("9a"), given("9a"));
    update(&mut rt, |s| s.view_file(first));
    reads(&mut rt, &row("9a").key(), Err(("NOT_FOUND".into(), String::new())));
    assert!(says(&rt, "This file is not there."));
    update(&mut rt, |s| s.viewed_file_changed(&row("9a"), Some(again)));
    reads(&mut rt, &row("9a").key(), Ok(b"Pak Budi,4".to_vec()));
    assert!(says(&rt, "Pak Budi,4"));
}

#[test]
fn the_new_one_can_be_shown_whatever_kept_the_old_one_from_the_screen() {
    for code in ["NOT_FOUND", "CREW_FILE_AWAY", "READ_ERROR", "FILE_TOO_LARGE"] {
        let mut rt = runtime_with(about(), PHONE);
        update(&mut rt, |s| s.view_file(Handed::of(&row("9a"), "orders.csv")));
        reads(&mut rt, &row("9a").key(), Err((code.into(), String::new())));
        update(&mut rt, |s| s.viewed_file_changed(&row("9a"), Some(Handed::of(&row("9b"), "orders.csv"))));
        assert!(!present(&rt, "crew-viewer-again"), "{code}: only the new one is worth a press");
        tap(&mut rt, "crew-viewer-show-new");
        assert_eq!(fetched(&rt, &row("9b").key()), 1, "{code}");
    }
}

#[test]
fn a_made_file_that_is_too_long_to_show_is_not_fetched_before_a_copy_is_wanted() {
    let mut rt = runtime_with(about(), PHONE);
    let long = Handed { size: Some(30 * 1024 * 1024), ..Handed::of(&row("9a"), "orders.csv") };
    update(&mut rt, |s| s.view_file(long));
    assert!(says(&rt, "This file is too long to show here.") && fetched(&rt, &row("9a").key()) == 0);
    tap(&mut rt, "crew-viewer-save");
    assert_eq!(fetched(&rt, &row("9a").key()), 1);
}

#[test]
fn a_pdf_of_a_request_opens_in_code_too() {
    let mut s = about();
    s.crew.mode = WorkspaceMode::Code;
    let mut rt = runtime_with(s, DESKTOP);
    let source = Source::Asked { request: "r1".into(), file: "f1".into() };
    // The host hides a name that looks like a secret, and says what the file is.
    let file = Handed { kind: Some(Shown::Pdf), ..Handed::of(&source, "file") };
    update(&mut rt, |s| s.view_file(file));
    reads(&mut rt, &source.key(), Ok(INVOICE.to_vec()));
    opened(&mut rt);
    assert!(present(&rt, "crew-viewer") && says(&rt, "1 / 2"));
}

#[path = "viewer_kinds_tests.rs"]
mod kinds;
#[path = "viewer_picture_tests.rs"]
mod pictures;
