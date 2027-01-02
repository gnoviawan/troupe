//! Crew's reading view, for every chat of a teammate that Crew shows. Tool detail is opt-in; a
//! pending approval sits where it was asked (mockup 14), and a question is the last row. Work that
//! the person only reads shows every step. Never expose raw transport errors as conversation text.
use super::code_chat::teller;
use super::doing::{self, Doing};
use super::group_runs;
use super::talk::{self, COLUMN, Look, NameLine, Said, Step, Went, steady::{self, Stand}};
use super::talk_seen::Marks;
use super::works_rounds::{self, Rounds};
use crate::State;
use model::acp::types::{ChatMessage, Object, Role};
use model::crew::CrewMemberView;
use model::crew_posts::{self, Kind, Post};
use rune::{El, col, el, icon, row, text};
use std::collections::BTreeMap;
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::chat::attachments::Stands;
use ui::chat::picture::Pictures;
use ui::markdown::Kept;
use ui::{Button, ButtonSize, ButtonVariant};

/// The face beside what a teammate said.
pub(super) const FACE: f32 = 32.0;
/// The height of the row that says what a teammate does, under their own words.
const WORKING: f32 = 20.0;
/// Where the words of an answer begin: beside its face.
const WORDS: f32 = FACE + 12.0;

/// How near the top of a talk its older messages are read.
const NEAR_TOP: f32 = 240.0;
/// How many of them at once.
const OLDER: usize = 100;

/// The column of all rows of a talk, in its scroller.
pub(super) fn rows_key(session: &str) -> String {
    format!("crew-chat-rows-{session}")
}

