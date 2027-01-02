//! A chat at or near its Account's usage limit, at work (`ClaudeLimitWarning`,
//! `ClaudeLimitNotice`, their Codex and Antigravity twins, `use-*-limit.ts` and
//! `*-account/limit-actions.ts`):
//! - the near-limit warning in the composer, with an Account switch and Dismiss;
//! - the at-limit notice that takes the composer's dock: switch to another Account and
//!   continue (the restart sends the switch notice as the next prompt), or continue when the
//!   window resets (the host keeps the schedule);
//! - the host's own limit actions: a scheduled or cancelled continue, a failure, and a chat the
//!   host moved onto another agent, which this client follows once that agent connects here.
//!
//! Only Account names and ids reach this module; nothing here reads or logs a token.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::limit_follow::Follow;
use model::acp::types::SessionStatus;
use model::settings::account_chip as chip;
use model::settings::accounts::{Provider, UsageTone, format_reset};
use model::settings::codex_limits as codex;
use model::settings::limits::{self as lim, Choice, LimitAction, RateLimit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsEvent, WsEventType, WsRequestType};
use ui::composer::limit_dock::{LimitAct, LimitDock, Menu, MenuRow, MenuTrigger, Next};
use ui::overlay::ToastKind;

use crate::State;
use crate::sync::Pending;

#[path = "limits_antigravity.rs"]
mod antigravity;

/// How long a follow waits for the host's new agent to connect here (`FOLLOW_WAIT_MS`).
pub(crate) const FOLLOW_WAIT_S: f64 = 60.0;

/// A continue this client scheduled for a Codex or Antigravity chat.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resume {
    /// Epoch ms.
    pub at: f64,
    /// The open turn at the schedule (`None`: the turn had ended); a newer turn cancels it.
    pub turn: Option<String>,
}

/// A host move this client waits to follow.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PendingFollow {
    provider: Provider,
    from_agent: Option<String>,
    new_agent: String,
    switched: Option<(String, String)>,
    /// The account list read asked for with the move: keying waits for it (or a later one).
    list_seq: u64,
    deadline: f64,
}

/// A followed `switched` move waiting for the account list read after it, to know whether the
/// chat now runs an Account of its own (`keyFollowedAgent` awaits `readOwnChatAccount`).
#[derive(Clone, Debug, PartialEq)]
struct Keying {
    provider: Provider,
    new_agent: String,
    list_seq: u64,
}

/// The switch notice being sent now: whether the model refused it, or the turn it went out as.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NoticeSend {
    pub rejected: bool,
    pub turn: Option<String>,
}

/// The limit docks' state.
#[derive(Default)]
pub struct LimitsUi {
    /// Dismissed warnings, by chat, status and reset time, so a new window shows again.
    dismissed: BTreeSet<String>,
    /// Claude's at-limit pick of the Account to go on with, by chat.
    chosen: BTreeMap<String, String>,
    /// The chat whose dock menu is open.
    menu: Option<String>,
    /// The Account a switch is in progress to, by chat.
    pub(crate) switching: BTreeMap<String, String>,
    /// When the host continues each chat, epoch ms (the Claude store, and the Codex and
    /// Antigravity resume stores).
    pub(crate) resume: BTreeMap<String, Resume>,
    /// Chats whose continue is being cancelled, with the cancel's number: only the reply to
    /// that cancel settles it, and the schedule stays shown until the host confirms.
    cancelling: BTreeMap<String, u64>,
    /// The last cancel's number.
    cancel_seq: u64,
    /// Host moves waiting for their agent to connect here, by chat.
    follows: BTreeMap<String, PendingFollow>,
    /// Host failures already shown, by chat and log position.
    reported: BTreeSet<(String, u64)>,
    /// Followed host switches waiting on a fresh account list, by chat.
    keying: BTreeMap<String, Keying>,
    /// The newest account list read that arrived, by provider.
    listed: BTreeMap<&'static str, u64>,
    /// A Codex or Antigravity at-limit switch in progress, with the continue it set aside:
    /// the host's continue is dropped once the restart ran, the saved one shows again when it
    /// did not.
    pub(crate) saved: BTreeMap<String, (Provider, Option<Resume>)>,
    /// The switch notice being sent now.
    pub(crate) notice_send: Option<NoticeSend>,
    /// When the OpenCode limit notices redraw.
    pub(crate) opencode_due: Option<f64>,
    /// Switch notices on their way to the host, by chat and turn.
    notice_turns: BTreeSet<(String, String)>,
    /// What each Antigravity limit arrived with, by chat.
    arrivals: BTreeMap<String, antigravity::Arrival>,
}

