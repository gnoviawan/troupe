//! Buttons, and what a press does: change the card's own `$state`, or ask something of the app.

use std::cell::RefCell;

use openui_lang::{Element, Map, Plan, Step, Value};
use rune::{El, Tx, el, icon, row};
use theme::icons as i;

use super::draw::{Pen, string, washed};
use super::report::{inner, recast, word};
use super::tool::{on, space};
use super::{CardEdit, CardHooks, CardRun, paint, view};
use crate::base::button::{Button, ButtonSize, ButtonVariant};
use crate::pointer;

/// A form while its card draws, and after it, when one of its buttons is pressed.
#[derive(Default)]
pub(super) struct Sending {
    pub form: String,
    /// What each field holds, by its label.
    pub entries: Vec<(String, String)>,
    /// Whether a field's rules fail.
    pub wrong: bool,
    /// The filled buttons that send the form. With exactly one, Return in a field presses it.
    pub primary: Vec<CardRun>,
}

/// Whether `plan` sends the reader's words to the agent. A button without a plan does.
fn sends(plan: Option<&Plan>) -> bool {
    plan.is_none_or(|plan| plan.steps.iter().any(|step| matches!(step, Step::ToAssistant { .. })))
}

/// Whether a card can do every step of `plan`.
fn runnable(plan: &Plan) -> bool {
    let known = |step: &Step| match step {
        Step::Set { .. } | Step::Reset { .. } | Step::ToAssistant { .. } | Step::OpenUrl { .. } | Step::Run { .. } => true,
        Step::Custom { name, .. } => name == view::COPY,
    };
    !plan.steps.is_empty() && plan.steps.iter().all(known)
}

/// An action written as an object, as older programs do: `{type: "open_url", url}`, or a message
/// with its `context`. The rest is a host's own, which no card can do.
fn plan_of(action: &Map, label: &str) -> Option<Plan> {
    let nested = match action.get("params") {
        Some(Value::Map(params)) => Some(params),
        _ => None,
    };
    let param = |key: &str| action.get(key).or_else(|| nested?.get(key)).filter(|v| !v.is_null());
    let step = match action.get("type").map(super::draw::words).unwrap_or_default().as_str() {
        "open_url" => Step::OpenUrl { url: param("url").map(super::draw::words)? },
        "" | "continue_conversation" => Step::ToAssistant { message: label.to_owned(), context: param("context").cloned() },
        _ => return None,
    };
    Some(Plan { steps: vec![step] })
}

/// `action` with the item it was pressed on beside what it sends. Without one, the item is sent.
pub(super) fn with_item(action: Option<&Value>, label: &str, item: &Map) -> Value {
    let plan = match action {
        Some(Value::Plan(plan)) => plan.clone(),
        Some(Value::Map(action)) => match plan_of(action, label) {
            Some(plan) => plan,
            None => return Value::Map(action.clone()),
        },
        _ => return Value::Null,
    };
    let chosen = format!("Selected item: {}", Value::Map(item.clone()).to_json());
    let steps = plan.steps.into_iter().map(|step| match step {
        Step::ToAssistant { message, context } => {
            let before = context.filter(|c| !c.is_null()).map(|c| if let Value::Str(s) = &c { s.clone() } else { c.to_json().to_string() });
            let context = before.map_or(chosen.clone(), |before| format!("{before}\n{chosen}"));
            Step::ToAssistant { message, context: Some(Value::Str(context)) }
        }
        step => step,
    });
    Value::Plan(Plan { steps: steps.collect() })
}

/// Presses a button: a send first checks its form's fields.
pub(super) fn press<S: 'static>(s: &mut S, tx: &mut Tx, cards: &CardHooks<S>, key: &str, mut run: CardRun, form: Option<&RefCell<Sending>>) {
    if let Some(form) = form.filter(|_| sends(run.plan.as_ref())) {
        let form = form.borrow();
        if form.wrong && run.checks {
            return (cards.card)(s, key).apply(CardEdit::Tried(form.form.clone()));
        }
        run.entries = form.entries.clone();
    }
    for ask in (cards.card)(s, key).run(run) {
        (cards.ask)(s, ask, tx);
    }
}

impl<S: 'static> Pen<'_, S> {
    /// Whether the card can send a message now. Not while the reply it would answer is still
    /// arriving, nor where nobody can write.
    pub fn can_send(&self) -> bool {
        self.cards.sends && !self.streaming
    }

    /// What pressing `e` runs, or None when it can do nothing here now: a step no card can do, or
    /// a message that cannot be sent.
    pub fn run_of(&self, e: &Element, label: String, plain_sends: bool) -> Option<CardRun> {
        let plan = match e.props.get("action") {
            Some(Value::Plan(plan)) => Some(plan.clone()),
            Some(Value::Map(action)) => Some(plan_of(action, &label)?),
            None | Some(Value::Null) if plain_sends && !label.is_empty() => None,
            _ => return None,
        };
        let able = !on(e, "disabled") && plan.as_ref().is_none_or(runnable) && (self.can_send() || !sends(plan.as_ref()));
        let checks = !matches!(e.props.get("checks"), Some(Value::Bool(false)));
        able.then(|| CardRun { card: self.key.to_owned(), program: self.program.to_owned(), plan, label, entries: Vec::new(), checks })
    }