pub fn view(
    s: &State,
    t: &'static Tokens,
    member: &CrewMemberView,
    session: &str,
    phone: bool,
) -> El {
    let look = Look::new(t, phone);
    // Work that is only to read is opened to see how it went, so nothing of it is left out.
    let read = s.only_reads(session);
    let all = read || s.crew.detailed;
    let hooks = Kept::new(&super::group_transcript::hooks(s, t, &crate::chat_cards::CardIn::Chat(session.to_owned()), look.prose()));
    let crew: Vec<&CrewMemberView> = s.crew.members.iter().collect();
    // A growth stack, as the Code transcript is: each row's place follows the drawn height of the
    // rows above. In a plain column a streamed line draws at once while the rows below still
    // glide to their new place, so they cover it.
    let mut content = col()
        .key(rows_key(session))
        .w_full()
        .max_w(COLUMN)
        .gap(look.gap())
        .pt(if phone { 14.0 } else { 24.0 })
        .pb(24.0)
        .growth(rune::GrowthSpec::default());
    let messages = s
        .session
        .chat
        .acp
        .messages
        .get(session)
        .map_or(&[][..], Vec::as_slice);
    let tools = s
        .session
        .chat
        .acp
        .tool_calls
        .get(session)
        .map_or(&[][..], Vec::as_slice);
    let tools = super::skill_steps::in_chat(s, session, messages, tools);
    // Tool calls stand ahead of the message that came after them.
    let mut next_tool = 0;
    let mut handed = super::transcript_hand_offs::HandedOff::of(s, t, member, session, phone);
    let mut told = super::remembered::Told::of(s, look, session, messages);
    let mut hired = false;
    let shown: Vec<_> = messages.iter().filter(|m| model::crew::simple_message(&m.role)).collect();
    let newest = shown.iter().rposition(|m| m.role != Role::User).filter(|_| s.crew.detailed);
    let mut item = super::approval_card::chat_item(s, t, session, phone);
    let mut asks = item.as_ref().map_or_else(String::new, |i| i.shape.clone());
    // What goes again: a card, or the row for the first word.
    let mut stands: Vec<Stand> = item.iter().filter(|i| i.asked.is_some()).map(|i| Stand::card(&i.id)).collect();
    // How many messages and steps stand over the card.
    let mut over = (0, 0);
    // Whether the last row drawn is the member's own, so that a card under it needs no face.
    let mut theirs = false;
    // Whether that row has steps and no words yet.
    let mut only_steps = false;
    // What was said in a group is in the group: here one line opens it. Detailed shows all of it.
    let runs = if all { BTreeMap::new() } else { group_runs::runs(handed.posts, &shown) };
    let rounds = if all { Rounds::default() } else { Rounds::of(s, session, &shown) };
    // The last message of the run that is left out.
    let mut folded: Option<usize> = None;
    let mut marks = Marks::of(s, look, session);
    let mut went_on = super::another_ai_view::WentOn::of(s, session);
    // An answer that ended a moment ago goes on until what it made is there, and both come in one frame.
    let ends = s.made_awaited_in(session);
    let busy = ends || s.session.chat.acp.sessions.get(session).is_some_and(model::acp::types::Session::turn_busy);
    let question = s.session.chat.acp.pending_questions.values().any(|q| q.session_id == session) || s.crew_question(session).is_some();
    stands.extend(s.crew_question(session).map(|asked| Stand::card(asked.id())));
    // What stands under the last message: what it handed off, what goes on, and what was noted.
    let mut under_last = None;
    for (n, message) in shown.iter().enumerate() {
        // The steps and the hand-offs before this message are the run's too.
        let after_run = folded.is_some();
        folded = folded.filter(|last| n <= *last).or_else(|| rounds.folds(n));
        let mut steps = Vec::new();
        while let Some(tool) = tools.get(next_tool) {
            if came_after(tool, message) {
                break;
            }
            steps.push(&**tool);
            next_tool += 1;
        }
        if after_run {
            steps.clear();
        }
        // Steps stand with the words that came after them. Those before the person's next message,
        // or before a card, have no such words.
        let card = item.take_if(|i| i.at < message.timestamp);
        let alone = match &card {
            _ if message.role == Role::User => steps.len(),
            Some(card) => steps.partition_point(|tool| tool_at(tool) <= card.at),
            None => 0,
        };
        let with = steps.split_off(alone);
        if let Some(first) = steps.first() {
            content = content.children(marks.before(tool_at(first), None)).child(steps_alone(s, look, member, session, &steps));
        }
        if card.is_some() {
            over = (n, next_tool - with.len());
        }
        content = content.children(card.map(|i| asked(s, look, member, session, i, true)));
        let from = with.first().map_or(message.timestamp, |first| tool_at(first));
        let went = went_on.before(look, &member.name, &message.id);
        if went.is_some() && folded.is_none() {
            // The line belongs to the day of the message under it.
            content = content.children(marks.lines(from, false));
        }
        content = content.children(went);
        theirs = message.role != Role::User && folded.is_none();
        let mut handed_off = None;
        match message.role {
            Role::User if after_run => handed.skip(crew_posts::turn_id(&message.id)),
            Role::User => content = content.children(handed.next(crew_posts::turn_id(&message.id))),
            _ => handed_off = handed.before(message.timestamp),
        }
        if message.role == Role::User {
            content = content.children(told.next(message, !after_run));
        }
        if folded.is_none() {
            content = content.children(marks.before(from, theirs.then_some(message.timestamp)));
        }
        if let Some(run) = runs.get(&n) {
            folded = Some(run.last);
            content = content.child(group_runs::line(look, &message.id, run, marks.say_the_day_of(run.at)));
        }
        if folded.is_some() {
            continue;
        }
        // Under the message it came with, so over the answer.
        let knows = super::knows::line(s, look, member, message).map(|line| line.pl(if phone { 0.0 } else { FACE + 12.0 }));
        let mut words = group_runs::words(message);
        if message.role == Role::User
            && let Some(update) = model::acp::subagent_update::parse(&message.blocks)
        {
            let name = doing::helper_updates(update.items.len());
            let body = ui::chat::subagent_update::plain(&update.items);
            let post = Post { kind: Kind::SubAgents, name: &name, body: &body };
            content = content.child(post_marker(s, look, &post, &message.id, &clock(message.timestamp), all)).children(knows);
            continue;
        }
        if message.role == Role::User
            && let Some(post) = crew_posts::read(&message.id, &words).or_else(|| crew_posts::notice(&message.id, &words))
        {
            if rounds.begins(n) {
                content = content.children(knows);
                continue;
            }
            let time = clock(message.timestamp);
            let Some(marker) = handed.marker(&post, &message.id, &time) else {
                content = content.child(post_marker(s, look, &post, &message.id, &time, all)).children(knows);
                continue;
            };
            content = content.child(marker);
            // What a person wrote in a group is their message here too.
            if post.kind != Kind::Group || post.hand_off(|_| true).is_some() || post.body.is_empty() {
                content = content.children(knows);
                continue;
            }
            // Unless the group's routine posted it.
            if let Some(posted) = super::routines::posted::in_chat(s, look, &post, &message.id, &time) {
                content = content.child(posted).children(knows);
                continue;
            }
            words = post.body.to_owned();
        }
        let via = model::crew_via::of(message);
        let is_elsewhere = model::crew_via::is_elsewhere(message);
        if message.role == Role::User
            && !is_elsewhere
            && message.blocks.iter().all(|b| b.get("text").is_some())
            && model::crew_intro::hired_marker(&words).is_some()
        {
            // A Retry puts the marker on record again, but they were hired once.
            if !std::mem::replace(&mut hired, true) {
                let words = hired_words(message.timestamp);
                let marker = marker_row(look, &i::USER_PLUS, words, false);
                content = content.child(marker.key(format!("crew-hired-marker-{}", message.id)));
            }
            continue;
        }
        // What a phone's message quotes is drawn by `written`.
        let (reply, typed) = if theirs || is_elsewhere { (None, words.as_str()) } else { model::crew_via::split(&words) };
        // They read a message of a group, and the sign that they have nothing to add is not for a person.
        let answer = (message.role != Role::User).then(|| model::crew_hearing::said(typed, message.streaming));
        // A reaction can come before the work, and then an answer comes too.
        let goes_on = shown.get(n + 1).map_or(busy, |next| next.role != Role::User);
        let (words, passed) = answer.map_or_else(
            || (typed.to_owned(), None),
            |answer| (answer.words, answer.reacted.filter(|_| goes_on).or(answer.passed)),
        );
        let prose = if let Some(passed) = passed {
            marker_row(look, &i::CHECK, passed, false).key("passed")
        } else if is_elsewhere {
            super::written::elsewhere(s, look, &words, &crew)
        } else {
            super::group_transcript::prose(s, t, &message.id, &words, message.streaming, &hooks)
        };
        let items = model::chat_media::attachments(&message.blocks);
        let media = ui::chat::attachments::media_blocks(
            t,
            &format!("media-{}", message.id),
            &items,
            Pictures::of(hooks.hooks(), phone),
            if message.role == Role::User { Stands::Own } else { Stands::Reply },
        );
        let key = format!("crew-message-{}", message.id);
        let own = Said { session, id: &message.id, words: &words };
        let can_copy = !message.streaming && !words.trim().is_empty();
        let copy = (can_copy && !phone).then(|| super::skill_press::beside(s, look, own, talk::copy(s, look, own)));
        let copy = copy.map(|copy| if theirs { super::reply::beside(s, look, own, &member.name, copy) } else { copy });
        if message.role == Role::User {
            let is_shown = |to: &str| shown[..n].iter().position(|m| m.id == to).is_some_and(|at| !rounds.hides(at) && !group_runs::hides(&runs, at));
            let quote = reply.map(|reply| super::reply::quote(s, t, look.prose(), (session, &message.id), &reply, is_shown, phone).0);
            let prose = col().w_full().child(prose);
            let body = match quote {
                Some(quote) => Some(super::reply::over(quote, &words, prose)),
                None => (media.is_none() || !words.trim().is_empty()).then_some(prose),
            };
            let body = body.map(|body| super::unseen::words(s, body, session, &message.id));
            let written = talk::written(look, via, media, copy, body, None);
            let written = super::unseen::message(s, talk::held(look, written.key(key), own, false), session, &message.id);
            content = content.child(written).children(knows);
            continue;
        }
        let took = with.first().map(|first| (message.timestamp - tool_at(first)) as i64);
        // A phone has no pointer to find Copy with, so an answer with nothing under it shows it.
        let mut under = None;
        if n + 1 == shown.len() {
            let after = under_last.insert([handed.next(None), handed.rest(), told.last()]);
            let ends = item.is_none() && next_tool == tools.len() && !question && after.iter().all(Option::is_none);
            under = (phone && can_copy && !busy && ends).then(|| super::reply::beside(s, look, own, &member.name, talk::copy(s, look, own)));
        }
        // The first piece of an answer can be blank. It has the height of the line that comes.
        let line = if message.streaming { look.prose().line_height } else { 0.0 };
        let prose = col().w_full().min_h(line).child(prose).children(media);
        let words = talk::held(look, prose.key(key), own, true);
        let parts = tool_steps(s, look, member, session, &with, took).into_iter().chain(handed_off).chain([words]).chain(under);
        // The steps are here before the words: the row keeps its name when they come.
        let id = with.first().map_or(message.id.as_str(), |first| ui::chat::timeline::tool_id(first));
        // No answer has on record what gave it, so only the newest one says what the chat runs on,
        // unless that is something else since it was asked.
        let is_newest = newest == Some(n) && {
            let asked = shown[..n].iter().rfind(|m| m.role == Role::User).map_or(message.timestamp, |m| m.timestamp);
            !s.thought_otherwise(&member.id, asked)
        };
        let after = is_newest.then(|| runs_on(s, member, session)).flatten();
        let over = Over { at: message.timestamp, after, copy };
        let whole = said(s, look, member, session, over, parts.collect()).key(format!("crew-said-{id}"));
        content = content.child(super::reply::marked(s, look, &message.id, whole));
    }
    let now_in = runs.values().next_back().filter(|run| folded == Some(run.last)).map(|run| run.group.name.as_str());
    let mut later = Vec::new();
    if now_in.is_some() {
        handed.skip(None);
    }
    let [handed_off, goes_on, noted] = under_last.unwrap_or_else(|| {
        let next = if now_in.is_none() { handed.next(None) } else { None };
        [next, handed.rest(), if now_in.is_none() { told.last() } else { None }]
    });
    if now_in.is_none() {
        let mut steps: Vec<&Object> = tools[next_tool..].iter().map(|tool| &**tool).collect();
        // What they did since the answer goes under it.
        let since = item.as_ref().map_or(steps.len(), |i| steps.partition_point(|tool| tool_at(tool) <= i.at));
        later = steps.split_off(since);
        if let Some(first) = steps.first() {
            content = content.children(marks.before(tool_at(first), None)).child(steps_alone(s, look, member, session, &steps));
            (theirs, only_steps) = (true, true);
        }
    }
    content = content.children(handed_off).children(goes_on);
    if item.is_some() {
        asks.push_str(if theirs { " under their words" } else { " under their name" });
        over = (shown.len(), tools.len() - later.len());
    }
    // The waiting card is the last row there is, and the one with an answer on its way until the
    // teammate goes on.
    let waiting = later.is_empty() && item.as_ref().is_some_and(|i| i.asked.is_some());
    content = content.children(item.map(|i| asked(s, look, member, session, i, theirs)));
    if let Some(first) = later.first() {
        content = content.children(marks.before(tool_at(first), None)).child(steps_alone(s, look, member, session, &later));
        (theirs, only_steps) = (true, true);
    }
    content = content.children(noted).children(went_on.last(look, &member.name));
    // Nothing is being worked on while the card or a question waits for the user.
    if busy && !waiting && !question {
        // The first word takes the room under the row, so that nothing over it moves. What is said in a
        // group is not said here.
        let words = look.prose().line_height;
        let room = match now_in {
            Some(_) => 0.0,
            None if !theirs => look.first_word() + look.gap() + WORKING,
            None if only_steps => WORKING + talk::BETWEEN + words,
            None => 0.0,
        };
        stands.extend((room > 0.0).then(|| Stand::row("first-word")));
        let row = working(s, look, member, session, now_in, theirs, ends);
        content = content.child(col().key("crew-now-room").w_full().min_h(room).child(row));
    }
    if !messages.is_empty() && !busy && !waiting && !question {
        content = content.children(super::app_notice::rows(s, look, member, session));
    }
    // Nobody says hello in a chat that is not the teammate's own.
    if messages.is_empty() && !busy && !waiting && !question && s.crew_home_member(session).is_none() {
        let words = text("Nothing here yet.").key("crew-chat-empty").font(look.body(400.0)).color(t.colors.muted_foreground);
        return talk::nothing_yet("crew-chat-nothing-yet", teller(s, t, member, session, 48.0).0, [words]);
    }
    if messages.is_empty() && !busy && !waiting && !question {
        let id = session.to_owned();
        let ideas = talk::ideas(look, [member], |idea, _| {
            let id = id.clone();
            move |s: &mut State, tx: &mut rune::Tx| {
                let typed = s.draft_mut(&crate::composer::Host::Chat(id.clone())).edit.text.trim();
                // What somebody typed themselves stays.
                if typed.is_empty() || model::crew_intro::is_idea(typed) {
                    s.seed_composer(&id, idea.words, tx);
                }
            }
        });
        let hello = super::intro::empty_chat(s, t, member, phone).items_center();
        let face = super::member_view::avatar_on_page(s, member, 48.0, ui::crew_face::Motion::Still);
        return talk::nothing_yet("crew-chat-nothing-yet", face, [hello].into_iter().chain(ideas));
    }
    // Nothing that holds a card grows or fades: it and the rows by it take their places at once.
    // It stays so while the card waits: it is pressed where it is drawn.
    let swapped = ui::workspace::swapped("crew-chat-asks", format!("{session} {asks} {over:?} {}", works_rounds::chat_shape(s, session)));
    // The first that comes of an answer lands at once too: it takes the place of the row with the
    // same face that said what the teammate does, and a row that faded there would show both. It
    // is noted before the answer too, so the first of a second try counts as well.
    let asked = shown.iter().rfind(|m| m.role == Role::User).map_or("", |m| m.id.as_str());
    let answers = ui::workspace::swapped("crew-chat-answers", format!("{session} {asked} {theirs}")) && theirs;
    // So does the first word after steps, which takes the room that was kept for it.
    let words = ui::workspace::swapped("crew-chat-first-word", format!("{session} {asked} {only_steps}")) && theirs && !only_steps;
    let made = ui::workspace::swapped("crew-chat-made", format!("{session} {}", s.made_shape()));
    let content = if swapped || answers || words || made || s.chat_card_waits(session) { content.instant_changes() } else { content };
    let typed = shown.iter().rfind(|m| steady::is_persons(m)).map(|m| m.id.as_str());
    let content = talk::near(s, content, &stands);
    let content = steady::keep(s, look, session, &rows_key(session), content, stands, &steady::at(s, typed));
    let (id, top) = (session.to_owned(), session.to_owned());
    let list = super::card_places::scrolls(col(), session)
        .key(ui::chat::scroll_key(session))
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .px(if phone { 16.0 } else { 24.0 })
        .scroll(rune::ScrollSpec { stick_bottom: true })
        // What is read stays put when something above it grows or arrives.
        .scroll_anchor()
        .on_at_bottom_if(move |s: &mut State, at_end| s.talk_at_end(&id, at_end))
        .on_near_top_if(NEAR_TOP, move |s: &mut State, near| s.talk_near_top(&top, near))
        .child(super::question::after(s, t, member, session, phone, content))
        .thin_bar(t);
    // Scrolled up, the way back shows. It is marked while a card or a question waits there.
    let waits = usize::from(waiting || question);
    let jump = s.session.chat.reader.is_away(session).then(|| ui::chat::latest::scroll_to_latest::<State>(t, session, waits));
    // Older messages that are read or did not come. That there are no more needs no word.
    let older = ui::chat::older_status::older_banner_kind(&s.session.chat.acp, session)
        .map(|kind| ui::chat::older_status::banner(t, kind, session, crate::chat_view::lenses().step));
    super::unseen::stands(el(), session).key(format!("chat-transcript-{session}")).w_full().grow(1.0).min_h(0.0).child(list).children(older).children(jump)
}

