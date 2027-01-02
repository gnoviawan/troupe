//! The notice of a failed OpenCode turn in the composer's dock: a sign-in request, a usage
//! limit, a command's hint, or a plain failure. Also the tokens a turn used, beside its actions.

use std::rc::Rc;

use model::acp::opencode_errors::{Kind, TurnUsage};
use rune::{El, icon, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::composer::dock::{self, Dock, Tone};
use crate::composer::glyphs::GAUGE;
use crate::type_::{TEXT_SM, TEXT_XS};

/// A press in the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    SignIn,
    Connect,
    Retry,
    Details,
    Dismiss,
}

pub type OnAct<S> = Rc<dyn Fn(&mut S, Act)>;

pub struct Spec<'a> {
    pub key: String,
    pub kind: Kind,
    pub title: &'a str,
    pub body: String,
    pub code: Option<f64>,
    pub data: Option<&'a Value>,
    pub details_open: bool,
    /// The main action: `SignIn` or `Retry`, with its label.
    pub primary: Option<(Act, &'a str)>,
    /// The actions beside it.
    pub secondary: Vec<(Act, &'a str)>,
    pub phone: bool,
}

fn press<S: 'static>(on: &OnAct<S>, act: Act) -> impl Fn(&mut S) + 'static {
    let on = on.clone();
    move |s: &mut S| on(s, act)
}

pub fn notice<S: 'static>(t: &'static Tokens, spec: Spec<'_>, on: &OnAct<S>) -> El {
    let c = &t.colors;
    let phone = spec.phone;
    let hint = spec.kind == Kind::Command;
    let (tone, glyph) = match spec.kind {
        Kind::SignIn => (Tone::Warning, &i::SHIELD_ALERT),
        Kind::Limit => (Tone::Warning, &GAUGE),
        Kind::Command => (Tone::Neutral, &i::INFO),
        Kind::Rejected | Kind::Failed => (Tone::Destructive, &i::ALERT_CIRCLE),
    };
    let mut secondary: Vec<El> = spec
        .secondary
        .iter()
        .map(|&(act, label)| {
            dock::ghost(phone, label).build(t).key(format!("{}-{}", spec.key, name(act))).on_press(press(on, act))
        })
        .collect();
    let has_details = !hint && (spec.code.is_some() || spec.data.is_some());
    if has_details {
        let (label, chevron) = if spec.details_open { ("Hide details", &i::CHEVRON_UP) } else { ("Details", &i::CHEVRON_DOWN) };
        secondary.push(
            dock::ghost(phone, label)
                .trailing(icon(chevron, 14.0).color(c.muted_foreground).a11y_hidden())
                .build(t)
                .key(format!("{}-details", spec.key))
                .expanded(spec.details_open)
                .on_press(press(on, Act::Details)),
        );
    }
    let below = (has_details && spec.details_open).then(|| {
        super::notice::detail_well(
            t,
            &super::notice::Spec {
                key: String::new(),
                title: "",
                message: String::new(),
                code: spec.code,
                data: spec.data,
                raw: None,
                details_open: true,
                retry: None,
                phone,
            },
        )
    });
    Dock {
        role: if hint { "status" } else { "alert" },
        tone,
        icon: glyph,
        title: spec.title,
        text: Some(&spec.body),
        phone,
        secondary,
        hang: dock::size(phone).1,
        primary: spec.primary.map(|(act, label)| {
            dock::primary(phone, label).build(t).key(format!("{}-{}", spec.key, name(act))).on_press(press(on, act))
        }),
        dismiss: Some(dock::dismiss(t, if hint { "Dismiss" } else { "Dismiss error" }, format!("{}-dismiss", spec.key)).on_press(press(on, Act::Dismiss))),
        below,
        key: spec.key,
    }
    .build(t)
}

fn name(act: Act) -> &'static str {
    match act {
        Act::SignIn => "sign-in",
        Act::Connect => "connect",
        Act::Retry => "retry",
        Act::Details => "details",
        Act::Dismiss => "dismiss",
    }
}

/// "1.2k tokens" beside a turn's actions. Its tooltip splits the count.
pub(super) fn usage(t: &Tokens, id: &str, usage: TurnUsage, phone: bool) -> El {
    let (label, detail) = (usage.label(), usage.detail());
    text(label.clone())
        .key(format!("turn-usage-{id}"))
        .font(if phone { TEXT_SM } else { TEXT_XS })
        .color(t.colors.muted_foreground)
        .single_line()
        .px(4.0)
        .label(format!("{label}. {detail}"))
        .help(detail)
}
