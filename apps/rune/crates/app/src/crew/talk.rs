//! What a talk with a teammate and a talk in a group have in common, so that both read the same:
//! the sizes of the words, the line with a name, Copy, a person's bubble, the lines between days
//! and the rows of what somebody did.

use rune::{El, MiddleTruncate, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::base::bubble::{BUBBLE_TEXT, bubble_around};
use ui::base::diff_stat_counts::tabular;
use ui::base::icon_swap::icon_swap;
use ui::chat::sizes;
use ui::composer::view::NARROW_PX;
use ui::type_::sans;

use model::crew::CrewMemberView;
use model::crew_intro::Idea;

use crate::State;
use crate::composer::chat_gutter;

#[path = "talk_steady.rs"]
pub(super) mod steady;

/// The room between two things that somebody did or said at once.
pub(super) const BETWEEN: f32 = 10.0;
/// The room between a name and the words under it on a phone.
const UNDER_NAME: f32 = 2.0;

/// How high a row is thought to be that was never near what shows.
const ROW: f32 = 120.0;
/// A talk with so few rows has all of them laid out.
const FEW_ROWS: usize = 24;

/// The widest a talk goes in Crew, with a teammate or in a group, Simple or Detailed.
pub(super) const COLUMN: f32 = 680.0;

/// The words and the sizes of one talk, on a desktop or on a phone. Crew has one look for every talk
/// and so has Code: a group's in Code takes its measures from the transcript of Code's own chats.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub t: &'static Tokens,
    pub phone: bool,
    /// The talk stands in Code.
    pub code: bool,
    /// It stands in Code in a pane that is narrow for a message box.
    pub narrow: bool,
}

impl Look {
    /// The look of Crew, and of what is the same in both.
    pub fn new(t: &'static Tokens, phone: bool) -> Self {
        Self { t, phone, code: false, narrow: false }
    }

    /// The look of a talk that can stand in either. No other place asks where it stands.
    pub fn of(s: &State, t: &'static Tokens, phone: bool) -> Self {
        let code = !s.in_crew();
        let narrow = code && !phone && s.crew_ui.pane_width.get() - 2.0 * chat_gutter(false) < NARROW_PX;
        Self { t, phone, code, narrow }
    }

