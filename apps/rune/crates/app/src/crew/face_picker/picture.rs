//! The Picture tab: the place to drop or choose one, and then the square to move and zoom it in.

use model::crew_picture::{ARROW, BOX, Crop, MAX_ZOOM};
use rune::{Color, Cursor, Drag, El, Key, Phase, SurfaceFit, Transition, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use super::own::Photo;
use super::{DROP, editor, locked};
use crate::State;
use crate::crew::editor::note;

/// How tall the place to drop a picture is: as tall as the square that comes there.
const PLACE: f32 = BOX;
const CORNER: f32 = 12.0;
/// What the circle leaves out is this dark, and the circle has this line, in every theme: they lie on
/// the picture.
const LEFT_OUT: f32 = 0.65;
const LINE: f32 = 0.85;
/// How much of a picture is left while another one opens over it.
const REPLACED: f32 = 0.35;
const OPENS: &str = "Opening the picture…";

/// What of the picture is in the square, in a place of `side` points.
fn drawn(s: &State, photo: &Photo, side: f32) -> El {
    let [x, y, w, h] = photo.crop.drawn(side);
    let image = photo.image(s.session.viewers.images.as_ref());
    let place = el().absolute(x, y).size(w, h).transition(Transition::none());
    image.map_or_else(el, |image| place.pixels_fit(image.pixels(), SurfaceFit::Fill))
}

/// The face as it is before it is saved. None while the character is the face.
pub(super) fn face(s: &State, side: f32) -> Option<El> {
    let own = &editor(s).own;
    if !own.tab {
        return None;
    }
    if let Some(mark) = own.awaited() {
        return s.crew_faces.picture(mark, side, false);
    }
    let photo = own.photo()?;
    Some(el().size(side, side).shrink().a11y_hidden().clip_rounded(side / 2.0).child(drawn(s, photo, side)))
}

pub(super) fn tab(s: &State, t: &'static Tokens, phone: bool) -> El {
    let own = &editor(s).own;
    let comes = own.opens() || own.awaited().is_some_and(|mark| !s.crew_faces.picture_failed(mark));
    let out = if own.photo().is_some() || comes { chosen(s, t, phone) } else { empty(s, t, phone) };
    let out = out.key(DROP).w_full();
    if locked(s) {
        return out;
    }
    out.on_drop_files(|s: &mut State, files, _| s.drop_face_picture(files))
        .on_drop_hover(|s: &mut State, over, _| s.face_drop_hover(over))
        .on_key(|_: &mut State, key, tx: &mut Tx| {
            let pastes = key.is_command('v') && !key.mods.shift && !key.mods.alt;
            if pastes {
                tx.read_clipboard(|s: &mut State, content, _| {
                    s.paste_face_picture(content);
                });
            }
            pastes
        })
}

fn button(s: &State, t: &'static Tokens, words: &str, key: &str, phone: bool) -> El {
    Button::new(words)
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(locked(s))
        .build(t)
        .key(key.to_owned())
}

fn problem(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let words = editor(s).own.problem?;
    Some(
        note(t, words, phone)
            .key("crew-face-problem")
            .color(t.colors.destructive)
            .align(rune::Align::Center)
            .role("alert"),
    )
}

/// Nothing is chosen yet.
fn empty(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let title = if phone { "Use a picture of your own" } else { "Drop a picture here" };
    let words = col()
        .items_center()
        .gap(2.0)
        .child(text(title).font(sans(if phone { 15.0 } else { 13.0 }, 500.0, 20.0)).color(c.foreground))
        .child(note(t, "JPG, PNG or WebP, up to 10 MB", phone));
    let choose = button(s, t, "Choose a picture", "crew-face-choose", phone)
        .on_press(|s: &mut State, tx: &mut Tx| s.pick_face_picture(tx));
    let place = col()
        .min_h(PLACE)
        .padding(16.0)
        .gap(12.0)
        .items_center()
        .justify_center()
        .radius(CORNER)
        .border(1.0, c.field_border)
        .border_dash(5.0, 4.0)
        .child(icon(&i::IMAGE_ICON, 24.0).color(c.muted_foreground).a11y_hidden())
        .child(words)
        .child(choose)
        .children(problem(s, t, phone));
    if editor(s).own.over { place.fill(c.row_hover) } else { place }
}

/// One is open or opens, or the saved one is on its way here.
fn chosen(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let own = &editor(s).own;
    let photo = own.photo();
    let off = locked(s) || photo.is_none() || own.opens();
    let sign = |glyph| icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden();
    let zoom = photo.map_or(1.0, |photo| photo.crop.zoom());
    let slider = rune_kit::Slider::new("crew-face-zoom", zoom)
        .range(1.0..=MAX_ZOOM)
        .step(0.01)
        .keyboard_step(0.1)
        .label("Zoom")
        .hide_label()
        .value_text(format!("{:.0}%", zoom * 100.0))
        .width(BOX - 2.0 * (14.0 + 8.0))
        .control_size(if phone { rune_kit::ControlSize::ExtraLarge } else { rune_kit::ControlSize::Small })
        .disabled(off)
        .on_change(|s: &mut State, at: f32, _| s.move_face_picture(|crop| crop.zoom_in_place(at)))
        .build(theme::kit(&t.family, t.dark));
    let another = button(s, t, "Choose another", "crew-face-choose", phone)
        .on_press(|s: &mut State, tx: &mut Tx| s.pick_face_picture(tx));
    let remove = button(s, t, "Remove", "crew-face-remove", phone).on_press(|s: &mut State| s.remove_face_picture());
    let hint = match problem(s, t, phone) {
        Some(problem) => problem,
        None if own.opens() => note(t, OPENS, phone).role("status"),
        None => note(t, "Drag to move it", phone),
    };
    col()
        .gap(8.0)
        .items_center()
        .child(square(s, t, photo, off))
        .child(row().w(BOX).gap(8.0).items_center().child(sign(&i::MINUS)).child(slider).child(sign(&i::PLUS)))
        // In the hint's place, where it is in view on a phone too and moves nothing.
        .child(hint)
        .child(row().gap(8.0).justify_center().child(another).child(remove))
}

fn square(s: &State, t: &'static Tokens, photo: Option<&Photo>, off: bool) -> El {
    let cover = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden();
    let half = BOX / 2.0;
    let opens = editor(s).own.opens();
    let area = el()
        .key("crew-face-crop")
        .size(BOX, BOX)
        .shrink_by(0.0)
        .radius(CORNER)
        .clip_rounded(CORNER)
        .fill(t.colors.muted)
        .children(photo.map(|photo| drawn(s, photo, BOX).opacity(if opens { REPLACED } else { 1.0 })))
        .child(cover().fill(Color::BLACK.alpha(LEFT_OUT)).cutout_circle([half, half], half - 0.5, half + 0.5))
        .child(cover().radius(half).border(1.5, Color::WHITE.alpha(LINE)))
        .children(opens.then(|| cover().center().child(Spinner::new().size(20.0).decorative().build(t.colors.foreground, false))));
    if off {
        return area.a11y_hidden();
    }
    area.role("group")
        .label("Move the picture with the arrow keys")
        .cursor(Cursor::Grab)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.colors.focus_ring)
        .touch_drags_at_once()
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            match d.phase {
                Phase::Down => d.set_data_xy(editor(s).own.photo().map_or([0.0; 2], |photo| photo.crop.at())),
                // A second finger ends the drag of the first. The picture stays where that one left it.
                Phase::Up if d.cancelled() => {}
                Phase::Move | Phase::Up => {
                    let [x, y] = d.data_xy();
                    s.move_face_picture(|crop| crop.move_to([x + d.dx, y + d.dy]));
                }
            }
            tx.instant();
        })
        .on_wheel(|s: &mut State, e: rune::WheelEvent, tx: &mut Tx| {
            // With Ctrl it comes as a pinch. Two fingers on a screen say here how far they moved, and in a
            // pinch how far apart they are.
            if e.touch {
                s.move_face_picture(|crop| crop.move_by([e.dx, e.dy]));
                tx.instant();
            } else if !e.mods.ctrl {
                zoom(s, [e.x, e.y], (e.dy / 400.0).exp(), tx);
            }
            e.touch || !e.mods.ctrl
        })
        .on_magnify(|s: &mut State, e: rune::MagnifyEvent, tx: &mut Tx| {
            zoom(s, [e.x, e.y], (1.0 + e.delta).max(0.01), tx);
            true
        })
        .on_key(|s: &mut State, key, tx: &mut Tx| {
            let by = match key.key {
                Key::Left => [-ARROW, 0.0],
                Key::Right => [ARROW, 0.0],
                Key::Up => [0.0, -ARROW],
                Key::Down => [0.0, ARROW],
                _ => return false,
            };
            s.move_face_picture(|crop| crop.move_by(by));
            tx.instant();
            true
        })
}

fn zoom(s: &mut State, at: [f32; 2], times: f32, tx: &mut Tx) {
    s.move_face_picture(|crop: &mut Crop| crop.zoom_to(crop.zoom() * times, at));
    tx.instant();
}

/// The face at the sizes of a chat, a list and a line, before anything is saved.
pub(super) fn sizes(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let name = editor(s).name.text.trim();
    let name = if name.is_empty() { "Your teammate" } else { name };
    let faces = [40.0, 28.0, 20.0].map(|side| super::now(s, side, Motion::Still));
    let words = col()
        .min_w(0.0)
        .grow(1.0)
        .child(text(name.to_owned()).font(sans(if phone { 15.0 } else { 13.0 }, 500.0, 20.0)).color(c.foreground).single_line().truncate())
        .child(note(t, "In a chat and in the list", phone));
    let card = row().w_full().padding(12.0).gap(12.0).items_center().radius(10.0).fill(c.card).border(1.0, c.border).children(faces).child(words);
    col().key("crew-face-sizes").w_full().gap(6.0).child(super::title(t, "How it looks", phone)).child(card)
}