impl State {
    /// The top of a talk came near, or is far again. A page can be shorter than the window, so more
    /// of them are read as long as it stays near (`crew_talk_tick`).
    pub(super) fn talk_near_top(&mut self, session: &str, near: bool) -> bool {
        let talk = &mut self.crew_ui.talk;
        talk.near_top = near.then(|| session.to_owned());
        talk.older_than = None;
        near && self.read_older_in(session)
    }

    /// The end of a talk came into view, or left it. Back at the end, what was read back is let go,
    /// as in Code. A talk whose top is in view as well would read it and let it go in turn.
    pub(super) fn talk_at_end(&mut self, session: &str, at_end: bool) -> bool {
        let changed = self.session.chat.reader.set_at_end(session, at_end);
        if changed && at_end && self.crew_ui.talk.near_top.as_deref() != Some(session) {
            self.acp_step(model::acp::Event::ClearSessionBackfill(session.to_owned()));
        }
        changed
    }

    /// Asks for the messages before the ones that are here. A page that did not come waits for the
    /// person, who has Try again over the talk.
    pub(super) fn read_older_in(&mut self, session: &str) -> bool {
        let acp = &self.session.chat.acp;
        if !acp.history_cut(session) || acp.loading_older(session) || acp.older_failed(session) {
            return false;
        }
        let first = acp.messages.get(session).and_then(|messages| messages.first()).map(|message| message.id.clone());
        if first.is_none() || first == self.crew_ui.talk.older_than {
            return false;
        }
        self.crew_ui.talk.older_than = first;
        self.acp_step(model::acp::Event::LoadOlderMessages(session.to_owned(), OLDER));
        true
    }
}

