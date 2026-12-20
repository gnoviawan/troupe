//! The hire and edit sheet's face: the live preview beside Name, Shuffle, and compact pickers
//! for character, colour, expression, markings and accessory.
use crate::State;
use model::crew_face::{FaceState, Part};
use rune::{El, col, el, row, text};
use theme::Tokens;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

/// The live face, large and animated, beside the Name field. Tapping it says hello.
pub(super) fn header(s: &State, t: &'static Tokens, phone: bool, name: El) -> El {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let side = if phone { 96.0 } else { 112.0 };
    let preview = el()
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
        .label(format!("{}, say hello", e.face.label()))
        .focusable(true)
        .on_press(|s: &mut State| s.crew_ui.face_taps = s.crew_ui.face_taps.wrapping_add(1).max(1));
    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .child(preview)
        .child(
            col().grow(1.0).min_w(0.0).gap(8.0).child(name).child(
                Button::new("Shuffle")
                    .variant(ButtonVariant::Outline)
                    .size(if phone {
                        ButtonSize::Touch
                    } else {
                        ButtonSize::Sm
                    })
                    .disabled(locked(s))
                    .build(t)
                    .key("crew-face-shuffle")
                    .on_press(|s: &mut State| s.shuffle_crew_face()),
            ),
        )
}

fn locked(s: &State) -> bool {
    s.crew.read_only || s.crew_ui.editor.as_ref().is_none_or(|e| e.saving)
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
    el().size(side, side)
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
        .on_press(move |s: &mut State| s.set_crew_face(part, n))
}

/// Character and colour as face and swatch tiles; the rest as small chips.
pub(super) fn controls(s: &State, t: &'static Tokens, phone: bool) -> El {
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
    pub fn set_crew_face(&mut self, part: Part, value: u8) {
        if let Some(e) = &mut self.crew_ui.editor
            && !e.saving
        {
            e.face = e.face.with(part, value.into());
        }
    }

    pub fn shuffle_crew_face(&mut self) {
        if let Some(e) = &mut self.crew_ui.editor
            && !e.saving
        {
            e.face = e.face.shuffled(crate::ids::random_u64());
            log::info!("[crew] shuffled the face");
        }
    }
}
