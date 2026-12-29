//! What a talk with a teammate and a talk in a group have in common, so that both read the same:
//! the sizes of the words, the line with a name, Copy, a person's bubble, the lines between days
//! and the rows of what somebody did.

use rune::{El, MiddleTruncate, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::base::diff_stat_counts::tabular;
use ui::base::icon_swap::icon_swap;
use ui::type_::sans;

use model::crew::CrewMemberView;
use model::crew_intro::Idea;

use crate::State;

/// The widest a talk goes, with a teammate or in a group, Simple or Detailed.
pub(super) const COLUMN: f32 = 680.0;

/// The words and the sizes of one talk, on a desktop or on a phone.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub t: &'static Tokens,
    pub phone: bool,
}

impl Look {
    /// What somebody said: 16 px on a desktop, 15 px on a phone.
    pub fn prose(self) -> rune::TextStyle {
        if self.phone { sans(15.0, 400.0, 22.0) } else { sans(16.0, 400.0, 24.0) }
    }

    /// 14 px on a desktop, 15 px on a phone.
    pub fn body(self, weight: f32) -> rune::TextStyle {
        sans(if self.phone { 15.0 } else { 14.0 }, weight, 20.0)
    }

    /// 12 px on a desktop, 15 px on a phone.
    pub fn small(self, weight: f32) -> rune::TextStyle {
        if self.phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
    }

    /// A time or a count: 12 px on a desktop, 13 px on a phone.
    pub fn time(self) -> rune::TextStyle {
        tabular(if self.phone { sans(13.0, 400.0, 20.0) } else { sans(12.0, 400.0, 16.0) })
    }

    /// The space between two rows of a talk.
    pub fn gap(self) -> f32 {
        if self.phone { 14.0 } else { 16.0 }
    }
}

/// The name of a file, or an address, in one line. Where it has no room its middle goes, and up to
/// `most` letters of its last word stay with the ending.
pub(super) fn file_name(whole: &str, most: usize, font: rune::TextStyle, ink: rune::Color) -> El {
    let cut = MiddleTruncate::tail(model::crew_viewer::keeps(whole, most));
    text(whole.to_owned()).font(font).color(ink).truncate_middle_with(cut).min_w(0.0).help(whole.to_owned())
}

/// The line over what somebody said.
pub(super) struct NameLine {
    pub name: String,
    pub time: String,
    /// "· writing…". It stands right after the time, so that what follows gives way and not this.
    pub so_far: Option<&'static str>,
    /// For whom, or what they run on.
    pub after: Option<String>,
    pub copy: Option<El>,
}

/// Name, time, what follows it, and Copy at the end. As high with Copy as without. What follows has
/// only the room that is left, so it gives way first, from its end, and the name last.
pub(super) fn name_line(look: Look, line: NameLine) -> El {
    let c = &look.t.colors;
    let quiet = |words: String| text(words).font(look.small(400.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0);
    let follows = (line.so_far.is_some() || line.after.is_some()).then(|| {
        row()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .items_center()
            .children(line.so_far.map(|so_far| quiet(so_far.to_owned()).key("so-far").shrink()))
            .children(line.after.map(|after| quiet(after).grow(1.0)))
    });
    let is_full = follows.is_some();
    row()
        .key("header")
        .w_full()
        .min_h(if look.phone { 24.0 } else { 28.0 })
        .gap(6.0)
        .items_center()
        .child(text(line.name).font(look.small(500.0)).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
        .child(text(line.time).font(look.time()).color(c.muted_foreground).single_line().shrink_by(0.0))
        .children(follows)
        .children(line.copy.map(|copy| if is_full { copy.shrink_by(0.0) } else { row().grow(1.0).justify_end().child(copy) }))
}

/// The face, the name and under it all that somebody did and said at once.
pub(super) fn said(look: Look, face: El, line: NameLine, parts: Vec<El>) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .hover_group()
        .child(face)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(name_line(look, line))
                .child(col().key("body").w_full().pt(if look.phone { 2.0 } else { 0.0 }).gap(10.0).children(parts)),
        )
}

/// A message that can be copied. `words` are what goes to the clipboard.
#[derive(Clone, Copy)]
pub(super) struct Said<'a> {
    pub session: &'a str,
    pub id: &'a str,
    pub words: &'a str,
}

/// The icon of Copy, and of a press beside it, across.
pub(super) const GLYPH: f32 = 14.0;
/// The height of Copy on a phone.
pub(super) const COPY_PHONE: f32 = 44.0;

