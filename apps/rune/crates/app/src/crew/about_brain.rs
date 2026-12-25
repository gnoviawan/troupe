//! The Brain tab: the agent and model the member runs on, its thinking level when the
//! agent exposes one, the chat's sign-in, and how much it may do without asking.

use model::crew::{self, CrewMemberView};
use model::selector as sel;
use rune::{El, col, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::base::button::GHOST_PRESS;
use ui::composer::account_chip::{AccountAct, AccountChipView};
use ui::composer::selector::account::{pin, reading_ink, status};
use ui::overlay::{Menu, MenuItem, Placement};
use ui::settings::{self, card};
use ui::type_::{TEXT_XS, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::composer::Host;

use super::{member_chat_id, section};

pub(super) fn sections(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    phone: bool,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let mut out = vec![section(
        t,
        "crew-brain-runs",
        "Runs on",
        &format!("The AI that does {}'s thinking. Switch any time: {} keeps the job, apps and memory.", m.name, m.name),
        vec![runs_card(s, t, m)],
    )];
    if let Some(account) = account_section(s, t, m, layer) {
        out.push(section(
            t,
            "crew-brain-account-section",
            "Account",
            &format!("Which sign-in {} uses, and what happens at the limit.", m.name),
            vec![account],
        ));
    }
    out.push(section(
        t,
        "crew-brain-mode",
        &format!("Before {} acts", m.name),
        &format!("How much {} can do without asking you first.", m.name),
        vec![mode_card(s, t, m, phone)],
    ));
    out
}

fn brain<'a>(m: &'a CrewMemberView) -> &'a Value {
    m.rest.get("brain").filter(|v| v.is_object()).unwrap_or(&Value::Null)
}

pub(in crate::crew) fn brain_agent(m: &CrewMemberView) -> &str {
    brain(m).get("agentId").and_then(Value::as_str).unwrap_or_default()
}

/// The model's display name: the live chat's model list knows it; a custom id shows as is.
pub(in crate::crew) fn model_label(s: &State, m: &CrewMemberView) -> String {
    let model = brain(m).get("model").and_then(Value::as_str).unwrap_or_default();
    if model.is_empty() {
        return "Agent default".to_owned();
    }
    if let Some(chat) = member_chat_id(s, m)
        && s.chat_config_id(&chat).as_deref() == Some(brain_agent(m))
        && let Some(session) = s.session.chat.acp.sessions.get(&chat)
        && let Some(list) = session
            .rest
            .get("models")
            .and_then(|v| v.get("availableModels"))
            .and_then(Value::as_array)
        && let Some(found) = list.iter().find(|row| row.get("modelId").and_then(Value::as_str) == Some(model))
        && let Some(name) = found.get("name").and_then(Value::as_str)
        && !name.is_empty()
    {
        return name.to_owned();
    }
    model.to_owned()
}

/// The agent a member runs on, then its model when one is set, for a turn's header.
pub(in crate::crew) fn runs_on(s: &State, m: &CrewMemberView) -> Vec<String> {
    let id = brain_agent(m);
    let agent = s.session.composer.agents.iter().find(|a| a.id == id).map_or(id, |a| a.name.as_str());
    let picked = brain(m).get("model").and_then(Value::as_str).is_some_and(|model| !model.is_empty());
    let model = picked.then(|| model_label(s, m));
    std::iter::once(agent.to_owned()).filter(|agent| !agent.is_empty()).chain(model).collect()
}

