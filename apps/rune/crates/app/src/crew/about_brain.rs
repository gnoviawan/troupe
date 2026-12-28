//! The Brain tab: the AI and the model a member thinks with, how long it thinks when the AI has
//! levels for that, the sign-in of the chat, and how much is done without asking.

use model::crew::{self, CrewMemberView};
use model::selector as sel;
use rune::{El, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use ui::base::button::GHOST_PRESS;
use ui::composer::account_chip::{AccountAct, AccountChipView};
use ui::composer::selector::account::{pin, reading_ink, status};
use ui::overlay::{Menu, MenuItem, Placement};
use ui::settings::{self, card};
use ui::type_::sans;

use crate::State;
use crate::composer::Host;
use crate::crew::form_rows::{choices, picker, pressed};

use super::member_chat_id;
use super::rows::{blank, button, part, shell, title, words};

/// Overlay keys of the menus.
const AI: &str = "crew-brain-ai";
const MODEL: &str = "crew-brain-model";
const THINKING: &str = "crew-brain-thinking-menu";
const MODE: &str = "crew-brain-mode-menu";
pub(super) const USUAL: &str = "Its usual model";

pub(super) fn sections(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    phone: bool,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let name = &m.name;
    let mut out = vec![part(
        t,
        phone,
        "crew-brain-runs",
        "Thinks with",
        "",
        &format!("The AI that does {name}'s thinking. Switch any time: {name} keeps the job, apps and memory."),
        vec![thinks_with(s, t, m, phone, layer)],
    )];
    if let Some(account) = account_section(s, t, m, phone, layer) {
        out.push(part(
            t,
            phone,
            "crew-brain-account-section",
            "Account",
            "",
            &format!("Which sign-in {name} uses, and what happens at the limit."),
            vec![account],
        ));
    }
    out.push(part(
        t,
        phone,
        "crew-brain-mode",
        &format!("Before {name} acts"),
        "",
        &format!("How much {name} can do without asking you first."),
        vec![mode_card(s, t, m, phone, layer)],
    ));
    out
}

fn brain(m: &CrewMemberView) -> &Value {
    m.rest.get("brain").filter(|v| v.is_object()).unwrap_or(&Value::Null)
}

pub(in crate::crew) fn brain_agent(m: &CrewMemberView) -> &str {
    brain(m).get("agentId").and_then(Value::as_str).unwrap_or_default()
}

fn brain_model(m: &CrewMemberView) -> Option<&str> {
    brain(m).get("model").and_then(Value::as_str).filter(|model| !model.is_empty())
}

/// The name the open home chat has for `model`, or for the one it is on when None is asked.
fn live_model(s: &State, m: &CrewMemberView, model: Option<&str>) -> Option<String> {
    let chat = member_chat_id(s, m).filter(|chat| s.chat_config_id(chat).as_deref() == Some(brain_agent(m)))?;
    let models = s.session.chat.acp.sessions.get(&chat)?.rest.get("models")?;
    let id = model.or_else(|| models.get("currentModelId")?.as_str())?;
    let found = models.get("availableModels")?.as_array()?.iter().find(|row| row.get("modelId").and_then(Value::as_str) == Some(id))?;
    found.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).map(str::to_owned)
}

/// The models `agent` is known to offer, each with its name. Empty until it was seen running.
fn known_models(s: &State, agent: &str) -> Vec<(String, String)> {
    let known = sel::known_catalog(&s.session.chat.acp, &s.session.composer.selector.catalogs, "", agent);
    let named = |model: sel::CatalogModel| {
        let name = if model.name.trim().is_empty() { model.value.clone() } else { model.name };
        (model.value, name)
    };
    known.into_iter().flat_map(|catalog| catalog.options).map(named).collect()
}