/// A quiet icon that shows with the pointer on the message or the focus on itself. On a phone it is
/// always there, so only the last answer has one.
pub(super) fn copy(s: &State, look: Look, said: Said<'_>) -> El {
    let c = &look.t.colors;
    let key = format!("copy:message:{}:{}", said.session, said.id);
    let copied = s.session.chat.copy_ticks.get(&key).is_some_and(|until| *until > s.now);
    let (glyph, state, ink) = if copied { (&i::CHECK, "copied", c.success) } else { (&i::COPY, "copy", c.muted_foreground) };
    let label = if copied { "Copied" } else { "Copy" };
    let words = said.words.to_owned();
    let icon = icon_swap(glyph, state, GLYPH, ink);
    let button = quiet_icon(look, format!("crew-copy-{}", said.id), label, icon).on_press(move |s: &mut State, tx: &mut rune::Tx| {
        let copy = crate::chat_view::on_copy();
        copy(s, &key, words.clone(), tx);
    });
    let rest = if copied || look.phone { 1.0 } else { 0.0 };
    let out = row().shrink_by(0.0).group_opacity(rest, 1.0).child(button);
    // On a phone it stands under the words: its glyph starts where they do, not its box.
    if look.phone { out.ml((GLYPH - COPY_PHONE) / 2.0) } else { out }
}

/// A press that is only an icon, in the line with the name.
pub(super) fn quiet_icon(look: Look, key: String, label: &str, icon: El) -> El {
    let c = &look.t.colors;
    let side = if look.phone { COPY_PHONE } else { 28.0 };
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .size(side, side)
        .items_center()
        .justify_center()
        .radius(6.0)
        .hover(c.row_hover)
        .child(icon.a11y_hidden())
}

/// A ghost button that begins a line. Its words start where those over it do, not its box: it goes
/// out by the space at its side, that of `ButtonSize::Touch` on a phone and of `Xs` on a desktop.
pub(super) fn flush(button: El, phone: bool) -> El {
    button.ml(if phone { -16.0 } else { -8.0 })
}

/// On a phone a long press opens the sheet with Copy.
pub(super) fn held(look: Look, el: El, said: Said<'_>, reply: bool) -> El {
    if !look.phone || said.words.trim().is_empty() {
        return el;
    }
    let sheet = ui::chat::MessageSheet {
        session: said.session.to_owned(),
        message_id: said.id.to_owned(),
        reply,
        text: said.words.to_owned(),
        excerpt: ui::markdown::Rendered::default(),
        edit: None,
        retry: false,
    };
    el.on_secondary_press(move |s: &mut State, _: rune::PointerPress, _: &mut rune::Tx| s.open_message_sheet(sheet.clone()))
}

/// A person's message on the right, with Copy left of it. `column` is the width of the talk. The
/// narrowest phone has less room than the bubble may take, so it gives way.
pub(super) fn bubble(look: Look, column: f32, copy: Option<El>, words: El) -> El {
    row()
        .w_full()
        .gap(4.0)
        .items_start()
        .justify_end()
        .hover_group()
        .children(copy)
        .child(
            col()
                .key("bubble")
                .shrink()
                .min_w(0.0)
                .max_w(if look.phone { 300.0 } else { column * 0.75 })
                .px(14.0)
                .py(8.0)
                .radius(16.0)
                .fill(look.t.colors.muted)
                .child(words),
        )
}

/// A person's message: its pictures and files, and under them the words in their bubble. Without
/// words there is no bubble. `via` is where it was written, when that was not here.
pub(super) fn written(look: Look, column: f32, via: Option<&'static str>, files: Option<El>, copy: Option<El>, words: Option<El>) -> El {
    let under = if via.is_some() { UNDER_VIA } else { 0.0 };
    let via = via.map(|via| from_there(look, via));
    let Some(files) = files else { return bubble(look, column, copy, words.unwrap_or_else(el)).children(via).pb(under) };
    // Three squares on a phone, four on a desktop. The narrowest phone has two on a line.
    let files = files.shrink().min_w(0.0).max_w(if look.phone { 304.0 } else { column * 0.75 });
    col()
        .w_full()
        .gap(8.0)
        .child(row().w_full().justify_end().child(files))
        .children(words.map(|words| bubble(look, column, copy, words)))
        .children(via)
        .pb(under)
}

/// What a message with "from Telegram" under it keeps free besides, so that the words are not on the
/// next name.
const UNDER_VIA: f32 = 8.0;

/// "from Telegram", small, close under a person's message. It is as high as the space before the next
/// row, and that begins below [`UNDER_VIA`].
fn from_there(look: Look, via: &'static str) -> El {
    let font = if look.phone { sans(13.0, 400.0, look.gap()) } else { sans(12.0, 400.0, look.gap()) };
    text(via).key("via").font(font).color(look.t.colors.muted_foreground).single_line().pin(None, None, Some(14.0), Some(UNDER_VIA - look.gap()))
}

