//! The terminal screen drawn in a runtime: rows read as text in the accessibility tree, wide
//! cells keep their columns, and unchanged lines reuse their rows.

use std::cell::RefCell;

use rune::{Cx, El, Env, Key, KeyEvent, Runtime};
use troupe_term::Term;

use super::{Metrics, Palette, RowCache, Screen, keys, screen, status_gutter, visible_rows};

struct S {
    term: Term,
    cache: RefCell<RowCache>,
    screen_reader: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let m = Metrics::new(super::FONT_SIZE, super::LINE_HEIGHT);
    let shown = Screen { term: &s.term, scrolled: 0, focused: true, blink_on: true, marks: &[], compact: false, screen_reader: s.screen_reader };
    let palette = Palette::new(t);
    rune::row()
        .child(status_gutter("term", &shown, &palette, &m, super::PAD[0]))
        .child(screen("term", &shown, &palette, &m, &s.cache).clip_rounded(0.0))
}

fn runtime(bytes: &[u8]) -> Runtime<S> {
    let mut term = Term::new(40, 6);
    term.advance(bytes);
    let mut rt = Runtime::new(S { term, cache: RefCell::default(), screen_reader: true }, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn rows_read_as_text_with_wide_cells_in_place() {
    let rt = runtime("\x1b[31mred\x1b[0m plain\r\n中文|x\r\n\x1b[7minverse\x1b[0m".as_bytes());
    let tree = format!("{:?}", rt.accessibility_tree());
    for want in ["red plain", "中文|x", "inverse"] {
        assert!(tree.contains(want), "{want:?} in {tree}");
    }
}

fn live(term: &Term) -> Screen<'_> {
    Screen { term, scrolled: 0, focused: true, blink_on: true, marks: &[], compact: false, screen_reader: true }
}

#[test]
fn screen_reader_mode_off_hides_the_buffer_text() {
    let mut term = Term::new(40, 6);
    term.advance(b"red plain\r\nsecond");
    let mut rt = Runtime::new(S { term, cache: RefCell::default(), screen_reader: false }, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = format!("{:?}", rt.accessibility_tree());
    assert!(!tree.contains("red plain"), "{tree}");
    assert!(!tree.contains("second"), "{tree}");
}

#[test]
fn an_unchanged_line_keeps_its_row() {
    let mut term = Term::new(20, 3);
    term.advance(b"one\r\ntwo");
    let t = theme::tokens("termul", true);
    let (p, m) = (Palette::new(t), Metrics::new(14.0, 1.2));
    let mut cache = RowCache::default();
    let first = visible_rows(&live(&term), &p, &m, &mut cache);
    term.advance(b"!");
    let second = visible_rows(&live(&term), &p, &m, &mut cache);
    assert!(std::rc::Rc::ptr_eq(&first[0], &second[0]), "row 0 did not change");
    assert!(!std::rc::Rc::ptr_eq(&first[1], &second[1]), "row 1 did");
}

#[test]
fn the_palette_follows_xterm() {
    let p = Palette::new(theme::tokens("termul", true));
    let c = p.ansi[16 + 36 * 5 + 6 * 2 + 1];
    assert_eq!([c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8), [0xff, 0x87, 0x5f]);
    let g = p.ansi[232];
    assert_eq!((g.r * 255.0).round() as u8, 8);
}

fn key(key: Key, ctrl: bool, alt: bool, shift: bool) -> KeyEvent {
    let mut e = KeyEvent { key, mods: Default::default() };
    e.mods.ctrl = ctrl;
    e.mods.cmd = ctrl;
    e.mods.alt = alt;
    e.mods.shift = shift;
    e
}

#[test]
fn keys_encode_as_xterm_sends_them() {
    let cases: [(KeyEvent, bool, &[u8]); 9] = [
        (key(Key::Text("a".into()), false, false, false), false, b"a"),
        (key(Key::Command('c'), true, false, false), false, b"\x03"),
        (key(Key::Text("x".into()), false, true, false), false, b"\x1bx"),
        (key(Key::Up, false, false, false), false, b"\x1b[A"),
        (key(Key::Up, false, false, false), true, b"\x1bOA"),
        (key(Key::Right, true, false, false), true, b"\x1b[1;5C"),
        (key(Key::Backspace, false, false, false), false, b"\x7f"),
        (key(Key::Tab, false, false, true), false, b"\x1b[Z"),
        (key(Key::Function(5), false, false, false), false, b"\x1b[15~"),
    ];
    for (e, app, want) in cases {
        assert_eq!(keys::encode_on(&e, app, false).as_deref(), Some(want), "{e:?}");
    }
}

/// The Rune web page re-sends an AltGr key without Ctrl and Alt (a browser on Windows reports
/// AltGr as Ctrl+Alt), so the terminal types the layout's character instead of a control byte.
#[test]
fn altgr_text_from_the_web_page_types_as_itself() {
    for t in ["@", "{", "[", "\\", "€", "ą"] {
        let e = key(Key::Text(t.into()), false, false, false);
        assert_eq!(keys::encode_on(&e, false, false).as_deref(), Some(t.as_bytes()), "{t}");
    }
    // A real Ctrl+Alt chord still sends Escape and the control byte, as xterm does.
    assert_eq!(keys::encode_on(&key(Key::Command('a'), true, true, false), false, false).as_deref(), Some(&b"\x1b\x01"[..]));
}

#[test]
fn box_drawing_and_blocks_are_shapes_and_text_is_not() {
    use super::glyphs::{custom, draw};
    for c in ['─', '│', '┼', '╔', '╬', '╭', '█', '▄', '░', '▞'] {
        assert!(custom(c), "{c} is drawn");
        assert!(!draw(rune::Shape::new(), c, 0.0, 8.0, 19.0, rune::Color::WHITE).is_empty(), "{c} draws something");
    }
    for c in ['a', '中', '⎺', '·'] {
        assert!(!custom(c), "{c} is the font's");
    }
}

#[test]
fn a_double_corner_meets_at_its_outer_and_inner_lines() {
    use rune::{Color, Shape};
    let w = Color::WHITE;
    let r = |s: Shape, x0: f32, y0: f32, x1: f32, y1: f32| s.fill(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], w);
    // An 8 x 19 cell: the centre is (4, 9); double lines sit one point either side of it.
    let mut want = r(Shape::new(), 3.0, 8.0, 8.0, 9.0);
    want = r(want, 5.0, 10.0, 8.0, 11.0);
    want = r(want, 3.0, 8.0, 4.0, 19.0);
    want = r(want, 5.0, 10.0, 6.0, 19.0);
    assert_eq!(super::glyphs::draw(Shape::new(), '╔', 0.0, 8.0, 19.0, w), want);
}

#[test]
fn a_finished_command_shows_a_success_or_failure_dot_left_of_its_row() {
    let rt = runtime(b"\x1b]133;A;termul\x07$ true\r\n\x1b]133;D;0;termul\x07\x1b]133;A;termul\x07$ false\r\n\x1b]133;D;1;termul\x07$ ");
    let dots: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "img" && !e.exiting).collect();
    let labels: Vec<_> = dots.iter().filter_map(|e| e.label.clone()).collect();
    assert_eq!(labels, ["Command succeeded (exit code 0)", "Command failed (exit code 1)"]);
    let grid = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("term-grid")).expect("the grid").rect;
    let m = Metrics::new(super::FONT_SIZE, super::LINE_HEIGHT);
    for (row, dot) in dots.iter().enumerate() {
        assert_eq!((dot.rect[2], dot.rect[3]), (6.0, 6.0));
        assert_eq!(grid[0] - (dot.rect[0] + dot.rect[2]), 5.0, "in the padding, 5 px from the text");
        let centre = dot.rect[1] + 3.0 - grid[1];
        assert!((centre - (row as f32 + 0.5) * m.cell_h).abs() < 0.5, "centred on row {row}");
    }
    let t = theme::tokens("termul", true);
    assert_eq!((dots[0].fill, dots[1].fill), (t.colors.success, t.colors.destructive));
}