/// Over what the member did and said: when, what they ran on, and Copy.
#[derive(Default)]
struct Over {
    at: f64,
    after: Option<String>,
    copy: Option<El>,
}

/// Something the member did and said: face, name, time, then `parts`.
fn said(s: &State, look: Look, member: &CrewMemberView, session: &str, over: Over, parts: Vec<El>) -> El {
    let (face, name) = teller(s, look.t, member, session, FACE);
    talk::said(look, face, NameLine { name, time: Some(clock(over.at)), so_far: None, after: over.after, copy: over.copy }, parts)
}

/// The AI a chat runs on, and the model that is set for it, as a group's turn says it. The chat of
/// a teammate who got another AI since stays with its own, and that one's model is not known.
fn runs_on(s: &State, member: &CrewMemberView, session: &str) -> Option<String> {
    let id = s.chat_config_id(session)?;
    let agent = s.session.composer.agents.iter().find(|agent| agent.id == id)?;
    let same = super::about::brain_agent(member) == id;
    let runs = if same { super::about::runs_on(s, member) } else { vec![agent.name.clone()] };
    Some(runs.iter().map(|part| format!("· {part}")).collect::<Vec<_>>().join(" "))
}

/// Steps that no words came after yet.
fn steps_alone(s: &State, look: Look, member: &CrewMemberView, session: &str, steps: &[&Object]) -> El {
    let (id, at) = steps.first().map_or(("none", 0.0), |first| (ui::chat::timeline::tool_id(first), tool_at(first)));
    let parts = tool_steps(s, look, member, session, steps, None).into_iter().collect();
    said(s, look, member, session, Over { at, ..Over::default() }, parts).key(format!("crew-said-{id}"))
}

