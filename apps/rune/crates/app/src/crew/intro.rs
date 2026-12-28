//! What a member's chat gets first: the hello that makes a new hire speak, or the words typed on
//! Today. Either waits in memory until the chat has loaded, then goes out once.

use model::acp::Event;
use model::acp::prompt::SendOptions;
use model::acp::types::{Session, SessionStatus};
use model::crew::{CrewMemberView, CrewPage, MemberChat};
use model::crew_intro::{self, Idea};
use rune::{El, TextEdit, col, icon, row, text};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use theme::Tokens;
use theme::icons as i;
use ui::crew_face::Motion;
use ui::overlay::FieldMenu;
use ui::paint::shadows;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::composer::Host;
use crate::ids::now_ms;

const ASK_FIELD: &str = "crew-today-ask";

/// The first thing a member's chat is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum First {
    /// The hidden hire prompt, shown as the "Hired" marker.
    Hello,
    /// What the user typed on Today.
    Ask(String),
    /// Words that wait in the chat's message box for the user to send.
    Draft(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pending {
    pub member: String,
    pub first: First,
}

/// A first send the host has not answered yet, by its turn id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    chat: String,
    member: String,
    first: First,
    /// The host put the prompt on record, so a later failure is the turn's and not the send's.
    accepted: bool,
}

#[derive(Default)]
pub(crate) struct IntroUi {
    /// One at a time: every start costs tokens, and the host opens one member chat at a time.
    pub pending: Option<Pending>,
    pub sent: BTreeMap<String, Sent>,
    /// The field on Today. It keeps its words until they are sent.
    pub ask: TextEdit,
    /// Who the words go to when an idea from their job put them there, until the field empties.
    ask_to: Option<String>,
    pub ask_failed: bool,
}

impl IntroUi {
    /// Today's words, without whom they were for.
    pub(super) fn keep_words(old: &mut IntroUi) -> IntroUi {
        IntroUi { ask: std::mem::take(&mut old.ask), ..IntroUi::default() }
    }
}

fn text_block(words: String) -> Value {
    json!({ "type": "text", "text": words })
}

/// The hidden prompt behind a hello's marker, for a Retry that has only the marker to go by.
/// `None` for any other message, or outside a member's chat.
pub(crate) fn hidden_wire(s: &State, session: &str, display: &[Value]) -> Option<Vec<Value>> {
    s.crew.members.iter().find(|m| m.chat_id.as_deref() == Some(session)).or_else(|| s.crew_member_for_chat(session))?;
    let [block] = display else { return None };
    let title = crew_intro::hired_marker(block.get("text")?.as_str()?)?;
    Some(vec![text_block(crew_intro::first_prompt(title))])
}

impl State {
    /// The hello would do nothing, or act for someone who may not send.
    fn hello_blocked(&self, member: &CrewMemberView) -> bool {
        self.routines_locked() || self.paused_words(member).is_some()
    }

    /// Why a teammate starts nothing by themselves right now.
    fn paused_words(&self, member: &CrewMemberView) -> Option<String> {
        if self.crew.paused_at(now_ms() as u64) {
            return Some("Your crew is paused".to_owned());
        }
        member.paused.then(|| format!("{} is paused", member.name))
    }

    /// A single hire was saved and its chat is opening: they speak first.
    pub(super) fn greet_new_hire(&mut self, member: &str) {
        self.crew_ui.intro.pending = Some(Pending { member: member.to_owned(), first: First::Hello });
    }

    pub(crate) fn say_hello(&mut self, member: &str) {
        let Some(row) = self.crew.members.iter().find(|m| m.id == member) else {
            return;
        };
        if self.hello_blocked(row) {
            return;
        }
        self.start_first(member, First::Hello);
    }

    /// Who the words on Today go to: whoever the idea came from, and nobody else once they left.
    /// Words that came from no idea go to the crew's own target.
    fn ask_target(&self) -> Option<&CrewMemberView> {
        match &self.crew_ui.intro.ask_to {
            Some(id) => self.crew.members.iter().find(|m| m.id == *id),
            None => crew_intro::today_target(&self.crew),
        }
    }

    /// Today's field: open the chat of whoever it goes to, and send the words once it has loaded.
    pub(crate) fn send_today_ask(&mut self) {
        let words = self.crew_ui.intro.ask.text.trim().to_owned();
        let target = self.ask_target().map(|m| m.id.clone());
        let Some(member) = target.filter(|_| !words.is_empty() && !self.routines_locked()) else {
            return;
        };
        self.crew_ui.intro.ask_failed = false;
        self.start_first(&member, First::Ask(words));
    }