    /// The handler of a control that runs `run`.
    pub fn pressing(&self, run: CardRun) -> impl Fn(&mut S, &mut Tx) + 'static + use<S> {
        let (cards, key, form) = (self.cards.clone(), self.key.to_owned(), self.sending.borrow().clone());
        move |s: &mut S, tx: &mut Tx| press(s, tx, &cards, &key, run.clone(), form.as_deref())
    }

    pub fn button(&self, e: &Element) -> El {
        let (color, variant) = (string(e, "color"), string(e, "variant"));
        let look = match (color.as_str(), variant.as_str()) {
            (_, "outline") => ButtonVariant::Outline,
            (_, "soft") => ButtonVariant::Secondary,
            (_, "ghost") => ButtonVariant::Ghost,
            ("danger", _) => ButtonVariant::Destructive,
            _ => ButtonVariant::Default,
        };
        let size = match string(e, "size").as_str() {
            _ if pointer::coarse() => ButtonSize::Touch,
            "sm" => ButtonSize::Xs,
            "lg" => ButtonSize::Default,
            _ => ButtonSize::Sm,
        };
        let run = self.run_of(e, string(e, "label"), true);
        let mut button = Button::new(string(e, "label")).variant(look).size(size).disabled(run.is_none());
        let c = &self.t.colors;
        button = match (color.as_str(), look) {
            ("success", ButtonVariant::Default) => button.fill(c.success_fill).ink(c.success_foreground),
            ("danger", ButtonVariant::Outline | ButtonVariant::Ghost | ButtonVariant::Secondary) => button.ink(c.destructive),
            ("success", _) => button.ink(c.success),
            _ => button,
        };
        if let Some(glyph) = super::glyph::glyph(&string(e, "icon"), 14.0) {
            button = button.leading(glyph.a11y_hidden());
        }
        let button = button.build(self.t);
        let Some(run) = run else { return button };
        if let Some(form) = self.sending.borrow().as_ref()
            && look == ButtonVariant::Default
            && sends(run.plan.as_ref())
        {
            form.borrow_mut().primary.push(run.clone());
        }
        button.on_press(self.pressing(run))
    }

    /// The standard library's `Button`. Only a primary one checks its form.
    pub fn standard_button(&self, e: &Element) -> El {
        let variant = string(e, "variant");
        let look = match variant.as_str() {
            "secondary" => "soft",
            "tertiary" => "ghost",
            _ => "solid",
        };
        let size = match string(e, "size").as_str() {
            "large" => "lg",
            "small" | "extra-small" => "sm",
            _ => "md",
        };
        let color = if string(e, "type") == "destructive" { "danger" } else { "" };
        self.button(&recast(e, "Button", [("variant", word(look)), ("size", word(size)), ("color", word(color)), ("checks", Value::Bool(look == "solid"))]))
    }

    pub fn standard_icon_button(&self, e: &Element) -> Option<El> {
        let look = match string(e, "variant").as_str() {
            "primary" => "solid",
            "tertiary" => "ghost",
            _ => "outline",
        };
        let label = string(e, "name").replace(['-', '_'], " ");
        let icon = inner(e, "icon").map(|i| string(i, "name")).unwrap_or_default();
        self.icon_button(&recast(e, "IconButton", [("icon", word(icon)), ("label", word(label)), ("variant", word(look)), ("checks", Value::Bool(look == "solid"))]))
    }

    pub fn icon_button(&self, e: &Element) -> Option<El> {
        let name = string(e, "icon");
        let label = Some(string(e, "label")).filter(|l| !l.is_empty()).unwrap_or_else(|| name.replace(['-', '_'], " "));
        let run = self.run_of(e, label.clone(), !self.page.tool);
        let c = &self.t.colors;
        let (look, ink) = match string(e, "variant").as_str() {
            "solid" if run.is_none() => (ButtonVariant::Default, c.disabled_foreground),
            "solid" => (ButtonVariant::Default, c.primary_foreground),
            "ghost" => (ButtonVariant::Ghost, self.fore()),
            _ => (ButtonVariant::Outline, c.foreground),
        };
        let size = if pointer::coarse() { ButtonSize::Touch } else { ButtonSize::IconSm };
        let drawn = super::glyph::glyph(&name, 16.0)?.color(ink).a11y_hidden();
        let button = Button::new(label.clone()).variant(look).size(size).disabled(run.is_none()).leading(drawn).bare();
        let button = if string(e, "shape") == "square" { button } else { button.round() };
        let out = button.build(self.t).help(label);
        Some(match run {
            Some(run) => out.on_press(self.pressing(run)),
            None => out,
        })
    }

    /// Any content, made one button. A control inside it keeps its own presses.
    pub fn pressable(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let (body, fill) = self.on_ground(&string(e, "background"), || self.lines(e, path, 4.0));
        let radius = paint::radius(e).unwrap_or(8.0);
        let (pad, least) = if pointer::coarse() { (10.0, pointer::TOUCH_TARGET) } else { (8.0, 0.0) };
        let mut out = body.role("button").min_w(0.0).min_h(least).padding(space(e, "padding").unwrap_or(pad)).radius(radius);
        out = match fill {
            Some(fill) => out.fill(fill),
            None => washed(self.t, out),
        };
        if let Some(Value::Bool(picked)) = e.props.get("selected") {
            out = out.checked(*picked);
            if *picked {
                let tick = el().size(16.0, 16.0).center().radius(999.0).fill(c.foreground).child(icon(&i::CHECK, 10.0).color(c.background));
                let corner = row().absolute(0.0, 0.0).w_full().padding(6.0).justify_end().child(tick);
                out = out.border(1.0, c.foreground.alpha(0.12)).child(corner.a11y_hidden());
            } else {
                out = out.border(1.0, c.border);
            }
        }
        match self.run_of(e, super::blocks::plain(e), false) {
            Some(run) => out.focusable(true).focus_ring(2.0, 2.0, c.focus_ring).on_press(self.pressing(run)),
            None => out,
        }
    }
}