/// An approval's row, the same one before and after the answer. It is never a part of a message or
/// of the steps: a card that went from one to the other was on screen twice while the first left. A
/// card with nothing of the member's above it has their face over it.
fn asked(
    s: &State,
    look: Look,
    member: &CrewMemberView,
    session: &str,
    item: super::approval_card::ChatItem,
    theirs: bool,
) -> El {
    let row = match item.asked.filter(|_| !theirs) {
        Some(at) => said(s, look, member, session, Over { at, ..Over::default() }, vec![item.el]),
        None => col().w_full().pl(44.0).child(item.el),
    };
    row.key(format!("crew-approval-place-{}", item.id))
}

/// Whether a tool call came after a message, by the number each got as it arrived. Their times do not
/// tell: a turn that arrives at once has one time, and what was loaded has those of another computer.
pub(super) fn came_after(tool: &Object, message: &ChatMessage) -> bool {
    match (tool.get("seq").and_then(serde_json::Value::as_f64), message.seq) {
        (Some(call), Some(said)) => call > said,
        _ => tool_at(tool) > message.timestamp,
    }
}

/// A tool call's host timestamp.
pub(super) fn tool_at(tool: &Object) -> f64 {
    tool.get("timestamp").and_then(serde_json::Value::as_f64).unwrap_or(0.0)
}