    fn start_first(&mut self, member: &str, first: First) {
        self.crew_ui.intro.pending = Some(Pending { member: member.to_owned(), first });
        let open = matches!(&self.crew.crew_page, CrewPage::Member { id } if id == member)
            && matches!(&self.crew.member_chat, MemberChat::Open { member_id, .. } if member_id == member);
        if !open {
            self.open_crew_member(member);
        }
        self.crew_intro_tick();
    }

    /// Sends the pending first message once its chat has loaded. Leaving the member, or a chat
    /// that cannot open, drops it.
    pub(crate) fn crew_intro_tick(&mut self) -> bool {
        let Some(member) = self.crew_ui.intro.pending.as_ref().map(|p| p.member.clone()) else {
            return false;
        };
        let here = self.code_shows_member(&member)
            || self.in_crew() && matches!(&self.crew.crew_page, CrewPage::Member { id } if *id == member);
        let (chat, mut refused) = match &self.crew.member_chat {
            MemberChat::Open { member_id, chat_id } if *member_id == member => (Some(chat_id.clone()), false),
            MemberChat::Error { member_id, .. } => (None, *member_id == member),
            _ => (None, false),
        };
        refused |= chat.as_deref().is_some_and(|chat| self.session.chat.restore.error(chat).is_some());
        if !here || refused {
            log::info!("[crew.intro] dropped a first message whose chat did not open");
            if let Some(Pending { first: First::Ask(_), .. }) = self.crew_ui.intro.pending.take() {
                self.crew_ui.intro.ask_failed = true;
            }
            return true;
        }
        let loaded = chat.filter(|chat| {
            self.session.chat.loaded.contains(chat) && !self.session.chat.acp.history_opening(chat)
        });
        let row = self.crew.members.iter().find(|m| m.id == member).cloned();
        let (Some(chat), Some(row)) = (loaded, row) else {
            return false;
        };
        let Some(Pending { first, .. }) = self.crew_ui.intro.pending.take() else {
            return false;
        };
        let sends = match &first {
            First::Hello => !self.hello_blocked(&row) && self.chat_untouched(&chat),
            First::Ask(_) | First::Draft(_) => !self.routines_locked(),
        };
        if sends {
            self.send_first(chat, &row, first);
        } else if matches!(first, First::Ask(_)) {
            self.crew_ui.intro.ask_failed = true;
        }
        true
    }

    /// Nobody has said anything here, and nothing is on its way.
    fn chat_untouched(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        acp.messages.get(chat).is_none_or(Vec::is_empty)
            && acp.prompt_queues.get(chat).is_none_or(Vec::is_empty)
            && !acp.sessions.get(chat).is_some_and(Session::turn_busy)
    }

    /// An idea would replace what the user typed, or nothing may be sent from here.
    fn idea_blocked(&self) -> bool {
        let typed = self.crew_ui.intro.ask.text.trim();
        self.routines_locked() || !(typed.is_empty() || crew_intro::is_idea(typed))
    }

    fn latest_turn(&self, chat: &str) -> Option<String> {
        let session = self.session.chat.acp.sessions.get(chat)?;
        session.rest.get("latestPromptTurnId").and_then(Value::as_str).map(str::to_owned)
    }

    fn send_first(&mut self, chat: String, member: &CrewMemberView, first: First) {
        let event = match &first {
            First::Hello => Event::SendPromptBlocks(
                chat.clone(),
                vec![text_block(crew_intro::first_prompt(&member.job))],
                Some(SendOptions {
                    display_blocks: Some(vec![text_block(crew_intro::marker(&member.job))]),
                    record_display: true,
                }),
            ),
            First::Ask(words) => Event::SendPrompt(chat.clone(), words.clone()),
            First::Draft(words) => {
                let edit = &mut self.draft_mut(&Host::Chat(chat)).edit;
                // What was typed there before stays.
                if edit.text.trim().is_empty() {
                    edit.replace_text(words.clone());
                }
                return;
            }
        };
        log::info!("[crew.intro] first message to {chat}");
        self.start_auto_resume(&chat);
        let before = self.latest_turn(&chat);
        self.session.composer.rejected = false;
        self.acp_step(event);
        let rejected = std::mem::take(&mut self.session.composer.rejected);
        if matches!(first, First::Ask(_)) {
            self.crew_ui.intro.ask_failed = rejected;
            if !rejected {
                self.crew_ui.intro.ask = TextEdit::default();
                self.crew_ui.intro.ask_to = None;
            }
        }
        if let Some(turn) = self.latest_turn(&chat).filter(|turn| before.as_ref() != Some(turn)) {
            self.crew_ui.intro.sent.insert(turn, Sent { chat, member: member.id.clone(), first, accepted: false });
        }
    }

    /// The host echoed a prompt: it is on record there.
    pub(crate) fn first_send_accepted(&mut self, turn: &str) {
        if let Some(sent) = self.crew_ui.intro.sent.get_mut(turn) {
            sent.accepted = true;
        }
    }

