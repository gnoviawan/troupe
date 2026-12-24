//! Buttons, and what a press does: change the card's own `$state`, or ask something of the app.

use std::cell::RefCell;

use openui_lang::{Element, Plan, Step, Value};
use rune::{El, Tx, el, icon, row};
use theme::icons as i;

use super::draw::{Pen, string};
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
        Step::Set { .. } | Step::Reset { .. } | Step::ToAssistant { .. } | Step::OpenUrl { .. } => true,
        Step::Custom { name, .. } => name == view::COPY,
        Step::Run { .. } => false,
    };
    !plan.steps.is_empty() && plan.steps.iter().all(known)
}

/// Presses a button: a send first checks its form's fields.
pub(super) fn press<S: 'static>(s: &mut S, tx: &mut Tx, cards: &CardHooks<S>, key: &str, mut run: CardRun, form: Option<&RefCell<Sending>>) {
    if let Some(form) = form.filter(|_| sends(run.plan.as_ref())) {
        let form = form.borrow();
        if form.wrong {
            return (cards.card)(s, key).apply(CardEdit::Tried(form.form.clone()));
        }
        run.entries = form.entries.clone();
    }
    for ask in (cards.card)(s, key).run(run) {
        (cards.ask)(s, ask, tx);
    }
}

impl<S: 'static> Pen<'_, S> {
    /// What pressing `e` runs, or None when it can do nothing here now: a step no card can do, or
    /// a message while the reply it would answer is still arriving.
    fn run_of(&self, e: &Element, label: String, plain_sends: bool) -> Option<CardRun> {
        let plan = match e.props.get("action") {
            Some(Value::Plan(plan)) => Some(plan.clone()),
            None | Some(Value::Null) if plain_sends && !label.is_empty() => None,
            _ => return None,
        };
        let able = !on(e, "disabled") && plan.as_ref().is_none_or(runnable) && !(self.streaming && sends(plan.as_ref()));
        able.then(|| CardRun { program: self.program.to_owned(), plan, label, entries: Vec::new() })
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

    pub fn icon_button(&self, e: &Element) -> Option<El> {
        let name = string(e, "icon");
        let side = if pointer::coarse() { 44.0 } else { 32.0 };
        let c = &self.t.colors;
        let label = Some(string(e, "label")).filter(|l| !l.is_empty()).unwrap_or_else(|| name.replace(['-', '_'], " "));
        let run = self.run_of(e, label.clone(), false);
        let mut out = row().role("button").label(label.clone()).help(label).size(side, side).center().radius(999.0).disabled(run.is_none());
        let ink = match string(e, "variant").as_str() {
            "solid" => {
                out = out.fill(c.primary_fill).hover(c.primary_fill_hover);
                c.primary_foreground
            }
            "ghost" => {
                out = out.hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(0.1));
                self.fore()
            }
            _ => {
                out = out.fill(c.card).border(1.0, c.border).hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(0.1));
                c.foreground
            }
        };
        out = out.child(super::glyph::glyph(&name, 16.0)?.color(ink).a11y_hidden());
        Some(match run {
            Some(run) => out.focusable(true).focus_ring(2.0, 2.0, c.focus_ring).on_press(self.pressing(run)),
            None => out.opacity(0.5),
        })
    }

    /// Any content, made one button. A control inside it keeps its own presses.
    pub fn pressable(&self, e: &Element, path: &str) -> El {
        let c = &self.t.colors;
        let (body, fill) = self.on_ground(&string(e, "background"), || self.lines(e, path, 4.0));
        let radius = paint::radius(e).unwrap_or(8.0);
        let mut out = body.role("button").min_w(0.0).padding(space(e, "padding").unwrap_or(8.0)).radius(radius);
        out = match fill {
            Some(fill) => out.fill(fill),
            None => out.hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(0.1)),
        };
        if let Some(Value::Bool(picked)) = e.props.get("selected") {
            out = out.checked(*picked);
            if *picked {
                let tick = el().size(16.0, 16.0).center().radius(999.0).fill(c.primary_fill).child(icon(&i::CHECK, 10.0).color(c.primary_foreground));
                let corner = row().absolute(0.0, 0.0).w_full().padding(6.0).justify_end().child(tick);
                out = out.border(1.5, c.primary).child(corner.a11y_hidden());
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
