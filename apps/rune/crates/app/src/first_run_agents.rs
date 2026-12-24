//! Onboarding's "Check your agents" step (`onboarding/AgentsStep.tsx` and `AgentSetupRow.tsx`):
//! every agent in the host catalog with what it still needs, the one action that moves it
//! toward ready (Install, Sign in, Get Node.js or uv, How to install), "Check again", and the
//! short list behind "Show all N agents". The rules are `model::setup::agents`; this module
//! reads the catalog and the account lists, runs the actions and draws the step.

use std::collections::{BTreeMap, BTreeSet};

use model::privacy::StepOutcome;
use model::selector::SupportedEntry;
use model::settings::accounts::{Provider, Readiness};
use model::settings::project_accounts::default_account;
use model::setup::agents::{self as rules, Action, SignIn, Tone};
use rune::{El, Tx, col, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::ToastKind;
use ui::settings::{StatusTone, status_word};
use ui::type_::{TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_RELAXED, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::crew::first_run::{Path, Step};
use crate::first_run_view::{back, frame, touch};
use crate::settings_accounts::Target;
use crate::settings_agents::AgentsCall;
use crate::sync::Pending;

/// The step's own state: the catalog read it waits on, the toggle, and each row's run.
#[derive(Default)]
pub struct AgentsStep {
    /// A catalog read from this step is out (`checking`).
    pub checking: bool,
    pub show_all: bool,
    /// Rows running an install, by agent id, with the word they show meanwhile.
    pub busy: BTreeMap<String, String>,
    /// Installs that failed, by agent id, with the host's words. Crew's step keeps them on the row.
    pub failed: BTreeMap<String, String>,
    /// Rows whose "How to install" guide is open, by agent id.
    pub guides: BTreeSet<String>,
    /// A Codex or Antigravity sign-in waiting for its config's save (`await saveSupportedAgentConfig`).
    pub(crate) sign_in_after_save: Option<Target>,
    /// The landing pick waiting for its config's save; remembered only once it is saved.
    pub(crate) remember_after_save: Option<String>,
    /// The landing waiting for its pick's save (`landOnboarding` awaits it): the project it lands in.
    pub(crate) land_after_save: Option<Option<String>>,
    /// Crew's Continue waiting for its pick's save: a hire names that config, so Nina waits.
    pub(crate) meet_after_save: bool,
    /// Configs whose onboarding save is still out: present in `composer.agents` only optimistically.
    pub(crate) saving: BTreeSet<String>,
}

/// Where a catalog-only config's save stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saved {
    /// Saved already, or nothing to save.
    Already,
    /// The write is out; its answer settles in `onboarding_saved`.
    Pending,
    Failed,
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The provider whose default account a row's sign-in reads (`useProviderSignIn`).
fn provider_of(agent_id: &str) -> Option<Provider> {
    match agent_id {
        "claude-acp" => Some(Provider::Claude),
        "codex-acp" => Some(Provider::Codex),
        "antigravity-acp" => Some(Provider::Antigravity),
        _ => None,
    }
}

impl State {
    /// The step opened: a fresh catalog and every account list.
    pub(crate) fn onboarding_agents_opened(&mut self) {
        self.onboarding_check_agents();
    }

    /// "Check again" (`recheck` and `signIn.reload`).
    pub(crate) fn onboarding_check_agents(&mut self) {
        self.refresh_acp_catalog();
        self.first_run.agents_step.checking = self.session.composer.selector.acp_catalog_asked;
        for p in Provider::ALL {
            let unread = self.account_group(p).snapshot.is_none();
            self.account_group_mut(p).loading = unread;
            self.accounts_reload(p);
        }
    }

    /// The catalog read answered.
    pub(crate) fn onboarding_catalog_settled(&mut self) {
        self.first_run.agents_step.checking = false;
    }

    /// The step's rows: the host catalog over the saved configs.
    pub(crate) fn onboarding_entries(&self) -> Vec<SupportedEntry> {
        self.agent_entries()
    }

    /// `signIn.of`: a list still loading is Checking; a failed list or one with no default
    /// account says nothing, so the row stays Ready.
    fn onboarding_sign_in(&self, agent_id: &str) -> Option<SignIn> {
        let group = self.account_group(provider_of(agent_id)?);
        if group.loading && group.snapshot.is_none() {
            return Some(SignIn::Checking);
        }
        if group.error.is_some() {
            return None;
        }
        let account = default_account(group.snapshot.as_ref()?)?;
        Some(match Readiness::of(account, None) {
            Readiness::Ready => SignIn::Ready,
            Readiness::SignedOut => SignIn::SignedOut,
            Readiness::Unconfirmed => SignIn::Unconfirmed,
        })
    }

    /// `signIn.providerOf`: the default account a row's Sign in acts on.
    fn onboarding_account(&self, agent_id: &str) -> Option<Target> {
        let provider = provider_of(agent_id)?;
        let account = default_account(self.account_group(provider).snapshot.as_ref()?)?;
        let id = account.get("id").and_then(Value::as_str)?.to_owned();
        let name = account.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        Some(Target { provider, id, name })
    }

    fn onboarding_status(&self, entry: &SupportedEntry) -> rules::Status {
        rules::status(entry, self.onboarding_sign_in(&entry.id))
    }

    /// A row's action.
    fn onboarding_act(&mut self, agent_id: &str, act: Action, tx: &mut Tx) {
        match act {
            Action::Install => {
                if self.first_run.agents_step.busy.contains_key(agent_id) {
                    return;
                }
                self.first_run.agents_step.failed.remove(agent_id);
                self.first_run.agents_step.busy.insert(agent_id.to_owned(), "Installing…".to_owned());
                self.command(WsRequestType::InstallAcpAgent, json!({ "agentId": agent_id }), Pending::Agents(AgentsCall::Onboarding(agent_id.to_owned())));
            }
            Action::SignIn => {
                let Some(target) = self.onboarding_account(agent_id) else { return };
                // Codex and Antigravity sign in through their saved launch config
                // (`saveSupportedAgentConfig` in `AgentSetupRow`); a failed save stops here.
                if target.provider == Provider::Claude {
                    return self.accounts_sign_in(target);
                }
                if self.first_run.agents_step.sign_in_after_save.is_some() {
                    return;
                }
                match self.onboarding_save_config(agent_id, true) {
                    Saved::Already => self.accounts_sign_in(target),
                    Saved::Pending => self.first_run.agents_step.sign_in_after_save = Some(target),
                    Saved::Failed => {}
                }
            }
            Action::GetRuntime(runtime) => {
                if tx.open_url(runtime.help_url()).is_err() {
                    log::warn!("[onboarding] Could not open the {} download page", runtime.name());
                }
            }
            Action::HowToInstall => {
                let guides = &mut self.first_run.agents_step.guides;
                if !guides.remove(agent_id) {
                    guides.insert(agent_id.to_owned());
                }
            }
        }
    }

    /// `saveSupportedAgentConfig`: saves a ready entry's catalog-only config to `acp/agents`
    /// (optimistic, rolled back if the write fails).
    fn onboarding_save_config(&mut self, agent_id: &str, sign_in: bool) -> Saved {
        let Some(entry) = self.onboarding_entries().into_iter().find(|e| e.id == agent_id) else { return Saved::Failed };
        let Some(config) = entry.config else { return Saved::Already };
        if self.first_run.agents_step.saving.contains(&config.id) {
            return Saved::Pending;
        }
        if self.session.composer.agents.iter().any(|a| a.id == config.id) {
            return Saved::Already;
        }
        let next = crate::settings_agents::upsert_for_dialog(&self.raw_agents(), config.to_save_value());
        self.first_run.agents_step.saving.insert(config.id.clone());
        self.agents_save(crate::settings_agents::Save::Onboarding { name: entry.agent_name, sign_in }, next);
        // A write that could not go out settles at once, with the list restored.
        if self.first_run.agents_step.saving.contains(&config.id) { Saved::Pending } else { Saved::Failed }
    }

    /// An onboarding save settled. Whatever waited on it goes ahead now: a sign-in opens and
    /// a pick is remembered only if it was saved; a landing goes ahead either way.
    pub(crate) fn onboarding_saved(&mut self, result: &Result<(), String>) {
        let step = &mut self.first_run.agents_step;
        step.saving.clear();
        let (sign_in, remember, land) = (step.sign_in_after_save.take(), step.remember_after_save.take(), step.land_after_save.take());
        let meet = std::mem::take(&mut step.meet_after_save);
        if result.is_ok() {
            if let Some(target) = sign_in {
                self.accounts_sign_in(target);
            }
            if let Some(id) = remember {
                self.onboarding_remember(id);
            }
        }
        if meet {
            match result {
                Ok(()) => self.crew_step(Step::Meet),
                Err(why) => self.toast_error("Could not save your AI", why),
            }
        }
        if let Some(project_id) = land {
            self.complete_onboarding(project_id);
        }
    }

    /// `rememberNewChatAgent`: the launcher starts new chats on the pick.
    fn onboarding_remember(&mut self, id: String) {
        self.remember_new_chat_agent(&id);
    }

    /// `landOnboarding`: the chosen agent is saved, then remembered for new chats once the save
    /// lands; the landing waits for it. A failed save is logged, remembers nothing, and does not
    /// hold the user in onboarding.
    /// True when the landing must wait for the pick's save (`onboarding_saved` finishes it).
    pub(crate) fn onboarding_land_agent(&mut self) -> bool {
        let Some(picked) = self.first_run.agent.clone() else { return false };
        let Some(entry) = self.onboarding_entries().into_iter().find(|e| rules::serves(e, &picked)) else { return false };
        let id = entry.config.as_ref().map_or(entry.config_id.clone(), |c| c.id.clone());
        match self.onboarding_save_config(&entry.id, false) {
            Saved::Already => self.onboarding_remember(id),
            Saved::Pending => {
                self.first_run.agents_step.remember_after_save = Some(id);
                return true;
            }
            Saved::Failed => {}
        }
        false
    }

    /// Crew's Continue: the picked agent is saved, then Nina opens. A failed save stays here,
    /// because the host would not know the agent the hires name.
    pub(crate) fn onboarding_crew_agent(&mut self, agent_id: &str) {
        if self.first_run.agents_step.meet_after_save {
            return;
        }
        let Some(entry) = self.onboarding_entries().into_iter().find(|e| e.id == agent_id) else { return };
        if self.onboarding_status(&entry) != rules::Status::Ready {
            return;
        }
        let id = entry.config.as_ref().map_or(entry.config_id.clone(), |c| c.id.clone());
        log::info!("[onboarding] Agent chosen for the crew: {agent_id}");
        self.first_run.agent = Some(id.clone());
        match self.onboarding_save_config(agent_id, false) {
            Saved::Already => {
                self.onboarding_remember(id);
                self.crew_step(Step::Meet);
            }
            Saved::Pending => {
                self.first_run.agents_step.remember_after_save = Some(id);
                self.first_run.agents_step.meet_after_save = true;
            }
            Saved::Failed => self.toast_error("Could not save your AI", "Try again."),
        }
    }

    /// An install from a row answered: the catalog reads again, so the row turns ready.
    pub(crate) fn onboarding_installed(&mut self, agent_id: &str, result: Result<Option<Value>, WsError>) {
        self.first_run.agents_step.busy.remove(agent_id);
        match result {
            Ok(_) => {
                log::info!("[onboarding] An agent installed");
                self.onboarding_check_agents();
            }
            Err(e) => {
                log::warn!("[onboarding] An agent install failed");
                self.first_run.agents_step.failed.insert(agent_id.to_owned(), e.message.clone());
                if self.first_run.crew.path != Path::Code {
                    return;
                }
                let name = self.onboarding_entries().into_iter().find(|e| e.id == agent_id).map_or_else(|| agent_id.to_owned(), |e| e.agent_name);
                self.toasts.push(self.now, ToastKind::Error, format!("Could not install {name}: {}", e.message), None);
            }
        }
    }
}

fn tone(t: Tone) -> StatusTone {
    match t {
        Tone::Success => StatusTone::Success,
        Tone::Warning => StatusTone::Warning,
        Tone::Muted => StatusTone::Muted,
    }
}

/// `AgentSetupRow`: one pick-one option card. Only a ready agent can be chosen. Crew draws the
/// rows as one card, names the account, and keeps a failed install on its row.
fn agent_row(s: &State, t: &'static Tokens, entry: &SupportedEntry, chosen: bool, phone: bool, crew: bool) -> El {
    let c = &t.colors;
    let status = s.onboarding_status(entry);
    let busy = s.first_run.agents_step.busy.get(&entry.id);
    let failed = s.first_run.agents_step.failed.get(&entry.id).filter(|_| crew && busy.is_none() && status == rules::Status::Installable);
    let word = match busy {
        Some(label) => rules::Word::busy(label),
        None if crew => rules::crew_word(status, s.onboarding_sign_in(&entry.id)),
        None => rules::word(status),
    };
    let account = s.onboarding_account(&entry.id);
    let (name_font, detail_font) = if crew && phone { (sans(15.0, 500.0, 20.0), sans(13.0, 400.0, 18.0)) } else { (TEXT_XS_MEDIUM, TEXT_XS) };
    let selectable = status == rules::Status::Ready;
    let icon_data = ui::agent_icon::AgentIconData {
        agent_id: Some(entry.config_id.clone()),
        template_id: Some(entry.id.clone()),
        name: Some(entry.agent_name.clone()),
        icon: entry.config.as_ref().and_then(|c| c.icon.clone()),
        definition_icon: None,
    };
    let tile = if crew { row().key("icon").size(24.0, 24.0) } else { row().key("icon").size(32.0, 32.0).radius(8.0).fill(c.muted) };
    let tile = tile.center().child(crate::agent_icons::view(s, t, &icon_data, 16.0));
    let mut name = row().w_full().min_w(0.0).gap(4.0).child(text(entry.agent_name.clone()).font(name_font).color(c.foreground).single_line().truncate());
    if let Some(account) = account.as_ref().filter(|a| crew && status == rules::Status::Ready && !a.name.is_empty()) {
        name = name.child(text(format!("· {}", account.name)).key("account").font(detail_font).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    }
    let detail = failed.cloned().unwrap_or_else(|| rules::detail(entry, status));
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(name)
        .child(text(detail).key("detail").font(detail_font).color(c.muted_foreground).single_line().truncate());
    let lead = row().key("lead").grow(1.0).min_w(192.0).gap(12.0).items_center().child(tile).child(words);
    let status_el = match failed {
        Some(_) => status_word(t, "status", StatusTone::Danger, "Didn't finish", false),
        None => status_word(t, "status", tone(word.tone), &word.label, word.pending),
    };
    let mut end = row().key("end").gap(12.0).items_center().child(status_el);
    if let Some(act) = rules::action(status, busy.is_some(), account.is_some()) {
        let id = entry.id.clone();
        let variant = if matches!(act, Action::Install | Action::SignIn) { ButtonVariant::Secondary } else { ButtonVariant::Ghost };
        let label = if failed.is_some() { "Try again".to_owned() } else { act.label() };
        let mut button = Button::new(label).variant(variant).size(ButtonSize::Xs).build(t).key(format!("onboarding-agent-action-{}", entry.id));
        if let Action::GetRuntime(_) = act {
            button = button.child(icon(glyph("ExternalLink"), 12.0).color(c.foreground).ml(4.0));
        }
        if act == Action::HowToInstall {
            button = button.label(format!("How to install {}", entry.agent_name));
        }
        end = end.child(touch(button.on_press(move |s: &mut State, tx: &mut rune::Tx| s.onboarding_act(&id, act, tx)), phone));
    }
    let check = row().key("check").size(16.0, 16.0).center();
    // Crew's buttons sit at the card's edge; only rows that can be picked keep room for the check.
    if !crew || selectable {
        end = end.child(if chosen { check.child(icon(glyph("Check"), 14.0).color(c.foreground).label("Default")) } else { check });
    }
    let mut card = col()
        .key(format!("agent-{}", entry.id))
        .role("option")
        .label(entry.agent_name.clone())
        .w_full();
    card = if crew {
        card.fill(c.foreground.alpha(if chosen { 0.03 } else { 0.0 }))
    } else {
        card.radius(8.0)
            .clip_rounded(8.0)
            .fill(if chosen { c.foreground.alpha(0.03) } else { c.card })
            .border(1.0, if chosen { c.foreground.alpha(0.12) } else { c.border })
    };
    card = card
        .child(row().w_full().min_h(56.0).flex_wrap().px(if crew { 14.0 } else { 12.0 }).py(10.0).gap(12.0).items_center().child(lead).child(end));
    if s.first_run.agents_step.guides.contains(&entry.id) && status == rules::Status::ManualInstall {
        let command = rules::manual_command(entry, s.session.composer.selector.acp_catalog.as_ref());
        card = card.child(
            text(rules::manual_guide(entry, command.as_deref()))
                .key("guide")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .pt(12.0)
                .pb(12.0)
                .pr(12.0)
                .pl(56.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.6)),
        );
    }
    if selectable {
        let config_id = entry.config_id.clone();
        card = card.hover(c.foreground.alpha(0.03)).on_press(move |s: &mut State| s.first_run.agent = Some(config_id.clone()));
    }
    card
}

/// What Code and Crew say and do differently around the same agent rows.
pub(crate) struct Spec {
    pub heading: &'static str,
    pub body: &'static str,
    /// The words beside a Continue that has nobody to continue with.
    pub hint: &'static str,
    /// Crew's look: the rows in one card, and "Set up later" always in reach.
    pub crew: bool,
    /// Continue, with the picked agent's catalog id and config id.
    pub next: fn(&mut State, &str, &str),
    /// "Set up later".
    pub later: fn(&mut State),
    /// Puts the step's content and footer in its screen, after the heading and body.
    pub place: fn(&State, &'static Tokens, bool, &Spec, El, El) -> El,
}

/// Code's step (`AgentsStep.tsx`).
pub(crate) const CODE: Spec = Spec {
    heading: "Check your agents",
    body: "Troupe runs the coding agents you already use. Pick the one new chats start with. You can add more later.",
    hint: "Install or sign in to one agent to continue",
    crew: false,
    next: |s, id, config_id| {
        log::info!("[onboarding] Agent chosen: {id}");
        s.first_run.agent = Some(config_id.to_owned());
        s.leave_onboarding_step(StepOutcome::Completed);
    },
    later: |s| {
        s.first_run.agent = None;
        log::info!("[onboarding] Agent chosen: none");
        s.leave_onboarding_step(StepOutcome::Skipped);
    },
    place: |_, t, phone, spec, content, end| {
        let footer = row().w_full().justify_between().items_center().child(back(t, 0, phone)).child(end);
        frame(t, 1, spec.heading, spec.body, true, content, footer)
    },
};

/// The step: its group of rows, then its way on.
pub(crate) fn step(s: &State, t: &'static Tokens, phone: bool, spec: &Spec) -> El {
    let c = &t.colors;
    let ui = &s.first_run.agents_step;
    let entries = s.onboarding_entries();
    let saved: Vec<String> = s.session.composer.agents.iter().map(|a| a.id.clone()).collect();
    let (featured, rest) = rules::featured(&entries, &saved);
    let ready: Vec<&SupportedEntry> = entries.iter().filter(|e| s.onboarding_status(e) == rules::Status::Ready).collect();
    let loading = ui.checking && entries.is_empty();
    let picked = s.first_run.agent.as_deref();
    let mut undecided = false;
    let (chosen, title) = if spec.crew {
        let signed_in: Vec<&SupportedEntry> =
            ready.iter().copied().filter(|e| s.onboarding_sign_in(&e.id) == Some(SignIn::Ready)).collect();
        // A sign-in check that still runs may find the agent to start on, so none is offered yet.
        // The sign-in of an agent that is not installed yet decides nothing.
        undecided = picked.is_none()
            && signed_in.is_empty()
            && entries.iter().any(|e| s.onboarding_status(e) == rules::Status::CheckingSignIn);
        let chosen = rules::crew_chosen(&ready, &signed_in, picked).filter(|_| !undecided);
        (chosen, rules::crew_heading(loading, signed_in.len(), ready.len()))
    } else {
        (rules::chosen(&ready, picked), rules::heading(loading, ready.len()))
    };
    let check_again = Button::new("Check again")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .icon(glyph("RefreshCw"))
        .disabled(ui.checking)
        .build(t)
        .key("onboarding-check-again")
        .on_press(|s: &mut State| s.onboarding_check_agents());
    let head = row()
        .key("head")
        .w_full()
        .min_h(28.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .child(text(title).key("onboarding-agents-heading").font(TEXT_SM_MEDIUM).color(c.foreground).role("heading"))
        .child(touch(check_again, phone));
    let body = if loading {
        row()
            .key("onboarding-agents-loading")
            .w_full()
            .min_h(56.0)
            .px(12.0)
            .py(10.0)
            .gap(12.0)
            .items_center()
            .justify_between()
            .radius(8.0)
            .fill(c.card)
            .border(1.0, c.border)
            .child(text("Looking for agents on this computer").font(TEXT_XS).color(c.muted_foreground))
            .child(status_word(t, "status", StatusTone::Muted, "Checking…", true))
    } else {
        let visible = featured.iter().chain(if ui.show_all { rest.iter() } else { [].iter() });
        let rows = visible.map(|&i| {
            let entry = &entries[i];
            agent_row(s, t, entry, chosen.is_some_and(|c| c.config_id == entry.config_id), phone, spec.crew)
        });
        let list = if spec.crew {
            ui::settings::card(t, "onboarding-agents-list", rows.collect())
        } else {
            col().key("onboarding-agents-list").w_full().gap(8.0).children(rows)
        };
        list.role("listbox").label("Agents")
    };
    let mut content = col().w_full().gap(12.0).child(head).child(body);
    if !rest.is_empty() {
        let toggle = text(rules::toggle_label(ui.show_all, entries.len()))
            .key("onboarding-show-all")
            .role("button")
            .font(TEXT_XS_RELAXED)
            .color(c.muted_foreground)
            .on_press(|s: &mut State| s.first_run.agents_step.show_all = !s.first_run.agents_step.show_all);
        content = content.child(touch(toggle, phone));
    }
    let mut end = row().flex_wrap().gap(8.0).items_center().justify_end();
    let nobody = !ui.checking && !undecided && chosen.is_none();
    if nobody {
        end = end.child(text(spec.hint).font(TEXT_XS).color(c.muted_foreground));
    }
    if nobody || spec.crew {
        let later = spec.later;
        end = end.child(touch(
            Button::new("Set up later")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .build(t)
                .key("onboarding-later")
                .on_press(move |s: &mut State| later(s)),
            phone,
        ));
    }
    let next = chosen.map_or("Continue".to_owned(), |a| format!("Continue with {}", a.agent_name));
    let chosen_id = chosen.map(|a| (a.config_id.clone(), a.id.clone()));
    let on_next = spec.next;
    end = end.child(touch(
        Button::new(next)
            .size(ButtonSize::Sm)
            .disabled(chosen.is_none() || ui.meet_after_save)
            .build(t)
            .key("onboarding-continue")
            .on_press(move |s: &mut State| {
                if let Some((config_id, id)) = &chosen_id {
                    on_next(s, id, config_id);
                }
            }),
        phone,
    ));
    (spec.place)(s, t, phone, spec, content, end)
}

#[cfg(test)]
#[path = "first_run_agents_tests.rs"]
mod tests;