/// A `set_*_resume` on the wire.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ResumeCall {
    provider: Provider,
    session: String,
    at: Option<f64>,
    /// The open turn at the schedule.
    turn: Option<String>,
    /// A cancel's number (0 for a schedule).
    cancel: u64,
}

/// What a chat's limit reads now.
pub(crate) struct LimitCtx {
    pub provider: Provider,
    project: String,
    runs_on: String,
    own: Option<String>,
    project_account: String,
    pub name: String,
    pub limit: RateLimit,
    reset: Option<String>,
    alternatives: Vec<Choice>,
    /// The provider has no other Account.
    lone: bool,
    /// Only a usage read puts the chat at its limit, so the notice can be dismissed.
    dismissible: bool,
    /// Credits pay for use past the full window.
    on_credits: bool,
}

impl LimitCtx {
    fn dismiss_key(&self, session: &str) -> String {
        dismiss_key(session, &self.runs_on, &self.limit, self.dismissible)
    }
}

fn dismiss_key(session: &str, account: &str, limit: &RateLimit, notice: bool) -> String {
    if notice { codex::notice_dismiss_key(session, account, limit) } else { lim::dismiss_key(session, limit) }
}

fn set_resume(p: Provider) -> WsRequestType {
    match p {
        Provider::Claude => WsRequestType::SetClaudeResume,
        Provider::Codex => WsRequestType::SetCodexResume,
        Provider::Antigravity => WsRequestType::SetAntigravityResume,
    }
}

fn set_chat(p: Provider) -> WsRequestType {
    match p {
        Provider::Claude => WsRequestType::SetChatClaudeAccount,
        Provider::Codex => WsRequestType::SetChatCodexAccount,
        Provider::Antigravity => WsRequestType::SetChatAntigravityAccount,
    }
}

/// The provider whose limit action an event carries.
#[must_use]
pub(crate) fn action_provider(kind: WsEventType) -> Option<Provider> {
    match kind {
        WsEventType::ClaudeLimitAction => Some(Provider::Claude),
        WsEventType::CodexLimitAction => Some(Provider::Codex),
        WsEventType::AntigravityLimitAction => Some(Provider::Antigravity),
        _ => None,
    }
}

fn tone_color(t: &theme::Tokens, tone: UsageTone) -> rune::Color {
    match tone {
        UsageTone::Normal => t.colors.success,
        UsageTone::Warning => t.colors.warning,
        UsageTone::Critical => t.colors.destructive,
    }
}

/// How long after its reset a teammate's limit asks for a redraw, so that its notice changes.
const JUST_RESET_MS: f64 = 1000.0;

impl State {
    /// The limit a chat shows, with its Accounts; `None` without one, for a chat that is not a
    /// managed provider's, or once its warning was dismissed.
    pub(crate) fn limit_ctx(&self, session: &str) -> Option<LimitCtx> {
        let config = self.chat_config_id(session)?;
        let provider = chip::provider_for_config(&config)?;
        let project = self.project_of(&crate::composer::Host::Chat(session.to_owned())).filter(|p| !p.is_empty())?;
        let group = self.account_group(provider);
        let snapshot = group.snapshot.as_ref()?;
        let runs_on = chip::account_for(snapshot, &project, Some(session))?;
        let current = chip::find_account(snapshot, &runs_on)?;
        // Resets are wall-clock times.
        let now_ms = crate::ids::now_ms();
        let live = self.session.chat.acp.session_usage.get(session).and_then(|u| u.rate_limit.as_ref());
        let usage = group.usage.get(&runs_on);
        let shown = if provider == Provider::Codex {
            codex::codex_limit(live, usage, now_ms).map(|shown| {
                let notice = shown.from_usage && lim::is_at_limit(provider, &shown.limit);
                (shown.limit, notice, shown.on_credits)
            })
        } else {
            lim::display_limit(provider, live, usage, now_ms).map(|limit| (limit, false, false))
        };
        let (limit, dismissible, on_credits) = shown.or_else(|| {
            let over = live.and_then(RateLimit::from_value).filter(|limit| limit.passed(now_ms) && self.stays_when_over(session, limit))?;
            Some((over, false, false))
        })?;
        if self.session.composer.limits.dismissed.contains(&dismiss_key(session, &runs_on, &limit, dismissible)) {
            return None;
        }
        let usage_of = |id: &str| group.usage.get(id).cloned();
        Some(LimitCtx {
            provider,
            runs_on: runs_on.clone(),
            own: chip::own_chat_account(snapshot, session),
            project_account: chip::account_for(snapshot, &project, None).unwrap_or_default(),
            project,
            name: current.get("name").and_then(Value::as_str).unwrap_or(&runs_on).to_owned(),
            reset: format_reset(limit.resets_at.map(|s| s * 1000.0), now_ms),
            alternatives: lim::alternatives(provider, snapshot, &usage_of, &runs_on, now_ms),
            lone: !lim::has_other_accounts(snapshot, &runs_on),
            limit,
            dismissible,
            on_credits,
        })
    }

