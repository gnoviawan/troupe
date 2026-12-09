use std::rc::Rc;

use model::chat_media::ChatImage;
use rune::{Cx, El, Env, Image, Runtime};
use theme::Tokens;

use super::super::{ChatMedia, Hooks, prose};
use super::{Piece, split};

/// A 1×1 PNG, the same fixture the attachment tiles decode.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3,
    134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn picture() -> Image {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let image = cache.load(PNG.to_vec());
    image.wait().expect("the fixture decodes");
    image
}

fn alts(src: &str) -> Vec<Vec<String>> {
    split(src)
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Gallery(items) => Some(items.into_iter().map(|item| item.alt).collect()),
            Piece::Text(_) => None,
        })
        .collect()
}

#[test]
fn four_images_on_one_line_are_one_strip() {
    let src = "Four avatars:\n\n![a](https://img.test/a.png) ![b](https://img.test/b.png) ![c](https://img.test/c.png) ![d](https://img.test/d.png)\n\nPick one.\n";
    assert_eq!(alts(src), vec![vec!["a", "b", "c", "d"]]);
}

#[test]
fn image_paragraphs_separated_by_blank_lines_are_one_strip() {
    let src = "![a](https://img.test/a.png)\n\n![b](https://img.test/b.png)\n\n![c](https://img.test/c.png)\n";
    assert_eq!(alts(src), vec![vec!["a", "b", "c"]]);
}

#[test]
fn text_between_images_keeps_them_inline() {
    let src = "![a](https://img.test/a.png)\n\nBetween\n\n![b](https://img.test/b.png)\n\nSee ![c](https://img.test/c.png) and ![d](https://img.test/d.png)\n";
    assert!(alts(src).is_empty(), "{:?}", alts(src));
}

#[test]
fn one_image_stays_a_picture() {
    let src = "Here:\n\n![solo](https://img.test/solo.png)\n";
    assert!(alts(src).is_empty());
}

#[test]
fn a_strip_lays_out_112_point_tiles_that_share_one_viewer() {
    struct S {
        viewer: Option<(usize, usize)>,
    }
    fn draw(_s: &S, _: &mut Cx<S>) -> El {
        let t: &'static Tokens = theme::tokens("termul", true);
        let shot = picture();
        let images = Rc::new(move |src: &str| {
            (src == "https://img.test/a.png" || src == "https://img.test/b.png")
                .then(|| shot.clone())
        });
        let hooks = Hooks {
            images,
            chat_media: Some(ChatMedia {
                open: Rc::new(|s: &mut S, images: Vec<ChatImage>, at| {
                    s.viewer = Some((at, images.len()))
                }),
                cwd: None,
                workspace: None,
                clips: None,
                mark: None,
                message_id: None,
            }),
            ..Hooks::default()
        };
        prose(
            t,
            "reply",
            "![a](https://img.test/a.png)\n\n![b](https://img.test/b.png)\n",
            false,
            &hooks,
        )
    }
    let mut rt = Runtime::new(
        S { viewer: None },
        draw,
        (760.0, 400.0),
        Env::new(true, 1.0),
    );
    for _ in 0..8 {
        rt.frame(1.0 / 30.0);
    }
    let group = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("2 images"))
        .expect("the strip");
    assert_eq!(group.role, "group");
    let tile = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Open image: b"))
        .expect("the second tile");
    assert_eq!((tile.rect[2], tile.rect[3]), (112.0, 112.0));
    let (x, y) = (tile.rect[0] + 4.0, tile.rect[1] + 4.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 30.0);
    assert_eq!(rt.state.viewer, Some((1, 2)));
}

#[test]
fn images_inside_a_quote_or_a_list_stay_there() {
    let quote = "> ![a](https://img.test/a.png)\n>\n> ![b](https://img.test/b.png)\n";
    let list = "- ![a](https://img.test/a.png)\n- ![b](https://img.test/b.png)\n";
    assert!(alts(quote).is_empty(), "a quote keeps its pictures");
    assert!(alts(list).is_empty(), "a list keeps its pictures");
}

#[test]
fn hidden_image_destinations_still_open_the_viewer() {
    struct S {
        viewer: Option<(usize, usize)>,
    }
    fn draw(_s: &S, _: &mut Cx<S>) -> El {
        let t: &'static Tokens = theme::tokens("termul", true);
        let shot = picture();
        let images = Rc::new(move |src: &str| {
            (src == "https://img.test/a.png" || src == "https://img.test/b.png")
                .then(|| shot.clone())
        });
        let chips: super::super::LinkChips = Rc::new(|_: &str, _: bool| None);
        let hooks = Hooks {
            images,
            link_chips: Some(chips),
            chat_media: Some(ChatMedia {
                open: Rc::new(|s: &mut S, images: Vec<ChatImage>, at| {
                    s.viewer = Some((at, images.len()))
                }),
                cwd: None,
                workspace: None,
                clips: None,
                mark: None,
                message_id: None,
            }),
            ..Hooks::default()
        };
        prose(
            t,
            "reply",
            "![a](https://img.test/a.png)\n\n![b](https://img.test/b.png)\n",
            false,
            &hooks,
        )
    }
    let mut rt = Runtime::new(
        S { viewer: None },
        draw,
        (760.0, 400.0),
        Env::new(true, 1.0),
    );
    for _ in 0..8 {
        rt.frame(1.0 / 30.0);
    }
    let tile = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Open image: b"))
        .expect("the chip prefix is unwrapped");
    let (x, y) = (tile.rect[0] + 4.0, tile.rect[1] + 4.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 30.0);
    assert_eq!(rt.state.viewer, Some((1, 2)));
}

#[test]
fn a_reference_before_the_images_still_links() {
    fn draw(_s: &(), _: &mut Cx<()>) -> El {
        let t: &'static Tokens = theme::tokens("termul", true);
        let hooks = Hooks {
            chat_media: Some(ChatMedia {
                open: Rc::new(|_: &mut (), _, _| {}),
                cwd: None,
                workspace: None,
                clips: None,
                mark: None,
                message_id: None,
            }),
            ..Hooks::default()
        };
        prose(
            t,
            "reply",
            "See [docs][d].\n\n![a](https://img.test/a.png)\n\n![b](https://img.test/b.png)\n\n[d]: https://guide.test/d\n",
            false,
            &hooks,
        )
    }
    let mut rt = Runtime::new((), draw, (760.0, 400.0), Env::new(true, 1.0));
    for _ in 0..4 {
        rt.frame(1.0 / 30.0);
    }
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        texts
            .iter()
            .any(|text| text.contains("docs") && !text.contains("[d]")),
        "{texts:?}"
    );
}

#[test]
fn a_video_breaks_the_run() {
    let src = "![a](https://img.test/a.png)\n\n![clip](https://img.test/clip.mp4)\n\n![b](https://img.test/b.png)\n";
    assert!(alts(src).is_empty());
}
