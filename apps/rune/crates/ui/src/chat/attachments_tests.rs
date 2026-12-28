//! Message attachments, reply images and the image viewer, drawn and pressed.

use std::cell::RefCell;
use std::rc::Rc;

use model::chat_media::{Attachment, ChatImage, ImageSource, Lightbox};
use rune::{Cx, El, Env, Image, Key, KeyEvent, Mods, Runtime, col};

use super::attachments::{OnImageOpen, Stands, media_blocks};
use super::picture::{Again, NOT_READ, Pictures};
use super::lightbox;
use crate::markdown::{ChatMedia, Hooks, Images, prose};

thread_local! {
    static PICTURE: Image = crate::test_image::png();
}

fn picture() -> Image {
    PICTURE.with(Clone::clone)
}

#[derive(Default)]
struct S {
    attachments: Vec<Attachment>,
    reply: Option<String>,
    /// The sources the image hook was asked for.
    asked: Rc<RefCell<Vec<String>>>,
    /// Sources the hook has a picture for.
    known: Vec<String>,
    /// The picture it has, instead of one that is 1×1.
    shown: Option<Image>,
    /// Sources that could not be read.
    failed: Vec<String>,
    viewer: Option<Lightbox>,
    downloads: usize,
}

fn image(name: &str, path: &str) -> ChatImage {
    ChatImage { name: name.into(), source: ImageSource::File(path.into()) }
}

fn opener() -> OnImageOpen<S> {
    Rc::new(|s: &mut S, set: Vec<ChatImage>, at: usize| s.viewer = Lightbox::open(set, at))
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let (asked, known) = (s.asked.clone(), s.known.clone());
    let shown = s.shown.clone();
    let images: Images = Rc::new(move |src: &str| {
        asked.borrow_mut().push(src.to_owned());
        known.iter().any(|k| k == src).then(|| shown.clone().unwrap_or_else(picture))
    });
    let open = opener();
    let failed = s.failed.clone();
    let again = Again::<S> {
        failed: Rc::new(move |src: &str| failed.iter().any(|k| k == src)),
        ask: Rc::new(|s: &mut S, src: &str| s.failed.retain(|k| k != src)),
    };
    let mut root = col().key("root").w_full().h_full();
    let from = Pictures { images: Some(&images), open: Some(&open), again: Some(&again), clips: None, phone: false };
    if let Some(block) = media_blocks(t, "m1", &s.attachments, from, Stands::Reply) {
        root = root.child(block);
    }
    if let Some(reply) = &s.reply {
        let hooks = Hooks::<S> { images: images.clone(), chat_media: Some(ChatMedia { open: open.clone(), again: None, cwd: Some("/w".into()), workspace: None, clips: None, mark: None, message_id: None }), ..Hooks::default() };
        root = root.child(prose(t, "reply", reply, false, &hooks));
    }
    let mut layer = Vec::new();
    if let Some(viewer) = &s.viewer {
        let shown = s.known.iter().any(|k| k == viewer.current().source.key()).then(picture);
        let actions = lightbox::Actions::<S> {
            close: Rc::new(|s: &mut S| s.viewer = None),
            lens: |s: &mut S| s.viewer.as_mut(),
            zoom_key: Rc::new(|_: &S, _: &KeyEvent| None),
            download: Rc::new(|s: &mut S, _tx: &mut rune::Tx| s.downloads += 1),
        };
        lightbox::view(t, viewer, shown, false, actions, &mut layer);
    }
    root.children(layer)
}

fn run(s: S) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (760.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..20 {
        rt.frame(1.0 / 30.0);
    }
}

fn find(rt: &Runtime<S>, pred: impl Fn(&rune::ElementInfo) -> bool) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| pred(e))
}