    /// `atUsageLimit`: a live chat at its limit, whose dock the at-limit notice takes.
    pub(crate) fn at_usage_limit(&self, session: &str) -> bool {
        let status = self.session.chat.acp.sessions.get(session).map(|s| s.status);
        // The computer closes a teammate's old chat a moment before the one with the other AI is here.
        let live = status == Some(SessionStatus::Active) || status == Some(SessionStatus::Closed) && self.goes_on_elsewhere(session);
        live && self.limit_ctx(session).is_some_and(|c| lim::is_at_limit(c.provider, &c.limit))
    }

    /// The dock a chat's composer shows: the at-limit notice (`notice`) or the near-limit
    /// warning.
    pub(crate) fn limit_dock(&self, t: &theme::Tokens, session: &str, phone: bool, notice: bool) -> Option<LimitDock> {
        let ctx = self.limit_ctx(session)?;
        let ui = &self.session.composer.limits;
        let at = lim::is_at_limit(ctx.provider, &ctx.limit);
        let key = format!("limit-{}-{session}", ctx.provider.id());
        let menu_open = ui.menu.as_deref() == Some(session);
        let row = |c: &Choice, checked: bool| MenuRow {
            id: c.id.clone(),
            name: c.name.clone(),
            detail: c.rounded().map(|p| format!("{p}% used")),
            checked,
        };
        if !notice {
            if at || !lim::is_near_limit(&ctx.limit) {
                return None;
            }
            let (switch_to, menu) = match ctx.provider {
                Provider::Claude => (
                    None,
                    (!ctx.alternatives.is_empty()).then(|| Menu {
                        trigger: MenuTrigger::Words("Switch account"),
                        rows: ctx.alternatives.iter().map(|c| row(c, false)).collect(),
                        exhausted: None,
                        open: menu_open,
                    }),
                ),
                _ => (ctx.alternatives.first().map(|c| (c.id.clone(), c.name.clone())), None),
            };
            let body = ctx.reset.as_deref().map(lim::sentence);
            return Some(LimitDock {
                key,
                at_limit: false,
                title: lim::warning_title(ctx.provider, &ctx.name, &ctx.limit),
                body: if ctx.on_credits { Some(codex::credits_body(body)) } else { body },
                scheduled: None,
                next: Next::Warning { switch_to, menu },
                teammate: None,
                pick_ai: false,
                phone,
                dismissible: false,
            });
        }
        if !at {
            return None;
        }
        let teammate = self.crew_member_for_chat(session).map(|m| m.name.clone());
        let scheduled = ui.resume.get(session).map(|r| {
            let words = match &teammate {
                Some(name) => crate::crew::failures::goes_on(name, r.at),
                None => format!("Continues at {}", crate::ids::clock_time(r.at)),
            };
            (words, ui.cancelling.contains_key(session))
        });
        let claude = ctx.provider == Provider::Claude;
        let chosen = if claude {
            ui.chosen.get(session).and_then(|id| ctx.alternatives.iter().find(|c| &c.id == id)).or(ctx.alternatives.first())
        } else {
            ctx.alternatives.first()
        };
        let other_ai = self.goes_on_with(session);
        let next = if let Some(name) = ui.switching.get(session) {
            Next::Switching(name.clone())
        } else if let Some(ai) = other_ai {
            Next::GoingOn(ai)
        } else if let Some(best) = chosen {
            if claude {
                Next::Switch {
                    lead: Some("Go on with"),
                    menu: Some(Menu {
                        trigger: MenuTrigger::Chosen {
                            name: best.name.clone(),
                            detail: best.rounded().map(|p| format!("{p}% used")),
                            tone: tone_color(t, best.tone()),
                        },
                        rows: ctx.alternatives.iter().map(|c| row(c, c.id == best.id)).collect(),
                        exhausted: Some((
                            ctx.name.clone(),
                            ctx.reset.as_deref().map_or_else(|| "Resets soon".to_owned(), |r| lim::sentence(r).trim_end_matches('.').to_owned()),
                        )),
                        open: menu_open,
                    }),
                    primary: "Switch and continue".into(),
                    primary_icon: false,
                    target: best.id.clone(),
                }
            } else {
                let others: Vec<MenuRow> = ctx
                    .alternatives
                    .iter()
                    .skip(1)
                    .map(|c| MenuRow { detail: if ctx.provider == Provider::Codex { c.rounded().map(|p| format!("{p}% used")) } else { None }, ..row(c, false) })
                    .collect();
                Next::Switch {
                    lead: None,
                    menu: (!others.is_empty()).then(|| Menu { trigger: MenuTrigger::Words("Other account"), rows: others, exhausted: None, open: menu_open }),
                    primary: format!("Switch to {} and continue", best.name),
                    primary_icon: true,
                    target: best.id.clone(),
                }
            }
        } else if scheduled.is_some() {
            Next::None
        } else {
            let passed = ctx.limit.resets_at.is_some_and(|at| at * 1000.0 <= crate::ids::now_ms());
            Next::NoRoom { add_account: self.writes_admitted(), resume: ctx.limit.resets_at.is_some(), passed }
        };
        let (title, body) = match &teammate {
            Some(name) => {
                let ai = self.chat_ai(session);
                let at = ctx.limit.resets_at.map(|s| s * 1000.0).filter(|_| scheduled.is_none());
                let on = at.map(|at| crate::crew::failures::can_go_on(name, at));
                let refused = self.another_ai_refused(session).map(str::to_owned);
                let body = refused.into_iter().chain(on).collect::<Vec<_>>().join(" ");
                (crate::crew::failures::limit_reached(ai.as_deref()), Some(body).filter(|body| !body.is_empty()))
            }
            None => {
                let body = if ctx.lone {
                    lim::lone_notice_body(ctx.provider, ctx.reset.as_deref())
                } else {
                    lim::notice_body(ctx.provider, ctx.reset.as_deref(), chosen)
                };
                (lim::notice_title(ctx.provider, &ctx.name, &ctx.limit), Some(body))
            }
        };
        let pick_ai = teammate.is_some() && self.groups_locked().is_none();
        // A switch in progress or a scheduled continue stays in view.
        let dismissible = (ctx.dismissible || antigravity::open_ended(ctx.provider, &ctx.limit)) && scheduled.is_none() && !matches!(next, Next::Switching(_) | Next::GoingOn(_));
        Some(LimitDock { key, at_limit: true, title, body, scheduled, next, teammate, pick_ai, phone, dismissible })
    }