    /// What somebody said: in Crew 16 px on a desktop and 15 px on a phone.
    pub fn prose(self) -> rune::TextStyle {
        match self.phone {
            _ if self.code => BUBBLE_TEXT,
            true => sans(15.0, 400.0, 22.0),
            false => sans(16.0, 400.0, 24.0),
        }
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

    /// The space between two rows of a talk. In Code a row has it in itself ([`Self::room`]).
    pub fn gap(self) -> f32 {
        match self.phone {
            _ if self.code => 0.0,
            true => 14.0,
            false => 16.0,
        }
    }

    /// What a row keeps free over and under itself.
    pub fn room(self) -> f32 {
        if self.code { sizes::ROW } else { 0.0 }
    }

    /// The widest a talk goes.
    pub fn column(self) -> f32 {
        if self.code { ui::chat::COLUMN_MAX_W } else { COLUMN }
    }

    /// What a talk keeps free at each side.
    pub fn side(self) -> f32 {
        match self.phone {
            _ if self.code => sizes::SIDE,
            true => 16.0,
            false => 24.0,
        }
    }

    /// What it keeps free over its first row and under its last.
    pub fn ends(self) -> (f32, f32) {
        match self.phone {
            _ if self.code => (ui::chat::LIST_PADDING_Y, ui::chat::LIST_PADDING_Y),
            true => (14.0, 24.0),
            false => (24.0, 24.0),
        }
    }

    /// What the message box keeps free at each side.
    pub fn box_side(self) -> f32 {
        match self.phone {
            true => 16.0,
            false if self.code => chat_gutter(self.narrow),
            false => 24.0,
        }
    }

    /// `card`, which waits for the person. Code's other talks have it over the message box, which goes
    /// out a little over the words of a narrow one, so here it is as wide. `key` is the card's own.
    pub fn docked(self, key: &str, card: El) -> El {
        let out = self.side() - self.box_side();
        if self.code && out > 0.0 { col().key(format!("docked-{key}")).mx(-out).child(card) } else { card }
    }

    /// The height of the line with the name.
    fn name_high(self) -> f32 {
        match self.phone {
            _ if self.code => sizes::FACE,
            true => 24.0,
            false => 28.0,
        }
    }

    /// How high an answer in Crew is with one line of words: what a turn takes before the first of them
    /// is there, so that nothing moves when it comes.
    pub fn first_word(self) -> f32 {
        let under_name = if self.phone { UNDER_NAME } else { 0.0 };
        self.name_high() + under_name + self.prose().line_height
    }

    /// The face of who speaks in a group. In Code it stands in the line with the name.
    pub fn face(self) -> f32 {
        if self.code { sizes::FACE } else { 28.0 }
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
    /// None while nothing was sent.
    pub time: Option<String>,
    /// "· writing…". It stands right after the time, so that what follows gives way and not this.
    pub so_far: Option<&'static str>,
    /// For whom, or what they run on.
    pub after: Option<String>,
    pub copy: Option<El>,
}

/// Name, time, what follows it, and Copy at the end. As high with Copy as without. What follows has
/// only the room that is left, so it gives way first, from its end, and the name last.
fn name_line(look: Look, face: Option<El>, line: NameLine) -> El {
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
    let (gap, name, time) = if look.code {
        (sizes::BESIDE_FACE, sizes::speaker(look.phone, 500.0), sizes::speaker(look.phone, 400.0))
    } else {
        (6.0, look.small(500.0), look.time())
    };
    row()
        .key("header")
        .w_full()
        .min_h(look.name_high())
        .gap(gap)
        .items_center()
        .children(face)
        .child(text(line.name).font(name).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
        .children(line.time.map(|at| text(at).font(time).color(c.muted_foreground).single_line().shrink_by(0.0)))
        .children(follows)
        .children(line.copy.map(|copy| {
            // It is higher than the line in Code, which stays as high without it.
            let copy = if look.code { copy.my(-4.0) } else { copy };
            if is_full { copy.shrink_by(0.0) } else { row().grow(1.0).justify_end().child(copy) }
        }))
}

/// The rows of a talk, of which only those near what shows are laid out, as in Code: each piece of an
/// answer draws the talk again, and the rows far away cost the most of it. All of them are while
/// something looks for the place of one: a card that waits holds the words near it, and is pressed
/// where it stands, and a quote, a button or a row of Activity leads to one that can be anywhere.
pub(super) fn near(s: &State, rows: El, stands: &[steady::Stand]) -> El {
    let goes = s.marked_message().is_some() || s.crew_ui.works.row.goes() || s.crew_ui.feeds.activity.jumps();
    let all = goes || stands.iter().any(steady::Stand::is_card);
    rows.virtualize(ROW).virtual_keep_mounted_up_to(if all { usize::MAX } else { FEW_ROWS })
}

/// The face, the name and under it all that somebody did and said at once.
pub(super) fn said(look: Look, face: El, line: NameLine, parts: Vec<El>) -> El {
    if look.code {
        return under_line(name_line(look, Some(face), line), parts);
    }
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
                .child(name_line(look, None, line))
                .child(col().key("body").w_full().pt(if look.phone { UNDER_NAME } else { 0.0 }).gap(BETWEEN).children(parts)),
        )
}

/// A card that waits for the person, of somebody whose turn is not on the page.
pub(super) fn waits(look: Look, face: El, name: String, card: El) -> El {
    let font = if look.code { sizes::speaker(look.phone, 500.0) } else { look.small(500.0) };
    let name = text(name).font(font).color(look.t.colors.foreground);
    if look.code {
        return under_line(row().gap(sizes::BESIDE_FACE).items_center().child(face).child(name), vec![card]);
    }
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(face)
        .child(col().grow(1.0).min_w(0.0).gap(10.0).child(name).child(card))
}

/// Code's own: what somebody said begins under their face, at the edge of the column. Under it stays
/// the room that the actions have there, which a group has in the line, so that both talks have the
/// same distance from one row to the next.
pub(super) fn under_line(line: El, parts: Vec<El>) -> El {
    col()
        .w_full()
        .pt(sizes::ROW)
        .pb(sizes::OVER_ACTIONS + sizes::ACTIONS + sizes::ROW)
        .hover_group()
        .child(line)
        .child(col().key("body").w_full().pt(sizes::ROW).gap(10.0).children(parts))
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

/// As wide as something of the person goes. The most on a phone in Crew is `phone`. In Code the column
/// around it says so.
fn widest(look: Look, el: El, phone: f32) -> El {
    match look.phone {
        _ if look.code => el,
        true => el.max_w(phone),
        false => el.max_w(COLUMN * 0.75),
    }
}

/// A person's message with Copy left of it. In Crew it is a whole row. The narrowest phone has less
/// room there than the bubble may take, so it gives way.
pub(super) fn bubble(look: Look, copy: Option<El>, words: El, pills: Option<El>) -> El {
    if look.code {
        // In a column the bubble is as wide as its longest line, as Code's is. So Copy is beside it.
        let copy = copy.map(|copy| copy.pin(Some(-32.0), Some(0.0), None, None));
        return bubble_around(look.t, words).key("bubble").max_w_full().min_w(0.0).children(copy).children(pills);
    }
    let boxed = col().px(14.0).py(8.0).radius(16.0).fill(look.t.colors.muted).child(words).children(pills);
    row()
        .w_full()
        .gap(4.0)
        .items_start()
        .justify_end()
        .hover_group()
        .children(copy)
        .child(widest(look, boxed.key("bubble").shrink().min_w(0.0), 300.0))
}

/// What stands over the lower edge of a message, at its right, and how much of the line there it takes.
pub(super) struct Pills {
    pub drawn: El,
    pub wide: f32,
}

/// A person's message: its pictures and files, and under them the words in their bubble. Without
/// words there is no bubble. `via` is where it was written, when that was not here.
pub(super) fn written(look: Look, via: Option<&'static str>, files: Option<El>, copy: Option<El>, words: Option<El>, pills: Option<Pills>) -> El {
    // "from Telegram" stands beside the pills.
    let beside = pills.as_ref().map_or(0.0, |pills| pills.wide);
    let pills = pills.map(|pills| pills.drawn);
    let (on_files, on_words) = if words.is_none() && files.is_some() { (pills, None) } else { (None, pills) };
    // Three squares on a phone, four on a desktop. The narrowest phone has two on a line.
    let files = files.map(|files| row().w_full().justify_end().child(widest(look, files.shrink().min_w(0.0), 304.0).children(on_files)));
    if look.code {
        let via = via.map(|via| ui::chat::via::words(look.t, look.phone, via).mr(16.0 + beside));
        let words = words.or_else(|| files.is_none().then(el)).map(|words| bubble(look, copy, words, on_words));
        // Under it stays the room that the actions have in Code's other talks.
        let under = row().w_full().h(sizes::ACTIONS).items_center().justify_end().children(via);
        let all = col().w_frac(sizes::WIDEST).items_end().gap(sizes::OVER_ACTIONS).children(files).children(words).child(under);
        return col().w_full().py(sizes::ROW).items_end().hover_group().child(all);
    }
    let under = if via.is_some() { UNDER_VIA } else { 0.0 };
    let via = via.map(|via| from_there(look, via, beside));
    let Some(files) = files else { return bubble(look, copy, words.unwrap_or_else(el), on_words).children(via).pb(under) };
    col()
        .w_full()
        .gap(8.0)
        .child(files)
        .children(words.map(|words| bubble(look, copy, words, on_words)))
        .children(via)
        .pb(under)
}

/// What a message with "from Telegram" under it keeps free besides, so that the words are not on the
/// next name.
const UNDER_VIA: f32 = 8.0;

/// "from Telegram", small, close under a person's message. It is as high as the space before the next
/// row, and that begins below [`UNDER_VIA`]. `beside` is what the pills take there.
fn from_there(look: Look, via: &'static str, beside: f32) -> El {
    let font = if look.phone { sans(13.0, 400.0, look.gap()) } else { sans(12.0, 400.0, look.gap()) };
    text(via).key("via").font(font).color(look.t.colors.muted_foreground).single_line().pin(None, None, Some(14.0 + beside), Some(UNDER_VIA - look.gap()))
}

/// "Yesterday", between two days.
pub(super) fn day_line(look: Look, words: String) -> El {
    row().w_full().min_h(20.0 + 2.0 * look.room()).py(look.room()).items_center().justify_center().child(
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
        .min_h(20.0 + 2.0 * look.room())
        .py(look.room())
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

#[cfg(test)]
#[path = "talk_tests.rs"]
mod tests;