/// `unset`, then the models a member's AI is known to offer, and the one set now whatever it is.
pub(super) fn models(s: &State, m: &CrewMemberView, unset: String, now: Option<&str>) -> Vec<(Option<String>, String)> {
    let mut out = vec![(None, unset)];
    out.extend(known_models(s, brain_agent(m)).into_iter().map(|(id, name)| (Some(id), name)));
    if let Some(now) = now
        && !out.iter().any(|(id, _)| id.as_deref() == Some(now))
    {
        out.push((Some(now.to_owned()), model_name(s, m, now)));
    }
    out
}

/// A model's own name where one is known, else the id it is set by.
fn model_name(s: &State, m: &CrewMemberView, model: &str) -> String {
    live_model(s, m, Some(model))
        .or_else(|| known_models(s, brain_agent(m)).into_iter().find(|(id, _)| id == model).map(|(_, name)| name))
        .unwrap_or_else(|| model.to_owned())
}

/// "Its usual model (Opus)": what stands where no model was picked. The chat knows which one that
/// is once it runs.
fn usual(s: &State, m: &CrewMemberView) -> String {
    let now = live_model(s, m, None).filter(|_| brain_model(m).is_none());
    now.map_or_else(|| USUAL.to_owned(), |name| format!("{USUAL} ({name})"))
}

/// The model's display name, or that it is the AI's usual one.
pub(in crate::crew) fn model_label(s: &State, m: &CrewMemberView) -> String {
    brain_model(m).map_or_else(|| usual(s, m), |model| model_name(s, m, model))
}

/// The AI a member thinks with, then its model when one is set, for a turn's header.
pub(in crate::crew) fn runs_on(s: &State, m: &CrewMemberView) -> Vec<String> {
    let id = brain_agent(m);
    let agent = s.session.composer.agents.iter().find(|a| a.id == id).map_or(id, |a| a.name.as_str());
    let model = brain_model(m).map(|model| model_name(s, m, model));
    std::iter::once(agent.to_owned()).filter(|agent| !agent.is_empty()).chain(model).collect()
}

fn locked(s: &State) -> bool {
    s.crew.read_only || s.crew_ui.mutation_pending
}

/// A row with its name on the left and a picker on the right.
fn choice(t: &Tokens, key: &str, name: &str, under: &str, phone: bool, control: El) -> El {
    // One word has nowhere to give way: the value beside it does.
    let words = if name.contains(' ') || !under.is_empty() {
        words(t, name, under, phone)
    } else {
        title(t, name, phone).shrink_by(0.0).grow(1.0)
    };
    shell(key, phone).role("group").label(name.to_owned()).child(words).child(control)
}

