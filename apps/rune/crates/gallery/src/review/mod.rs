//! The review page: every finding of the foundations and primitives review, each as the live
//! component (or, for a value or a hand-drawn stand-in, what it was) next to the proposal this
//! page drew so it could be judged before the fix. Every case has since landed in `ui`, so a
//! left cell that draws the real component shows the fix. Colour is out of scope.

mod base;
mod foundations;
mod motion;
mod overlay;

#[cfg(test)]
mod tests;

use rune::{El, col, row, text};
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS, sans};
use ui::*;

use crate::Ctx;
use crate::sink::{header, section};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Breaks interaction or the accessibility floor.
    Blocking,
    /// A real craft problem.
    Should,
    /// Optional polish.
    Nit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// One right answer.
    Fix,
    /// Taste, or a project rule says otherwise.
    Yours,
}

/// One finding.
pub struct Case {
    pub title: &'static str,
    pub severity: Severity,
    pub call: Call,
    /// Where the code is (`ui/src/base/button.rs:98`), and whether React has it too.
    pub source: &'static str,
    pub problem: &'static str,
    pub fix: &'static str,
    pub before: fn(&Ctx) -> El,
    pub after: fn(&Ctx) -> El,
}

fn tag(t: &ui::Tokens, case: &Case) -> El {
    let (label, variant) = match case.severity {
        Severity::Blocking => ("Blocking", BadgeVariant::Destructive),
        Severity::Should => ("Should fix", BadgeVariant::Secondary),
        Severity::Nit => ("Nit", BadgeVariant::Outline),
    };
    let call = match case.call {
        Call::Fix => "One right answer",
        Call::Yours => "Your call",
    };
    row()
        .gap(8.0)
        .items_center()
        .child(Badge::new(label).variant(variant).build(t))
        .child(text(call).font(TEXT_XS).color(t.colors.muted_foreground))
}

fn column(c: &Ctx, label: &str, body: El) -> El {
    let t = c.t;
    col()
        .grow(1.0)
        .min_w(300.0)
        .gap(8.0)
        .child(text(label.to_owned()).font(MONO_XS).color(t.colors.muted_foreground))
        .child(col().w_full().min_h(96.0).padding(20.0).justify_center().radius(12.0).fill(t.colors.background).border(1.0, t.colors.border).child(body))
}

fn card(c: &Ctx, number: usize, case: &Case) -> El {
    let t = c.t;
    let k = &t.colors;
    col()
        .key(format!("review-case-{number}"))
        .w_full()
        .gap(14.0)
        .padding(20.0)
        .radius(12.0)
        .fill(k.card)
        .border(1.0, k.border)
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(10.0)
                .items_center()
                .child(text(format!("{number}")).font(MONO_XS).color(k.muted_foreground))
                .child(text(case.title).font(sans(14.0, 600.0, 20.0)).color(k.foreground).role("heading").grow(1.0).wrap())
                .child(tag(t, case)),
        )
        .child(text(case.source).font(MONO_XS).color(k.muted_foreground).wrap())
        .child(text(case.problem).font(TEXT_SM).color(k.secondary_foreground).wrap())
        .child(text(format!("Fix: {}", case.fix)).font(TEXT_SM).color(k.foreground).wrap())
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(16.0)
                .items_stretch()
                .child(column(c, "Live component · or the old value", (case.before)(c)))
                .child(column(c, "Proposal · as drawn before the fix", (case.after)(c))),
        )
}

fn group(c: &Ctx, start: usize, title: &str, about: &str, cases: &[Case]) -> El {
    let body = col().w_full().gap(20.0).children(cases.iter().enumerate().map(|(i, case)| card(c, start + i, case)));
    section(c.t, title, about, body)
}

pub fn page(c: &Ctx) -> El {
    let narrow = c.window.0 < 720.0;
    let groups: [(&str, &str, &[Case]); 4] = [
        ("Foundations", "Type, shape and elevation: the values every component reads.", foundations::CASES),
        ("Motion", "Durations, curves and springs, judged against docs/design/motion.md and the web client.", motion::CASES),
        ("Base components", "ui/src/base: controls, chips, text and layout parts.", base::CASES),
        ("Overlays", "ui/src/overlay: dialogs, menus, popovers, sheets and toasts.", overlay::CASES),
    ];
    let total: usize = groups.iter().map(|g| g.2.len()).sum();
    let mut page = col()
        .w_full()
        .max_w(1240.0)
        .padding(if narrow { 16.0 } else { 32.0 })
        .gap(48.0)
        .child(header(
            c,
            "Troupe on Rune · review",
            &format!("{total} cases grouping the 94 findings of three reviews of the foundations and primitives, colour aside. Every case is now fixed in ui. Where the left column draws the real component it shows the fix; where it is a value or a stand-in it still shows what was. The right column is the proposal as drawn before the fix. Turn on Touch in the header to see the coarse-pointer targets."),
        ));
    let mut start = 1;
    for (title, about, cases) in groups {
        page = page.child(group(c, start, title, about, cases));
        start += cases.len();
    }
    col().key("review").grow(1.0).min_w(0.0).h_full().scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
}
