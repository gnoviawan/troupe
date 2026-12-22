//! In-picker agent setup and the sign-in form (`PanelAgentSetup.tsx`, `SignInActions.tsx`), and
//! the phone sheet's status blocks (`SelectorRows.tsx`; the panel's are in `states`).

use crate::overlay::FieldMenu as _;
use model::selector::{AgentTab, ModelStatus, SetupPhase};
use rune::{El, Span, TextEdit, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::rows::{ROW_PX, agent_glyph, tab_icon_data};
use crate::agent_icon::AgentIcons;
use super::{SelectorAct, SelectorHooks, SetupView, SignInView};
use crate::type_::{TEXT_SM_MEDIUM, TEXT_XS};
use crate::{Button, ButtonSize, ButtonVariant, Spinner, panel_field_state};

fn list_message(t: &Tokens, title: String, detail: Option<&str>, loading: bool) -> El {
    let c = &t.colors;
    let mut lead = row().gap(6.0).items_center();
    if loading {
        lead = lead.child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false));
    }
    lead = lead.child(
        text(title)
            .font(TEXT_XS)
            .color(c.foreground)
            .wrap(),
    );
    let mut box_el = col()
        .role("status")
        .w_full()
        .min_h(64.0)
        .justify_center()
        .gap(2.0)
        .px(8.0)
        .py(6.0)
        .child(lead);
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        box_el = box_el.child(
            text(detail.to_owned())
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    box_el
}

pub(super) fn busy_block<S: 'static>(
    t: &'static Tokens,
    key: &str,
    agent_name: &str,
    can_cancel: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let status = if can_cancel {
        format!("{agent_name} is working on a turn.")
    } else {
        "This chat is busy. Wait for the queued prompts or the open request to finish.".to_owned()
    };
    let on_wait = hooks.act.clone();
    let wait_btn = Button::new("Wait")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key(format!("{key}-busy-wait"))
        .grow(if can_cancel { 2.0 } else { 5.0 })
        .on_press(move |s: &mut S, tx: &mut Tx| on_wait(s, SelectorAct::Wait, tx));
    let mut actions = row().w_full().gap(8.0).px(4.0).child(wait_btn);
    if can_cancel {
        let on_cancel = hooks.act.clone();
        let cancel_btn = Button::new("Cancel turn and switch")
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Xs)
            .build(t)
            .key(format!("{key}-busy-cancel"))
            .grow(3.0)
            .on_press(move |s: &mut S, tx: &mut Tx| {
                on_cancel(s, SelectorAct::CancelTurnAndSwitch, tx);
            });
        actions = actions.child(cancel_btn);
    }
    col()
        .key(format!("{key}-busy"))
        .w_full()
        .gap(8.0)
        .pt(6.0)
        .pb(4.0)
        .child(
            row()
                .role("status")
                .px(8.0)
                .gap(6.0)
                .items_center()
                .child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false))
                .child(
                    text(status)
                        .font(TEXT_XS)
                        .color(c.muted_foreground)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .child(actions)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn install_state<S: 'static>(
    t: &'static Tokens,
    key: &str,
    tab: &AgentTab,
    config_id: String,
    reason: Option<String>,
    installing: bool,
    blocked: bool,
    can_install: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    if reason.is_some() || !can_install {
        return list_message(
            t,
            format!("{} is not available", tab.name),
            Some(reason.as_deref().unwrap_or("Set it up in Settings to use it here.")),
            false,
        );
    }
    let on_install = hooks.act.clone();
    let label = if installing {
        "Installing…".to_owned()
    } else {
        format!("Install {}", tab.name)
    };
    let mut btn = Button::new(label)
        .variant(ButtonVariant::Default)
        .size(ButtonSize::Xs)
        .disabled(installing || blocked)
        .build(t)
        .key(format!("{key}-install-{}", tab.config_id))
        .w_full();
    if !installing && !blocked {
        btn = btn.on_press(move |s: &mut S, tx: &mut Tx| {
            on_install(s, SelectorAct::Install(config_id.clone()), tx);
        });
    }
    col()
        .w_full()
        .gap(8.0)
        .pb(4.0)
        .child(list_message(
            t,
            format!("{} is not installed", tab.name),
            Some("Install it to use its models in this chat."),
            false,
        ))
        .child(row().w_full().px(4.0).child(btn))
}