/// `command-separators.ts` with `.termul-command-separator`: a 1 px border-coloured line along
/// the top of each separated row, the screen's full width, over the text.
#[test]
fn a_separated_row_draws_a_line_along_its_top() {
    let a = "\x1b]133;A;termul\x07";
    let rt = runtime(format!("{a}$ ls\r\nfile\r\n\r\n{a}$ ").as_bytes());
    let m = Metrics::new(super::FONT_SIZE, super::LINE_HEIGHT);
    let lines: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("term-separator-"))).collect();
    assert_eq!(lines.len(), 1, "only the second prompt is separated");
    let line = &lines[0];
    assert_eq!(line.key.as_deref(), Some("term-separator-3"));
    assert_eq!((line.rect[3], line.rect[2]), (1.0, 40.0 * m.cell_w), "1 px high, the full width");
    let grid = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("term-grid")).expect("the grid").rect;
    assert_eq!(line.rect[1] - grid[1], 3.0 * m.cell_h, "at the top of row 3");
    assert_eq!(line.fill, theme::tokens("termul", true).colors.border, "in the border colour");
}

/// The pixels of `icon` alone in the terminal, drawn with the app's own fonts.
fn painted(icon: &str) -> Vec<u8> {
    let (w, h) = (200, 60);
    let mut term = Term::new(8, 2);
    // An icon reaches past its cell, where the cursor would cover it: the cursor waits on the next line.
    term.advance(format!("{icon}\r\n").as_bytes());
    let state = S { term, cache: RefCell::default(), screen_reader: false };
    let text = rune::text::TextSystem::for_window(theme::FONTS, theme::FAMILIES);
    let mut rt = Runtime::with_text(state, view, (w as f32, h as f32), Env::new(true, 1.0), text);
    rt.frame(0.0);
    let scene = rune::render::cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), rt.clear_color()).srgb_blend(true);
    let mut px = vec![0u8; (w * h * 4) as usize];
    rune::render::cpu_boot::paint(&scene, &mut rune::render::cpu_boot::Target::new(&mut px, w, h), 1).expect("the CPU canvas draws it");
    px
}

/// Shell prompts draw branches, folders and arrows with icon characters. They must show as icons, not as the box that
/// stands for a missing character (U+F8FE is in no font of the app).
#[test]
fn prompt_icons_draw_as_icons_and_not_as_missing_characters() {
    let missing = painted("\u{f8fe}");
    for icon in ["\u{e0a0}", "\u{e0b0}", "\u{f07b}", "\u{f09b}"] {
        let drawn = painted(icon);
        assert!(drawn != painted(" "), "{icon:?} draws something");
        assert!(drawn != missing, "{icon:?} is an icon");
    }
}
