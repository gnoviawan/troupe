//! What the panel and the phone's sheet show where the model list would be: a message, a list
//! on its way or one that could not load, an agent to install; and in the strip's place, a busy
//! chat's answer to a switch. On the `phone` the words take the phone's text size and the buttons the touch size.

use model::selector::{AgentTab, ModelStatus};
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::rows::{ROW_PX, Scale};
use super::{SelectorAct, SelectorHooks, SignInView};
use crate::type_::{TEXT_TOUCH, TEXT_XS};
use crate::{Button, ButtonSize, ButtonVariant, skeleton};

/// What leads a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Lead {
    None,
    Failed,
}

pub(super) fn words(copy: impl Into<String>, ink: rune::Color, phone: bool) -> El {
    text(copy.into()).font(if phone { TEXT_TOUCH } else { TEXT_XS }).color(ink).wrap_anywhere().shrink().min_w(0.0)
}

/// A state and what to do about it.
pub(super) fn message(t: &Tokens, title: impl Into<String>, detail: Option<&str>, lead: Lead, phone: bool) -> El {
    let c = &t.colors;
    let mark = match lead {
        Lead::None => None,
        Lead::Failed => Some(icon(&i::ALERT_CIRCLE, 14.0).color(c.destructive).a11y_hidden()),
    };
    let mut copy = col().grow(1.0).min_w(0.0).gap(4.0).child(words(title, c.foreground, phone));
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        copy = copy.child(words(detail, c.muted_foreground, phone));
    }
    row()
        .role("status")
        .w_full()
        .px(ROW_PX)
        .py(8.0)
        .gap(8.0)
        .children(mark.map(|m| row().h(line(phone)).items_center().child(m)))
        .child(copy)
}

/// A list on its way: rows of the list's own height where its rows will be.
pub(super) fn loading(t: &Tokens, title: &str, scale: Scale) -> El {
    const WIDTHS: [f32; 6] = [112.0, 148.0, 96.0, 132.0, 84.0, 120.0];
    let rows = WIDTHS.map(|w| row().w_full().h(scale.row()).px(ROW_PX).items_center().child(skeleton(t).size(w, 10.0).radius(4.0)));
    col().role("status").label(title.to_owned()).w_full().gap(1.0).children(rows)
}

/// The height of a line of [`words`], for the glyph beside it.
fn line(phone: bool) -> f32 {
    if phone { TEXT_TOUCH.line_height } else { TEXT_XS.line_height }
}

fn button<S: 'static>(t: &Tokens, label: impl Into<String>, variant: ButtonVariant, key: String, act: SelectorAct, phone: bool, hooks: &SelectorHooks<S>) -> El {
    let on = hooks.act.clone();
    Button::new(label.into())
        .variant(variant)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(t)
        .key(key)
        .on_press(move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx))
}

/// The composer's own agent could not list its models: why, and Sign in or Try again. `cached`:
/// the last list still shows above it.
#[allow(clippy::too_many_arguments)]
pub(super) fn own_error<S: 'static>(
    t: &Tokens,
    key: &str,
    title: String,
    detail: Option<&str>,
    status: &ModelStatus,
    cached: bool,
    phone: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let sign_in = status.can_sign_in.then(|| {
        let label = status.sign_in_label.clone().unwrap_or_else(|| "Sign in".to_owned());
        button(t, label, ButtonVariant::Default, format!("{key}-status-signin"), SelectorAct::StatusSignIn, phone, hooks)
    });
    let retry = status.can_retry.then(|| button(t, "Try again", ButtonVariant::Secondary, format!("{key}-status-retry"), SelectorAct::RetryModels, phone, hooks));
    let said = if cached {
        let mut copy = col().role("status").w_full().px(ROW_PX).pt(8.0).pb(8.0).gap(4.0).child(words(title, t.colors.muted_foreground, phone));
        if let Some(detail) = detail.filter(|d| !d.is_empty()) {
            copy = copy.child(words(detail, t.colors.muted_foreground, phone));
        }
        copy
    } else {
        message(t, title, detail, Lead::Failed, phone)
    };
    let mut out = col().w_full().child(said);
    if sign_in.is_some() || retry.is_some() {
        let even = |b: El| if cached || phone { b.grow(1.0).flex_basis(0.0) } else { b };
        out = out.child(row().w_full().px(ROW_PX).pb(ROW_PX).gap(8.0).children(sign_in.map(even)).children(retry.map(even)));
    }
    out
}