pub(super) fn clock(ms: f64) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::DateTime::from_timestamp_millis(ms as i64)
            .map(|date| {
                date.with_timezone(&crate::ids::local_zone())
                    .format("%H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        format!("{:02}:{:02}", date.get_hours(), date.get_minutes())
    }
}

/// "Hired today", or "Hired 17 Dec" on a later day. `at` is host time in ms.
pub(crate) fn hired_words(at: f64) -> String {
    let at = at as i64;
    if super::local_time::days_from(at, crate::ids::now_ms() as i64) == 0 {
        "Hired today".to_owned()
    } else {
        format!("Hired {}", super::local_time::day_date(at))
    }
}

/// A work row that stands in for a message nobody typed. `whole` breaks its words over lines.
pub(super) fn marker_row(look: Look, glyph: &'static rune::Icon, words: String, whole: bool) -> El {
    let c = &look.t.colors;
    let words = text(words).font(look.small(400.0)).color(c.muted_foreground).shrink().min_w(0.0);
    let words = if whole { words.wrap_anywhere() } else { words.single_line().truncate() };
    row()
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(words)
}

/// The time of a marker, after its words. A long name gives way to it.
pub(super) fn marker_time(look: Look, time: &str) -> El {
    text(format!("· {time}")).font(look.small(400.0)).color(look.t.colors.muted_foreground).single_line().shrink_by(0.0)
}

/// The start of a turn the host began, such as a routine's run or a hand-off: a work row in place
/// of the message it posted. What it asked stands under it where `all` is shown. An idea shows that
/// always, unless its title says it all: the person started it, perhaps in their own words.
pub(super) fn post_marker(s: &State, look: Look, post: &Post<'_>, id: &str, time: &str, all: bool) -> El {
    let slug = match post.kind {
        Kind::Routine => "routine",
        Kind::Group => "group",
        Kind::HandOff => "hand-off",
        Kind::Idea => "idea",
        Kind::Notice => "notice",
        Kind::SubAgents => "sub-agent",
    };
    let (idea, routine) = (post.kind == Kind::Idea, post.kind == Kind::Routine);
    // The detailed view names the kind of turn too (mockup 13). The sign of a routine is that word.
    let lead = post.kind.word().filter(|_| !routine && (s.crew.detailed || idea)).map(|word| format!("{word} · ")).unwrap_or_default();
    let words = format!("{lead}{}", post.name);
    let glyph = ui::chat::crew_post::glyph(post);
    let marker = if idea {
        marker_row(look, glyph, format!("{words} · {time}"), true)
    } else {
        marker_row(look, glyph, words, false).child(marker_time(look, time))
    };
    let marker = if routine { marker.role("group").label(format!("Started by the routine “{}” · {time}", post.name)) } else { marker };
    let out = col().key(format!("crew-{slug}-marker-{id}")).w_full().gap(4.0).child(marker);
    let body = format!("crew-{slug}-marker-body-{id}");
    if routine {
        return out.children(all.then(|| instructions(s, look, post, id, &body)).flatten());
    }
    let shows = if idea { post.body != post.name } else { all };
    out.children((shows && !post.body.is_empty()).then(|| post_body(look.t, body, post.body, look.phone)))
}

/// What a routine asks for and what came in, each behind a press. What the host adds for the
/// teammate stays in the chat's record: a person has no use for it.
fn instructions(s: &State, look: Look, post: &Post<'_>, id: &str, body: &str) -> Option<El> {
    let (task, arrived) = post.task();
    let open = |key: &str| s.session.chat.reader.is_tool_open(key);
    let press = |key: String, words: String, open: bool| {
        Button::new(words)
            .variant(ButtonVariant::Ghost)
            .size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(look.t)
            .key(format!("{key}-open"))
            .expanded(open)
            .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&key))
    };
    let (came, came_open) = (format!("crew-routine-came-{id}"), open(&format!("crew-routine-came-{id}")));
    let shown = open(body);
    let mut ways = Vec::new();
    let mut under = Vec::new();
    if !task.is_empty() {
        let words = if shown { "Hide the instructions" } else { "Show the instructions" };
        ways.push(press(body.to_owned(), words.to_owned(), shown));
        under.extend(shown.then(|| post_body(look.t, body.to_owned(), task, look.phone)));
    }
    if let Some(arrived) = arrived.filter(|arrived| arrived.count > 0) {
        if arrived.titles.is_empty() {
            ways.push(text(arrived.words()).font(look.small(400.0)).color(look.t.colors.muted_foreground));
        } else {
            ways.push(press(came.clone(), arrived.words(), came_open));
            under.extend(came_open.then(|| post_body(look.t, came, &arrived.titles.join("\n"), look.phone)));
        }
    }
    (!ways.is_empty()).then(|| {
        // The words of the first button begin where everything under the marker does.
        let room = if look.phone { 16.0 } else { 8.0 };
        let ways = row().w_full().pl(WORDS - room).gap(4.0).items_center().flex_wrap().children(ways);
        col().w_full().gap(4.0).child(ways).children(under)
    })
}