    /// A press in a chat's limit dock.
    pub(crate) fn limit_act(&mut self, session: &str, act: LimitAct) {
        let Some(ctx) = self.limit_ctx(session) else { return };
        let at = lim::is_at_limit(ctx.provider, &ctx.limit);
        match act {
            LimitAct::Menu(open) => self.session.composer.limits.menu = open.then(|| session.to_owned()),
            LimitAct::Dismiss if antigravity::open_ended(ctx.provider, &ctx.limit) => self.dismiss_open_limit(session),
            LimitAct::Dismiss => {
                if at && !ctx.dismissible {
                    return;
                }
                if at {
                    log::info!("[limits] a {} limit notice from a usage read was dismissed", ctx.provider.id());
                    self.session.composer.limits.menu = None;
                }
                self.session.composer.limits.dismissed.insert(ctx.dismiss_key(session));
            }
            LimitAct::Pick(id) => {
                self.session.composer.limits.menu = None;
                if at && ctx.provider == Provider::Claude {
                    // Claude's at-limit menu picks the Account; the button switches.
                    self.session.composer.limits.chosen.insert(session.to_owned(), id);
                } else if let Some(choice) = ctx.alternatives.iter().find(|c| c.id == id).cloned() {
                    self.limit_switch(session, &ctx, &choice);
                }
            }
            LimitAct::Switch(id) => {
                // The Account the button was drawn with; one that has gone since does nothing.
                if let Some(choice) = ctx.alternatives.iter().find(|c| c.id == id).cloned() {
                    self.limit_switch(session, &ctx, &choice);
                }
            }
            LimitAct::Resume => {
                if let Some(reset) = ctx.limit.resets_at {
                    self.limit_resume(ctx.provider, session, Some(reset * 1000.0));
                }
            }
            LimitAct::CancelResume => self.limit_resume(ctx.provider, session, None),
            LimitAct::AddAccount => self.open_settings(Some(crate::settings_accounts::PAGE)),
            LimitAct::PickAi => self.ask_which_ai(session, format!("limit-{}-{session}-pick-ai", ctx.provider.id())),
        }
    }

