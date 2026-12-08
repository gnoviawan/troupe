//! Inline video and audio (`ChatVideo`, `ChatAudio`). A local video is a play button until
//! the reader asks; an address shows the player at once and waits to load; audio draws nothing
//! until its bytes are ready. A read the host refuses says why, in the same words as React.

use std::rc::Rc;

use model::chat_media::{ChatClip, ClipKind};
use rune::{col, el, icon, row, text, El};
use theme::icons as i;
use theme::Tokens;

use crate::type_::sans;

/// What the app has for one clip this frame.
pub enum ClipFace {
    /// A local video, not asked for yet.
    Prompt,
    /// A local video whose bytes are on the way.
    Loading,
    /// An `https:` video before its bytes (web draws the browser's player over this slot).
    Stage,
    /// The clip cannot play.
    Failed(String),
    /// A video with a picture. `playing` chooses Play or Pause.
    Video { picture: El, playing: bool },
    /// An audio control.
    Audio { playing: bool },
    /// Audio that is still loading: React draws nothing.
    Quiet,
}

/// Asks the app to start or toggle `key`.
pub type OnPlay<S> = Rc<dyn Fn(&mut S, &str)>;

/// The app's clip for a source key, and how a control starts it.
pub struct Clips<S> {
    pub face: Rc<dyn Fn(&ChatClip) -> ClipFace>,
    pub play: OnPlay<S>,
}

impl<S> Clone for Clips<S> {
    fn clone(&self) -> Self {
        Clips {
            face: self.face.clone(),
            play: self.play.clone(),
        }
    }
}

const PROMPT_W: f32 = 192.0;
const PROMPT_H: f32 = 96.0;
/// `max-h-96`.
const MAX_H: f32 = 384.0;
/// The browser's default video box before metadata.
const STAGE_H: f32 = 150.0;

fn shown_name(name: &str, humanize: bool) -> String {
    if humanize {
        crate::composer::attach::humanize_name(name)
    } else {
        name.to_owned()
    }
}

/// The control for `clip`. None while audio is still loading.
pub fn view<S: 'static>(
    t: &'static Tokens,
    key: &str,
    clip: &ChatClip,
    face: ClipFace,
    play: &OnPlay<S>,
    humanize: bool,
) -> Option<El> {
    let name = shown_name(&clip.name, humanize);
    let play_key = clip.source.key().to_owned();
    Some(match face {
        ClipFace::Quiet => return None,
        ClipFace::Prompt => prompt(t, key, &name, false, play, play_key),
        ClipFace::Loading => prompt(t, key, &name, true, play, play_key),
        ClipFace::Stage => stage(t, key, &name, play, play_key),
        ClipFace::Failed(reason) => match clip.kind {
            ClipKind::Video => video_error(t, key, &reason),
            ClipKind::Audio => audio_error(t, key, &reason),
        },
        ClipFace::Video { picture, playing } => {
            video_ready(t, key, &name, picture, playing, play, play_key)
        }
        ClipFace::Audio { playing } => audio_ready(t, key, &name, playing, play, play_key),
    })
}

fn prompt<S: 'static>(
    t: &'static Tokens,
    key: &str,
    name: &str,
    busy: bool,
    play: &OnPlay<S>,
    source: String,
) -> El {
    let label = format!("Play video: {name}");
    let caption = if busy {
        "Loading video".to_owned()
    } else {
        name.to_owned()
    };
    let mut button = col()
        .key(key.to_owned())
        .w(PROMPT_W)
        .h(PROMPT_H)
        .radius(6.0)
        .border(1.0, t.colors.border.alpha(0.4))
        .fill(t.colors.muted.alpha(0.4))
        .px(12.0)
        .gap(6.0)
        .center()
        .role("button")
        .label(label)
        .cursor(if busy {
            rune::Cursor::Default
        } else {
            rune::Cursor::Pointer
        })
        .child(
            icon(&i::VIDEO_ICON, 20.0)
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            text(caption)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .truncate(),
        );
    if !busy {
        let play = play.clone();
        button = button.on_press(move |s: &mut S| play(s, &source));
    }
    button
}

fn stage<S: 'static>(
    t: &'static Tokens,
    key: &str,
    name: &str,
    play: &OnPlay<S>,
    source: String,
) -> El {
    let play = play.clone();
    el().key(key.to_owned())
        .w_full()
        .h(STAGE_H)
        .max_h(MAX_H)
        .radius(6.0)
        .fill(t.colors.muted)
        .center()
        .role("button")
        .label(name.to_owned())
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut S| play(s, &source))
        .child(
            icon(&i::VIDEO_ICON, 20.0)
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
}

fn video_ready<S: 'static>(
    t: &'static Tokens,
    key: &str,
    name: &str,
    picture: El,
    playing: bool,
    play: &OnPlay<S>,
    source: String,
) -> El {
    let play = play.clone();
    let action = if playing { "Pause" } else { "Play" };
    col()
        .key(key.to_owned())
        .w_full()
        .gap(4.0)
        .child(
            picture
                .max_h(MAX_H)
                .w_full()
                .radius(6.0)
                .clip_rounded(6.0)
                .fill(t.colors.muted)
                .label(name.to_owned()),
        )
        .child(
            el().role("button")
                .label(format!("{action} {name}"))
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut S| play(s, &source))
                .child(
                    text(action.to_owned())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.foreground),
                ),
        )
}

fn video_error(t: &Tokens, key: &str, reason: &str) -> El {
    col()
        .key(key.to_owned())
        .min_h(PROMPT_H)
        .w(256.0)
        .radius(6.0)
        .border(1.0, t.colors.border.alpha(0.4))
        .fill(t.colors.muted.alpha(0.4))
        .px(12.0)
        .py(8.0)
        .gap(6.0)
        .center()
        .role("status")
        .help(reason.to_owned())
        .child(
            icon(&i::VIDEO_ICON, 20.0)
                .color(t.colors.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            text(reason.to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        )
}

fn audio_ready<S: 'static>(
    t: &'static Tokens,
    key: &str,
    name: &str,
    playing: bool,
    play: &OnPlay<S>,
    source: String,
) -> El {
    let play = play.clone();
    let action = if playing { "Pause" } else { "Play" };
    row()
        .key(key.to_owned())
        .gap(8.0)
        .items_center()
        .label(format!("Play {name}"))
        .child(
            el().role("button")
                .label(format!("{action} {name}"))
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut S| play(s, &source))
                .child(
                    text(action.to_owned())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.foreground),
                ),
        )
        .child(
            text(name.to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .truncate(),
        )
}

fn audio_error(t: &Tokens, key: &str, reason: &str) -> El {
    text(reason.to_owned())
        .key(key.to_owned())
        .font(sans(12.0, 400.0, 16.0))
        .color(t.colors.muted_foreground)
        .role("status")
}

#[cfg(test)]
#[path = "playable_tests.rs"]
mod tests;
