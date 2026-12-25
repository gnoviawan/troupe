//! The text field menu: a right-click on a field opens Copy, Cut, Paste and Select All with
//! React's enabled states, and each row acts on that field.

use rune::{El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, TextStyle, col, text_input};

use super::FieldMenu;

#[derive(Default)]
struct State {
    field: TextEdit,
    secret: TextEdit,
}

fn view(s: &State, _: &mut rune::Cx<State>) -> El {
    let t = theme::tokens("termul", true);
    let page = col()
        .padding(40.0)
        .gap(20.0)
        .child(
            text_input(&s.field, TextStyle::new(14.0, 400.0))
                .key("field")
                .size(300.0, 30.0)
                .on_edit_menu(|s: &mut State| &mut s.field),
        )
        .child(
            text_input(&s.secret, TextStyle::new(14.0, 400.0))
                .key("secret")
                .size(300.0, 30.0)
                .on_edit_menu(|s: &mut State| &mut s.secret),
        );
    let mut layer = Vec::new();
    super::build::<State>(t, &mut layer);
    crate::overlay::root(page, layer)
}

fn runtime(text: &str) -> (Runtime<State>, rune::clipboard::MemoryClipboard) {
    super::close();
    let secret = TextEdit::new("hunter2").secure();
    let state = State { field: TextEdit::new(text), secret };
    let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.frame(0.0);
    rt.frame(0.016);
    (rt, clipboard)
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

fn item(rt: &Runtime<State>, name: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "menuitem" && e.label.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no {name} row"))
}

fn pick(rt: &mut Runtime<State>, name: &str) {
    let key = item(rt, name).key.expect("keyed row");
    let (x, y) = rt.find(&key).expect("row on screen");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

fn menu_open(rt: &Runtime<State>) -> bool {
    rt.find(&format!("{}-menu", super::MENU)).is_some()
}

#[test]
fn a_right_click_on_a_field_opens_copy_cut_paste_and_select_all() {
    let (mut rt, _) = runtime("hello world");
    right_click(&mut rt, "field");
    assert!(menu_open(&rt), "the menu opens at the press");
    let names: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "menuitem")
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(names, ["Copy", "Cut", "Paste", "Select All"]);
    // No selection: Copy and Cut are off, Paste and Select All are on.
    assert!(!item(&rt, "Copy").focusable && !item(&rt, "Cut").focusable);
    assert!(item(&rt, "Paste").focusable && item(&rt, "Select All").focusable);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!menu_open(&rt), "Escape closes it");
}

#[test]
fn select_all_then_copy_and_cut_act_on_the_field() {
    let (mut rt, clipboard) = runtime("hello world");
    right_click(&mut rt, "field");
    pick(&mut rt, "Select All");
    assert!(!menu_open(&rt), "a row closes the menu");
    assert_eq!(rt.state.field.range(), (0, 11));

    right_click(&mut rt, "field");
    assert!(item(&rt, "Copy").focusable, "a selection turns Copy on");
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("hello world"));
    assert_eq!(rt.state.field.text, "hello world", "Copy leaves the text");

    rt.update(|s, _| s.field.set_selection(0, 6));
    rt.frame(0.016);
    right_click(&mut rt, "field");
    pick(&mut rt, "Cut");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("hello "));
    assert_eq!(rt.state.field.text, "world");
}

#[test]
fn paste_inserts_the_clipboard_text_at_the_caret() {
    let (mut rt, clipboard) = runtime("world");
    clipboard.set_text("hello ");
    rt.update(|s, _| s.field.set_caret(0));
    rt.frame(0.016);
    right_click(&mut rt, "field");
    pick(&mut rt, "Paste");
    // The clipboard answers on a later frame; the field's own paste runs then.
    for i in 1..=4 {
        rt.frame(0.032 + 0.016 * f64::from(i));
    }
    assert_eq!(rt.state.field.text, "hello world");
}

#[test]
fn a_password_field_copies_and_cuts_nothing() {
    let (mut rt, _) = runtime("x");
    rt.update(|s, _| {
        let end = s.secret.text.len();
        s.secret.set_selection(0, end);
    });
    rt.frame(0.016);
    right_click(&mut rt, "secret");
    assert!(!item(&rt, "Copy").focusable && !item(&rt, "Cut").focusable);
}


#[test]
fn a_field_without_a_key_opens_no_menu() {
    fn bare(s: &State, _: &mut rune::Cx<State>) -> El {
        let t = theme::tokens("termul", true);
        let page = col().padding(40.0).child(
            text_input(&s.field, TextStyle::new(14.0, 400.0)).size(300.0, 30.0).on_edit_menu(|s: &mut State| &mut s.field),
        );
        let mut layer = Vec::new();
        super::build::<State>(t, &mut layer);
        crate::overlay::root(page, layer)
    }
    super::close();
    let mut rt = Runtime::new(State { field: TextEdit::new("x"), secret: TextEdit::new("") }, bare, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt.secondary_down(100.0, 55.0);
    rt.secondary_up(100.0, 55.0);
    for i in 1..=3 {
        rt.frame(0.016 * f64::from(i));
    }
    assert!(!menu_open(&rt), "a menu whose rows could not act stays closed");
    assert!(!super::is_open());
}

/// The Menu key opens the menu on the focused field, though its press point is the field's
/// bottom edge, where a hit test would find what lies below it.
#[test]
fn the_menu_key_opens_the_menu_on_the_focused_field() {
    let (mut rt, _) = runtime("hello world");
    let (x, y) = rt.find("field").expect("the field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.key(KeyEvent { key: Key::ContextMenu, mods: Mods::default() });
    rt.frame(0.032);
    rt.frame(0.048);
    assert!(menu_open(&rt), "the Menu key opens it");
    pick(&mut rt, "Select All");
    assert_eq!(rt.state.field.range(), (0, 11));
    assert_eq!(rt.state.secret.text, "hunter2", "the field below is untouched");
}


/// Two windows of the desktop app run on one thread: the menu belongs to the one it opened in.
#[test]
fn a_menu_open_in_one_window_is_not_open_in_another() {
    let (mut rt, _) = runtime("hello world");
    rt.set_window_key(Some("chat"));
    let (x, y) = rt.find("field").expect("the field");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    for i in 1..=3 {
        rt.frame(0.016 * f64::from(i));
    }
    crate::window::enter(Some("main"));
    assert!(!super::is_open(), "the main window has no menu");
    super::close();
    crate::window::enter(Some("chat"));
    assert!(super::is_open(), "and does not close the other's");
    crate::window::enter(None);
}

#[test]
fn a_row_left_from_before_another_window_opened_its_menu_does_nothing() {
    let (mut rt, _) = runtime("hello world");
    right_click(&mut rt, "field");
    let key = item(&rt, "Select All").key.expect("keyed row");
    let (x, y) = rt.find(&key).expect("row on screen");
    super::OPEN.with(|o| o.borrow_mut().as_mut().expect("a request").window = "chat".into());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    assert_eq!(rt.state.field.range(), (11, 11), "the row did not act");
    crate::window::enter(Some("chat"));
    assert!(super::is_open(), "the other window keeps its menu");
    super::close();
    crate::window::enter(None);
}