/// The agent row and, when the agent exposes one, the thinking level row.
fn runs_card(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let agent_id = brain_agent(m);
    let config = s.session.composer.agents.iter().find(|a| a.id == agent_id);
    let agent_name = config.map_or(agent_id, |a| a.name.as_str());
    let edit_id = m.id.clone();
    let icon_data = crate::agent_icons::agent_ref_data(s, agent_id, config.map(|a| a.name.as_str()));
    let agent_row = row()
        .key("crew-brain-agent")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(crate::agent_icons::glyph(s, t, &icon_data, 20.0))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(if agent_name.is_empty() { "No agent picked".to_owned() } else { agent_name.to_owned() })
                        .font(sans(12.0, 500.0, 16.0))
                        .color(t.colors.foreground)
                        .single_line()
                        .truncate(),
                )
                .child(
                    text(model_label(s, m))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(
            Button::new("Change")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .disabled(locked)
                .build(t)
                .key("crew-brain-change")
                .min_h(28.0)
                .on_press(move |s: &mut State| s.edit_crew_member(Some(&edit_id))),
        );
    let mut rows = vec![agent_row];
    if let Some(thinking) = thinking_row(s, t, m) {
        rows.push(thinking);
    }
    card(t, "crew-brain-runs-card", rows)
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

/// The thinking level segmented control.
fn thinking_row(s: &State, t: &'static Tokens, m: &CrewMemberView) -> Option<El> {
    let Levels { option: option_id, values, stored } = levels(&brain_options(s, m))?;
    let current = crew::brain_config_value(m, &option_id)
        .map(str::to_owned)
        .or(stored)
        .unwrap_or_else(|| values[0].value.clone());
    let chosen = values.iter().position(|v| v.value == current).unwrap_or(0);
    let labels: Vec<String> = values.iter().map(level_name).collect();
    let refs: Vec<(&str, Option<usize>)> = labels.iter().map(|l| (l.as_str(), None)).collect();
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let id = m.id.clone();
    let control = settings::segmented(t, "crew-brain-thinking-segmented", "Thinking", &refs, chosen, false, move |i, e| {
        let id = id.clone();
        let option_id = option_id.clone();
        let values = values.clone();
        let e = if locked { e.disabled(true).focusable(false) } else { e };
        e.on_press(move |s: &mut State| {
            if i != chosen {
                s.set_member_brain_config(&id, &option_id, &values[i].value);
            }
        })
    });
    Some(settings::setting(
        t,
        "crew-brain-thinking",
        "Thinking",
        "More thinking is slower and uses more of your plan",
        Some(control),
    ))
}

/// The sign-in row: the account the member's home chat runs on, and the ones it can pick. None
/// until the provider's account list is read, or when the agent has no per-chat accounts at all.
fn account_section(s: &State, t: &'static Tokens, m: &CrewMemberView, layer: &mut Vec<El>) -> Option<El> {
    let host = Host::Chat(member_chat_id(s, m)?);
    let view = s.account_view(&host)?;
    let menu = account_menu(t, &host, &view, layer);
    Some(card(
        t,
        "crew-brain-account-card",
        vec![settings::setting(
            t,
            "crew-brain-sign-in",
            "Sign-in",
            "",
            Some(menu),
        )],
    ))
}

/// The account with its usage, and the menu that picks another one.
fn account_menu(t: &'static Tokens, host: &Host, view: &AccountChipView, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let provider = view.provider;
    let act = |act: AccountAct| {
        let host = host.clone();
        move |s: &mut State| s.account_chip_act(&host, provider, act.clone())
    };
    let mut trigger = row()
        .key("crew-brain-account")
        .role("button")
        .label(view.aria.clone())
        .h(32.0)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .disabled(view.switching)
        .child(status(t, view))
        .child(text(view.name.clone()).font(TEXT_XS).color(c.foreground).single_line().truncate().max_w(160.0));
    if view.chat_only {
        trigger = trigger.child(pin(t));
    }
    if let Some(reason) = view.not_ready {
        trigger = trigger.child(text(reason).font(TEXT_XS).color(c.muted_foreground).single_line());
    } else {
        for (n, r) in view.readings.iter().enumerate() {
            trigger = trigger.child(
                text(format!("{} {}%", r.short, r.percent))
                    .key(format!("reading-{n}"))
                    .font(TEXT_XS.features("'tnum' 1"))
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

/// Mode: whether tool permission prompts wait for the user (`approvals`).
fn mode_card(s: &State, t: &'static Tokens, m: &CrewMemberView, _phone: bool) -> El {
    let allow = m.rest.get("approvals").and_then(Value::as_str) == Some("allowAll");
    let chosen = usize::from(allow);
    let locked = s.crew.read_only || s.crew_ui.mutation_pending;
    let id = m.id.clone();
    let control = settings::segmented(
        t,
        "crew-brain-mode-segmented",
        "Mode",
        &[("Ask me first", None), ("Just do it", None)],
        chosen,
        false,
        move |i, e| {
            let id = id.clone();
            let e = if locked { e.disabled(true).focusable(false) } else { e };
            e.on_press(move |s: &mut State| {
                if (i == 1) != allow {
                    s.set_member_field(&id, "approvals", json!(if i == 1 { "allowAll" } else { "ask" }));
                }
            })
        },
    );
    let mut rows = vec![settings::setting(t, "crew-brain-mode-row", "Mode", "", Some(control))];
    if allow {
        rows.push(
            row()
                .key("crew-brain-allow-warning")
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(6.0)
                .items_start()
                .child(rune::icon(theme::icons::named("AlertTriangle").expect("bundled icon"), 14.0).color(t.colors.warning).a11y_hidden())
                .child(
                    text("Troupe answers every permission prompt with Allow, except mode switches.")
                        .font(sans(12.0, 400.0, 19.5))
                        .color(t.colors.warning)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    card(t, "crew-brain-mode-card", rows)
}
