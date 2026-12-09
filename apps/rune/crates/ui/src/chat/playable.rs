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
    /// Play or pause, the time, and a scrubber. `at` and `end` are seconds.
    /// Desktop playback does not report a position, so both stay 0 there.
    Audio { playing: bool, at: f64, end: f64 },
    /// Audio that is still loading: React draws nothing.
    Quiet,
}

/// Asks the app to start or toggle `key`.
pub type OnPlay<S> = Rc<dyn Fn(&mut S, &str)>;

/// The app's clip for a source key, and how a control starts it.
/// `face` also takes the message id, so two messages with the same video each get a player.
pub struct Clips<S> {
    pub face: Rc<dyn Fn(&ChatClip, &str) -> ClipFace>,
    pub play: OnPlay<S>,
}

/// The browser player's identity: the message plus the URL. The bytes stay keyed by the URL.
pub fn page_key(message_id: &str, source_key: &str) -> String {
    if message_id.is_empty() {
        source_key.to_owned()
    } else {
        format!("{message_id}\n{source_key}")
    }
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
        ClipFace::Audio { playing, at, end } => {
            audio_ready(t, key, &name, playing, at, end, play, play_key)
        }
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

/// The same box as Chrome's default `<audio controls>`: 300 by 54. React leaves the
/// element at that user-agent size (`max-w-full` only caps the width).
const AUDIO_W: f32 = 300.0;
const AUDIO_H: f32 = 54.0;

fn clock(secs: f64) -> String {
    let secs = if secs.is_finite() && secs > 0.0 {
        secs
    } else {
        0.0
    };
    let total = secs.round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

fn audio_ready<S: 'static>(
    t: &'static Tokens,
    key: &str,
    name: &str,
    playing: bool,
    at: f64,
    end: f64,
    play: &OnPlay<S>,
    source: String,
) -> El {
    let play = play.clone();
    let action = if playing { "Pause" } else { "Play" };
    let time = format!("{} / {}", clock(at), clock(end));
    let fraction = if end > 0.0 {
        (at / end).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    row()
        .key(key.to_owned())
        .w(AUDIO_W)
        .h(AUDIO_H)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .fill(t.colors.muted)
        .label(format!("Play {name}"))
        .child(
            el().role("button")
                .label(format!("{action} {name}"))
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut S| play(s, &source))
                .child(
                    text(action.to_owned())
                        .font(sans(12.0, 500.0, 16.0))
                        .color(t.colors.foreground),
                ),
        )
        .child(
            text(time)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.foreground),
        )
        .child(
            row()
                .grow(1.0)
                .h(4.0)
                .radius(2.0)
                .clip_rounded(2.0)
                .fill(t.colors.border)
                .child(
                    el().grow(fraction)
                        .h(4.0)
                        .fill(t.colors.foreground),
                )
                .child(el().grow(1.0 - fraction).h(4.0)),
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