/// Another agent's models could not load. When it asks for a sign-in, Sign in opens it in the
/// panel.
#[allow(clippy::too_many_arguments)]
pub(super) fn other_error<S: 'static>(
    t: &Tokens,
    key: &str,
    title: &str,
    detail: Option<&str>,
    can_retry: bool,
    sign_in: Option<&SignInView<'_>>,
    phone: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    let mut out = col().w_full().child(message(t, title, detail, Lead::Failed, phone));
    let sign = sign_in.map(|s| {
        let config_id = s.config_id.clone();
        let act = match s.account_method() {
            Some(method) => SelectorAct::SignInMethod { config_id, method_id: method.id.clone() },
            None => SelectorAct::OpenSetup(config_id),
        };
        button(t, "Sign in", ButtonVariant::Default, format!("{key}-other-signin"), act, phone, hooks)
    });
    let retry = can_retry.then(|| button(t, "Try again", ButtonVariant::Secondary, format!("{key}-retry"), SelectorAct::RetryModels, phone, hooks));
    if sign.is_some() || retry.is_some() {
        out = out.child(row().w_full().px(ROW_PX).pb(8.0).gap(8.0).flex_wrap().children(sign).children(retry));
    }
    if let Some(note) = sign_in.and_then(SignInView::note) {
        out = out.child(row().w_full().px(ROW_PX).pb(8.0).child(words(note, t.colors.muted_foreground, phone)));
    }
    out
}

/// An agent the host can install, is installing, or cannot run.
#[allow(clippy::too_many_arguments)]
pub(super) fn install<S: 'static>(
    t: &Tokens,
    key: &str,
    tab: &AgentTab,
    reason: Option<String>,
    installing: bool,
    blocked: bool,
    can_install: bool,
    phone: bool,
    hooks: &SelectorHooks<S>,
) -> El {
    if let Some(guide) = tab.entry.as_ref().and_then(model::selector::entries::install_guide) {
        let on = hooks.act.clone();
        let actions = super::setup::guide_actions(t, &format!("{key}-guide"), guide, phone, true, move |s: &mut S, act, tx: &mut Tx| on(s, SelectorAct::Guide(act), tx));
        return col()
            .w_full()
            .child(message(t, guide.title, Some(guide.text), Lead::None, phone))
            .child(row().w_full().px(ROW_PX).pb(ROW_PX).child(actions));
    }
    if reason.is_some() || !can_install {
        return message(t, format!("{} is not available", tab.name), Some(reason.as_deref().unwrap_or("Set it up in Settings to use it here.")), Lead::None, phone);
    }
    let label = if installing { "Installing…".to_owned() } else { format!("Install {}", tab.name) };
    let off = installing || blocked;
    let mut press = Button::new(label).size(if phone { ButtonSize::Touch } else { ButtonSize::Sm }).disabled(off).build(t).key(format!("{key}-install-{}", tab.config_id)).w_full();
    if !off {
        let (on, config_id) = (hooks.act.clone(), tab.config_id.clone());
        press = press.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::Install(config_id.clone()), tx));
    }
    col()
        .w_full()
        .child(message(t, format!("{} is not installed", tab.name), Some("Install it to use its models in this chat."), Lead::None, phone))
        .child(row().w_full().px(ROW_PX).pb(ROW_PX).child(press))
}

/// A busy chat was asked to switch to `target`: wait, or stop its turn first when only a turn is
/// in the way. It takes the strip's place, where the options of the model in use were.
#[allow(clippy::too_many_arguments)]
pub(super) fn busy<S: 'static>(t: &Tokens, key: &str, agent_name: &str, target: &str, can_cancel: bool, phone: bool, hooks: &SelectorHooks<S>) -> El {
    let question = if can_cancel {
        format!("{agent_name} is still replying. Switch to {target}?")
    } else {
        "This chat is busy. Wait for the queued prompts or the open request to finish.".to_owned()
    };
    // The strip has one height, and the question keeps to it.
    let question = words(question, t.colors.foreground, phone).max_lines(if can_cancel { 2 } else { 3 }).role("status");
    let wait = button(t, "Wait", ButtonVariant::Secondary, format!("{key}-busy-wait"), SelectorAct::Wait, phone, hooks);
    let out = if can_cancel {
        let stop = button(t, "Cancel turn and switch", ButtonVariant::Default, format!("{key}-busy-cancel"), SelectorAct::CancelTurnAndSwitch, phone, hooks);
        col().w_full().gap(4.0).child(question).child(row().w_full().gap(8.0).justify_end().child(wait).child(stop))
    } else {
        row().w_full().gap(12.0).items_center().child(question.grow(1.0)).child(wait)
    };
    out.key(format!("{key}-busy"))
}
