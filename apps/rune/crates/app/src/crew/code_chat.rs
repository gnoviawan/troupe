//! A teammate's home chat as a Code tab (mockup 55): the card on top that says who this is, and
//! the small tags that card and the hire page share.

use std::rc::Rc;

use model::crew::{CrewMemberView, CrewPage, MemberChat, WorkspaceMode};
use model::crew_asks::{Asks, member_says};
use model::workspace::CrewTab;
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::crew_face::Motion;
use ui::markdown::Speaker;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::code_tabs::Shown;
use super::talk::Look;
use crate::{Route, State};

/// How long after the hire the card still says so.
const JUST_NOW_MS: u64 = 60 * 60 * 1000;

impl State {
    /// The member whose home chat `session` is, whichever workspace shows it.
    pub(crate) fn crew_home_member(&self, session: &str) -> Option<&CrewMemberView> {
        let open = match &self.crew.member_chat {
            MemberChat::Open { member_id, chat_id } if chat_id == session => Some(member_id),
            _ => None,
        };
        self.crew.members.iter().find(|m| m.chat_id.as_deref() == Some(session) || open == Some(&m.id))
    }

    /// The member whose chat `session` is, their own or one for a group.
    pub(crate) fn crew_chat_member(&self, session: &str) -> Option<&CrewMemberView> {
        self.crew_home_member(session).or_else(|| self.crew.crew_chat(session).map(|chat| chat.member))
    }

    /// Leave Code for this member's page in the Crew workspace. Code's tab waits as it was.
    pub(crate) fn open_in_crew(&mut self, id: &str) {
        self.member_chat_asked(id);
        self.leave_code_for(CrewPage::Member { id: id.to_owned() });
    }

    /// Open a member's home chat in the workspace on screen.
    pub(crate) fn open_member_here(&mut self, id: &str) {
        if self.crew.mode == WorkspaceMode::Code {
            self.open_code_crew_member(id);
        } else {
            self.open_crew_member(id);
        }
    }

    /// Open a chat that is no member's own in the workspace on screen.
    pub(super) fn open_chat_here(&mut self, session: &str) {
        if self.crew.mode == WorkspaceMode::Code {
            self.show_home_chat_in_code(session);
        } else {
            self.open_crew_chat(session);
        }
    }

    /// Open what there is to know and set about a member in the workspace on screen.
    pub(crate) fn open_about_here(&mut self, id: &str) {
        if self.crew.mode == WorkspaceMode::Crew {
            self.open_crew_member(id);
            self.open_crew_about(id);
        } else if self.crew.members.iter().any(|m| m.id == id) {
            self.open_crew_about(id);
            self.open_code_page(CrewTab::About { member: id.to_owned() });
        }
    }

    /// The way back on an About page: to their chat in Crew, and in Code to what it opened over.
    pub(super) fn leave_about(&mut self) {
        if self.crew.mode == WorkspaceMode::Crew {
            self.crew_address.up = true;
            self.close_crew_about();
            return;
        }
        self.save_about_role();
        if let Some(Shown::Page(page)) = self.code_crew_in_front() {
            let id = page.tab_id();
            self.leave_code_tab(id);
        }
    }
}