    /// A first message failed. One the host never took is undone: the words go back to Today, and
    /// a hello leaves the chat as empty as it was, with its Say hello button. One it took keeps
    /// its place in the chat, with the chat's own error and Retry.
    pub(crate) fn first_send_failed(&mut self, turn: &str, sent: Sent) {
        if sent.accepted {
            return;
        }
        if let First::Ask(words) = sent.first {
            self.crew_ui.intro.ask_failed = true;
            if self.crew_ui.intro.ask.text.trim().is_empty() {
                // Theirs even when they have left since: the field then says so.
                self.crew_ui.intro.ask_to = Some(sent.member);
                self.crew_ui.intro.ask.replace_text(words);
            }
            return;
        }
        let acp = &mut self.session.chat.acp;
        let Some(messages) = acp.messages.get_mut(&sent.chat) else {
            return;
        };
        if messages.len() != 1 || messages[0].id != format!("turn:{turn}") {
            return;
        }
        messages.clear();
        if let Some(session) = acp.sessions.get_mut(&sent.chat).filter(|s| s.status != SessionStatus::Closed) {
            session.last_error = None;
        }
    }
}

/// An empty member chat: what to do, and the hello that lets them start.
pub(super) fn empty_chat(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let going = s.crew_ui.intro.pending.as_ref().is_some_and(|p| p.member == m.id);
    let id = m.id.clone();
    let hello = Button::new("Say hello")
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
        .disabled(going || s.hello_blocked(m))
        .build(t)
        .key("crew-say-hello")
        .on_press(move |s: &mut State| s.say_hello(&id));
    let hello = match s.paused_words(m) {
        Some(why) => hello.help(why),
        None => hello,
    };
    col()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            text(format!("Message {} to get started.", m.name))
                .key("crew-chat-empty")
                .font(sans(16.0, 400.0, 24.0))
                .color(t.colors.muted_foreground),
        )
        .child(hello)
}

fn section_head(t: &Tokens, title: &str, count: usize, phone: bool) -> El {
    let count = (count > 0).then(|| {
        text(count.to_string())
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
            .color(t.colors.muted_foreground)
    });
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text(title.to_owned())
                .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                .color(t.colors.foreground)
                .role("heading"),
        )
        .children(count)
}

/// Members nobody has spoken to yet, or whose hello never went out. Each starts only when pressed,
/// so one who could not start now is left out.
pub(super) fn hello_list(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let now = now_ms() as u64;
    let quiet: Vec<&CrewMemberView> = s
        .crew
        .members
        .iter()
        .filter(|m| crew_intro::unspoken(m, &s.rail.live.activity, now) && !s.hello_blocked(m))
        .filter(|m| m.chat_id.as_deref().is_none_or(|chat| s.chat_untouched(chat)))
        .collect();
    if quiet.is_empty() {
        return None;
    }
    let mut list = col().w_full();
    for m in &quiet {
        let id = m.id.clone();
        list = list.child(
            row()
                .key(format!("crew-today-hello-row-{}", m.id))
                .w_full()
                .min_h(if phone { 52.0 } else { 36.0 })
                .gap(if phone { 12.0 } else { 10.0 })
                .items_center()
                .child(super::member_view::avatar(s, m, if phone { 32.0 } else { 24.0 }, Motion::Still))
                .child(
                    text(format!("{} {}", m.name, m.job))
                        .spans(vec![rune::Span::new(0, m.name.len()).weight(500.0)])
                        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                        .color(t.colors.foreground)
                        .single_line()
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new("Say hello")
                        .variant(ButtonVariant::Secondary)
                        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                        .build(t)
                        .label(format!("Say hello to {}", m.name))
                        .key(format!("crew-today-hello-{}", m.id))
                        .on_press(move |s: &mut State| s.say_hello(&id)),
                ),
        );
    }
    Some(
        col()
            .key("crew-today-hello")
            .w_full()
            .gap(10.0)
            .child(section_head(t, "Say hello to your crew", quiet.len(), phone))
            .child(list),
    )
}

/// What to ask for, on the first day and whenever the page is `quiet`. A chip fills the field, or
/// on a phone the message box of the chat it opens, and leaves the sending to the user.
pub(super) fn or_try(s: &State, t: &'static Tokens, phone: bool, quiet: bool) -> Option<El> {
    if !quiet && !crew_intro::first_day(&s.crew, &s.rail.live.activity, now_ms() as u64) {
        return None;
    }
    let ideas = crew_intro::ideas(&s.crew);
    if ideas.is_empty() {
        return None;
    }
    let chips = ideas.into_iter().enumerate().map(|(n, (idea, member))| chip(s, t, n, idea, member, phone));
    Some(
        col()
            .key("crew-today-try")
            .w_full()
            .gap(10.0)
            .child(section_head(t, "Or try", 0, phone))
            .child(row().w_full().flex_wrap().gap(8.0).children(chips)),
    )
}

