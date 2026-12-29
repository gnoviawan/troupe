//! The card of a job that a teammate goes on with until it is done, under the answer it began with:
//! how far it is, a row for each part with what proves it, and the buttons. It is one card from the
//! offer to the end, and its title, its line and its rows keep their places all the way: the title
//! has a line of its own, the line under it shares one of a fixed height with Stop, and all that
//! takes more words stands under the rows (`works_halts`). While a round runs the talk itself says
//! who works, so the card does not.

use model::acp::types::Session;
use model::crew::CrewMemberView;
use model::crew_rooms::TurnState;
use model::crew_works::{self as works, About, Press, Proof, Reader, Words};
use rune::{El, col, icon, row, text};
use theme::icons as i;
use troupe_protocol::ws::{CrewWork, CrewWorkAnswer as Answer, CrewWorkPart, CrewWorkState as Is, CrewWorkWhy as Why};
use ui::type_::{TEXT_TOUCH_MEDIUM, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use super::form_rows::{error, pressed};
use super::talk::{self, Look};
use super::works_group::{self, Spot};
use super::{local_time, routine_parts};
use crate::ids::now_ms;
use crate::{Route, State};

/// The place of the mark before a title and before a part.
pub(super) const MARK: f32 = 16.0;
/// The space at both sides of a card, and between a mark and its words.
pub(super) const SIDE: f32 = 12.0;
pub(super) const GAP: f32 = 10.0;
/// The words of the quiet line start here, as those of what a teammate remembered do.
const INDENT: f32 = super::remembered::INDENT;

/// The jobs whose card stands under the answer of `turn`. None when there is none. `folds` is
/// whether this page folds the earlier rounds away; one that shows all of them has no row for them.
pub(super) fn under(s: &State, look: Look, chat: &str, turn: &str, spot: Spot<'_>, folds: bool) -> Option<El> {
    let card = |work: &CrewWork| Card { folds, ..Card::of(s, look, work, spot) }.view();
    let works = s.works_here(chat, turn, spot.group());
    let cards: Vec<El> = works.map(|work| works_group::watched(card(work), works_group::card_key(&work.id))).collect();
    (!cards.is_empty()).then(|| col().key(format!("crew-works-{chat}-{turn}")).w_full().gap(6.0).children(cards))
}

pub(super) struct Card<'a> {
    pub s: &'a State,
    pub look: Look,
    pub work: &'a CrewWork,
    pub spot: Spot<'a>,
    member: Option<&'a CrewMemberView>,
    pub name: &'a str,
    /// Whether the teammate or the crew is paused.
    paused: bool,
    /// Without a link the card says what was last known, and takes no press.
    pub live: bool,
    /// The buttons it has on this device.
    pub presses: Vec<Press>,
    /// Why the last press did nothing.
    pub trouble: Option<String>,
    /// Whether the page folds the earlier rounds away.
    folds: bool,
}

impl<'a> Card<'a> {
    fn of(s: &'a State, look: Look, work: &'a CrewWork, spot: Spot<'a>) -> Self {
        let ui = &s.crew_ui.works;
        let member = s.crew.members.iter().find(|m| m.id == work.member_id).or_else(|| s.crew.past_member(&work.chat_id));
        let name = member.map_or("Your teammate", |m| m.name.as_str());
        let mut presses = if s.works_locked() { Vec::new() } else { works::presses(work, ui.picked(&work.id)) };
        let (trouble, blocks) = ui.trouble(work, name).map_or((None, false), |(words, blocks)| (Some(words), blocks));
        presses.retain(|press| !blocks || press.answer != Answer::GoOn);
        let paused = routine_parts::held(s, &work.member_id, now_ms() as i64);
        let live = super::today::link_live(s);
        Self { s, look, work, spot, member, name, paused, live, presses, trouble, folds: false }
    }

    fn view(&self) -> El {
        let c = &self.look.t.colors;
        let out = if works::is_line(self.work) {
            self.quiet()
        } else {
            let words = self.words();
            let mut parts = vec![self.head(&words)];
            parts.extend(self.rows());
            parts.extend(self.handed_on());
            // Over the buttons, so that it stays under the finger when those come and go.
            parts.extend(self.earlier().filter(|_| self.folds));
            parts.extend(self.foot(words.more));
            let lined = parts.into_iter().enumerate();
            let lined = lined.map(|(n, part)| if n == 0 { part } else { part.border_sides([1.0, 0.0, 0.0, 0.0], c.border) });
            col().w_full().radius(10.0).fill(c.card).border(1.0, c.border).children(lined.collect::<Vec<_>>())
        };
        let out = out.key(works_group::card_key(&self.work.id)).role("group").label(self.work.goal.clone());
        if self.live { out } else { out.opacity(0.6) }
    }