fn press_at(rt: &mut Runtime<S>, rect: [f32; 4]) {
    let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn press_label(rt: &mut Runtime<S>, label: &str) {
    let e = find(rt, |e| e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("{label} drawn"));
    press_at(rt, e.rect);
}

fn key(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn a_messages_images_are_tiles_that_open_one_viewer_for_the_set() {
    let attachments = vec![
        Attachment::Image(image("first.png", "/w/a.png")),
        Attachment::File { name: "main.rs".into(), mime: Some("text/x-rust".into()) },
        Attachment::Image(image("second.png", "/w/b.png")),
        Attachment::Text { name: "notes.md".into(), text: "# embedded".into() },
    ];
    let known = vec!["/w/a.png".to_owned(), "/w/b.png".to_owned()];
    let mut rt = run(S { attachments, known, ..S::default() });
    let tile = find(&rt, |e| e.label.as_deref() == Some("Open image: second.png")).expect("the second image is a button");
    assert_eq!((tile.rect[2], tile.rect[3]), (96.0, 96.0), "attachment tiles are 96 points");
    let card = find(&rt, |e| e.label.as_deref() == Some("main.rs")).expect("the file is a card");
    assert_eq!((card.rect[2], card.rect[3]), (96.0, 96.0));
    assert!(texts(&rt).contains(&"# embedded".to_owned()), "embedded text shows: {:?}", texts(&rt));
    press_at(&mut rt, tile.rect);
    let viewer = rt.state.viewer.clone().expect("the viewer opens");
    assert_eq!((viewer.index(), viewer.images.len()), (1, 2), "it opens at the pressed image of the message's images");
    assert!(texts(&rt).contains(&"2 / 2".to_owned()), "{:?}", texts(&rt));
}

#[test]
fn an_image_still_loading_shows_its_file_card_and_opens_nothing() {
    let mut rt = run(S { attachments: vec![Attachment::Image(image("shot.png", "/w/a.png"))], ..S::default() });
    assert_eq!(rt.state.asked.borrow().as_slice(), ["/w/a.png"], "the tile asks the cache by its source key");
    assert!(find(&rt, |e| e.label.as_deref() == Some("Open image: shot.png")).is_none());
    press_label(&mut rt, "shot.png");
    assert!(rt.state.viewer.is_none());
}

fn one(shape: Option<[u32; 2]>) -> S {
    let known = shape.map(|_| "/w/a.png".to_owned()).into_iter().collect();
    let shown = shape.map(|[w, h]| crate::test_image::png_sized(w, h));
    S { attachments: vec![Attachment::Image(image("shot.png", "/w/a.png"))], known, shown, ..S::default() }
}

fn keyed(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    find(rt, |e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

#[test]
fn a_picture_that_is_alone_keeps_its_height_when_it_comes() {
    assert_eq!(keyed(&run(one(None)), "m1-att0")[2..], [224.0, 168.0], "before it is here");
    let photo = run(one(Some([400, 300])));
    assert_eq!(keyed(&photo, "m1-att0")[2..], [224.0, 168.0]);
    assert_eq!(keyed(&run(one(Some([300, 400]))), "m1-att0")[2..], [126.0, 168.0]);
    let tiny = run(one(Some([20, 20])));
    let (place, shown) = (keyed(&tiny, "m1-att0"), keyed(&tiny, "m1-att0-picture"));
    assert_eq!((place[2..].to_vec(), shown[2..].to_vec()), (vec![96.0, 168.0], vec![20.0, 20.0]), "never blown up");
    assert_eq!([shown[0] - place[0], shown[1] - place[1]], [38.0, 38.0], "in the middle of a square at the words");
    let small = run(one(Some([160, 120])));
    let (place, tile) = (keyed(&small, "m1-att0"), keyed(&small, "m1-att0-tile"));
    assert_eq!((place[2..].to_vec(), tile), (vec![160.0, 168.0], [place[0], place[1], 160.0, 120.0]), "no ground above or below it");
}

#[test]
fn a_picture_that_cannot_be_read_says_so_and_a_press_asks_again() {
    let failed = || vec!["/w/a.png".to_owned()];
    let mut rt = run(S { failed: failed(), ..one(None) });
    assert!(texts(&rt).contains(&NOT_READ.to_owned()), "{:?}", texts(&rt));
    assert_eq!(keyed(&rt, "m1-att0")[2..], [224.0, 168.0], "as large as before");
    press_label(&mut rt, "shot.png. This picture can't be read right now. Try again");
    assert!(rt.state.failed.is_empty() && rt.state.viewer.is_none());
    assert!(!texts(&rt).contains(&NOT_READ.to_owned()), "it is on its way again");

    // Among others it says the same in its square.
    let other = Attachment::Image(image("b.png", "/w/b.png"));
    let mut two = S { failed: failed(), ..one(None) };
    two.attachments.push(other);
    let rt = run(two);
    assert!(texts(&rt).contains(&NOT_READ.to_owned()));
    assert_eq!(keyed(&rt, "m1-att0")[2..], [96.0, 96.0]);
}

#[test]
fn the_viewer_pages_with_arrows_and_buttons_and_closes_on_escape() {
    let set = vec![image("a.png", "/a.png"), image("b.png", "/b.png"), image("c.png", "/c.png")];
    let known = set.iter().map(|i| i.source.key().to_owned()).collect();
    let mut rt = run(S { viewer: Lightbox::open(set, 0), known, ..S::default() });
    assert!(texts(&rt).contains(&"1 / 3".to_owned()));
    press_label(&mut rt, "Previous image");
    assert_eq!(rt.state.viewer.as_ref().map(Lightbox::index), Some(0), "Previous does nothing at the first image");
    assert!(find(&rt, |e| e.label.as_deref() == Some("a.png") && e.role == "image").is_some(), "the image shows, named by its alt");
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.viewer.as_ref().map(Lightbox::index), Some(1), "ArrowRight pages forward");
    press_label(&mut rt, "Next image");
    assert_eq!(rt.state.viewer.as_ref().map(Lightbox::index), Some(2));
    assert!(texts(&rt).contains(&"3 / 3".to_owned()));
    key(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer.as_ref().map(Lightbox::index), Some(1), "ArrowLeft pages back");
    press_label(&mut rt, "Download b.png");
    assert_eq!(rt.state.downloads, 1, "Download saves the image shown");
    key(&mut rt, Key::Escape);
    assert!(rt.state.viewer.is_none(), "Escape closes the viewer");
}

#[test]
fn a_press_beside_the_image_closes_the_viewer() {
    let mut rt = run(S { viewer: Lightbox::open(vec![image("a.png", "/a.png")], 0), known: vec!["/a.png".into()], ..S::default() });
    assert!(!texts(&rt).iter().any(|t| t.contains(" / ")), "a single image has no counter");
    assert!(find(&rt, |e| e.label.as_deref() == Some("Next image")).is_none(), "nor paging");
    let stage = find(&rt, |e| e.key.as_deref().is_some_and(|k| k.starts_with("image-lightbox-stage"))).expect("stage");
    press_at(&mut rt, [stage.rect[0], stage.rect[1], 40.0, 40.0]);
    assert!(rt.state.viewer.is_none(), "a press on the stage beside the image closes it");
}

#[test]
fn close_closes_the_viewer() {
    let mut rt = run(S { viewer: Lightbox::open(vec![image("a.png", "/a.png")], 0), known: vec!["/a.png".into()], ..S::default() });
    press_label(&mut rt, "Close image");
    assert!(rt.state.viewer.is_none());
}

#[test]
fn a_reply_image_resolves_against_the_chat_folder_and_opens_the_viewer() {
    let mut rt = run(S { reply: Some("Here:\n\n![chart](out/plot.png)\n".into()), known: vec!["/w/out/plot.png".into()], ..S::default() });
    assert!(rt.state.asked.borrow().iter().any(|s| s == "/w/out/plot.png"), "asked: {:?}", rt.state.asked.borrow());
    press_label(&mut rt, "Open image: chart");
    let viewer = rt.state.viewer.clone().expect("the reply image opens the viewer");
    assert_eq!(viewer.current(), &image("chart", "/w/out/plot.png"));
}
