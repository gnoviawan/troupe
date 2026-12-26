//! The hire and edit sheet's face: the live preview beside Name, and the anchored picker's
//! character, colour, expression, markings and accessory choices.
use crate::State;
use model::crew_face::{FaceState, Part};
use rune::{El, col, el, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::overlay::{Placement, Popover};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

/// Overlay key of the face picker.
pub const FACE_POPOVER: &str = "crew-face-popover";

/// The live, animated face beside the Name field.
pub(super) fn header(s: &State, name: El) -> El {
    row()
        .w_full()
        .gap(14.0)
        .items_end()
        .child(preview(s, 72.0))
        .child(col().grow(1.0).min_w(0.0).child(name))
}

/// The face is the picker's only visible control: a press opens the picker and gives a hello
/// as it does.
pub(super) fn preview(s: &State, side: f32) -> El {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    el()
        .size(side, side)
        .child(s.crew_faces.view(
            e.face,
            FaceState::Idle,
            side,
            Motion::Preview {
                taps: s.crew_ui.face_taps,
            },
        ))
        .key("crew-face-preview")
        .role("button")
        .label(format!("{}, change face", e.face.label()))
        .expanded(s.overlays.is_open(FACE_POPOVER))
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_crew_face_picker())
}

fn locked(s: &State) -> bool {
    s.crew.read_only || s.crew_ui.editor.as_ref().is_none_or(|e| e.saving)
}

/// The face picker in its popover, anchored to the face that opened it. The character row
/// scrolls with the rest on a small screen rather than leaving the form tall.
pub(super) fn overlay(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if s.crew_ui.editor.is_none() {
        return;
    }
    let locked = locked(s);
    let picker = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(10.0)
        .directional_focus()
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text("Face")
                        .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                        .color(t.colors.foreground),
                )
                .child(
                    Button::new("Shuffle")
                        .variant(ButtonVariant::Outline)
                        .size(if phone {
                            ButtonSize::Touch
                        } else {
                            ButtonSize::Sm
                        })
                        .disabled(locked)
                        .build(t)
                        .key("crew-face-shuffle")
                        .on_press(|s: &mut State| s.shuffle_crew_face()),
                ),
        )
        .child(
            col()
                .key("crew-face-picker-scroll")
                .w_full()
                .shrink()
                .min_h(0.0)
                .max_h(if phone { 400.0 } else { 480.0 })
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(controls(s, t, phone))
                .thin_bar(t),
        );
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

/// One labelled row of choices, with the current pick named beside its title.
fn group(t: &Tokens, phone: bool, part: Part, picked: u8, choices: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .gap(8.0)
                .child(
                    text(part.title())
                        .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0))
                        .color(t.colors.foreground),
                )
                .child(
                    text(part.names()[usize::from(picked)])
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                        .color(t.colors.muted_foreground),
                ),
        )
        .child(choices.w_full().flex_wrap())
}

fn tile(t: &Tokens, side: f32, picked: bool, locked: bool, part: Part, n: u8, body: El) -> El {
    let tile = el().size(side, side)
        .center()
        .radius(side / 2.0)
        .border(
            2.0,
            if picked {
                t.colors.foreground
            } else {
                t.colors.background
            },
        )
        .hover(t.colors.row_hover)
        .key(format!("crew-face-{}-{n}", part.title().to_lowercase()))
        .role("button")
        .label(part.names()[usize::from(n)])
        .focusable(!locked)
        .child(body)
        .on_press(move |s: &mut State| s.set_crew_face(part, n));
    if part == Part::Kind && n == 0 { tile.autofocus() } else { tile }
}

/// Character and colour as face and swatch tiles; the rest as small chips.
fn controls(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let locked = locked(s);
    let side = if phone { 44.0 } else { 36.0 };
    let mut out = col().w_full().gap(12.0).key("crew-face-picker");
    for part in Part::ALL {
        let picked = e.face.get(part);
        let mut choices = row().gap(if phone { 6.0 } else { 4.0 });
        for n in 0..part.names().len() as u8 {
            let face = e.face.with(part, n.into());
            let choice = match part {
                Part::Kind => tile(
                    t,
                    side,
                    n == picked,
                    locked,
                    part,
                    n,
                    s.crew_faces
                        .view(face, FaceState::Idle, side - 8.0, Motion::Still),
                ),
                Part::Tone => tile(
                    t,
                    side,
                    n == picked,
                    locked,
                    part,
                    n,
                    el().size(side - 12.0, side - 12.0)
                        .radius((side - 12.0) / 2.0)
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
                    chip.build(t)
                        .key(format!("crew-face-{}-{n}", part.title().to_lowercase()))
                        .on_press(move |s: &mut State| s.set_crew_face(part, n))
                }
            };
            choices = choices.child(choice);
        }
        out = out.child(group(t, phone, part, picked, choices));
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
        self.close(super::editor::RUNS_MENU);
        self.crew_ui.face_taps = self.crew_ui.face_taps.wrapping_add(1).max(1);
        self.overlays.open(FACE_POPOVER);
        log::info!("[crew] opened the face picker");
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