    /// `switchTo`: the chat's own Account becomes `choice`; at the limit, the chat restarts on
    /// it and continues with the switch notice.
    fn limit_switch(&mut self, session: &str, ctx: &LimitCtx, choice: &Choice) {
        if self.session.composer.limits.switching.contains_key(session) {
            return;
        }
        if ctx.own.as_deref() == Some(choice.id.as_str()) {
            return;
        }
        let at = lim::is_at_limit(ctx.provider, &ctx.limit);
        log::info!("[limits] a chat switches its {} account (at limit={at})", ctx.provider.id());
        self.session.composer.limits.switching.insert(session.to_owned(), choice.name.clone());
        if ctx.provider == Provider::Claude && self.session.composer.limits.resume.contains_key(session) {
            self.cancel_resume(ctx.provider, session);
        } else if at && ctx.provider != Provider::Claude {
            // Codex and Antigravity set the continue aside until the restart shows how it went.
            let saved = self.session.composer.limits.resume.remove(session);
            self.session.composer.limits.cancelling.remove(session);
            self.session.composer.limits.saved.insert(session.to_owned(), (ctx.provider, saved));
        }
        let notice = at.then(|| lim::switch_notice(ctx.provider, &ctx.name, &choice.name, lim::window_name(ctx.provider, &ctx.limit)));
        let host = crate::composer::Host::Chat(session.to_owned());
        self.call(
            set_chat(ctx.provider),
            json!({ "projectId": ctx.project, "sessionId": session, "accountId": choice.id, "expectedAccountId": ctx.runs_on }),
            Pending::AccountChip(Box::new(crate::composer_accounts::ChipCall::Chat {
                provider: ctx.provider,
                host,
                session: session.to_owned(),
                account: Some(choice.id.clone()),
                runs_on: ctx.runs_on.clone(),
                project_account: ctx.project_account.clone(),
                target: Some(choice.name.clone()),
                notice,
            })),
        );
    }

    /// An at-limit switch ended (`ran`: the chat restarted on the new Account). A Codex or
    /// Antigravity continue is then dropped on the host; otherwise the one set aside shows again.
    pub(crate) fn limit_switch_settled(&mut self, session: &str, ran: bool) {
        let Some((provider, saved)) = self.session.composer.limits.saved.remove(session) else { return };
        if !ran {
            if let Some(saved) = saved {
                self.session.composer.limits.resume.entry(session.to_owned()).or_insert(saved);
            }
            return;
        }
        // Nothing waits on the reply (`.catch(() => undefined)`): a cancel number of 0 settles
        // no schedule shown here.
        self.call(
            set_resume(provider),
            json!({ "sessionId": session, "at": null }),
            Pending::LimitResume(Box::new(ResumeCall { provider, session: session.to_owned(), at: None, turn: None, cancel: 0 })),
        );
    }

    /// Sends the switch notice a restarted chat continues with; a refusal (now, or by the host)
    /// warns that it was not sent.
    pub(crate) fn limit_notice_send(&mut self, session: &str, notice: String) {
        self.session.composer.limits.notice_send = Some(NoticeSend::default());
        self.acp_step(model::acp::Event::SendPrompt(session.to_owned(), notice));
        let sent = self.session.composer.limits.notice_send.take().unwrap_or_default();
        if sent.rejected {
            self.limit_notice_failed();
        } else if let Some(turn) = sent.turn {
            self.session.composer.limits.notice_turns.insert((session.to_owned(), turn));
        }
    }

    /// A prompt settled: a switch notice's failure warns. Returns whether it was one.
    pub(crate) fn limit_notice_settled(&mut self, session: &str, turn: &str, failed: bool, busy: bool) {
        let key = (session.to_owned(), turn.to_owned());
        if busy || !self.session.composer.limits.notice_turns.remove(&key) {
            return;
        }
        if failed {
            self.limit_notice_failed();
        }
    }

    fn limit_notice_failed(&mut self) {
        log::warn!("[composer.accounts] a chat restarted, but its continuation notice failed");
        self.toasts.push(
            self.now,
            ToastKind::Warning,
            "The chat moved to the new account".to_owned(),
            Some("The message asking it to continue was not sent. Send a message to continue."),
        );
    }

    /// Asks the host to drop a chat's continue, once while a cancel is out. The schedule stays
    /// shown (with "Cancelling…") until the host confirms, so a refused cancel can be retried.
    fn cancel_resume(&mut self, provider: Provider, session: &str) {
        let ui = &mut self.session.composer.limits;
        if ui.cancelling.contains_key(session) {
            return;
        }
        ui.cancel_seq += 1;
        let cancel = ui.cancel_seq;
        ui.cancelling.insert(session.to_owned(), cancel);
        self.call(
            set_resume(provider),
            json!({ "sessionId": session, "at": null }),
            Pending::LimitResume(Box::new(ResumeCall { provider, session: session.to_owned(), at: None, turn: None, cancel })),
        );
    }