/// The words under a work row that stands for a post. They begin where those of an answer do.
pub(super) fn post_body(t: &'static Tokens, key: String, words: &str, phone: bool) -> El {
    text(words.to_owned()).key(key).font(Look::new(t, phone).body(400.0)).color(t.colors.foreground).wrap_anywhere().pl(WORDS)
}

/// What the member does now, under the last message. `group` is where, when that is not this chat's
/// own work: then the group says what. Under their own words the row needs no face.
fn working(s: &State, look: Look, member: &CrewMemberView, session: &str, group: Option<&str>, theirs: bool, ends: bool) -> El {
    let mut now = doing::in_chat(s, session, None);
    if let Some(now) = now.as_mut().filter(|_| ends && theirs) {
        now.what = "writing".to_owned();
    }
    let now = match group {
        Some(name) => Doing { what: format!("working in {name}"), since: now.and_then(|now| now.since) },
        None => now.unwrap_or_else(|| Doing::working(None)),
    };
    let line = doing::line(look, format!("crew-working-{session}"), &member.name, &now);
    let face = (!theirs).then(|| super::member_view::avatar_on_page(s, member, FACE, ui::crew_face::Motion::Ambient));
    row().key("crew-now").w_full().gap(12.0).items_center().pl(if theirs { FACE + 12.0 } else { 0.0 }).children(face).child(line)
}

