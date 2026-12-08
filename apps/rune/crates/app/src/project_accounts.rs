//! Project settings → Accounts (`ProjectProviderSettings.tsx`, `CodexProjectAccountSettings.tsx`
//! and `AntigravityProjectAccountSettings.tsx`): one pick-one list per provider, "Follow default"
//! first. A choice is a draft the window's footer Save writes (`use-project-*-account-draft.ts`),
//! after renewing the agent's credentials so a chat started meanwhile does not land on the old
//! account. The account lists come from Settings → Accounts' groups. The rules and words are
//! `model::settings::project_accounts`.

use model::acp::Event;
use model::settings::accounts::{AccountTone, Provider, Readiness};
use model::settings::project_accounts::{self as rules, FOLLOW_DEFAULT, Pick};
use rune::{El, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::ToastKind;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_accounts::{
    AccountsCall, Target, avatar, bar, dot, glyph, percent_color, provider_data,
};
use crate::sync::Pending;

pub const PAGE: &str = "provider";

fn index(p: Provider) -> usize {
    match p {
        Provider::Claude => 0,
        Provider::Codex => 1,
        Provider::Antigravity => 2,
    }
}

fn set_kind(p: Provider) -> WsRequestType {
    match p {
        Provider::Claude => WsRequestType::SetProjectClaudeAccount,
        Provider::Codex => WsRequestType::SetProjectCodexAccount,
        Provider::Antigravity => WsRequestType::SetProjectAntigravityAccount,
    }
}

/// The project window's account drafts.
#[derive(Default)]
pub struct ProjectAccountsUi {
    pub picks: [Pick; 3],
    /// Counts each provider's picks, so a save reply settles only the pick it wrote.
    pub revision: [u64; 3],
    /// The "Open Accounts" toasts of signed-out refusals still waiting for a press.
    pub refusal_toasts: Vec<u64>,
    /// A saved pick clears once the account list read after the save (this `list_asked` or
    /// later) arrives, so the choice never flicks back to the old saved one in between.
    pub settle: [Option<u64>; 3],
}

impl State {
    /// The project the form edits, for the account choices.
    fn accounts_project(&self) -> Option<String> {
        self.project_ui.inited.clone()
    }

    fn usage_of(&self, p: Provider) -> impl Fn(&str) -> Option<Value> + '_ {
        move |id: &str| self.account_group(p).usage.get(id).cloned()
    }

    /// The project's saved choice for `p`.
    pub(crate) fn project_account_saved(&self, p: Provider) -> Option<String> {
        let project = self.accounts_project()?;
        rules::saved(self.account_group(p).snapshot.as_ref(), &project)
    }

    /// The choice the page shows for `p`.
    pub(crate) fn project_account_value(&self, p: Provider) -> Option<String> {
        self.project_ui.accounts.picks[index(p)].value(self.project_account_saved(p).as_deref())
    }

    pub(crate) fn project_accounts_dirty(&self) -> bool {
        // A saved pick waiting for the reloaded list is not a change.
        Provider::ALL.iter().any(|p| {
            self.project_ui.accounts.settle[index(*p)].is_none()
                && self.project_ui.accounts.picks[index(*p)]
                    .dirty(self.project_account_saved(*p).as_deref())
        })
    }

    pub(crate) fn project_accounts_reset(&mut self) {
        for pick in &mut self.project_ui.accounts.picks {
            pick.reset();
        }
        self.project_ui.accounts.settle = [None; 3];
    }

    /// An account list read arrived: a pick saved before it asked is now the saved choice.
    pub(crate) fn project_accounts_listed(&mut self, p: Provider, seq: u64) {
        if self.project_ui.accounts.settle[index(p)].is_some_and(|asked| seq >= asked) {
            self.project_ui.accounts.settle[index(p)] = None;
            self.project_ui.accounts.picks[index(p)].reset();
        }
    }

    /// `choose`: a ready account (or a ready default) other than the shown one.
    pub(crate) fn project_account_choose(&mut self, p: Provider, choice: Option<String>) {
        let Some(snapshot) = self.account_group(p).snapshot.clone() else {
            return;
        };
        if choice == self.project_account_value(p)
            || rules::readiness(p, &snapshot, &self.usage_of(p), choice.as_deref())
                != Readiness::Ready
        {
            return;
        }
        let saved = self.project_account_saved(p);
        self.project_ui.accounts.settle[index(p)] = None;
        self.project_ui.accounts.revision[index(p)] += 1;
        self.project_ui.accounts.picks[index(p)].set(choice, saved.as_deref());
    }

    /// Manage accounts: Settings → Accounts, once nothing is left unsaved.
    pub(crate) fn project_manage_accounts(&mut self) {
        if self.project_dirty() {
            self.toasts.push(
                self.now,
                ToastKind::Warning,
                "Save or discard your changes first.",
                None,
            );
            return;
        }
        self.leave_project_settings();
        self.open_settings(Some(PAGE));
    }

    /// The footer Save: each changed choice renews its agent's credentials, then writes.
    pub(crate) fn save_project_accounts(&mut self, project: &str) {
        for p in Provider::ALL {
            let saved = self.project_account_saved(p);
            if self.project_ui.accounts.settle[index(p)].is_some()
                || !self.project_ui.accounts.picks[index(p)].dirty(saved.as_deref())
            {
                continue;
            }
            let value = self.project_account_value(p);
            let revision = self.project_ui.accounts.revision[index(p)];
            log::info!("[project-settings] save the {} account choice", p.id());
            self.acp_step(Event::RenewAgentCredentials(
                rules::config_id(p).to_owned(),
                project.to_owned(),
            ));
            self.call(
                set_kind(p),
                json!({ "projectId": project, "accountId": value }),
                Pending::Accounts(AccountsCall::ProjectChoice(p, project.to_owned(), revision)),
            );
        }
    }

    /// A save's reply. `revision` is the pick it wrote: a pick made after Save stays a draft.
    pub(crate) fn project_account_saved_reply(
        &mut self,
        p: Provider,
        project: &str,
        revision: u64,
        result: Result<Option<Value>, WsError>,
    ) {
        match result {
            Ok(reply) => {
                // `applied: false`: the host kept the choice it had, so no chat restarts.
                if reply
                    .as_ref()
                    .and_then(|v| v.get("applied"))
                    .and_then(Value::as_bool)
                    == Some(false)
                {
                    log::info!(
                        "[project-settings] the {} account choice was not applied; not restarting chats",
                        p.id()
                    );
                } else {
                    // The credentials were renewed before the write (`credentialsRenewed`).
                    self.apply_project_account(p, project);
                }
                self.accounts_reload(p);
                if self.accounts_project().as_deref() == Some(project)
                    && self.project_ui.accounts.revision[index(p)] == revision
                {
                    self.project_ui.accounts.settle[index(p)] =
                        Some(self.account_group(p).list_asked);
                }
                return;
            }
            Err(e) => {
                log::warn!(
                    "[project-settings] the {} account choice was refused: {}",
                    p.id(),
                    e.code
                );
                match rules::signed_out_refusal(&e.code, &e.message) {
                    Some(sentence) => {
                        let id = self.toasts.push(self.now, ToastKind::Error, sentence, None);
                        self.toasts.action(id, "Open Accounts");
                        self.project_ui.accounts.refusal_toasts.push(id);
                    }
                    None => {
                        let words =
                            format!("Could not save the {} account: {}", p.name(), e.message);
                        self.toasts.push(self.now, ToastKind::Error, words, None);
                    }
                }
            }
        }
        self.accounts_reload(p);
    }

    /// A refusal toast's "Open Accounts".
    pub(crate) fn run_refusal_toast(&mut self, toast: u64) {
        let toasts = &mut self.project_ui.accounts.refusal_toasts;
        let Some(at) = toasts.iter().position(|id| *id == toast) else {
            return;
        };
        toasts.remove(at);
        self.toasts.dismiss(toast);
        self.open_settings(Some(PAGE));
    }
}

