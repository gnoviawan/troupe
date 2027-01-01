//! What a list of places to work in is built of, on About's Job tab and in Code's hire form: the row of a
//! place, the buttons that add one, and the menu of the projects.

use rune::{Color, El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::rows::shell;
use crate::State;
use crate::crew::form_rows::pressed;
use crate::new_project::PickFor;

/// The longest thing a computer says of a folder it does not take.
const LONGEST: &str = "This folder belongs to Troupe or holds passwords. Pick another one.";

/// How many letters of a path have room on one line.
pub(in crate::crew) fn room(phone: bool) -> usize {
    if phone { 30 } else { 60 }
}

/// The computer the crew works on, from where the person is.
pub(in crate::crew) fn computer(s: &State) -> &'static str {
    if s.host_is_local() { "this computer" } else { "your computer" }
}

/// Quiet words of a row.
pub(in crate::crew) fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    small(words, t.colors.muted_foreground, phone)
}

fn small(words: &str, ink: Color, phone: bool) -> El {
    let (size, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    text(words.to_owned()).font(sans(size, 400.0, line)).color(ink).wrap()
}

/// One row: a folder or a project, what is known of it, and what there is to do with it.
#[derive(Default)]
pub(in crate::crew) struct Place {
    key: String,
    name: String,
    path: Option<String>,
    detail: Option<String>,
    status: Option<String>,
    refused: bool,
    holds: bool,
    tail: Vec<El>,
}

impl Place {
    pub(in crate::crew) fn new(key: String, name: &str) -> Place {
        Place { key, name: name.to_owned(), ..Place::default() }
    }

    /// The whole path, for the pointer that rests on the row.
    pub(super) fn path(mut self, path: &str) -> Place {
        self.path = Some(path.to_owned());
        self
    }

    pub(in crate::crew) fn detail(mut self, words: String) -> Place {
        self.detail = Some(words);
        self
    }

    /// What is with the place now. Over a [`Place::detail`] it takes just that one's room, so a row
    /// says it and stops saying it without a move.
    pub(super) fn status(mut self, words: &str) -> Place {
        self.status = Some(words.to_owned());
        self
    }

    pub(super) fn refused(mut self) -> Place {
        self.refused = true;
        self
    }

    /// The row is as high as with the longest refusal, so one that comes moves nothing.
    pub(super) fn holds_a_refusal(mut self) -> Place {
        self.holds = true;
        self
    }

    pub(in crate::crew) fn tail(mut self, el: El) -> Place {
        self.tail.push(el);
        self
    }

    pub(super) fn tail_if(mut self, el: Option<El>) -> Place {
        self.tail.extend(el);
        self
    }

    pub(in crate::crew) fn row(self, t: &'static Tokens, phone: bool) -> El {
        let c = &t.colors;
        let (size, line, low) = if phone { (15.0, 20.0, 60.0) } else { (12.0, 16.0, 50.0) };
        // The name of a folder is never cut.
        let name = text(self.name).font(sans(size, 500.0, line)).color(c.foreground).wrap();
        let ink = if self.refused { c.warning } else { c.muted_foreground };
        let status = self.status.map(|words| small(&words, ink, phone).role("status"));
        // What gives the row its height while something else is said there.
        let unseen = if self.holds { Some(LONGEST.to_owned()) } else { self.detail.clone().filter(|_| status.is_some()) };
        let said = status.or_else(|| self.detail.map(|detail| quiet(t, &detail, phone)));
        let under = match unseen {
            Some(unseen) => Some(
                col()
                    .w_full()
                    .child(quiet(t, &unseen, phone).opacity(0.0).a11y_hidden())
                    .children(said.map(|said| said.pin(Some(0.0), Some(0.0), Some(0.0), None))),
            ),
            None => said,
        };
        let mut words = col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(name).children(under);
        if let Some(path) = self.path {
            words = words.help(path);
        }
        shell(self.key, phone)
            .min_h(low)
            .child(icon(&i::FOLDER, 16.0).color(c.muted_foreground).a11y_hidden())
            .child(words)
            .children(self.tail)
    }
}

/// A whole row that adds a place, as the last one of a card. `said` is its name for who can't see where
/// it stands.
pub(in crate::crew) fn adds(t: &'static Tokens, key: &str, label: &str, said: &str, phone: bool, off: bool) -> El {
    let c = &t.colors;
    let words = text(label.to_owned()).font(sans(if phone { 15.0 } else { 12.0 }, 500.0, if phone { 20.0 } else { 16.0 })).color(c.foreground);
    let line = shell(key, phone)
        .role("button")
        .label(said.to_owned())
        .focusable(!off)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .child(icon(&i::PLUS, 16.0).color(c.muted_foreground).a11y_hidden())
        .child(words.wrap().grow(1.0).min_w(0.0));
    if off { line.disabled(true).opacity(0.6) } else { line.hover(c.row_hover).press(c.row_hover) }
}

/// "+ Folder" and "+ Project" of Code.
pub(in crate::crew) fn plus(t: &'static Tokens, key: &str, label: &str, said: &str, phone: bool, off: bool) -> El {
    Button::new(label)
        .icon(&i::PLUS)
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(off)
        .build(t)
        .label(said.to_owned())
        .key(key.to_owned())
}

/// `button` that opens the picker of a folder.
pub(in crate::crew) fn picks(button: El, off: bool, pick_for: PickFor) -> El {
    if off {
        return button;
    }
    button.on_press(move |s: &mut State, tx: &mut rune::Tx| s.browse_folder(pick_for.clone(), tx))
}

pub(in crate::crew) fn menu_opener(button: El, menu: &'static str, off: bool) -> El {
    pressed(button, off, move |s| {
        if s.overlays.is_open(menu) {
            s.close(menu);
        } else {
            s.overlays.open(menu);
        }
    })
}

/// The ✕ of a row. The caller says what it does.
pub(in crate::crew) fn drops(t: &'static Tokens, key: &str, label: &str, phone: bool, off: bool) -> El {
    Button::icon_only(&i::X, label, if phone { ButtonSize::IconLg } else { ButtonSize::IconXs })
        .variant(ButtonVariant::Ghost)
        .rest_ink(t.colors.muted_foreground)
        .disabled(off)
        .build(t)
        .key(key.to_owned())
        .shrink_by(0.0)
}

pub(in crate::crew) fn project_name(s: &State, id: &str) -> String {
    let project = s.session.projects.store.projects.iter().find(|p| p.id == id);
    project.map_or_else(|| "A folder you shared".to_owned(), |p| p.name.clone())
}

/// The projects with a folder that are not among `have`, by id and name.
pub(in crate::crew) fn projects_left(s: &State, have: &[String]) -> Vec<(String, String)> {
    let all = s.session.projects.store.projects.iter();
    all.filter(|p| p.path.is_some() && p.is_archived != Some(true) && !have.contains(&p.id)).map(|p| (p.id.clone(), p.name.clone())).collect()
}

/// The menu of "+ Project": one press gives the project.
#[allow(clippy::too_many_arguments)]
pub(in crate::crew) fn project_menu(
    s: &State,
    t: &'static Tokens,
    key: &'static str,
    anchor: &str,
    have: &[String],
    phone: bool,
    layer: &mut Vec<El>,
    pick: impl Fn(&mut State, &str) + Clone + 'static,
) {
    let mut menu = Menu::new(key)
        .name("Projects")
        .width(if phone { 280.0 } else { 232.0 })
        .touch(phone)
        .open(true)
        .on_close(move |s: &mut State| s.close(key));
    for (id, name) in projects_left(s, have) {
        let pick = pick.clone();
        menu = menu.item(MenuItem::new(name).icon(&i::FOLDER).on_select(move |s: &mut State| {
            s.close(key);
            pick(s, &id);
        }));
    }
    menu.overlay(t, layer, anchor);
}

/// The buttons that add a place, as the last row of a card.
pub(super) fn adding(key: &str, phone: bool, buttons: Vec<El>) -> El {
    // A quiet button's words start in line with those of the rows.
    let buttons = row().gap(4.0).flex_wrap().items_center().children(buttons).ml(-8.0).grow(1.0).min_w(0.0);
    shell(key.to_owned(), phone).child(buttons)
}