pub(super) fn status_actions<S: 'static>(
    t: &'static Tokens,
    key: &str,
    title: String,
    detail: Option<&str>,
    status: &ModelStatus,
    compact: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let mut out = col().w_full().gap(if compact { 6.0 } else { 8.0 }).pb(4.0);
    if compact {
        let mut msg = col().w_full().gap(2.0).px(8.0).pt(6.0).child(
            text(title)
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap(),
        );
        if let Some(d) = detail.filter(|s| !s.is_empty()) {
            msg = msg.child(
                text(d.to_owned())
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .wrap(),
            );
        }
        out = out.child(msg);
    } else {
        out = out.child(list_message(t, title, detail, false));
    }
    let mut btns = row().w_full().gap(8.0).px(4.0);
    let mut has_btn = false;
    if status.can_sign_in {
        has_btn = true;
        let on = hooks.act.clone();
        let label = status.sign_in_label.clone().unwrap_or_else(|| "Sign in".to_owned());
        btns = btns.child(
            Button::new(label)
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Xs)
                .build(t)
                .key(format!("{key}-status-signin"))
                .grow(1.0)
                .on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::StatusSignIn, tx)),
        );
    }
    if status.can_retry {
        has_btn = true;
        let on = hooks.act.clone();
        btns = btns.child(
            Button::new("Try again")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key(format!("{key}-status-retry"))
                .grow(1.0)
                .on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::RetryModels, tx)),
        );
    }
    if has_btn {
        out = out.child(btns);
    }
    out
}

/// The sign-in form in the phone sheet, whose fields keep the sheet's own look.
pub(super) fn sign_in_actions<S: 'static>(
    t: &'static Tokens,
    key: &str,
    sign: &SignInView<'_>,
    disabled: bool,
    retry_act: SelectorAct,
    hooks: &SelectorHooks<S>,
) -> El {
    sign_in_form(t, key, sign, disabled, retry_act, sheet_field, hooks)
}

/// How a sign-in field is drawn: its text, placeholder and whether it is off.
type Field = fn(&Tokens, &TextEdit, &str, bool) -> El;