    /// A limit switch ended, however it went.
    pub(crate) fn limit_switch_done(&mut self, session: &str) {
        self.session.composer.limits.switching.remove(session);
    }

    /// "Continue when it resets" (`at`) or Cancel (`None`). Codex and Antigravity keep the
    /// schedule here at once; Claude's comes back as the host's `resume_scheduled`.
    fn limit_resume(&mut self, provider: Provider, session: &str, at: Option<f64>) {
        let Some(at) = at else {
            self.cancel_resume(provider, session);
            return;
        };
        let turn = self.session.chat.acp.sessions.get(session).and_then(|s| s.open_turn_id.clone());
        log::info!("[limits] a {} chat continues when its window resets", provider.id());
        // A newer schedule supersedes a cancel still out: its reply settles nothing.
        self.session.composer.limits.cancelling.remove(session);
        if provider != Provider::Claude {
            self.session.composer.limits.resume.insert(session.to_owned(), Resume { at, turn: turn.clone() });
        }
        self.call(
            set_resume(provider),
            // The host reads whole milliseconds.
            json!({ "sessionId": session, "at": at.round() as u64 }),
            Pending::LimitResume(Box::new(ResumeCall { provider, session: session.to_owned(), at: Some(at), turn, cancel: 0 })),
        );
    }

    /// The host answered a `set_*_resume`.
    pub(crate) fn limit_resume_answered(&mut self, call: ResumeCall, result: Result<Option<Value>, WsError>) {
        let ResumeCall { provider, session, at, turn, cancel } = call;
        let ui = &mut self.session.composer.limits;
        let owns = |ui: &LimitsUi| at.is_some_and(|at| ui.resume.get(&session).is_some_and(|r| r.at == at && r.turn == turn));
        match (at, result) {
            (Some(_), Err(e)) => {
                log::warn!("[limits] the host did not schedule a continue: {}", e.code);
                if provider == Provider::Claude {
                    self.toast_error("Could not change when the chat continues", &e.message);
                } else if owns(ui) {
                    ui.resume.remove(&session);
                    self.toast_error("Could not schedule the continue", &e.message);
                }
            }
            (Some(_), Ok(_)) => {
                // A newer turn started while the schedule was on its way: drop it again.
                let current = self.session.chat.acp.sessions.get(&session).and_then(|s| s.open_turn_id.clone());
                if provider != Provider::Claude && owns(ui) && lim::turn_replaced(turn.as_deref(), current.as_deref()) {
                    self.limit_resume(provider, &session, None);
                }
            }
            (None, Err(e)) => {
                if ui.cancelling.get(&session) != Some(&cancel) {
                    return;
                }
                log::warn!("[limits] the host did not cancel a continue: {}", e.code);
                // The schedule stays shown, with its Cancel to try again; it now counts as the
                // current turn's, so the replaced-turn check does not resend the cancel.
                ui.cancelling.remove(&session);
                let current = self.session.chat.acp.sessions.get(&session).and_then(|s| s.open_turn_id.clone());
                if let Some(r) = self.session.composer.limits.resume.get_mut(&session) {
                    r.turn = current;
                }
                let title = if provider == Provider::Claude { "Could not change when the chat continues" } else { "Could not cancel the continue" };
                self.toast_error(title, &e.message);
            }
            (None, Ok(_)) => {
                if ui.cancelling.get(&session) == Some(&cancel) {
                    ui.cancelling.remove(&session);
                    ui.resume.remove(&session);
                }
            }
        }
    }

