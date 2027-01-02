//! The pictures of a face of the user's own: both tabs, what can go wrong, and where it is drawn.
use serde_json::json;

use super::own::{Photo, UNREADABLE};
use crate::State;

/// What a picture is coloured with: the sky above and below, the hills and the clothes.
type Inks = [[f32; 3]; 4];
const EVENING: Inks = [[246.0, 200.0, 159.0], [168.0, 85.0, 58.0], [47.0, 75.0, 70.0], [34.0, 65.0, 77.0]];
const MORNING: Inks = [[186.0, 214.0, 232.0], [233.0, 226.0, 205.0], [96.0, 124.0, 84.0], [150.0, 62.0, 52.0]];
const HAIR: [f32; 3] = [58.0, 38.0, 32.0];
const SKIN: [f32; 3] = [201.0, 138.0, 99.0];
const SUN: [f32; 3] = [252.0, 233.0, 200.0];
const EYES: [f32; 3] = [34.0, 22.0, 15.0];

/// Somebody before the hills, drawn here as a photo of a person is nobody's to give away.
fn photo([above, below, hills, clothes]: Inks) -> (u32, u32, Vec<u8>) {
    let (w, h) = (900, 640);
    let ink = |x: f32, y: f32| -> [f32; 3] {
        let in_oval = |cx: f32, cy: f32, rx: f32, ry: f32| ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) < 1.0;
        if in_oval(396.0, 320.0, 8.0, 8.0) || in_oval(464.0, 320.0, 8.0, 8.0) || (in_oval(430.0, 372.0, 26.0, 12.0) && y > 372.0) {
            return EYES;
        }
        if in_oval(430.0, 325.0, 86.0, 108.0) || ((398.0..462.0).contains(&x) && (410.0..472.0).contains(&y)) {
            return SKIN;
        }
        if in_oval(430.0, 300.0, 118.0, 140.0) {
            return HAIR;
        }
        if in_oval(430.0, 660.0, 200.0, 210.0) {
            return clothes;
        }
        if y > 440.0 + 50.0 * (x / 140.0).sin() {
            return hills;
        }
        if in_oval(700.0, 150.0, 70.0, 70.0) {
            return SUN;
        }
        let down = y / h as f32;
        [0, 1, 2].map(|n| above[n] + (below[n] - above[n]) * down)
    };
    let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x as f32, y as f32)));
    let rgba = pixels.flat_map(|(x, y)| {
        let [r, g, b] = ink(x, y).map(|n| n as u8);
        [r, g, b, 255]
    });
    (w, h, rgba.collect())
}

/// Gives a teammate a picture, as the computer has it.
fn has_picture(s: &mut State, member: &str, inks: Inks, zoom: f32, point: [f32; 2]) {
    s.crew.takes.pictures = true;
    let mut photo = Photo::new(photo(inks));
    photo.crop.zoom_to(zoom, point);
    let mark = format!("picture-of-{member}");
    s.crew_faces.picture_landed(&mark, photo.cut());
    if let Some(m) = s.crew.members.iter_mut().find(|m| m.id == member) {
        m.rest.insert("picture".into(), json!(mark));
    }
}

fn two_pictures(s: &mut State) {
    has_picture(s, "mia", EVENING, 1.6, [105.0, 100.0]);
    has_picture(s, "raka", MORNING, 1.3, [105.0, 110.0]);
}

/// `--scene crew-face-character`: Mia's character, standing in the panel.
pub fn character_scene(s: &mut State) {
    crate::crew::about_scene(s);
    s.crew.takes.pictures = true;
    s.edit_crew_member(Some("mia"));
}

/// `--scene crew-face-picture-empty`: no picture is chosen yet.
pub fn empty_scene(s: &mut State) {
    character_scene(s);
    s.face_tab(true);
}

fn show(s: &mut State) {
    s.crew_ui.editor.as_mut().expect("open editor").own.show(photo(EVENING));
}

/// `--scene crew-face-picture`: one is chosen, and stands as it came.
pub fn chosen_scene(s: &mut State) {
    empty_scene(s);
    show(s);
}