/// What the member did, folded in Simple: "What I did · 2 steps · 1 min". Work that is only to read
/// has it open, and a press folds it. `took` is the time from the first step to the words that came
/// after them.
fn tool_steps(s: &State, look: Look, member: &CrewMemberView, session: &str, tools: &[&Object], took: Option<i64>) -> Option<El> {
    let c = &look.t.colors;
    let first = tools.first()?;
    let key = format!("crew-steps-{session}-{}", ui::chat::timeline::tool_id(first));
    let open = s.crew.detailed || s.session.chat.reader.is_tool_open(&key) != s.only_reads(session);
    let count = if tools.len() == 1 { "1 step".to_owned() } else { format!("{} steps", tools.len()) };
    let time = took.filter(|ms| *ms >= 1000).map(|ms| format!(" · {}", model::crew_room_words::duration(ms)));
    let fold = (!s.crew.detailed).then(|| {
        row()
            .key(key.clone())
            .role("button")
            .label(format!("What I did, {count}"))
            .expanded(open)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .min_h(if look.phone { 44.0 } else { 28.0 })
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .hover(c.row_hover)
            .child(icon(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 14.0).color(c.muted_foreground))
            .child(text(format!("What I did · {count}{}", time.unwrap_or_default())).font(look.body(400.0)).color(c.muted_foreground))
            .on_press({
                let key = key.clone();
                move |s: &mut State| s.session.chat.reader.toggle_tool(&key)
            })
    });
    // Every call is watched, open or not, so one that settles while folded still has a time.
    let now = ui::chat::subagents::now_ms();
    let went: Vec<Went> = tools.iter().map(|tool| went(s, session, tool, now)).collect();
    // The app of a step and its picture are only looked up for a row that is drawn.
    let rows = tools.iter().zip(went).filter(|_| open).map(|(tool, went)| step(s, look, member, session, tool, went));
    Some(col().key(format!("crew-work-{key}")).w_full().items_start().children(fold).children(rows))
}

/// How a step went. It is timed as the Code transcript times it: from its host timestamp to the
/// frame that saw it settle. A call loaded already settled has no time to show.
fn went(s: &State, session: &str, tool: &Object, now: f64) -> Went {
    let id = ui::chat::timeline::tool_id(tool);
    let status = tool.get("status").and_then(serde_json::Value::as_str);
    let settled = matches!(status, Some("completed" | "failed"));
    let seen = s.session.chat.reader.tool_settled_at(&format!("{session}/crew-step-{id}"), settled, now);
    match status {
        Some("failed") => Went::Failed,
        _ if !settled => Went::Working,
        _ => Went::Done(seen.map(|at| (at - tool_at(tool)) as i64)),
    }
}

/// One step.
fn step(s: &State, look: Look, member: &CrewMemberView, session: &str, tool: &Object, went: Went) -> El {
    let id = ui::chat::timeline::tool_id(tool);
    let (glyph, title) = match super::skill_steps::followed(tool) {
        Some(name) => (&i::SPARKLES, super::skill_steps::title(name)),
        None => (ui::chat::tool_call::glyph(tool), doing::step_title(tool)),
    };
    let app = super::app_notice::step_tile(s, look, member, tool);
    talk::step_in_app(look, Step { key: format!("crew-step-{session}-{id}"), glyph, title, went }, app)
}