    /// One host limit action (`applyClaudeLimitAction` and its twins).
    pub(crate) fn limit_action_event(&mut self, provider: Provider, event: &WsEvent) {
        let Some(session) = event.payload.get("sessionId").and_then(Value::as_str).or(event.sid.as_deref()).map(str::to_owned) else { return };
        let Some(action) = LimitAction::from_value(&event.payload) else { return };
        let ui = &mut self.session.composer.limits;
        match action {
            LimitAction::ResumeScheduled(at) => {
                let turn = ui.resume.get(&session).and_then(|r| r.turn.clone());
                ui.resume.insert(session, Resume { at, turn });
            }
            LimitAction::ResumeCancelled => {
                ui.resume.remove(&session);
                // The host dropped the schedule a switch set aside, so a switch that fails has
                // nothing to show again (#3590).
                if let Some((_, saved)) = ui.saved.get_mut(&session) {
                    *saved = None;
                }
                ui.cancelling.remove(&session);
            }
            LimitAction::Failed(reason) => {
                if !ui.reported.insert((session.clone(), event.seq)) {
                    return;
                }
                ui.resume.remove(&session);
                ui.cancelling.remove(&session);
                log::warn!("[limits] the host could not continue a {} chat at its limit", provider.id());
                self.toasts.push(self.now, ToastKind::Warning, "Troupe could not continue the chat".to_owned(), Some(&reason));
            }
            LimitAction::Switched { from_agent, new_agent, from_name, to_name } => {
                ui.resume.remove(&session);
                // The host gave the chat its own Account; lists read before show the old one,
                // so the new agent is keyed only once this read arrives.
                self.accounts_reload(provider);
                let list_seq = self.account_group(provider).list_asked;
                let follow = PendingFollow { provider, from_agent, new_agent, switched: Some((from_name, to_name)), list_seq, deadline: self.now + FOLLOW_WAIT_S };
                self.limit_follow(provider, &session, follow);
            }
            LimitAction::Resumed { from_agent, new_agent } => {
                ui.resume.remove(&session);
                self.limit_follow(provider, &session, PendingFollow { provider, from_agent, new_agent, switched: None, list_seq: 0, deadline: self.now + FOLLOW_WAIT_S });
            }
        }
    }

    fn limit_follow(&mut self, provider: Provider, session: &str, follow: PendingFollow) {
        self.session.composer.limits.follows.remove(session);
        let config = chip::config_for(provider);
        match self.session.chat.acp.follow_limit_agent(session, follow.from_agent.as_deref(), &follow.new_agent, config) {
            Follow::Followed => self.limit_followed(session, &follow),
            Follow::Waiting => {
                self.session.composer.limits.follows.insert(session.to_owned(), follow);
            }
            Follow::Stale => {}
        }
    }

    fn limit_followed(&mut self, session: &str, follow: &PendingFollow) {
        log::info!("[limits] a chat follows the host's new {} agent", follow.provider.id());
        if let Some((from, to)) = &follow.switched {
            let keying = Keying { provider: follow.provider, new_agent: follow.new_agent.clone(), list_seq: follow.list_seq };
            self.session.composer.limits.keying.insert(session.to_owned(), keying);
            if self.session.composer.limits.listed.get(follow.provider.id()).is_some_and(|&got| got >= follow.list_seq) {
                self.limit_keys_listed(follow.provider);
            }
            self.toasts.push(self.now, ToastKind::Success, format!("{from} reached its limit. Continued on {to}."), None);
        }
    }

    /// An account list read arrived (`seq`): followed host switches that waited for it take their
    /// reuse key, the chat's own when the list shows it runs an Account of its own, else the
    /// Project's. Runs before the list's own-account sync, so that sync finds the chat's agent
    /// keyed to it and does not restart it.
    pub(crate) fn limit_listed(&mut self, provider: Provider, seq: u64) {
        let got = self.session.composer.limits.listed.entry(provider.id()).or_default();
        *got = (*got).max(seq);
        self.limit_keys_listed(provider);
    }

    fn limit_keys_listed(&mut self, provider: Provider) {
        let got = self.session.composer.limits.listed.get(provider.id()).copied().unwrap_or_default();
        let ready: Vec<(String, Keying)> =
            self.session.composer.limits.keying.iter().filter(|(_, k)| k.provider == provider && k.list_seq <= got).map(|(s, k)| (s.clone(), k.clone())).collect();
        for (session, keying) in ready {
            self.session.composer.limits.keying.remove(&session);
            let own = self.account_group(provider).snapshot.as_ref().is_some_and(|snapshot| chip::own_chat_account(snapshot, &session).is_some());
            if self.session.chat.acp.key_limit_agent(&session, &keying.new_agent, chip::config_for(provider), own) {
                log::info!("[limits] a followed {} agent took its reuse key (own account={own})", provider.id());
            }
        }
    }

    /// A teammate's notice stays when the limit that stopped them is over: it says that they can go
    /// on now, with the button for it.
    fn stays_when_over(&self, session: &str, limit: &RateLimit) -> bool {
        limit.rejected() && self.crew_chat_member(session).is_some()
    }

