//! Clicks beside characters of several code points: the caret goes where the pointer is, and is
//! drawn there.

use model::editor::{Event, Read, sha256_hex};
use rune::{El, Env, Runtime};

use super::Editors;
use super::view::{PAD_LEFT, advance, caret_key};

const PATH: &str = "/p/a.txt";

fn view(s: &Editors, _cx: &mut rune::Cx<Editors>) -> El {
    super::view(s, |e| e, |e| e, theme::tokens("termul", true), PATH).unwrap_or_else(rune::el)
}

fn open(text: &str) -> Runtime<Editors> {
    let mut editors = Editors::default();
    editors.open(PATH, None);
    let read = Read { content: text.to_owned(), modified_at: 1.0, content_hash: Some(sha256_hex(text)) };
    editors.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    let mut rt = Runtime::new(editors, view, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

#[test]
fn a_click_puts_the_caret_where_it_is_drawn() {
    // Four columns: an accented letter, a family, a flag and a letter.
    let text = "e\u{301}👨\u{200d}👩\u{200d}👧🇮🇩x";
    let mut rt = open(text);
    let key = caret_key(PATH, 0);
    let line = rt.elements().iter().filter(|e| e.key.as_deref() == Some(key.as_str())).map(|e| e.rect).last().expect("the line");
    for (column, at) in [0, 2, 7, 9, 10].into_iter().enumerate() {
        let x = line[0] + PAD_LEFT + column as f32 * advance();
        rt.pointer_down(x + 1.0, line[1] + 5.0);
        rt.pointer_up(x + 1.0, line[1] + 5.0);
        rt.frame(1.0 + column as f64);
        rt.frame(1.5 + column as f64);
        assert_eq!(rt.state.docs.docs[PATH].editor.selection().range(), at..at, "a click at column {column}");
        let carets = rt.elements().iter().filter(|e| (e.rect[2] - 2.0).abs() < 0.01 && (e.rect[0] - x).abs() < 0.6).count();
        assert!(carets > 0, "the caret is drawn at column {column}");
    }
}

#[test]
fn two_clicks_select_a_word_and_three_a_line() {
    let mut rt = open("let word = 1;\nend");
    let key = caret_key(PATH, 0);
    let line = rt.elements().iter().filter(|e| e.key.as_deref() == Some(key.as_str())).map(|e| e.rect).last().expect("the line");
    let (x, y) = (line[0] + PAD_LEFT + 5.0 * advance(), line[1] + 5.0);
    for want in [5..5, 4..8, 0..14] {
        rt.pointer_down(x + 1.0, y);
        rt.pointer_up(x + 1.0, y);
        rt.frame(0.1);
        assert_eq!(rt.state.docs.docs[PATH].editor.selection().range(), want);
    }
}
