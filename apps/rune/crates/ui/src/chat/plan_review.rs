//! The cards for two forms the host makes of an agent's own requests (`acp::vendor::ask`): a
//! plan to review, with its Markdown and room for feedback, and a folder to trust.

use std::rc::Rc;

use model::acp::Event;
use rune::{El, TextEdit, Tx, col, text};
use serde_json::{Map, Value, json};
use theme::Tokens;

use super::super::Lenses;
use super::super::elicitation_questions::focus_on_appear;
use super::super::prompt_card::{INSET, Ink, Weight, answer, consent_head, fact, facts, footer, inset, panel, small};
use super::{Field, Form, Hooks};
use crate::markdown::{self, LinkTarget};
use crate::overlay::FieldMenu as _;
use crate::type_::TEXT_BASE_MEDIUM;
use crate::{Input, ThinBar as _};

pub const PLAN: &str = "troupe_plan_review";
pub const FEEDBACK: &str = "troupe_plan_feedback";
pub const TRUST: &str = "troupe_folder_trust";

/// The reserved field that makes a form one of these cards.
pub fn reserved(fields: &[Field]) -> Option<&Field> {
    fields.iter().find(|f| f.kind == "enum" && (f.name == PLAN || f.name == TRUST))
}

/// What a press on `choice` sends. Feedback goes with every answer but approval.
pub fn content(field: &str, choice: &str, form: &Form) -> Value {
    let mut out = Map::new();
    out.insert(field.to_owned(), json!(choice));
    let feedback = form.other_of(FEEDBACK);
    if field == PLAN && choice != "approve" && !feedback.is_empty() {
        out.insert(FEEDBACK.to_owned(), json!(feedback));
    }
    Value::Object(out)
}

fn respond<S: 'static>(lenses: Lenses<S>, hooks: Hooks<S>, id: &str, field: &'static str, choice: &'static str) -> impl Fn(&mut S) + Clone + 'static {
    let id = id.to_owned();
    move |s: &mut S| {
        let content = content(field, choice, (hooks.form)(s, &id));
        log::info!("[chat] {field} answered: {choice}");
        (lenses.step)(s, Event::RespondElicitation(id.clone(), "accept".into(), Some(content)));
    }
}

fn shell(id: &str, label: &str) -> El {
    col().key(format!("elicitation-{id}")).role("dialog").label(label.to_owned()).w_full().shrink().min_h(0.0)
}

fn focused<S: 'static>(card: El, id: &str, first: &str, lenses: Lenses<S>) -> El {
    let (acp, request) = (lenses.acp, id.to_owned());
    let session = move |s: &S| acp(s).pending_elicitations.values().find(|e| e.request_id == request).map(|e| e.session_id.clone());
    focus_on_appear(card, format!("elicitation-{id}"), session, first.to_owned(), lenses)
}

#[allow(clippy::too_many_arguments)]
pub fn card<S: 'static>(t: &'static Tokens, id: &str, message: &str, field: &Field, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>) -> El {
    if field.name == TRUST { trust(t, id, message, field, phone, lenses, hooks) } else { plan(t, id, message, field, form, phone, lenses, hooks) }
}

fn trust<S: 'static>(t: &'static Tokens, id: &str, message: &str, field: &Field, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>) -> El {
    const TITLE: &str = "Trust this folder?";
    let folder = field.description.clone().unwrap_or_default();
    let body = col()
        .w_full()
        .gap(10.0)
        .px(INSET)
        .pt(14.0)
        .pb(14.0)
        .child(consent_head(t, TITLE.to_owned(), None, text(message.to_owned()).wrap(), phone))
        .child(facts(t, vec![fact(t, "Folder", &[(folder, Ink::Code)], phone)]));
    let no = answer(t, "Don't trust", Weight::Secondary, phone).build(t).key("folder-trust-no").on_press(respond(lenses, hooks, id, TRUST, "reject"));
    let yes = answer(t, "Trust folder", Weight::Primary, phone).build(t).key("folder-trust-yes").on_press(respond(lenses, hooks, id, TRUST, "trust"));
    // Focus starts on the safe answer: a stray Enter must not trust a folder.
    panel(t, focused(shell(id, TITLE).child(body).child(footer(t, phone, Vec::new(), vec![no, yes])), id, "folder-trust-no", lenses))
}