fn tag(t: &Tokens, mark: El, words: String, phone: bool) -> El {
    row()
        .h(if phone { 28.0 } else { 24.0 })
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .fill(t.colors.muted)
        .child(mark)
        .child(
            text(words)
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                .color(t.colors.secondary_foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        )
}

/// The agent's mark and its model, or the agent's name while it runs on the agent's default.
pub(super) fn runs_tag(s: &State, t: &'static Tokens, agent: &str, model: &str, phone: bool) -> El {
    let name = s.session.composer.agents.iter().find(|a| a.id == agent).map(|a| a.name.as_str());
    let words = Some(model.trim())
        .filter(|model| !model.is_empty())
        .or(name)
        .map_or_else(|| model::settings::subagents::agent_short_name(agent), str::to_owned);
    let data = crate::agent_icons::agent_ref_data(s, agent, name);
    tag(t, crate::agent_icons::glyph(s, t, &data, 14.0), words, phone).max_w(180.0)
}

pub(super) fn apps_tag(t: &Tokens, apps: usize, phone: bool) -> El {
    let mark = icon(&i::PLUG, 14.0).color(t.colors.muted_foreground).a11y_hidden();
    tag(t, mark, format!("{apps} app{}", if apps == 1 { "" } else { "s" }), phone)
}

/// Whether they ask before acting. An agent may act unasked whatever the teammate is set to.
pub(super) fn asks_tag(t: &Tokens, allow: bool, asks: Asks, phone: bool) -> El {
    let (mark, words) = match asks {
        _ if allow => (&i::ZAP, "Without asking"),
        Asks::OnlyAnswers => (&i::SHIELD_CHECK, "Only answers"),
        // For the last two it is what Troupe is set to: how the agent acts is not known.
        Asks::First | Asks::Refuses | Asks::Unsaid => (&i::SHIELD_CHECK, "Ask me first"),
        Asks::SomeThings => (&i::SHIELD_ALERT, "Asks sometimes"),
        Asks::Never => (&i::ZAP, "Never asks"),
        Asks::Cannot => (&i::SHIELD_ALERT, "Can't ask first"),
    };
    let mark = icon(mark, 14.0).color(t.colors.muted_foreground).a11y_hidden();
    tag(t, mark, words.to_owned(), phone).key("crew-asks-tag").label(words)
}

/// What a member runs on, as [`runs_tag`] draws it.
pub(super) fn member_runs(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let brain = m.rest.get("brain").unwrap_or(&Value::Null);
    let agent = brain.get("agentId").and_then(Value::as_str).unwrap_or_default();
    let model = brain.get("model").and_then(Value::as_str).filter(|model| !model.is_empty());
    let model = model.map(|_| super::about::model_label(s, m)).unwrap_or_default();
    runs_tag(s, t, agent, &model, phone)
}

/// The face of the member whose home chat `session` is, for its tab.
pub(crate) fn member_face(s: &State, session: &str, side: f32) -> Option<El> {
    s.crew_home_member(session).map(|m| super::member_view::avatar(s, m, side, Motion::Still))
}

/// Over each answer in a member's home chat in Code: face, name and time (mockup 55), and under
/// them what the member was told of their work elsewhere.
pub(crate) fn member_speaker(s: &State, session: Option<&str>) -> Option<Speaker<State>> {
    let session = session?.to_owned();
    let id = s.crew_home_member(&session)?.id.clone();
    Some(Rc::new(move |s: &State, t: &'static Tokens, asked: Option<&str>, at: Option<f64>, phone: bool| {
        let c = &t.colors;
        let size = if phone { 15.0 } else { 12.0 };
        let m = s.crew.members.iter().find(|m| m.id == id);
        let name = m.map_or(id.as_str(), |m| m.name.as_str());
        let messages = s.session.chat.acp.messages.get(&session);
        let asked = messages.zip(asked).and_then(|(messages, asked)| messages.iter().rfind(|message| message.id == asked));
        let knows = m.zip(asked).and_then(|(m, asked)| super::knows::line(s, Look { t, phone }, m, asked));
        let line = row()
            .gap(8.0)
            .items_center()
            .children(m.map(|m| super::member_view::avatar(s, m, 20.0, Motion::Still)))
            .child(text(name.to_owned()).font(sans(size, 500.0, 20.0)).color(c.foreground).single_line().truncate().min_w(0.0))
            .children(at.map(|at| {
                text(super::local_time::clock(at as i64)).font(sans(size, 400.0, 20.0)).color(c.muted_foreground).single_line()
            }));
        col().w_full().child(line).children(knows)
    }))
}

