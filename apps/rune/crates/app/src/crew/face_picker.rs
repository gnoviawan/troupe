//! The hire and edit form's face: the live preview beside Name, and the choices of a face. They stand
//! in the panel of an edit, and in a popover over a hire: a character with its colour, expression,
//! markings and accessory, or a picture of the user's own.
pub(crate) mod own;
mod picture;
pub mod scenes;

use crate::State;
use model::crew_face::{FaceState, Part};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::overlay::{Placement, Popover};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

/// Overlay key of the face picker.
pub const FACE_POPOVER: &str = "crew-face-popover";

/// What takes a picture that is dropped.
pub const DROP: &str = "crew-face-drop";

/// The live face beside the Name field.
pub(super) fn header(s: &State, t: &Tokens, name: El) -> El {
    row()
        .w_full()
        .gap(14.0)
        .items_end()
        .child(preview(s, t, 72.0))
        .child(col().grow(1.0).min_w(0.0).child(name))
}

fn editor(s: &State) -> &super::hire_form::Editor {
    s.crew_ui.editor.as_ref().expect("open editor")
}

/// The face as the form has it, which is how the open tab says.
pub(super) fn now(s: &State, side: f32, motion: Motion) -> El {
    picture::face(s, side).unwrap_or_else(|| s.crew_faces.view(editor(s).face, FaceState::Idle, side, motion))
}

/// The form's own face. A character says hello to a press. In a hire the press opens the picker
/// too, and a pencil says so; an edit has the picker's choices in the page.
pub(super) fn preview(s: &State, t: &Tokens, side: f32) -> El {
    let e = editor(s);
    let taps = s.crew_ui.face_taps;
    let out = el().key("crew-face-preview").size(side, side).shrink_by(0.0).child(now(s, side, Motion::Preview { taps }));
    if e.id.is_some() {
        if picture::face(s, side).is_some() {
            return out.a11y_hidden();
        }
        return out
            .role("button")
            .label(format!("Say hello to the {}", e.face.label()))
            .focusable(true)
            .on_press(|s: &mut State| s.greet_from_crew_face());
    }
    let pencil = el()
        .pin(None, None, Some(-2.0), Some(-2.0))
        .size(24.0, 24.0)
        .center()
        .radius(12.0)
        .fill(t.colors.muted)
        .border(2.0, t.colors.background)
        .a11y_hidden()
        .child(icon(&i::EDIT, 12.0).color(t.colors.foreground));
    out.child(pencil)
        .role("button")
        .label("Change face")
        .expanded(s.overlays.is_open(FACE_POPOVER))
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_crew_face_picker())
}

fn locked(s: &State) -> bool {
    s.crew.read_only || s.crew_ui.editor.as_ref().is_none_or(|e| e.saving)
}

/// Where the choices stand, which says how large they are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// In the panel of an edit.
    Page,
    /// Over a hire.
    Popover,
}

/// The two tabs of a face, and under them how it looks. A computer that keeps no pictures has no
/// tabs: the character is the face.
pub(super) fn panel(s: &State, t: &'static Tokens, phone: bool, place: Place) -> El {
    let pictures = s.crew.takes.pictures;
    let tab = pictures && editor(s).own.tab;
    let out = col().key("crew-face-panel").w_full().gap(16.0);
    let out = out.children(pictures.then(|| {
        let tabs = ui::Segmented::new("Face", &["Character", "Picture"], usize::from(tab)).page(&[]).wide();
        let tabs = if phone { tabs.touch(sans(15.0, 500.0, 20.0)) } else { tabs };
        tabs.build(t, "crew-face-tab", false, |s: &mut State, n| s.face_tab(n == 1))
    }));
    out.child(if tab { picture::tab(s, t, phone) } else { controls(s, t, phone, place) })
        .children(pictures.then(|| picture::sizes(s, t, phone)))
}

/// The face picker in its popover, anchored to the face that opened it. It scrolls on a small screen
/// rather than leaving it.
pub(super) fn overlay(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if s.crew_ui.editor.is_none() {
        return;
    }
    let picker = col()
        .key("crew-face-picker-scroll")
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_h(if phone { 440.0 } else { 600.0 })
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        // Beside the bar, which lies over what is scrolled.
        .child(panel(s, t, phone, Place::Popover).pr(8.0))
        .thin_bar(t);
    Popover::new(FACE_POPOVER, rune::el())
        .label("Choose a face")
        .width(320.0)
        .padding(12.0)
        .placement(Placement::BottomStart)
        .open(true)
        .on_close(|s: &mut State| s.close(FACE_POPOVER))
        .child(picker)
        .overlay(t, layer, "crew-face-preview");
}

fn title(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned()).font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0)).color(t.colors.foreground).single_line()
}