/// "Yesterday", between two days.
pub(super) fn day_line(look: Look, words: String) -> El {
    row().w_full().min_h(20.0).items_center().justify_center().child(
        text(words).font(look.small(400.0)).color(look.t.colors.muted_foreground).single_line().role("heading"),
    )
}

/// Where what one has not read yet begins.
pub(super) fn new_line(look: Look) -> El {
    let c = &look.t.colors;
    let rule = || el().h(1.0).grow(1.0).min_w(0.0).fill(c.border);
    row()
        .key("crew-talk-new")
        .role("separator")
        .label("New messages")
        .w_full()
        .min_h(20.0)
        .gap(12.0)
        .items_center()
        .child(rule())
        .child(text("New").font(look.small(500.0)).color(c.foreground).single_line())
        .child(rule())
}

/// How a step went.
pub(super) enum Went {
    Working,
    Failed,
    /// Done, with the time it took when that is known.
    Done(Option<i64>),
}

/// One thing somebody did.
pub(super) struct Step {
    pub key: String,
    pub glyph: &'static rune::Icon,
    pub title: String,
    pub went: Went,
}

/// A row: the kind of step, its title, and at the right how it went.
pub(super) fn step_row(look: Look, step: Step) -> El {
    step_in_app(look, step, None)
}

/// [`step_row`] with the picture of the app it ran in, [`TILE`] wide, in place of the kind.
pub(super) fn step_in_app(look: Look, step: Step, app: Option<El>) -> El {
    let c = &look.t.colors;
    let failed = matches!(step.went, Went::Failed);
    let end = |words: String, ink: rune::Color| {
        text(words).key(format!("{}-time", step.key)).font(look.time()).color(ink).single_line().shrink_by(0.0)
    };
    let end = match step.went {
        Went::Working => Some(row().gap(6.0).items_center().child(spinner(look)).child(end("Working".to_owned(), c.muted_foreground))),
        Went::Failed => Some(end("Failed".to_owned(), c.destructive)),
        Went::Done(took) => took.map(|ms| end(model::crew_room_words::duration(ms), c.muted_foreground)),
    };
    let ink = if failed { c.destructive } else { c.muted_foreground };
    row()
        .key(step.key.clone())
        .w_full()
        .min_h(if look.phone { 32.0 } else { 28.0 })
        .py(4.0)
        .gap(8.0)
        .items_center()
        .child(row().w(TILE).justify_center().child(app.unwrap_or_else(|| icon(step.glyph, 14.0).color(ink))).a11y_hidden())
        .child(text(step.title).font(look.small(400.0)).color(c.foreground).wrap_anywhere().max_lines(2).grow(1.0).min_w(0.0))
        .children(end)
}

/// How wide the picture of an app is in a step's row.
pub(super) const TILE: f32 = 16.0;

/// How wide [`spinner`] is.
pub(super) const SPINNER: f32 = 12.0;

pub(super) fn spinner(look: Look) -> El {
    ui::Spinner::new().size(SPINNER).decorative().build(look.t.colors.muted_foreground, false)
}

/// What to ask for, made from the jobs of those who are here. A press fills the field and leaves
/// the sending to the person.
pub(super) fn ideas<'a, F>(look: Look, members: impl IntoIterator<Item = &'a CrewMemberView>, press: impl Fn(Idea, &CrewMemberView) -> F) -> Option<El>
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let c = &look.t.colors;
    let side = if look.phone { 44.0 } else { 32.0 };
    let ideas = model::crew_intro::ideas_of(members);
    let chips: Vec<El> = ideas
        .into_iter()
        .enumerate()
        .map(|(n, (idea, member))| {
            let fill = press(idea, member);
            row()
                .key(format!("crew-talk-idea-{n}"))
                .role("button")
                .label(format!("Try: {}", idea.words))
                .focusable(true)
                .focus_ring(2.0, 2.0, c.focus_ring)
                .h(side)
                .max_w_full()
                .px(12.0)
                .gap(8.0)
                .items_center()
                .radius(side / 2.0)
                .border(1.0, c.border)
                .hover(c.row_hover)
                .child(icon(super::rail::glyph(idea.icon), 14.0).color(c.muted_foreground).a11y_hidden())
                .child(text(idea.words).font(look.body(400.0)).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
                .on_press(move |s: &mut State, tx: &mut rune::Tx| fill(s, tx))
        })
        .collect();
    (!chips.is_empty()).then(|| {
        row().key("crew-talk-ideas").w_full().max_w(560.0).pt(4.0).gap(8.0).flex_wrap().justify_center().children(chips)
    })
}

/// The middle of a talk nobody has begun.
pub(super) fn nothing_yet(key: &'static str, faces: El, parts: impl IntoIterator<Item = El>) -> El {
    col()
        .key(key)
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(24.0)
        .gap(12.0)
        .center()
        .child(faces)
        .children(parts)
}