    pub fn key(&self, what: &str) -> String {
        format!("crew-work-{what}-{}", self.work.id)
    }

    fn words(&self) -> Words {
        let now = now_ms() as i64;
        // Without a link nobody knows whether the teammate is still at work: the time stands still.
        let since = self.work.working_since.and_then(|since| i64::try_from(since).ok()).unwrap_or(now);
        let next = self.work.next_at.and_then(|at| i64::try_from(at).ok()).map(|at| when(at, now));
        let ai = self.member.filter(|_| self.work.why == Some(Why::AiLimit)).and_then(|m| ai_name(self.s, m));
        let about = About {
            name: self.name,
            ai: ai.as_deref(),
            paused: self.paused,
            now: if self.live { now } else { since },
            next: next.as_deref(),
        };
        works::words(self.work, &about, Reader { asks: !self.s.works_locked(), phone: self.look.phone })
    }

    fn mark(&self) -> El {
        let c = &self.look.t.colors;
        // Between two rounds nothing in the talk says that it goes on.
        let between = self.work.state == Is::Working && self.work.phase.is_none() && !self.paused && self.live;
        let mark = if between && !self.talk_turns() {
            talk::spinner(self.look).key("turns")
        } else if self.work.why == Some(Why::Done) {
            icon(&i::CIRCLE_CHECK, MARK).color(c.success)
        } else {
            icon(&i::LIST_CHECKS, MARK).color(c.muted_foreground)
        };
        row().key("mark").w(MARK).h(20.0).shrink_by(0.0).center().child(mark.a11y_hidden())
    }

    /// Whether the talk itself says that the teammate works, also for the answer the job began with.
    fn talk_turns(&self) -> bool {
        let chat = &self.work.chat_id;
        match self.spot {
            Spot::Chat(_) => self.s.session.chat.acp.sessions.get(chat).is_some_and(Session::turn_busy),
            Spot::Group(p) => p.room.room.turns().any(|turn| turn.state == TurnState::Running && turn.chat_id.as_ref() == Some(chat)),
        }
    }

    /// The title at its whole width, and under it how far the job is beside the button to stop. The
    /// second line is as high with the button as without, so nothing under it moves when that goes.
    fn head(&self, words: &Words) -> El {
        let c = &self.look.t.colors;
        let phone = self.look.phone;
        let line = text(words.line.clone()).key("said").max_lines(if phone { 2 } else { 1 }).wrap_anywhere().grow(1.0).min_w(0.0);
        let line = if words.heading {
            line.font(self.look.small(500.0)).color(c.foreground)
        } else {
            line.font(self.look.small(400.0)).color(c.muted_foreground)
        };
        // The minutes of a job at work are no news to read out.
        let line = if works::goes_on(self.work) { line } else { line.role("status") };
        let title = text(self.work.goal.clone()).font(self.look.body(400.0)).color(c.foreground).wrap_anywhere();
        let stop = self.stop().map(|stop| self.button(stop, ButtonVariant::Secondary).shrink_by(0.0));
        col()
            .key("head")
            .w_full()
            .px(SIDE)
            .pt(if phone { 12.0 } else { 10.0 })
            .pb(if phone { 8.0 } else { 10.0 })
            .child(row().w_full().gap(GAP).items_start().child(self.mark()).child(title.grow(1.0).min_w(0.0)))
            .child(
                row()
                    .key("how-far")
                    .w_full()
                    .min_h(if phone || ui::pointer::coarse() { 44.0 } else { 28.0 })
                    .pl(MARK + GAP)
                    .gap(GAP)
                    .items_center()
                    .child(line)
                    .children(stop),
            )
    }

    /// The press that ends a job that goes on. It has its place in the head.
    pub fn stop(&self) -> Option<&Press> {
        self.presses.iter().find(|press| press.answer == Answer::Stop && works::goes_on(self.work))
    }

    /// The parts, each with its proof behind a press.
    fn rows(&self) -> Option<El> {
        let rows = works::rows(self.work);
        let mut out: Vec<El> = rows.shown.iter().map(|n| self.part(*n)).collect();
        if !rows.done.is_empty() {
            let key = self.key("done");
            let open = self.s.session.chat.reader.is_tool_open(&key);
            out.push(self.done(key, format!("{} done", rows.done.len()), open));
            out.extend(rows.done.iter().filter(|_| open).map(|n| self.part(*n)));
        }
        if out.is_empty() {
            return None;
        }
        let c = &self.look.t.colors;
        let lined = out.into_iter().enumerate();
        let lined = lined.map(|(n, part)| if n == 0 { part } else { part.border_sides([1.0, 0.0, 0.0, 0.0], c.border) });
        Some(col().key("parts").role("list").label("The parts of this job").w_full().children(lined.collect::<Vec<_>>()))
    }