fn small(t: &Tokens, words: String, key: &str) -> El {
    text(words)
        .key(key.to_owned())
        .font(sans(11.0, 400.0, 15.0))
        .color(t.colors.muted_foreground)
}

/// `CompactUsage`: the most used window's label, percent and bar, or why there is none.
fn compact_usage(t: &Tokens, usage: Option<&Value>, signed_out: bool) -> El {
    let c = &t.colors;
    let Some((words, window)) = rules::compact_usage(usage, signed_out) else {
        return col()
            .key("usage-loading")
            .w(168.0)
            .gap(6.0)
            .items_end()
            .a11y_hidden()
            .child(rune::el().w(64.0).h(8.0).radius(4.0).fill(c.muted))
            .child(rune::el().w_full().h(4.0).radius(2.0).fill(c.muted));
    };
    let Some((label, percent, tone)) = window else {
        let color = if signed_out {
            c.warning
        } else {
            c.muted_foreground
        };
        return text(words)
            .key("usage")
            .font(sans(11.0, 400.0, 15.0))
            .color(color);
    };
    let meter = model::settings::accounts::Meter {
        label: label.clone(),
        percent,
        resets_at: None,
    };
    col()
        .key("usage")
        .w(168.0)
        .gap(6.0)
        .items_end()
        .child(
            row()
                .gap(6.0)
                .child(
                    text(label)
                        .font(sans(11.0, 400.0, 15.0))
                        .color(c.muted_foreground),
                )
                .child(
                    text(format!("{}%", percent.round()))
                        .font(sans(11.0, 600.0, 15.0))
                        .color(percent_color(t, tone)),
                ),
        )
        .child(bar(t, &meter))
}