    /// Drops the limits whose window has reset. A Codex rejection that names no reset takes
    /// the one of the window it names while that is known. Returns whether one went, and when
    /// the next resets.
    fn limits_reset(&mut self, now: f64) -> (bool, Option<f64>) {
        let now_ms = crate::ids::now_ms();
        let limited: Vec<String> = self.session.chat.acp.session_usage.iter().filter(|(_, u)| u.rate_limit.is_some()).map(|(id, _)| id.clone()).collect();
        let mut wake: Option<f64> = None;
        let mut passed = false;
        for session in limited {
            let shown = self.limit_ctx(&session).map(|c| (c.provider, c.limit.resets_at));
            let live = self.session.chat.acp.session_usage.get(&session).and_then(|u| RateLimit::from_value(u.rate_limit.as_ref()?));
            let stays = live.is_some_and(|limit| self.stays_when_over(&session, &limit));
            let Some(limit) = self.session.chat.acp.session_usage.get_mut(&session).map(|u| &mut u.rate_limit) else { continue };
            let Some(read) = limit.as_ref().and_then(RateLimit::from_value) else { continue };
            if stays && read.passed(now_ms) {
                passed |= read.resets_at.is_some_and(|at| now_ms - at * 1000.0 < JUST_RESET_MS);
                continue;
            }
            if read.passed(now_ms) {
                log::info!("[limits] a chat's usage window reset; its limit is dropped");
                *limit = None;
                passed = true;
                continue;
            }
            let mut at = read.resets_at;
            if at.is_none()
                && let Some((Provider::Codex, Some(reset))) = shown
                && let Some(limit) = limit.as_mut()
            {
                limit["resetsAt"] = json!(reset);
                at = Some(reset);
            }
            let due = at.map(|at| now + (at * 1000.0 - now_ms) / 1000.0);
            wake = due.into_iter().chain(wake).reduce(f64::min);
        }
        (passed, wake)
    }

    /// Limits whose window reset, follows waiting on their agent, and Codex/Antigravity
    /// continues a newer turn replaced. Returns whether a limit went, and when to look again.
    pub(crate) fn limits_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let (passed, reset) = self.limits_reset(now);
        let (replaced_limit, room) = self.antigravity_limits_tick(now);
        let (passed, reset) = (passed || replaced_limit, reset.into_iter().chain(room).reduce(f64::min));
        let (redraw, opencode) = self.opencode_limit_tick(now);
        let (passed, reset) = (passed || redraw, reset.into_iter().chain(opencode).reduce(f64::min));
        let waiting: Vec<(String, PendingFollow)> = self.session.composer.limits.follows.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let mut wake = reset;
        for (session, follow) in waiting {
            let config = chip::config_for(follow.provider);
            match self.session.chat.acp.follow_limit_agent(&session, follow.from_agent.as_deref(), &follow.new_agent, config) {
                Follow::Followed => {
                    self.session.composer.limits.follows.remove(&session);
                    self.limit_followed(&session, &follow);
                }
                Follow::Stale => {
                    self.session.composer.limits.follows.remove(&session);
                }
                Follow::Waiting if now >= follow.deadline => {
                    log::warn!("[limits] the host's new agent did not connect here within {FOLLOW_WAIT_S} s; stopped waiting");
                    self.session.composer.limits.follows.remove(&session);
                }
                Follow::Waiting => wake = Some(wake.map_or(follow.deadline, |w: f64| w.min(follow.deadline))),
            }
        }
        let replaced: Vec<(String, Provider)> = self
            .session.composer
            .limits
            .resume
            .iter()
            .filter(|(session, r)| {
                if self.session.composer.limits.cancelling.contains_key(*session) {
                    return false;
                }
                let current = self.session.chat.acp.sessions.get(*session).and_then(|s| s.open_turn_id.as_deref());
                lim::turn_replaced(r.turn.as_deref(), current)
            })
            .filter_map(|(session, _)| {
                let provider = chip::provider_for_config(&self.chat_config_id(session)?)?;
                (provider != Provider::Claude).then(|| (session.clone(), provider))
            })
            .collect();
        for (session, provider) in replaced {
            log::info!("[limits] a newer turn replaced a scheduled continue; cancelling it");
            self.cancel_resume(provider, &session);
        }
        // The open agents tray's (or phone sheet's) elapsed times tick each second while a
        // command runs (running subagents' timers tick in `subagent_tick`).
        let ticking = self.open_tray_sessions().iter().filter_map(|id| self.session.chat.acp.sessions.get(id)).any(|session| ui::chat::background::commands(session).iter().any(|c| c.running));
        if ticking {
            let due = (now + 1.0).floor();
            wake = Some(wake.map_or(due, |w: f64| w.min(due)));
        }
        (passed, wake)
    }
}
