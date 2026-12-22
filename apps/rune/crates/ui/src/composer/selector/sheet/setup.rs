//! The screen that sets an agent up: save, start, sign in.

use model::selector::SetupPhase;
use rune::{El, col, row, text};
use theme::Tokens;

use super::{KEY, SheetAct, SheetHooks, SheetSpec, send};
use crate::composer::selector::setup::sign_in_actions;
use crate::composer::selector::{SelectorAct, SetupView};
use crate::type_::{TEXT_TOUCH, TITLE_LG};
use crate::{Button, ButtonSize, ButtonVariant};

/// `ProviderSetupScreen`: a hero with the agent's icon, then save, start or sign in.
pub(super) fn setup_screen<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, setup: &SetupView<'_>, hooks: &SheetHooks<S>) -> El {
    let c = &t.colors;
    let disabled = spec.selector.disabled;
    let name = &setup.tab.name;
    let hero = |title: String, detail: Option<String>| {
        let mut h = col()
            .role("status")
            .w_full()
            .items_center()
            .gap(4.0)
            .px(16.0)
            .pt(12.0)
            .pb(8.0)
            .child(row().size(56.0, 56.0).mb(8.0).center().radius(16.0).fill(c.foreground.alpha(0.08)).child((spec.glyph)(&setup.tab, 32.0)))
            .child(text(title).font(TITLE_LG).color(c.foreground).role("heading"));
        if let Some(d) = detail.filter(|d| !d.is_empty()) {
            h = h.child(text(d).font(TEXT_TOUCH).color(c.muted_foreground).align(rune::Align::Center).wrap());
        }
        h
    };
    let button = |label: String, key: &str, enabled: bool, act: Option<SelectorAct>| {
        let mut b = Button::new(label).variant(ButtonVariant::Default).size(ButtonSize::Touch).disabled(!enabled).build(t).key(format!("{KEY}-setup-{key}")).w_full();
        if let Some(act) = act.filter(|_| enabled) {
            b = b.on_press(send(hooks, SheetAct::Selector(act)));
        }
        b
    };
    let note = |words: String| row().w_full().justify_center().child(text(words).font(TEXT_TOUCH).color(c.muted_foreground).wrap());
    let (hero_el, actions) = match &setup.phase {
        SetupPhase::Confirm => {
            let mut a = col().w_full().gap(8.0).child(button(format!("Set up {name}"), "start", !disabled && setup.command.is_some(), Some(SelectorAct::SetupStart)));
            if let Some(command) = &setup.command {
                a = a.child(note(format!("Runs with {command} on this server.")));
            }
            (hero(format!("Set up {name}"), Some("Add it to this server's agents, then pick a model.".to_owned())), a)
        }
        SetupPhase::Saving => (hero(format!("Set up {name}"), None), button("Setting up…".to_owned(), "busy", false, None)),
        SetupPhase::Starting | SetupPhase::Ready => (hero(format!("Starting {name}"), Some("Reading its models.".to_owned())), button("Starting…".to_owned(), "busy", false, None)),
        SetupPhase::SignIn { error } => {
            let actions = match &setup.sign_in {
                Some(sign) => sign_in_actions(t, &format!("{KEY}-setup"), sign, disabled, SelectorAct::SetupRetry, &hooks.selector),
                None => button("Try again".to_owned(), "retry", !disabled, Some(SelectorAct::SetupRetry)),
            };
            (hero(format!("Sign in to {name}"), Some(error.detail.clone())), col().w_full().child(actions))
        }
        SetupPhase::Failed { title, detail } => (hero(title.clone(), Some(detail.clone())), button("Try again".to_owned(), "retry", !disabled, Some(SelectorAct::SetupRetry))),
    };
    let phase = match &setup.phase {
        SetupPhase::Confirm => "confirm",
        SetupPhase::Saving => "saving",
        SetupPhase::Starting => "starting",
        SetupPhase::Ready => "ready",
        SetupPhase::SignIn { .. } => "sign-in",
        SetupPhase::Failed { .. } => "failed",
    };
    col().key(format!("{KEY}-setup-{phase}")).w_full().gap(12.0).pb(8.0).child(hero_el).child(col().w_full().px(4.0).gap(8.0).child(actions))
}