    pub fn row(&self, mark: El, words: El, end: El) -> El {
        row()
            .w_full()
            .min_h(if self.look.phone { 44.0 } else { 40.0 })
            .px(SIDE)
            .py(5.0)
            .gap(GAP)
            .items_center()
            .child(row().w(MARK).shrink_by(0.0).center().child(mark.a11y_hidden()))
            .child(words.wrap_anywhere().grow(1.0).min_w(0.0))
            .child(end.shrink_by(0.0))
    }

    /// `line` as a button that opens what is under it. It stays under the finger: a talk that stands
    /// at its end would else go on to the new end.
    pub fn opens(&self, line: El, key: String, open: bool) -> El {
        let c = &self.look.t.colors;
        line.key(key.clone())
            .role("button")
            .expanded(open)
            .focusable(true)
            .radius(9.0)
            .focus_ring(2.0, -2.0, c.focus_ring)
            .hover(c.row_hover)
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                s.session.chat.reader.toggle_tool(&key);
                tx.keep_on_screen(key.clone());
            })
    }

    pub fn arrow(&self, open: bool) -> El {
        let glyph = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
        icon(glyph, 14.0).color(self.look.t.colors.muted_foreground).a11y_hidden()
    }

    /// What is done, behind one row when there is much of it.
    pub(super) fn done(&self, key: String, said: String, open: bool) -> El {
        let c = &self.look.t.colors;
        let words = text(said.clone()).font(self.look.body(400.0)).color(c.muted_foreground);
        let line = self.row(icon(&i::CHECK, MARK).color(c.success), words, self.arrow(open));
        col().key("done").role("listitem").w_full().child(self.opens(line, key, open).label(said))
    }

    fn part(&self, n: usize) -> El {
        let c = &self.look.t.colors;
        let part = &self.work.parts[n];
        let mark = match (part.done, works::is_seen(part)) {
            (true, true) => icon(&i::CHECK, MARK).color(c.success),
            (true, false) => icon(&i::CHECK, MARK).color(c.muted_foreground),
            (false, _) => icon(&i::CIRCLE_DASHED, MARK).color(c.muted_foreground),
        };
        let words = text(part.text.clone()).font(self.look.body(400.0)).color(c.foreground);
        let word = works::part_word(part, self.look.phone);
        let word = text(word).key("word").font(self.look.small(400.0)).color(c.muted_foreground).single_line();
        let line = self.row(mark, words, word);
        let out = col().key(format!("part-{n}")).role("listitem").w_full();
        let Some(proof) = works::proof(part) else { return out.child(line) };
        let key = format!("{}-{n}", self.key("part"));
        let open = self.s.session.chat.reader.is_tool_open(&key);
        let line = self.opens(line, key, open).label(format!("{}: {}", part.text, works::part_word(part, false)));
        out.child(line).children(open.then(|| self.proof(n, part, &proof)))
    }

    /// Where the person can check a part. What the teammate wrote is shown as it is written, and an
    /// address opens only after the question every link of a chat has.
    fn proof(&self, n: usize, part: &CrewWorkPart, proof: &Proof<'_>) -> El {
        let c = &self.look.t.colors;
        let name = self.name;
        let (words, way) = match *proof {
            Proof::Link { url, words } => {
                let to = url.to_owned();
                let open = self.way("Open page", part).on_press(move |s: &mut State| s.request_link_open(&to));
                (words.unwrap_or(url).to_owned(), Some(open))
            }
            Proof::File(file) => (file.to_owned(), self.open_file(file, part)),
            Proof::Missing(file) => (format!("{name} named \u{201c}{file}\u{201d}, but that file is not there."), None),
            Proof::Words(words) => (format!("{name} says: \u{201c}{words}\u{201d}"), None),
        };
        let words = text(words).font(self.look.small(400.0)).color(c.muted_foreground).wrap_anywhere();
        col()
            .key(format!("{}-{n}", self.key("proof")))
            .w_full()
            .pl(SIDE + MARK + GAP)
            .pr(SIDE)
            .pb(SIDE)
            .gap(8.0)
            .child(words)
            .children(way.map(|way| row().w_full().child(way.key(format!("{}-{n}", self.key("open"))))))
    }

    fn way(&self, words: &str, part: &CrewWorkPart) -> El {
        let size = if self.look.phone { ButtonSize::Touch } else { ButtonSize::Xs };
        let button = Button::new(words).variant(ButtonVariant::Secondary).size(size).build(self.look.t);
        self.reach(button.label(format!("{words}: {}", part.text)))
    }

    /// In Crew the file opens over the talk, as every file there does, and in Code as a tab. None in a
    /// chat's own window, which shows no files, and before anybody knows the folder.
    fn open_file(&self, file: &str, part: &CrewWorkPart) -> Option<El> {
        if matches!(self.s.route, Route::ThreadWindow(_)) {
            return None;
        }
        let home = super::about::member_home_path(self.s, self.member?)?;
        let file = works::file_in(file, &home).to_owned();
        if self.s.in_crew() {
            let chat = self.work.chat_id.clone();
            let open = move |s: &mut State| s.view_linked_file(Some(chat.as_str()), &file, (Some(home.as_str()), None));
            return Some(self.way("Open", part).on_press(open));
        }
        let path = super::about::member_file_path(&home, &file);
        Some(self.way("Open file", part).on_press(move |s: &mut State| super::about::open_path_in_code(s, &path)))
    }

    /// The button for one press. While its answer is on the way it is as wide as it was, with a
    /// spinner in place of its words.
    pub fn button(&self, press: &Press, variant: ButtonVariant) -> El {
        let phone = self.look.phone;
        let asked = self.s.crew_ui.works.asked(&self.work.id);
        let slug = match press.answer {
            Answer::GoOn => "go",
            Answer::No => "no",
            Answer::Stop => "stop",
            Answer::LookNow => "look",
            Answer::Unknown => "other",
        };
        let (size, font, side) =
            if phone { (ButtonSize::Touch, TEXT_TOUCH_MEDIUM, 16.0) } else { (ButtonSize::Xs, TEXT_XS_MEDIUM, 8.0) };
        let button = Button::new(press.words).variant(variant).size(size).disabled(!self.live).settling(asked.is_some());
        let out = if asked == Some(press) {
            let width = rune::text::advance(press.words, font).ceil() + 2.0 * side;
            button.bare().leading(talk::spinner(self.look)).build(self.look.t).w(width)
        } else {
            button.build(self.look.t)
        };
        let out = self.reach(out.label(format!("{}: {}", press.words, self.work.goal)).key(self.key(slug)));
        let (id, press) = (self.work.id.clone(), press.clone());
        pressed(out, !self.live, move |s| s.press_work(&id, press.clone()))
    }

    /// A finger on a desktop window needs the same room as on a phone.
    fn reach(&self, button: El) -> El {
        if self.look.phone || ui::pointer::coarse() { button.min_h(44.0) } else { button }
    }

    /// A job that was left before it began, in one line.
    fn quiet(&self) -> El {
        let c = &self.look.t.colors;
        let side = if self.look.phone { 44.0 } else { 28.0 };
        let mark = icon(&i::LIST_CHECKS, 14.0).color(c.muted_foreground).a11y_hidden();
        let words = text(self.words().line).key("said").font(self.look.small(400.0)).color(c.muted_foreground).wrap_anywhere();
        let line = row()
            .w_full()
            .gap(2.0)
            .items_start()
            .child(row().w(INDENT - 2.0).min_h(side).shrink_by(0.0).items_center().child(mark))
            .child(row().min_w(0.0).shrink().min_h(side).items_center().child(words.min_w(0.0).shrink().role("status")))
            .children(self.presses.iter().map(|press| self.button(press, ButtonVariant::Ghost).shrink_by(0.0)).collect::<Vec<_>>());
        let trouble = self.trouble.as_deref().map(|words| row().w_full().pl(INDENT).child(error(self.look.t, words, self.look.phone)));
        col().w_full().child(line).children(trouble)
    }
}

/// "at 15:00", "tomorrow at 08:00", "on Mon 4 Jan at 08:00".
pub(super) fn when(at: i64, now: i64) -> String {
    let clock = local_time::clock(at);
    match local_time::slot_day(at, now) {
        None => format!("at {clock}"),
        Some(_) if local_time::is_tomorrow(at, now) => format!("tomorrow at {clock}"),
        Some(day) => format!("on {day} at {clock}"),
    }
}

/// What the teammate thinks with, by the name its user knows. None for one this app does not know.
pub(super) fn ai_name(s: &State, member: &CrewMemberView) -> Option<String> {
    let id = super::about::brain_agent(member);
    let agent = s.session.composer.agents.iter().find(|agent| agent.id == id)?;
    Some(model::setup::agents::crew_name(id, &agent.name))
}