/// One labelled row of choices, with the current pick named beside its title.
fn group(t: &Tokens, phone: bool, part: Part, picked: u8, more: Option<El>, choices: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(title(t, part.title(), phone))
                .child(
                    text(part.names()[usize::from(picked)])
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                )
                .children(more.map(|more| row().grow(1.0).justify_end().child(more))),
        )
        .child(choices.w_full().flex_wrap())
}

fn tile(t: &Tokens, side: f32, picked: bool, locked: bool, part: Part, n: u8, body: El) -> El {
    let tile = el().size(side, side)
        .center()
        .radius(side / 2.0)
        .hover(t.colors.row_hover)
        .focus_ring(2.0, -2.0, t.colors.focus_ring)
        .key(format!("crew-face-{}-{n}", part.title().to_lowercase()))
        .role("button")
        .label(part.names()[usize::from(n)])
        .focusable(!locked)
        .child(body)
        .on_press(move |s: &mut State| s.set_crew_face(part, n));
    if picked { tile.fill(t.colors.foreground.alpha(0.10)).border(1.5, t.colors.muted_foreground) } else { tile }
}

/// Character and colour as face and swatch tiles; the rest as small chips.
fn controls(s: &State, t: &'static Tokens, phone: bool, place: Place) -> El {
    let e = editor(s);
    let locked = locked(s);
    let (side, face_side, swatch) = match (phone, place) {
        (true, _) => (48.0, 38.0, 30.0),
        (false, Place::Page) => (44.0, 34.0, 26.0),
        (false, Place::Popover) => (36.0, 28.0, 24.0),
    };
    let shuffle = || {
        Button::new("Shuffle")
            .variant(ButtonVariant::Outline)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .disabled(locked)
            .build(t)
            .key("crew-face-shuffle")
            .on_press(|s: &mut State| s.shuffle_crew_face())
    };
    let mut out = col().w_full().gap(if place == Place::Page { 16.0 } else { 12.0 }).directional_focus().key("crew-face-picker");
    for part in Part::ALL {
        let picked = e.face.get(part);
        let mut choices = row().gap(if phone { 6.0 } else { 4.0 });
        for n in 0..part.names().len() as u8 {
            let face = e.face.with(part, n.into());
            let choice = match part {
                Part::Kind => {
                    let drawn = s.crew_faces.view(face, FaceState::Idle, face_side, Motion::Still);
                    let tile = tile(t, side, n == picked, locked, part, n, drawn);
                    if n == 0 && place == Place::Popover { tile.autofocus() } else { tile }
                }
                Part::Tone => tile(
                    t,
                    side,
                    n == picked,
                    locked,
                    part,
                    n,
                    el().size(swatch, swatch)
                        .radius(swatch / 2.0)
                        .fill(ui::crew_face::fur(face)),
                ),
                _ => {
                    let mut chip = Button::new(part.names()[usize::from(n)])
                        .variant(ButtonVariant::Outline)
                        .size(if phone {
                            ButtonSize::Touch
                        } else {
                            ButtonSize::Xs
                        })
                        .disabled(locked);
                    if n == picked {
                        chip = chip.fill(t.colors.foreground.alpha(0.10));
                    }
                    let chip = chip.build(t);
                    let chip = if n == picked { chip.border(1.0, t.colors.muted_foreground) } else { chip };
                    chip
                        .key(format!("crew-face-{}-{n}", part.title().to_lowercase()))
                        .on_press(move |s: &mut State| s.set_crew_face(part, n))
                }
            };
            choices = choices.child(choice);
        }
        out = out.child(group(t, phone, part, picked, (part == Part::Kind).then(shuffle), choices));
    }
    out
}

impl State {
    /// Open the face picker over the form's face, or close it when the face is pressed again.
    pub fn toggle_crew_face_picker(&mut self) {
        if self.crew_ui.editor.is_none() {
            return;
        }
        if self.overlays.is_open(FACE_POPOVER) {
            self.close(FACE_POPOVER);
            return;
        }
        self.picker_close();
        self.greet_from_crew_face();
        self.overlays.open(FACE_POPOVER);
        log::info!("[crew] opened the face picker");
    }

    /// The character in the form says hello.
    fn greet_from_crew_face(&mut self) {
        self.crew_ui.face_taps = self.crew_ui.face_taps.wrapping_add(1).max(1);
    }

    pub fn set_crew_face(&mut self, part: Part, value: u8) {
        if let Some(e) = &mut self.crew_ui.editor
            && !e.saving
        {
            e.face = e.face.with(part, value.into());
            e.face_picked = true;
        }
    }

    /// Another face, and one nobody has while any is left.
    pub fn shuffle_crew_face(&mut self) {
        let taken = self.faces_in_use();
        if let Some(e) = &mut self.crew_ui.editor
            && !e.saving
        {
            e.face = e.face.shuffled(crate::ids::random_u64(), &taken);
            e.face_picked = true;
            log::info!("[crew] shuffled the face");
        }
    }
}