#[allow(clippy::too_many_arguments)]
fn plan<S: 'static>(t: &'static Tokens, id: &str, message: &str, field: &Field, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>) -> El {
    let c = &t.colors;
    let title = if message.trim().is_empty() { "Review the plan" } else { message };
    let mut head = col().w_full().gap(4.0).px(INSET).pt(14.0).pb(10.0);
    if title != "Review the plan" {
        head = head.child(text("Review the plan").font(small(phone)).color(c.muted_foreground));
    }
    head = head.child(text(title.to_owned()).key("plan-review-title").font(TEXT_BASE_MEDIUM).color(c.foreground).wrap());

    let open = hooks.request_link;
    let request = id.to_owned();
    let links = markdown::Hooks::<S> {
        on_link: Rc::new(move |s: &mut S, target: LinkTarget, _: &mut Tx| match target {
            LinkTarget::Url(url) => open(s, &url),
            LinkTarget::File(path) => {
                let pending = &(lenses.acp)(s).pending_elicitations;
                if let Some(session) = pending.values().find(|e| e.request_id == request).map(|e| e.session_id.clone()) {
                    (lenses.open_file)(s, &session, None, path);
                }
            }
            LinkTarget::Fragment(_) => {}
        }),
        ..markdown::Hooks::default()
    };
    let source = field.description.as_deref().unwrap_or_default();
    let prose = markdown::card_prose(t, &format!("plan-review-{id}"), source, &links);
    let scroll = col()
        .key("plan-review-body")
        .w_full()
        .max_h(if phone { 280.0 } else { 360.0 })
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(col().w_full().px(14.0).py(12.0).child(prose))
        .thin_bar(t);

    let revises = field.options.iter().any(|(value, ..)| value == "revise");
    let empty = TextEdit::new("");
    let rid = id.to_owned();
    let mut input = Input::new(form.texts.get(FEEDBACK).unwrap_or(&empty))
        .coarse(phone)
        .placeholder(if revises { "What should change? (optional)" } else { "Why reject it? (optional)" })
        .label("Feedback on the plan")
        .build(t)
        .key("plan-review-feedback")
        .on_edit_menu(move |s: &mut S| (hooks.form)(s, &rid).text(FEEDBACK));
    if revises {
        let (rid, send) = (id.to_owned(), respond(lenses, hooks, id, PLAN, "revise"));
        input = input.on_submit(move |s: &mut S, _: &mut Tx| {
            if !(hooks.form)(s, &rid).other_of(FEEDBACK).is_empty() {
                send(s);
            }
        });
    }
    let body = col()
        .w_full()
        .gap(10.0)
        .px(INSET)
        .pb(14.0)
        .shrink()
        .min_h(0.0)
        .child(inset(t, 10.0).shrink().min_h(0.0).child(scroll))
        .child(input);

    let button = |label: &str, weight, choice: &'static str| answer(t, label, weight, phone).build(t).key(format!("plan-review-{choice}")).on_press(respond(lenses, hooks, id, PLAN, choice));
    let mut end = Vec::new();
    if revises {
        end.push(button("Request changes", Weight::Secondary, "revise"));
    }
    end.push(button("Approve", Weight::Primary, "approve"));
    let start = vec![button("Reject", Weight::Refuse, "reject").ml(if phone { -16.0 } else { -12.0 })];
    // No answer takes focus: the card can appear while the user types.
    panel(t, shell(id, title).child(head).child(body).child(footer(t, phone, start, end)))
}