/// The AI, then its model and its thinking level where it has any to pick from.
fn thinks_with(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> El {
    let agents = &s.session.composer.agents;
    let connect = |s: &mut State| s.open_settings(Some(model::settings::agents::PAGE));
    if agents.is_empty() && s.session.composer.agents_read {
        return blank(
            t,
            "crew-brain-no-ai",
            &i::BRAIN,
            "Connect an AI first",
            &format!("{} needs one to think with. The one you already pay for works.", m.name),
            phone,
            Some(button(t, "crew-brain-connect", "Connect", phone, false, connect)),
        );
    }
    let locked = locked(s);
    let id = brain_agent(m);
    let config = agents.iter().find(|a| a.id == id);
    let model = if brain_model(m).is_some() { model_label(s, m) } else { usual(s, m).replacen("Its", "its", 1) };
    let (name, under) = match config {
        Some(agent) => (format!("{} · {model}", agent.name), format!("Uses the {} sign-in on this computer", agent.name)),
        None if agents.is_empty() => ("Loading…".to_owned(), String::new()),
        None => ("No AI picked".to_owned(), format!("The one {} had is no longer on this computer.", m.name)),
    };
    let glyph = crate::agent_icons::agent_ref_data(s, id, config.map(|a| a.name.as_str()));
    let anchor = "crew-brain-change";
    let first = shell("crew-brain-agent", phone)
        .child(crate::agent_icons::glyph(s, t, &glyph, 20.0))
        .child(words(t, &name, &under, phone))
        .child(button(t, anchor, "Change", phone, locked, |s| s.overlays.open(AI)));
    if s.overlays.is_open(AI) && !locked {
        ai_menu(s, t, m, phone, layer, anchor);
    }
    let mut rows = vec![first];
    if config.is_some() {
        rows.extend(model_row(s, t, m, phone, layer));
        rows.extend(thinking_row(s, t, m, phone, layer));
    }
    card(t, "crew-brain-runs-card", rows)
}

/// The AIs on this computer, and the way to one more.
fn ai_menu(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>, anchor: &str) {
    let now = brain_agent(m);
    let mut menu = Menu::new(AI).name("AI").touch(phone).open(true).on_close(|s: &mut State| s.close(AI));
    for agent in &s.session.composer.agents {
        let (member, id, on) = (m.id.clone(), agent.id.clone(), agent.id == now);
        menu = menu.item(MenuItem::new(agent.name.clone()).picked(on).on_select(move |s: &mut State| {
            s.close(AI);
            if !on {
                s.set_member_ai(&member, &id);
            }
        }));
    }
    menu.separator()
        .item(MenuItem::new("Connect another AI").on_select(|s: &mut State| {
            s.close(AI);
            s.open_settings(Some(model::settings::agents::PAGE));
        }))
        .overlay(t, layer, anchor);
}

/// Which of the AI's models. Not there until the AI was seen running, with nothing to pick from.
fn model_row(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let now = brain_model(m);
    let offered = models(s, m, usual(s, m), now);
    if offered.len() < 2 {
        return None;
    }
    let locked = locked(s);
    let at = offered.iter().position(|(id, _)| id.as_deref() == now);
    let names: Vec<&str> = offered.iter().map(|(_, name)| name.as_str()).collect();
    let shown = at.map_or(USUAL, |at| names[at]);
    let anchor = "crew-brain-model-pick";
    if !locked {
        let ids: Vec<Option<String>> = offered.iter().map(|(id, _)| id.clone()).collect();
        let member = m.id.clone();
        choices(s, t, MODEL, anchor, "Model", &names, at, layer, move |s, n| {
            if at != Some(n) {
                s.set_member_model(&member, ids[n].as_deref());
            }
        });
    }
    let open = s.overlays.is_open(MODEL);
    let control = picker(t, anchor, "Model", shown, open, locked, phone, |s| s.overlays.open(MODEL));
    Some(choice(t, "crew-brain-model-row", "Model", "", phone, control))
}

/// The config options the member's agent exposes: the live home chat's own first, then the
/// cache a picker or warm session filled.
fn brain_options(s: &State, m: &CrewMemberView) -> Vec<Value> {
    if let Some(chat) = member_chat_id(s, m)
        && s.chat_config_id(&chat).as_deref() == Some(brain_agent(m))
        && let Some(session) = s.session.chat.acp.sessions.get(&chat)
        && let Some(list) = session.rest.get("configOptions").and_then(Value::as_array)
        && !list.is_empty()
    {
        return list.clone();
    }
    cached_options(s, brain_agent(m))
}

/// The config options an earlier session of `agent` showed. Empty until there was one.
pub(in crate::crew) fn cached_options(s: &State, agent: &str) -> Vec<Value> {
    s.session
        .chat
        .acp
        .agent_options_cache
        .get(agent)
        .and_then(|v| v.get("configOptions"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The thinking levels an agent offers.
pub(in crate::crew) struct Levels {
    /// The config option they are values of.
    pub option: String,
    pub values: Vec<sel::FlatConfigValue>,
    /// The one the session that showed them had.
    pub stored: Option<String>,
}

/// The agent's thought-level option, when it has at least two values.
pub(in crate::crew) fn levels(options: &[Value]) -> Option<Levels> {
    let option = options
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some(sel::THOUGHT_LEVEL_CATEGORY))?;
    let values = sel::flatten_config_option_values(option);
    (values.len() >= 2).then_some(Levels {
        option: option.get("id").and_then(Value::as_str)?.to_owned(),
        values,
        stored: sel::stored_config_value(option),
    })
}

pub(in crate::crew) fn level_name(level: &sel::FlatConfigValue) -> String {
    let name = model::js_trim(&level.name);
    if name.is_empty() { level.value.clone() } else { name.to_owned() }
}

/// How long to think before answering.
fn thinking_row(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let Levels { option, values, stored } = levels(&brain_options(s, m))?;
    let current = crew::brain_config_value(m, &option)
        .map(str::to_owned)
        .or(stored)
        .unwrap_or_else(|| values[0].value.clone());
    let chosen = values.iter().position(|v| v.value == current).unwrap_or(0);
    let labels: Vec<String> = values.iter().map(level_name).collect();
    let names: Vec<&str> = labels.iter().map(String::as_str).collect();
    let locked = locked(s);
    let anchor = "crew-brain-thinking-pick";
    if !locked {
        let member = m.id.clone();
        choices(s, t, THINKING, anchor, "Thinking", &names, Some(chosen), layer, move |s, n| {
            if n != chosen {
                s.set_member_brain_config(&member, &option, &values[n].value);
            }
        });
    }
    let open = s.overlays.is_open(THINKING);
    let control = picker(t, anchor, "Thinking", names[chosen], open, locked, phone, |s| s.overlays.open(THINKING));
    Some(choice(t, "crew-brain-thinking", "Thinking", "More is slower and uses more of your plan", phone, control))
}

/// The sign-in row: the account the member's home chat runs on, and the ones it can pick. None
/// until the provider's account list is read, or when the agent has no per-chat accounts at all.
fn account_section(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let host = Host::Chat(member_chat_id(s, m)?);
    let view = s.account_view(&host)?;
    let menu = account_menu(t, &host, &view, phone, layer);
    Some(card(t, "crew-brain-account-card", vec![choice(t, "crew-brain-sign-in", "Sign-in", "", phone, menu)]))
}

/// The account with its usage, and the menu that picks another one.
fn account_menu(t: &'static Tokens, host: &Host, view: &AccountChipView, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let font = sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0);
    let provider = view.provider;
    let act = |act: AccountAct| {
        let host = host.clone();
        move |s: &mut State| s.account_chip_act(&host, provider, act.clone())
    };
    let mut trigger = row()
        .key("crew-brain-account")
        .role("button")
        .label(view.aria.clone())
        .h(if phone { 44.0 } else { 32.0 })
        .px(6.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(6.0)
        .focusable(!view.switching)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .disabled(view.switching)
        .child(status(t, view))
        .child(text(view.name.clone()).font(font).color(c.foreground).single_line().truncate().max_w(160.0));
    if view.chat_only {
        trigger = trigger.child(pin(t));
    }
    if let Some(reason) = view.not_ready {
        trigger = trigger.child(text(reason).font(font).color(c.muted_foreground).single_line());
    } else {
        for (n, r) in view.readings.iter().enumerate() {
            trigger = trigger.child(
                text(format!("{} {}%", r.short, r.percent))
                    .key(format!("reading-{n}"))
                    .font(font.features("'tnum' 1"))
                    .color(reading_ink(t, r.tone))
                    .single_line(),
            );
        }
    }
    if !view.switching {
        trigger = trigger
            .child(icon(&theme::icons::CHEVRON_DOWN, 12.0).color(c.muted_foreground).a11y_hidden())
            .on_press(act(AccountAct::Open(!view.open)));
    }
    let mut menu = Menu::new("crew-brain-accounts")
        .panel()
        .touch(phone)
        .name(view.heading.clone())
        .label(view.heading.clone())
        .width(256.0)
        .placement(Placement::BottomEnd)
        .open(view.open)
        .on_close(act(AccountAct::Open(false)));
    for r in &view.rows {
        let item = MenuItem::new(r.title.clone()).description(r.detail.clone()).picked(r.checked).disabled(r.disabled);
        menu = menu.item(if r.disabled { item } else { item.on_select(act(AccountAct::Choose(r.id.clone()))) });
    }
    menu.separator().item(MenuItem::new("Manage accounts").on_select(act(AccountAct::Manage))).build(t, layer, trigger)
}

/// Whether what a member wants to do waits for the person (`approvals`).
fn mode_card(s: &State, t: &'static Tokens, m: &CrewMemberView, phone: bool, layer: &mut Vec<El>) -> El {
    let allow = m.just_does_it();
    let locked = locked(s);
    let id = m.id.clone();
    let names = ["Ask me first", "Without asking"];
    let pick = move |s: &mut State, n: usize| {
        if (n == 1) != allow {
            s.set_member_field(&id, "approvals", json!(if n == 1 { "allowAll" } else { "ask" }));
        }
    };
    let name = &m.name;
    let row_of = |control: El| choice(t, "crew-brain-mode-row", &format!("When {name} wants to do something"), "", phone, control);
    let first = if phone {
        let anchor = "crew-brain-mode-pick";
        choices(s, t, MODE, anchor, "Mode", &names, Some(usize::from(allow)), layer, pick);
        let open = s.overlays.is_open(MODE);
        let control = picker(t, anchor, "Mode", names[usize::from(allow)], open, locked, true, |s| s.overlays.open(MODE));
        choice(t, "crew-brain-mode-row", "Asking", "", true, control)
    } else {
        let options = names.map(|name| (name, None));
        row_of(settings::segmented(t, "crew-brain-mode-segmented", "Mode", &options, usize::from(allow), false, move |n, e| {
            let pick = pick.clone();
            let e = if locked { e.disabled(true).focusable(false) } else { e };
            pressed(e, locked, move |s| pick(s, n))
        }))
    };
    let mut rows = vec![first];
    if allow {
        let words = format!("{name} starts at once, also on things that can't be undone. {}", super::rows::always_asks(name));
        let warn = &t.colors.warning;
        rows.push(
            shell("crew-brain-allow-warning", phone)
                .items_start()
                .child(icon(&i::ALERT_TRIANGLE, 14.0).color(*warn).mt(2.0).a11y_hidden())
                .child(
                    text(words)
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 22.0 } else { 18.0 }))
                        .color(*warn)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    card(t, "crew-brain-mode-card", rows)
}

impl State {
    /// Think with another AI, at its own usual model. A model, a mode and a thinking level belong
    /// to the AI they were picked for.
    pub(crate) fn set_member_ai(&mut self, id: &str, agent: &str) {
        self.set_member_brain(id, |brain| {
            brain["agentId"] = json!(agent);
            brain["model"] = Value::Null;
            brain["mode"] = Value::Null;
            brain["configOptions"] = json!({});
        });
    }

    /// Think with `model` of the same AI, or with the one it would take itself.
    pub(crate) fn set_member_model(&mut self, id: &str, model: Option<&str>) {
        self.set_member_brain(id, |brain| brain["model"] = json!(model));
    }

    fn set_member_brain(&mut self, id: &str, change: impl FnOnce(&mut Value)) {
        if self.crew.read_only || self.crew_ui.mutation_pending {
            return;
        }
        let Some(member) = self.crew.members.iter().find(|m| m.id == id) else { return };
        let mut brain = member.rest.get("brain").filter(|brain| brain.is_object()).cloned().unwrap_or_else(|| json!({}));
        change(&mut brain);
        let value = crew::set_member_field(member, "brain", brain);
        self.upsert_about_member(id, value);
    }
}