fn chip(s: &State, t: &'static Tokens, n: usize, idea: Idea, member: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    let side = if phone { 44.0 } else { 32.0 };
    let locked = if phone { s.routines_locked() } else { s.idea_blocked() };
    let to = member.id.clone();
    let words = |words: &str| text(words.to_owned()).font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0)).single_line();
    let chip = row()
        .key(format!("crew-today-try-{n}"))
        .role("button")
        .label(format!("Try: {}, goes to {}", idea.words, member.name))
        .focusable(!locked)
        .disabled(locked)
        .h(side)
        .max_w_full()
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(side / 2.0)
        .fill(c.card)
        .hover(c.muted)
        .child(icon(super::rail::glyph(idea.icon), 14.0).color(c.muted_foreground).a11y_hidden())
        // A phone may be too narrow for both. The name says who gets the words, and the whole
        // idea lands in the field, so the idea is the one cut short.
        .child(words(idea.words).color(c.foreground).truncate().shrink().min_w(0.0))
        .child(words(&member.name).color(c.muted_foreground).truncate().shrink_by(0.0).max_w(if phone { 80.0 } else { 120.0 }))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            if phone {
                s.start_first(&to, First::Draft(idea.words.to_owned()));
                return;
            }
            if s.idea_blocked() {
                return;
            }
            s.crew_ui.intro.ask.replace_text(idea.words);
            s.crew_ui.intro.ask_to = Some(to.clone());
            s.crew_ui.intro.ask_failed = false;
            tx.focus(ASK_FIELD, true);
        });
    shadows(chip, &t.shadows.shadow_control)
}

/// Today's field: a raised card over a foot that names who gets it. A phone has none: a person
/// writes to someone on that one's page.
pub(super) fn today_ask(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.intro;
    let target = s.ask_target();
    // The words were for somebody who left the crew. They can be read and cleared, not sent.
    let left = target.is_none() && ui.ask_to.is_some() && s.crew.loaded;
    let locked = s.routines_locked() || target.is_none() && !left;
    let who = target.map_or("your crew", |m| m.name.as_str());
    let field = Input::new(&ui.ask)
        .label("Ask your crew to do something")
        .placeholder("Ask your crew to do something")
        .coarse(ui::pointer::coarse())
        .disabled(locked)
        .build(t)
        .key(ASK_FIELD)
        .px(0.0)
        .fill(c.popover.alpha(0.0))
        .border(0.0, c.border)
        .hover_border(c.popover.alpha(0.0))
        .focus_within_ring(0.0, 0.0, c.focus_ring)
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.intro.ask)
        .on_input_change(|s: &mut State, _| {
            let intro = &mut s.crew_ui.intro;
            intro.ask_failed = false;
            if intro.ask.text.trim().is_empty() {
                intro.ask_to = None;
            }
        })
        .on_submit(|s: &mut State, _tx: &mut rune::Tx| s.send_today_ask());
    let send = Button::icon_only(&i::ARROW_UP, format!("Send to {who}"), ButtonSize::IconSm)
        .variant(ButtonVariant::Composer)
        .disabled(locked || left || ui.ask.text.trim().is_empty())
        .build(t)
        .key("crew-today-ask-send")
        .on_press(|s: &mut State| s.send_today_ask());
    let send = if ui::pointer::coarse() { send.min_w(44.0).min_h(44.0) } else { send };
    let card = shadows(
        col()
            .key("crew-today-ask-card")
            .w_full()
            .pl(16.0)
            .pr(10.0)
            .pt(4.0)
            .pb(10.0)
            .gap(5.0)
            .radius(20.0)
            .fill(c.popover)
            .child(field)
            .child(row().w_full().justify_end().child(send)),
        &t.shadows.shadow_control,
    );
    let (words, ink) = match target {
        Some(_) if ui.ask_failed => ("Not sent. Your words are still here.".to_owned(), c.destructive),
        Some(m) => (format!("Goes to {}", m.name), c.muted_foreground),
        None if left => ("They left the crew. Clear the field to ask someone else.".to_owned(), c.muted_foreground),
        None => ("Hire someone first.".to_owned(), c.muted_foreground),
    };
    let foot = row()
        .w_full()
        .min_h(36.0)
        .px(16.0)
        .gap(6.0)
        .items_center()
        .children(target.map(|m| super::member_view::avatar(s, m, 16.0, Motion::Still)))
        .child(
            text(words)
                .key("crew-today-ask-foot")
                .role("status")
                .font(sans(12.0, 400.0, 18.0))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    col()
        .key("crew-today-ask-box")
        .w_full()
        .radius(20.0)
        .border(0.5, c.border)
        .fill(c.muted)
        .child(card)
        .child(foot)
}