/// The default pill beside a name.
fn pill(t: &Tokens) -> El {
    let c = &t.colors;
    text("Default")
        .key("default-pill")
        .font(sans(10.0, 500.0, 12.0))
        .color(c.secondary_foreground)
        .px(6.0)
        .py(2.0)
        .radius(4.0)
        .fill(c.muted)
}

struct Option_ {
    key: String,
    selected: bool,
    disabled: bool,
    leading: El,
    title: El,
    sub: El,
    trailing: Option<El>,
}

/// `Option` / `AccountOptionRow`: a listbox option with its check.
fn option(t: &Tokens, o: Option_, phone: bool, press: impl Fn(&mut State) + 'static) -> El {
    let c = &t.colors;
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(o.title)
        .child(o.sub);
    let check = row()
        .key("check")
        .w(16.0)
        .h(16.0)
        .center()
        .child(if o.selected {
            rune::icon(glyph("Check"), 15.0)
                .color(c.foreground)
                .a11y_hidden()
        } else {
            rune::el()
        });
    let mut line = row()
        .key("line")
        .w_full()
        .gap(14.0)
        .items_center()
        .child(o.leading)
        .child(words);
    let mut el = col()
        .key(o.key)
        .role("option")
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(8.0)
        .radius(8.0)
        .items_stretch();
    match o.trailing {
        Some(trailing) if phone => {
            line = line.child(check);
            el = el.child(line).child(
                row()
                    .key("trailing")
                    .w_full()
                    .pl(50.0)
                    .justify_end()
                    .child(trailing),
            );
        }
        Some(trailing) => el = el.child(line.child(trailing).child(check)),
        None => el = el.child(line.child(check)),
    }
    if o.selected {
        el = el
            .fill(c.foreground.alpha(0.03))
            .border(1.0, c.foreground.alpha(0.12));
    }
    if o.disabled {
        return el.opacity(0.6);
    }
    el.on_press(press)
}

fn manage_button(t: &Tokens) -> El {
    Button::new("Manage accounts")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Xs)
        .icon(glyph("ExternalLink"))
        .build(t)
        .key("manage-accounts")
        .on_press(|s: &mut State| s.project_manage_accounts())
}

