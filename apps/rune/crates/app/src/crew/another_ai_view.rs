//! The list of AIs that "Pick another AI" opens at its button, or in a sheet on a phone, and the
//! quiet line where a teammate went on with another one, or a new topic began.

use model::acp::splice_origin;
use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, MobileSheet, Placement};
use ui::type_::sans;

use super::talk::Look;
use super::transcript::marker_row;
use crate::State;
use crate::settings_accounts::Target;

const LIST: &str = "crew-other-ai";
const TITLE: &str = "Pick another AI";
const SIGN_IN: &str = "Needs sign-in";
const MORE: &str = "More in Brain";
const NO_OTHER: &str = "No other AI is set up on your computer.";

struct Choice {
    id: String,
    name: String,
    /// The account to sign in to first.
    missing: Option<Target>,
}

fn choices(s: &State, chat: &str) -> Vec<Choice> {
    let own = s.chat_config_id(chat);
    let others = s.session.composer.agents.iter().filter(|agent| own.as_ref() != Some(&agent.id));
    let choice = |agent: &crate::composer::AgentConfig| {
        let name = s.ai_name(&agent.id);
        let missing = s.sign_in_known(&agent.id, &name, None).and_then(|known| known.missing);
        Choice { id: agent.id.clone(), name, missing }
    };
    others.map(choice).collect()
}

fn pick(s: &mut State, chat: &str, agent: &str, missing: Option<&Target>) {
    match missing {
        Some(account) => {
            s.crew_ui.other_ai.open = None;
            s.accounts_sign_in(account.clone());
        }
        None => s.go_on_with(chat, agent, true),
    }
}

fn more(s: &mut State, chat: &str) {
    s.crew_ui.other_ai.open = None;
    if let Some(id) = s.crew_member_for_chat(chat).map(|m| m.id.clone()) {
        s.open_member_brain(&id);
    }
}

/// A row of the phone's sheet.
fn sheet_row(t: &Tokens, key: &str, name: &str, under: Option<&str>, glyph: Option<El>) -> El {
    let c = &t.colors;
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name.to_owned()).font(sans(15.0, 400.0, 20.0)).color(c.foreground).single_line().truncate())
        .children(under.map(|under| text(under.to_owned()).font(sans(15.0, 400.0, 20.0)).color(c.muted_foreground)));
    row()
        .key(format!("{LIST}-{key}"))
        .role("button")
        .label(under.map_or_else(|| name.to_owned(), |under| format!("{name}, {under}")))
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .py(6.0)
        .gap(12.0)
        .items_center()
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .press(c.row_hover)
        .children(glyph)
        .child(words)
}

/// The open list. `phone` is the window on a phone.
pub(super) fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some((chat, button)) = &s.crew_ui.other_ai.open else { return };
    let glyph = |choice: &Choice| {
        let data = crate::agent_icons::agent_ref_data(s, &choice.id, Some(&choice.name));
        crate::agent_icons::glyph(s, t, &data, 20.0)
    };
    let close = |s: &mut State| s.crew_ui.other_ai.open = None;
    let choices = choices(s, chat);
    let to_brain = chat.clone();
    if let Some(window) = phone {
        let nothing = choices.is_empty().then(|| text(NO_OTHER).font(sans(15.0, 400.0, 20.0)).color(t.colors.muted_foreground).wrap().px(16.0).py(8.0));
        let mut rows = col().w_full().pb(12.0).children(nothing);
        for choice in choices {
            let under = choice.missing.is_some().then_some(SIGN_IN);
            let (glyph, chat) = (glyph(&choice), chat.clone());
            let line = sheet_row(t, &choice.id, &choice.name, under, Some(glyph));
            rows = rows.child(line.on_press(move |s: &mut State| pick(s, &chat, &choice.id, choice.missing.as_ref())));
        }
        let brain = sheet_row(t, "more", MORE, None, None).on_press(move |s: &mut State| more(s, &to_brain));
        MobileSheet::new(LIST, TITLE).open(true).close_button().child(rows.child(brain)).on_close(close).build(t, window, layer);
        return;
    }
    let mut menu = Menu::new(LIST).name(TITLE).width(260.0).open(true).placement(Placement::TopStart).on_close(close);
    if choices.is_empty() {
        menu = menu.note(NO_OTHER);
    }
    for choice in choices {
        let mut item = MenuItem::new(choice.name.clone()).leading(glyph(&choice));
        if choice.missing.is_some() {
            item = item.description(SIGN_IN);
        }
        let chat = chat.clone();
        menu = menu.item(item.on_select(move |s: &mut State| pick(s, &chat, &choice.id, choice.missing.as_ref())));
    }
    menu.separator().item(MenuItem::new(MORE).on_select(move |s: &mut State| more(s, &to_brain))).overlay(t, layer, button);
}

/// Where a talk went on in another chat, with another AI or with a new topic. The chats it began in are
/// read in front of it, and each one after the first starts with the line.
pub(super) struct WentOn {
    /// The chats that go on from another one, the oldest first.
    left: std::collections::VecDeque<Went>,
    session: String,
    /// The talk begins before the first message that is here, so that one is not known to be the first
    /// of its chat.
    is_cut: bool,
}

struct Went {
    chat: String,
    /// The AI they go on with. None where a new topic begins.
    ai: Option<String>,
}

impl WentOn {
    pub(super) fn of(s: &State, session: &str) -> Self {
        let records = s.session.chat.acp.agent_switches.get(session).into_iter().flatten();
        let left = records.filter_map(|record| {
            let chat = record.get("newSessionId").and_then(Value::as_str)?;
            if s.begins_topic(record) {
                return Some(Went { chat: chat.to_owned(), ai: None });
            }
            let agent = record.get("toConfigId").and_then(Value::as_str).filter(|id| !id.is_empty());
            let here = || if chat == session { s.chat_ai(session) } else { None };
            let ai = agent.map(|id| s.ai_name(id)).or_else(here);
            Some(Went { chat: chat.to_owned(), ai: Some(ai.unwrap_or_else(|| "another AI".to_owned())) })
        });
        Self { left: left.collect(), session: session.to_owned(), is_cut: !s.session.chat.acp.history_complete(session) }
    }

    /// The line over `message`, when it is the first one of its chat. The messages are asked for in
    /// their order.
    pub(super) fn before(&mut self, look: Look, name: &str, message: &str) -> Option<El> {
        let origin = splice_origin(message);
        let chat = origin.as_ref().map_or(self.session.as_str(), |origin| origin.source_id.as_str());
        let is_cut = std::mem::take(&mut self.is_cut);
        let at = self.left.iter().position(|went| went.chat == chat)?;
        let went = self.left.drain(..=at).next_back()?;
        (!is_cut).then(|| line(look, name, &went))
    }

    /// The line under everything, when nothing was said since.
    pub(super) fn last(mut self, look: Look, name: &str) -> Option<El> {
        self.left.pop_back().map(|went| line(look, name, &went))
    }
}

fn line(look: Look, name: &str, went: &Went) -> El {
    let key = format!("crew-went-over-{}", went.chat);
    match &went.ai {
        Some(ai) => marker_row(look, &i::SHUFFLE, format!("{name} goes on with {ai}"), false).key(key),
        None => super::new_topic::line(look, key),
    }
}