/// Over a member's home chat in Code. None for any other chat, and in the Crew workspace, which
/// has its own header.
pub(crate) fn member_card(s: &State, t: &'static Tokens, session: &str, phone: bool) -> Option<El> {
    if s.crew.mode != WorkspaceMode::Code || s.route != Route::Workspace {
        return None;
    }
    let m = s.crew_home_member(session)?;
    let c = &t.colors;
    let now = crate::ids::now_ms() as u64;
    let size = if phone { 15.0 } else { 12.0 };
    let hired = m.rest.get("createdAt").and_then(Value::as_u64).is_some_and(|at| now.saturating_sub(at) < JUST_NOW_MS);
    let about: Vec<&str> =
        [m.job.as_str(), if hired { "Just joined" } else { "" }].into_iter().filter(|words| !words.is_empty()).collect();
    let apps = m.rest.get("mcpServers").and_then(Value::as_array).map_or(0, Vec::len);
    let allow = m.rest.get("approvals").and_then(Value::as_str) == Some("allowAll");
    let asks = member_says(s.crew.asks.as_ref(), m);
    // The agent did not take the member's own mode back after a turn that had to ask.
    let held = s.crew.asks.as_ref().filter(|_| allow).and_then(|asks| asks.held_back(&m.id));
    let held = |phone: bool| {
        held.as_ref().map(|words| {
            let mark = icon(&i::SHIELD_ALERT, 14.0).color(c.muted_foreground).a11y_hidden();
            tag(t, mark, words.clone(), phone).key("crew-held-tag").label(words.clone())
        })
    };
    let tags = (!phone).then(|| {
        row()
            .gap(8.0)
            .items_center()
            .child(member_runs(s, t, m, false))
            .children((apps > 0).then(|| apps_tag(t, apps, false)))
            .child(asks_tag(t, allow, asks, false))
            .children(held(false))
    });
    let (id, more) = (m.id.clone(), m.id.clone());
    let menu_open = s.crew_ui.code_tabs.card_menu.as_ref() == Some(&m.id);
    let card = row()
        .key(format!("code-crew-card-{}", m.id))
        .role("region")
        .label(format!("{}, from your crew", m.name))
        .w_full()
        .min_h(52.0)
        .px(12.0)
        .py(8.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(super::member_view::avatar(s, m, 32.0, Motion::Ambient))
        .child(
            col()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(120.0)
                .child(text(m.name.clone()).font(sans(size, 500.0, 18.0)).color(c.foreground).single_line().truncate())
                .children((!about.is_empty()).then(|| {
                    text(about.join(" · "))
                        .key("code-crew-card-about")
                        .font(sans(size, 400.0, 18.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate()
                }))
                .children(phone.then(|| {
                    row().pt(4.0).gap(6.0).flex_wrap().child(member_runs(s, t, m, true)).child(asks_tag(t, allow, asks, true)).children(held(true))
                })),
        )
        .children(tags)
        .child(
            row()
                .gap(4.0)
                .items_center()
                .child(
                    Button::new(format!("About {}", m.name))
                        .variant(ButtonVariant::Ghost)
                        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                        .build(t)
                        .key("code-crew-card-about-button")
                        .on_press(move |s: &mut State| s.open_about_here(&id)),
                )
                .child(
                    Button::icon_only(
                        &i::MORE_HORIZONTAL,
                        format!("More for {}", m.name),
                        if phone { ButtonSize::IconLg } else { ButtonSize::IconXs },
                    )
                    .variant(ButtonVariant::Ghost)
                    .build(t)
                    .key(format!("code-crew-card-more-{}", m.id))
                    .expanded(menu_open)
                    .on_press(move |s: &mut State| s.crew_ui.code_tabs.card_menu = Some(more.clone())),
                ),
        );
    // As wide as the composer under it.
    let host = crate::composer::Host::Chat(session.to_owned());
    let gutter = if phone { 16.0 } else { crate::composer::chat_gutter(s.composer_narrow(&host)) };
    Some(col().w_full().items_center().px(gutter).pt(12.0).child(card.max_w(ui::chat::COLUMN_MAX_W)).children(super::apart_row::under_card(s, t, m, phone)))
}

/// The ⋯ of a card: the way to the Crew workspace, by name.
pub(super) fn card_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(id) = s.crew_ui.code_tabs.card_menu.clone().filter(|_| s.crew.mode == WorkspaceMode::Code) else { return };
    let anchor = format!("code-crew-card-more-{id}");
    Menu::new("code-crew-card-menu")
        .name("More")
        .touch(phone)
        .open(true)
        .placement(Placement::BottomEnd)
        .on_close(|s: &mut State| s.crew_ui.code_tabs.card_menu = None)
        .item(MenuItem::new("Open in Crew").icon(&i::ARROW_RIGHT).on_select(move |s: &mut State| {
            s.crew_ui.code_tabs.card_menu = None;
            s.open_in_crew(&id);
        }))
        .overlay(t, layer, &anchor);
}
