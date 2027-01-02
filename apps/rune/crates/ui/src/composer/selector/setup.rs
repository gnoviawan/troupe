//! In-picker agent setup and the sign-in form (`PanelAgentSetup.tsx`, `SignInActions.tsx`), in the
//! panel and in the phone's sheet.

use crate::overlay::FieldMenu as _;
use model::selector::SetupPhase;
use model::selector::entries::InstallGuide;
use rune::{El, Span, TextEdit, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::rows::{ROW_PX, Scale, agent_glyph, tab_icon_data};
use crate::agent_icon::AgentIcons;
use super::{SelectorAct, SelectorHooks, SetupView, SignInView};
use crate::type_::{TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS};
use crate::base::field_edge;
use crate::{Button, ButtonSize, ButtonVariant, panel_field_state};

/// A sign-in field: 32 px (44 for a finger), its edge 3:1 against the card.
fn setup_field(t: &Tokens, edit: &TextEdit, placeholder: &str, touch: bool, disabled: bool) -> El {
    let field = panel_field_state(t, edit, placeholder, touch, disabled);
    if disabled { field } else { field_edge(t, field) }
}

/// `SignInActions`: agent and terminal method buttons (agent-run methods first), API-key input
/// (masked), gateway form, and guidance notes. Secrets are never logged.
pub(super) fn sign_in_form<S: 'static>(
    t: &'static Tokens,
    key: &str,
    sign: &SignInView<'_>,
    disabled: bool,
    retry_act: SelectorAct,
    phone: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let touch = phone || crate::pointer::coarse();
    let size = if touch { ButtonSize::Touch } else { ButtonSize::Sm };
    let mut out = col().w_full().gap(8.0);
    // No agent started: the provider Account is signed out. Try again stays for a sign-in
    // made elsewhere.
    if let Some(method) = sign.methods.iter().find(|m| m.kind == super::ACCOUNT_KIND) {
        let (on, again) = (hooks.act.clone(), hooks.act.clone());
        let act = SelectorAct::SignInMethod { config_id: sign.config_id.clone(), method_id: method.id.clone() };
        return out
            .child(
                Button::new(method.name.clone())
                    .variant(ButtonVariant::Default)
                    .size(size)
                    .disabled(disabled)
                    .build(t)
                    .key(format!("{key}-auth-{}", method.id))
                    .w_full()
                    .on_press(move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx)),
            )
            .child(
                Button::new("Try again")
                    .variant(ButtonVariant::Secondary)
                    .size(size)
                    .disabled(disabled)
                    .build(t)
                    .key(format!("{key}-auth-retry"))
                    .w_full()
                    .on_press(move |s: &mut S, tx: &mut Tx| again(s, retry_act.clone(), tx)),
            );
    }
    if let Some(mid) = &sign.signing_in_method {
        let name = sign
            .methods
            .iter()
            .find(|m| &m.id == mid)
            .map_or(mid.as_str(), |m| m.name.as_str());
        out = out.child(
            Button::new(format!("Signing in with {}…", name.strip_prefix("Sign in with ").unwrap_or(name)))
                .variant(ButtonVariant::Default)
                .size(size)
                .disabled(true)
                .build(t)
                .w_full(),
        );
        if sign.cancellable {
            let (on, act) = (hooks.act.clone(), SelectorAct::CancelSignIn { config_id: sign.config_id.clone() });
            out = out.child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .size(size)
                    .build(t)
                    .key(format!("{key}-auth-cancel"))
                    .w_full()
                    .on_press(move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx)),
            );
        }
        return out;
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
                .size(size)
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
        let input = setup_field(t, sign.api_key_edit, "API key", touch, false)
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
            .size(size)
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
        let url_input = setup_field(t, sign.gateway_url_edit, "Gateway base URL", touch, false)
            .key(format!("{key}-gw-url"))
            .label("Gateway base URL")
            .w_full()
            .on_edit_menu(rune::edit_access(move |s: &mut S| url_access(s)));
        let key_input = setup_field(t, sign.gateway_key_edit, "API key (optional)", touch, false)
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
            .size(size)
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
            let input = setup_field(t, sign.factory_key_edit, "Factory API key", touch, sign.factory_saving)
                .key(format!("{key}-factory-key"))
                .label("Factory API key")
                .w_full()
                .secure()
                .on_edit_menu(rune::edit_access(move |s: &mut S| edit_access(s)));
            let can_save = !sign.factory_saving && !sign.factory_key_edit.text.trim().is_empty();
            let save_on = on.clone();
            let save_id = cid.clone();
            let save = Button::new(if sign.factory_saving { "Validating…" } else { "Save and connect" })
                .size(size)
                .disabled(!can_save)
                .build(t)
                .key(format!("{key}-factory-save"))
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    save_on(s, SelectorAct::SaveFactoryKey { config_id: save_id.clone() }, tx);
                });
            let cancel_on = on.clone();
            let cancel = Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .size(size)
                .disabled(sign.factory_saving)
                .build(t)
                .key(format!("{key}-factory-cancel"))
                .on_press(move |s: &mut S, tx: &mut Tx| cancel_on(s, SelectorAct::CancelFactoryKey, tx));
            out = out.child(
                col()
                    .key(format!("{key}-factory-form"))
                    .w_full()
                    .gap(6.0)
                    .child(text("Factory API key").font(small(phone)).color(c.foreground))
                    .child(input)
                    .child(row().w_full().gap(8.0).flex_wrap().child(save).child(cancel)),
            );
        } else {
            let name = method.name.clone();
            out = out.child(
                Button::new(name)
                    .variant(if runnable.is_empty() { ButtonVariant::Default } else { ButtonVariant::Secondary })
                    .size(size)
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
                .size(size)
                .disabled(disabled)
                .build(t)
                .key(format!("{key}-auth-retry"))
                .w_full()
                .on_press(move |s: &mut S, tx: &mut Tx| on(s, retry_act.clone(), tx)),
        );
    }

    for g in guidance {
        if let Some(desc) = g.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out = out.child(note(t, desc.to_owned(), phone));
        }
    }
    if let Some(copy) = sign.note() {
        out = out.child(note(t, copy, phone));
    }
    out
}