/// `ProviderGroup`: the logo, the heading, Claude's usage check, and Manage accounts.
fn group_head(s: &State, t: &'static Tokens, p: Provider) -> El {
    let c = &t.colors;
    let g = s.account_group(p);
    let logo = row()
        .size(20.0, 20.0)
        .center()
        .radius(6.0)
        .fill(c.foreground.alpha(0.06))
        .a11y_hidden()
        .child(crate::agent_icons::view(s, t, &provider_data(p), 14.0));
    let mut head = row()
        .key("head")
        .w_full()
        .min_h(28.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(logo)
        .child(
            text(p.heading())
                .font(sans(14.0, 500.0, 20.0))
                .color(c.foreground)
                .role("heading"),
        );
    head = head.child(rune::el().key("spacer").grow(1.0));
    if p == Provider::Claude && g.snapshot.is_some() {
        let checked = model::settings::accounts::oldest_check(g.usage.values());
        let status = if g.refreshing {
            Some("Updating…".to_owned())
        } else {
            checked.map(|at| {
                model::settings::accounts::format_checked(at, crate::editor_host::epoch_ms())
            })
        };
        if let Some(words) = status {
            head = head.child(small(t, words, "checked"));
        }
        head = head.child(
            ui::quiet_icon_button(
                t,
                glyph("RefreshCw"),
                format!("Refresh {} usage", p.heading()),
                24.0,
                13.0,
            )
            .key("refresh")
            .disabled(g.refreshing)
            .on_press(move |s: &mut State| s.accounts_usage(p, true)),
        );
    }
    head.child(manage_button(t))
}

fn notice(
    t: &Tokens,
    key: &str,
    danger: bool,
    title: String,
    body: String,
    action: Option<El>,
) -> El {
    let c = &t.colors;
    let ink = if danger { c.destructive } else { c.warning };
    let words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title).font(sans(12.0, 500.0, 16.0)).color(ink))
        .child(
            text(body)
                .font(sans(11.0, 400.0, 15.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    let mut el = row()
        .key(key.to_owned())
        .role("status")
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .radius(8.0)
        .fill(ink.alpha(0.07))
        .border(1.0, ink.alpha(0.25))
        .child(
            rune::icon(glyph("AlertCircle"), 15.0)
                .color(ink)
                .a11y_hidden(),
        )
        .child(words);
    if let Some(action) = action {
        el = el.child(action);
    }
    el
}

fn claude_group(s: &State, t: &'static Tokens, phone: bool) -> El {
    let p = Provider::Claude;
    let c = &t.colors;
    let g = s.account_group(p);
    let out = col()
        .key("claude-project-accounts")
        .role("group")
        .label(p.heading())
        .w_full()
        .gap(12.0)
        .items_stretch()
        .child(group_head(s, t, p));
    if g.loading {
        let skeleton = (0..3).fold(col().key("loading").gap(4.0).a11y_hidden(), |list, i| {
            list.child(
                row()
                    .key(format!("skeleton-{i}"))
                    .px(12.0)
                    .py(10.0)
                    .gap(14.0)
                    .items_center()
                    .child(rune::el().w(28.0).h(28.0).radius(14.0).fill(c.muted))
                    .child(
                        col()
                            .gap(6.0)
                            .child(rune::el().w(96.0).h(8.0).radius(4.0).fill(c.muted))
                            .child(rune::el().w(144.0).h(6.0).radius(3.0).fill(c.muted)),
                    ),
            )
        });
        return out.child(skeleton);
    }
    let Some(snapshot) = g.snapshot.as_ref().filter(|_| g.error.is_none()) else {
        let why = g
            .error
            .as_ref()
            .map_or_else(|| ".".to_owned(), |e| format!(": {e}"));
        let retry = Button::new("Try again")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Xs)
            .build(t)
            .key("retry")
            .on_press(move |s: &mut State| s.accounts_reload(p));
        return out.child(
            row()
                .key("failed")
                .w_full()
                .py(8.0)
                .gap(12.0)
                .items_center()
                .child(
                    text(format!("Claude accounts are not available right now{why}"))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(retry),
        );
    };
    let usage = s.usage_of(p);
    let value = s.project_account_value(p);
    let default = rules::default_account(snapshot);
    let follow_ready = rules::readiness(p, snapshot, &usage, None) == Readiness::Ready;
    let leading = row()
        .key("link")
        .w(28.0)
        .h(28.0)
        .radius(8.0)
        .center()
        .fill(c.muted)
        .a11y_hidden()
        .child(rune::icon(glyph("Link2"), 14.0).color(c.secondary_foreground));
    let default_usage = default.map(|a| {
        let id = a["id"].as_str().unwrap_or_default();
        let u = usage(id);
        let (tone, _) = rules::claude_option(a, u.as_ref());
        compact_usage(t, u.as_ref(), tone == AccountTone::SignedOut)
    });
    let follow = option(
        t,
        Option_ {
            key: format!("claude-option-{FOLLOW_DEFAULT}"),
            selected: value.is_none(),
            disabled: !follow_ready,
            leading,
            title: text("Follow default")
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground),
            sub: text(rules::follow_default_sub(p, snapshot, &usage))
                .font(sans(11.0, 400.0, 15.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
            trailing: default_usage,
        },
        phone,
        move |s: &mut State| s.project_account_choose(p, None),
    );
    let default_id = snapshot["defaultAccountId"].as_str().unwrap_or_default();
    let options = snapshot["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let id = a["id"].as_str().unwrap_or_default().to_owned();
            let name = a["name"].as_str().unwrap_or_default().to_owned();
            let u = usage(&id);
            let (tone, words) = rules::claude_option(a, u.as_ref());
            let mut title = row().gap(6.0).min_w(0.0).items_center().child(
                text(name.clone())
                    .font(sans(12.0, 500.0, 16.0))
                    .color(c.foreground)
                    .single_line()
                    .truncate()
                    .min_w(0.0),
            );
            if id == default_id && model::settings::accounts::shows_default_pill(&name) {
                title = title.child(pill(t));
            }
            let sub = row()
                .gap(6.0)
                .min_w(0.0)
                .items_center()
                .child(dot(t, tone))
                .child(
                    text(words)
                        .font(sans(11.0, 400.0, 15.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate()
                        .min_w(0.0),
                );
            let ready = Readiness::of(a, u.as_ref()) == Readiness::Ready;
            let choice = id.clone();
            option(
                t,
                Option_ {
                    key: format!("claude-option-{id}"),
                    selected: value.as_deref() == Some(id.as_str()),
                    disabled: !ready,
                    leading: avatar(t, &name),
                    title,
                    sub,
                    trailing: Some(compact_usage(t, u.as_ref(), tone == AccountTone::SignedOut)),
                },
                phone,
                move |s: &mut State| s.project_account_choose(p, Some(choice.clone())),
            )
        });
    let list = col()
        .key("options")
        .role("listbox")
        .label("Claude account for this project")
        .w_full()
        .gap(2.0)
        .items_stretch()
        .child(follow)
        .children(options);
    let mut out = out.child(list);
    if let Some((id, name)) = rules::signed_out(snapshot, &usage, value.as_deref()) {
        let signing = s.accounts_signing_in(&id);
        let target = Target {
            provider: p,
            id,
            name: name.clone(),
        };
        let button = Button::new(if signing { "Waiting…" } else { "Sign in" })
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Xs)
            .disabled(signing)
            .build(t)
            .key("sign-in");
        let button = if signing {
            button
        } else {
            button.on_press(move |s: &mut State| s.accounts_sign_in(target.clone()))
        };
        out = out.child(notice(
            t,
            "signed-out",
            false,
            format!("{name} is signed out"),
            "New Claude chats in this project cannot start until you sign in again.".into(),
            Some(button),
        ));
    }
    let now = crate::editor_host::epoch_ms();
    if let Some(n) = rules::limit_notice(
        snapshot,
        &usage,
        value.as_deref(),
        now,
        crate::git_history::parse_iso,
    ) {
        let action = n.alternative.map(|(id, name)| {
            Button::new(format!("Use {name}"))
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .icon(glyph("Shuffle"))
                .build(t)
                .key("use-alternative")
                .on_press(move |s: &mut State| s.project_account_choose(p, Some(id.clone())))
        });
        out = out.child(notice(t, "limit-reached", true, n.title, n.body, action));
    }
    out.child(
        row()
            .key("claude-note")
            .px(12.0)
            .gap(6.0)
            .items_center()
            .child(rune::icon(glyph("Info"), 12.0).color(c.muted_foreground).a11y_hidden())
            .child(text("Claude Agent chats here use this account. Open chats restart on it when you save.").font(sans(11.0, 400.0, 15.0)).color(c.muted_foreground).wrap()),
    )
}

fn other_group(s: &State, t: &'static Tokens, p: Provider, phone: bool) -> El {
    let c = &t.colors;
    let g = s.account_group(p);
    let out = col()
        .key(format!("{}-project-accounts", p.id()))
        .role("group")
        .label(p.heading())
        .w_full()
        .gap(12.0)
        .items_stretch()
        .child(group_head(s, t, p));
    if g.loading {
        return out.child(
            text(format!("Loading {} accounts…", p.name()))
                .key("loading")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .py(12.0),
        );
    }
    let Some(snapshot) = g.snapshot.as_ref().filter(|_| g.error.is_none()) else {
        let words = g
            .error
            .clone()
            .unwrap_or_else(|| format!("{} accounts are not available right now.", p.name()));
        return out.child(
            text(words)
                .key("failed")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .py(12.0)
                .wrap(),
        );
    };
    let usage = s.usage_of(p);
    let value = s.project_account_value(p);
    let row_for = |key: String,
                   name: &str,
                   sub: String,
                   selected: bool,
                   disabled: bool,
                   badge: bool,
                   choice: Option<String>,
                   sign_in: Option<Target>| {
        let mut title = row().gap(6.0).min_w(0.0).items_center().child(
            text(name.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        );
        if badge && model::settings::accounts::shows_default_pill(name) {
            title = title.child(pill(t));
        }
        let o = option(
            t,
            Option_ {
                key,
                selected,
                disabled,
                leading: avatar(t, name),
                title,
                sub: text(sub)
                    .font(sans(11.0, 400.0, 15.0))
                    .color(c.muted_foreground)
                    .single_line()
                    .truncate()
                    .min_w(0.0),
                trailing: None,
            },
            phone,
            move |s: &mut State| s.project_account_choose(p, choice.clone()),
        );
        let mut line = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(o.grow(1.0).min_w(0.0));
        if let Some(target) = sign_in {
            line = line.child(
                Button::new("Sign in")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("sign-in")
                    .on_press(move |s: &mut State| s.accounts_sign_in(target.clone())),
            );
        }
        line
    };
    let follow_ready = rules::readiness(p, snapshot, &usage, None) == Readiness::Ready;
    let mut list = col()
        .key("options")
        .role("listbox")
        .label(format!("{} account for this project", p.name()))
        .w_full()
        .gap(4.0)
        .items_stretch()
        .child(row_for(
            format!("{}-option-{FOLLOW_DEFAULT}", p.id()),
            "Follow default",
            rules::follow_default_sub(p, snapshot, &usage),
            value.is_none(),
            !follow_ready,
            false,
            None,
            None,
        ));
    let default_id = snapshot["defaultAccountId"].as_str().unwrap_or_default();
    for a in snapshot["accounts"].as_array().into_iter().flatten() {
        let id = a["id"].as_str().unwrap_or_default().to_owned();
        let name = a["name"].as_str().unwrap_or_default().to_owned();
        let ready = Readiness::of(a, None) == Readiness::Ready;
        let sign_in = (!ready).then(|| Target {
            provider: p,
            id: id.clone(),
            name: name.clone(),
        });
        list = list.child(row_for(
            format!("{}-option-{id}", p.id()),
            &name,
            rules::other_option(p, a),
            value.as_deref() == Some(id.as_str()),
            !ready,
            id == default_id,
            Some(id.clone()),
            sign_in,
        ));
    }
    out.child(list)
}

/// The page: Claude Code, Codex and Antigravity, then the note about other providers.
pub fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let note = text("Other providers get their own group here when they support accounts.")
        .key("other-providers")
        .font(sans(11.0, 400.0, 15.0))
        .color(c.muted_foreground)
        .mt(8.0)
        .wrap();
    crate::settings_accounts_dialogs::dialogs(s, t, layer);
    vec![
        claude_group(s, t, phone),
        other_group(s, t, Provider::Codex, phone),
        other_group(s, t, Provider::Antigravity, phone),
        note,
    ]
}

#[cfg(test)]
#[path = "project_accounts_tests.rs"]
mod tests;