fn sheet_field(t: &Tokens, edit: &TextEdit, placeholder: &str, disabled: bool) -> El {
    let c = &t.colors;
    text_input(edit, TEXT_XS)
        .label(placeholder.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .h(30.0)
        .align_y(rune::Align::Center)
        .px(8.0)
        .radius(6.0)
        .fill(c.input)
        .border(0.5, c.border)
        .disabled(disabled)
}

/// The panel's field: 32 px (44 for a finger), its edge 3:1 against the card.
fn setup_field(t: &Tokens, edit: &TextEdit, placeholder: &str, disabled: bool) -> El {
    let field = panel_field_state(t, edit, placeholder, crate::pointer::coarse(), disabled);
    if disabled { field } else { field.border(1.0, t.colors.field_border) }
}

/// `SignInActions`: agent and terminal method buttons (agent-run methods first), API-key input
/// (masked), gateway form, and guidance notes. Secrets are never logged.
fn sign_in_form<S: 'static>(
    t: &'static Tokens,
    key: &str,
    sign: &SignInView<'_>,
    disabled: bool,
    retry_act: SelectorAct,
    field: Field,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let mut out = col().w_full().gap(8.0);
    if let Some(mid) = &sign.signing_in_method {
        let name = sign
            .methods
            .iter()
            .find(|m| &m.id == mid)
            .map_or(mid.as_str(), |m| m.name.as_str());
        return out.child(
            Button::new(format!("Signing in with {}…", name.strip_prefix("Sign in with ").unwrap_or(name)))
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Sm)
                .disabled(true)
                .build(t)
                .w_full(),
        );
    }

    let factory = sign.methods.iter().find(|m| m.id == "factory-api-key");
    let runnable = sign.runnable();
    let api_keys: Vec<_> = sign.methods.iter().filter(|m| m.kind == "api-key" && m.id != "factory-api-key").collect();
    let gateway = sign.methods.iter().find(|m| m.kind == "gateway");
    let guidance: Vec<_> = sign.methods.iter().filter(|m| m.kind == "guidance").collect();

    for (idx, method) in runnable.iter().enumerate() {
        let on = hooks.act.clone();
        let cid = sign.config_id.clone();
        let mid = method.id.clone();
        out = out.child(
            Button::new(method.name.clone())
                .variant(if idx == 0 {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Secondary
                })
                .size(ButtonSize::Sm)
                .disabled(disabled)
                .build(t)
                .key(format!("{key}-auth-{}", method.id))
                .w_full()
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    on(
                        s,
                        SelectorAct::SignInMethod {
                            config_id: cid.clone(),
                            method_id: mid.clone(),
                        },
                        tx,
                    );
                }),
        );
    }

    for (idx, method) in api_keys.iter().enumerate() {
        let edit_access = hooks.api_key_edit.clone();
        let on = hooks.act.clone();
        let cid = sign.config_id.clone();
        let mid = method.id.clone();
        let input = field(t, sign.api_key_edit, "API key", false)
            .key(format!("{key}-apikey-{}", method.id))
            .label("API key")
            .w_full()
            // Masked: bullets as the key is typed; no copy, undo or accessible text.
            .secure()
            .on_edit_menu(rune::edit_access(move |s: &mut S| edit_access(s)));
        let btn = Button::new(method.name.clone())
            .variant(if runnable.is_empty() && idx == 0 {
                ButtonVariant::Default
            } else {
                ButtonVariant::Secondary
            })
            .size(ButtonSize::Sm)
            .disabled(disabled)
            .build(t)
            .key(format!("{key}-apikey-submit-{}", method.id))
            .w_full()
            .on_press(move |s: &mut S, tx: &mut Tx| {
                on(
                    s,
                    SelectorAct::SignInApiKey {
                        config_id: cid.clone(),
                        method_id: mid.clone(),
                    },
                    tx,
                );
            });
        out = out.child(col().w_full().gap(6.0).child(input).child(btn));
    }

    if let Some(gw) = gateway {
        let url_access = hooks.gateway_url_edit.clone();
        let key_access = hooks.gateway_key_edit.clone();
        let on = hooks.act.clone();
        let cid = sign.config_id.clone();
        let mid = gw.id.clone();
        let url_input = field(t, sign.gateway_url_edit, "Gateway base URL", false)
            .key(format!("{key}-gw-url"))
            .label("Gateway base URL")
            .w_full()
            .on_edit_menu(rune::edit_access(move |s: &mut S| url_access(s)));
        let key_input = field(t, sign.gateway_key_edit, "API key (optional)", false)
            .key(format!("{key}-gw-key"))
            .label("Gateway API key")
            .w_full()
            .secure()
            .on_edit_menu(rune::edit_access(move |s: &mut S| key_access(s)));
        let can_submit = !disabled && !sign.gateway_url_edit.text.trim().is_empty();
        let btn = Button::new(gw.name.clone())
            .variant(if runnable.is_empty() && api_keys.is_empty() {
                ButtonVariant::Default
            } else {
                ButtonVariant::Secondary
            })
            .size(ButtonSize::Sm)
            .disabled(!can_submit)
            .build(t)
            .key(format!("{key}-gw-submit"))
            .w_full()
            .on_press(move |s: &mut S, tx: &mut Tx| {
                on(
                    s,
                    SelectorAct::SignInGateway {
                        config_id: cid.clone(),
                        method_id: mid.clone(),
                    },
                    tx,
                );
            });
        out = out.child(
            col()
                .w_full()
                .gap(6.0)
                .child(url_input)
                .child(key_input)
                .child(btn),
        );
    }

    if let Some(method) = factory {
        let on = hooks.act.clone();
        let cid = sign.config_id.clone();
        if sign.factory_open {
            let edit_access = hooks.factory_key_edit.clone();
            let input = field(t, sign.factory_key_edit, "Factory API key", sign.factory_saving)
                .key(format!("{key}-factory-key"))
                .label("Factory API key")
                .w_full()
                .secure()
                .on_edit_menu(rune::edit_access(move |s: &mut S| edit_access(s)));
            let can_save = !sign.factory_saving && !sign.factory_key_edit.text.trim().is_empty();
            let save_on = on.clone();
            let save_id = cid.clone();
            let save = Button::new(if sign.factory_saving { "Validating…" } else { "Save and connect" })
                .size(ButtonSize::Sm)
                .disabled(!can_save)
                .build(t)
                .key(format!("{key}-factory-save"))
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    save_on(s, SelectorAct::SaveFactoryKey { config_id: save_id.clone() }, tx);
                });
            let cancel_on = on.clone();
            let cancel = Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .disabled(sign.factory_saving)
                .build(t)
                .key(format!("{key}-factory-cancel"))
                .on_press(move |s: &mut S, tx: &mut Tx| cancel_on(s, SelectorAct::CancelFactoryKey, tx));
            out = out.child(
                col()
                    .key(format!("{key}-factory-form"))
                    .w_full()
                    .gap(6.0)
                    .child(text("Factory API key").font(TEXT_XS).color(c.foreground))
                    .child(input)
                    .child(row().gap(8.0).child(save).child(cancel)),
            );
        } else {
            let name = method.name.clone();
            out = out.child(
                Button::new(name)
                    .variant(if runnable.is_empty() { ButtonVariant::Default } else { ButtonVariant::Secondary })
                    .size(ButtonSize::Sm)
                    .disabled(disabled)
                    .build(t)
                    .key(format!("{key}-factory-open"))
                    .w_full()
                    .on_press(move |s: &mut S, tx: &mut Tx| {
                        on(s, SelectorAct::OpenFactoryKey { config_id: cid.clone() }, tx);
                    }),
            );
        }
    }

    if runnable.is_empty() && api_keys.is_empty() && gateway.is_none() && factory.is_none() {
        let on = hooks.act.clone();
        out = out.child(
            Button::new("Try again")
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Sm)
                .disabled(disabled)
                .build(t)
                .key(format!("{key}-auth-retry"))
                .w_full()
                .on_press(move |s: &mut S, tx: &mut Tx| on(s, retry_act.clone(), tx)),
        );
    }

    for g in guidance {
        if let Some(desc) = g.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out = out.child(note(t, desc.to_owned()));
        }
    }
    if let Some(copy) = sign.note() {
        out = out.child(note(t, copy));
    }
    out
}