fn small(phone: bool) -> rune::TextStyle {
    if phone { TEXT_TOUCH } else { TEXT_XS }
}

fn note(t: &Tokens, copy: String, phone: bool) -> El {
    centered(t, text(copy), phone)
}

fn centered(t: &Tokens, copy: El, phone: bool) -> El {
    row().w_full().px(12.0).justify_center().child(copy.font(small(phone)).color(t.colors.muted_foreground).align(rune::Align::Center).wrap_anywhere().shrink().min_w(0.0))
}

/// `PanelAgentSetup`: in-picker agent setup flow.
pub(super) fn setup_view<S: 'static>(
    t: &'static Tokens,
    icons: Option<&AgentIcons>,
    key: &str,
    setup: &SetupView<'_>,
    disabled: bool,
    scale: Scale,
    hooks: &SelectorHooks<S>,
) -> El {
    let c = &t.colors;
    let (phone, words) = (scale.phone, scale.words());
    let size = if scale.touch { ButtonSize::Touch } else { ButtonSize::Sm };
    let on_back = hooks.act.clone();
    let back = row()
        .key(format!("{key}-setup-back"))
        .role("button")
        .label("Back to agents")
        .w_full()
        .min_h(scale.row())
        .px(ROW_PX)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .child(icon(&i::CHEVRON_LEFT, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(
            text("Back to agents")
                .font(words)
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
                    .font(if phone { TEXT_TOUCH_MEDIUM } else { TEXT_SM_MEDIUM })
                    .color(c.foreground),
            );
        if let Some(d) = detail.filter(|s| !s.is_empty()) {
            h = h.child(
                text(d)
                    .font(words)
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
                    .size(size)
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
                act_col = act_col.child(centered(t, text(format!("{LEAD}{cmd}.")).spans(vec![command]), phone));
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
                .size(size)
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
                .size(size)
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
                    phone,
                    hooks,
                ),
                None => {
                    let on = hooks.act.clone();
                    Button::new("Try again")
                        .variant(ButtonVariant::Default)
                        .size(size)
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
                    .size(size)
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

/// A press under an [`InstallGuide`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideAct {
    /// The install command is on the clipboard.
    Copied,
    CheckAgain,
}

/// What to do about an [`InstallGuide`]: check again, copy its command, open its page. Onboarding,
/// Settings and the selector share it. `check_again` is false where the page has its own.
pub fn guide_actions<S: 'static>(
    t: &Tokens,
    key: &str,
    guide: &'static InstallGuide,
    phone: bool,
    check_again: bool,
    on: impl Fn(&mut S, GuideAct, &mut Tx) + Clone + 'static,
) -> El {
    let size = if phone || crate::pointer::coarse() { ButtonSize::Touch } else { ButtonSize::Xs };
    let button = |label: &str, variant: ButtonVariant, glyph: &'static rune::Icon, name: &str| {
        Button::new(label).variant(variant).size(size).icon(glyph).build(t).key(format!("{key}-{name}"))
    };
    let again = on.clone();
    let check = check_again.then(|| {
        button("Check again", ButtonVariant::Secondary, &i::REFRESH_CW, "check-again").on_press(move |s: &mut S, tx: &mut Tx| again(s, GuideAct::CheckAgain, tx))
    });
    let copy = button("Copy command", ButtonVariant::Ghost, &i::COPY, "copy").on_press(move |s: &mut S, tx: &mut Tx| {
        tx.copy(guide.command.to_owned());
        on(s, GuideAct::Copied, tx);
    });
    let link = button(guide.link_label, ButtonVariant::Ghost, &i::EXTERNAL_LINK, "link").on_press(move |_: &mut S, tx: &mut Tx| {
        if tx.open_url(guide.url).is_err() {
            log::warn!("[agents] could not open the install page {}", guide.url);
        }
    });
    row().key(key.to_owned()).w_full().gap(4.0).flex_wrap().items_center().children(check).child(copy).child(link)
}