/// `--scene crew-face-picture-moved`: the same, moved and zoomed.
pub fn moved_scene(s: &mut State) {
    chosen_scene(s);
    s.move_face_picture(|crop| crop.zoom_to(1.9, [110.0, 110.0]));
}

/// `--scene crew-face-picture-light`.
pub fn light_scene(s: &mut State) {
    moved_scene(s);
    s.dark = false;
}

fn opens(s: &mut State) {
    s.crew_ui.editor.as_mut().expect("open editor").own.begin(1);
}

/// `--scene crew-face-picture-opens`: the first one is still opening.
pub fn opens_scene(s: &mut State) {
    empty_scene(s);
    opens(s);
}

/// `--scene crew-face-picture-opens-another`: another one opens, and the one before shows through.
pub fn opens_another_scene(s: &mut State) {
    moved_scene(s);
    opens(s);
}

fn refuse(s: &mut State) {
    s.crew_ui.editor.as_mut().expect("open editor").own.problem = Some(UNREADABLE);
}

/// `--scene crew-face-picture-error`: a file that is no picture.
pub fn error_scene(s: &mut State) {
    empty_scene(s);
    refuse(s);
}

/// `--scene crew-face-picture-error-kept`: the same after one was chosen, which stays.
pub fn error_kept_scene(s: &mut State) {
    moved_scene(s);
    refuse(s);
}

/// `--scene crew-face-picture-saved`: the panel opens on the picture she has.
pub fn saved_scene(s: &mut State) {
    crate::crew::about_scene(s);
    two_pictures(s);
    s.edit_crew_member(Some("mia"));
}

/// `--scene crew-face-picture-chat`: in the rail and in a chat. Bima is paused, and Leo has a character.
pub fn chat_scene(s: &mut State) {
    crate::crew::chat_reply_scene(s);
    two_pictures(s);
    has_picture(s, "bima", EVENING, 1.1, [90.0, 120.0]);
    if let Some(bima) = s.crew.members.iter_mut().find(|m| m.id == "bima") {
        bima.paused = true;
    }
}

/// `--scene crew-face-picture-chat-light`.
pub fn chat_light_scene(s: &mut State) {
    chat_scene(s);
    s.dark = false;
}

/// `--scene crew-face-picture-group`: in a group.
pub fn group_scene(s: &mut State) {
    crate::crew::group_chat_scene(s);
    two_pictures(s);
}

/// `--scene crew-face-picture-about`: on a teammate's page.
pub fn about_scene(s: &mut State) {
    crate::crew::about_scene(s);
    two_pictures(s);
}

/// `--scene code-crew-face-picture`: in Code's rail and in a chat there.
pub fn code_chat_scene(s: &mut State) {
    crate::crew::code_chat_reply_scene(s);
    two_pictures(s);
}

/// `--scene code-crew-face-picture-home`: on the crew's page in Code.
pub fn code_home_scene(s: &mut State) {
    crate::crew::code_home_scene(s);
    two_pictures(s);
}

/// `--scene crew-hire-face`: a hire's picker, on its characters.
pub fn hire_scene(s: &mut State) {
    crate::crew::hire_form_scene(s);
    s.crew.takes.pictures = true;
    s.toggle_crew_face_picker();
}

/// `--scene crew-hire-face-picture`: the same with a picture in it.
pub fn hire_picture_scene(s: &mut State) {
    hire_scene(s);
    s.face_tab(true);
    show(s);
    s.move_face_picture(|crop| crop.zoom_to(1.6, [110.0, 100.0]));
}

/// `--scene code-crew-hire-face-picture`: the same over Code's form.
pub fn code_hire_picture_scene(s: &mut State) {
    crate::crew::code_hire_profile_scene(s);
    s.crew.takes.pictures = true;
    s.toggle_crew_face_picker();
    s.face_tab(true);
    show(s);
    s.move_face_picture(|crop| crop.zoom_to(1.6, [110.0, 100.0]));
}