fn note(t: &Tokens, copy: String) -> El {
    centered(t, text(copy))
}

fn centered(t: &Tokens, copy: El) -> El {
    row().w_full().px(12.0).justify_center().child(copy.font(TEXT_XS).color(t.colors.muted_foreground).align(rune::Align::Center).wrap_anywhere().shrink().min_w(0.0))
}

/// `PanelAgentSetup`: in-picker agent setup flow.
pub(super) fn setup_view<S: 'static>(
    t: &'static Tokens,
    icons: Option<&AgentIcons>,
    key: &str,
    setup: &SetupView<'_>,
    disabled: bool,
    touch: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let on_back = hooks.act.clone();
    let back = row()
        .key(format!("{key}-setup-back"))
        .role("button")
        .label("Back to agents")
        .w_full()
        .min_h(if touch { 44.0 } else { 28.0 })
        .px(ROW_PX)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .child(icon(&i::CHEVRON_LEFT, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(
            text("Back to agents")
                .font(TEXT_XS)
                .color(c.muted_foreground),
        )
        .on_press(move |s: &mut S, tx: &mut Tx| on_back(s, SelectorAct::SetupBack, tx));

    let hero = |title: String, detail: Option<String>| -> El {
        let mut h = col()
            .role("status")
            .w_full()
            .items_center()
            .gap(4.0)
            .px(ROW_PX)
            .pt(4.0)
            .child(
                row()
                    .w(40.0)
                    .h(40.0)
                    .center()
                    .radius(12.0)
                    .fill(c.foreground.alpha(0.06))
                    .child(agent_glyph(t, icons, &tab_icon_data(&setup.tab), 18.0, c.foreground.alpha(0.8))),
            )
            .child(
                text(title)
                    .font(TEXT_SM_MEDIUM)
                    .color(c.foreground),
            );
        if let Some(d) = detail.filter(|s| !s.is_empty()) {
            h = h.child(
                text(d)
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .align(rune::Align::Center)
                    .wrap_anywhere()
                    .w_full(),
            );
        }
        h
    };

    let (hero_el, actions_el) = match &setup.phase {
        SetupPhase::Confirm => {
            let on_start = hooks.act.clone();
            let mut act_col = col().w_full().gap(8.0).child(
                Button::new(format!("Set up {}", setup.tab.name))
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Sm)
                    .disabled(disabled || setup.command.is_none())
                    .build(t)
                    .key(format!("{key}-setup-start"))
                    .w_full()
                    .on_press(move |s: &mut S, tx: &mut Tx| {
                        on_start(s, SelectorAct::SetupStart, tx);
                    }),
            );
            if let Some(cmd) = &setup.command {
                const LEAD: &str = "Runs with ";
                let command = Span::new(LEAD.len(), LEAD.len() + cmd.len()).color(c.foreground);
                act_col = act_col.child(centered(t, text(format!("{LEAD}{cmd}.")).spans(vec![command])));
            }
            (
                hero(
                    format!("Set up {}", setup.tab.name),
                    Some("Add it to your agents, then pick a model.".to_owned()),
                ),
                act_col,
            )
        }
        SetupPhase::Saving => (
            hero(format!("Set up {}", setup.tab.name), None),
            Button::new("Setting up…")
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Sm)
                .disabled(true)
                .build(t)
                .w_full(),
        ),
        SetupPhase::Starting | SetupPhase::Ready => (
            hero(
                format!("Starting {}", setup.tab.name),
                Some("Reading its models.".to_owned()),
            ),
            Button::new("Starting…")
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Sm)
                .disabled(true)
                .build(t)
                .w_full(),
        ),
        SetupPhase::SignIn { error } => {
            let actions = match &setup.sign_in {
                Some(sign) => sign_in_form(
                    t,
                    &format!("{key}-setup"),
                    sign,
                    disabled,
                    SelectorAct::SetupRetry,
                    setup_field,
                    hooks,
                ),
                None => {
                    let on = hooks.act.clone();
                    Button::new("Try again")
                        .variant(ButtonVariant::Default)
                        .size(ButtonSize::Sm)
                        .disabled(disabled)
                        .build(t)
                        .key(format!("{key}-setup-retry"))
                        .w_full()
                        .on_press(move |s: &mut S, tx: &mut Tx| {
                            on(s, SelectorAct::SetupRetry, tx);
                        })
                }
            };
            (
                hero(
                    format!("Sign in to {}", setup.tab.name),
                    Some(error.detail.clone()),
                ),
                actions,
            )
        }
        SetupPhase::Failed { title, detail } => {
            let on = hooks.act.clone();
            (
                hero(title.clone(), Some(detail.clone())),
                Button::new("Try again")
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Sm)
                    .disabled(disabled)
                    .build(t)
                    .key(format!("{key}-setup-retry"))
                    .w_full()
                    .on_press(move |s: &mut S, tx: &mut Tx| {
                        on(s, SelectorAct::SetupRetry, tx);
                    }),
            )
        }
    };

    col()
        .key(format!("{key}-setup"))
        .w_full()
        .gap(8.0)
        .pb(ROW_PX)
        .child(back)
        .child(hero_el)
        .child(col().w_full().px(ROW_PX).gap(8.0).child(actions_el))
}
