//! Settings, About on the desktop (`settings_about`): the version card (`VersionCard`: "Troupe vX", the status
//! line, one action and the band under it) and the Updates group (`UpdatesGroup`: the release
//! channel, with Stable shown disabled until Stable Rune builds exist, and the Nightly notice).

use model::updater::{self, Action, CHANNELS, Card, Dot, STABLE_HINT};
use rune::{El, Tx, col, el, row, text};
use theme::Tokens;
use ui::settings::{Tone, card, described, segmented, setting, switch_row, toned_notice};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::updater::UpdaterHooks;

/// The card's model for the state now.
pub fn card_model(s: &State) -> Card {
    let checked = s.updater.last_checked.map(|at| {
        model::automations::format::format_date_time(
            at,
            crate::ids::now_ms(),
            crate::automations_view::offset_min(),
        )
    });
    updater::card(&s.updater, s.update_channel(), checked.as_deref())
}

fn action_button(t: &'static Tokens, b: &updater::Button) -> El {
    let c = &t.colors;
    let busy = b.action == Action::Busy;
    let mut button = Button::new(b.label)
        .variant(if b.primary {
            ButtonVariant::Default
        } else {
            ButtonVariant::Secondary
        })
        .size(ButtonSize::Xs)
        .disabled(busy);
    if busy {
        button = button.leading(
            ui::base::Spinner::new()
                .size(12.0)
                .decorative()
                .build(c.muted_foreground, false),
        );
    }
    let action = b.action;
    let el = button.build(t).key("check-updates-button").min_w(144.0);
    if busy {
        return el;
    }
    el.on_press_tx(move |s: &mut State, tx: &mut Tx| match action {
        Action::Check => s.updater_check(false),
        Action::Download => s.updater_download(),
        Action::Install => s.updater_install(tx),
        Action::Retry(step) => s.updater_retry(step, tx),
        Action::Busy => {}
    })
}

/// A progress bar (`ProgressBar`): a 4 px track with the done part filled.
fn progress(t: &Tokens, percent: u8) -> El {
    let c = &t.colors;
    let done = f32::from(percent.clamp(1, 100));
    row()
        .key("download-progress")
        .role("progressbar")
        .label(format!("{percent}% complete"))
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(c.muted)
        .clip_rounded(2.0)
        .child(el().key("done").h_full().grow(done).fill(c.primary))
        .child(el().key("rest").h_full().grow(100.0 - done))
}

/// `VersionCard`.
pub fn version_card(s: &State, t: &'static Tokens, hooks: &UpdaterHooks) -> El {
    let c = &t.colors;
    let m = card_model(s);
    let mut status = row()
        .key("status")
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .role("status");
    if let Some(dot) = m.dot {
        let fill = match dot {
            Dot::Primary => c.primary,
            Dot::Success => c.success,
            Dot::Danger => c.destructive,
        };
        status = status.child(
            el().key("dot")
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(fill)
                .a11y_hidden(),
        );
    }
    let ink = if m.line_is_problem {
        c.destructive
    } else if m.dot.is_some() && !m.line.starts_with("Up to date") {
        c.foreground
    } else {
        c.muted_foreground
    };
    status = status.child(
        text(m.line.clone())
            .font(sans(12.0, 400.0, 16.0))
            .color(ink)
            .single_line(),
    );
    let title = row()
        .key("title")
        .gap(6.0)
        .items_end()
        .child(
            text("Troupe")
                .font(sans(14.0, 500.0, 20.0))
                .color(c.foreground),
        )
        .child(
            text(format!("v{}", (hooks.version)()))
                .key("app-version")
                .font(ui::type_::mono(12.0, 400.0, 16.0))
                .color(c.secondary_foreground),
        );
    let mut head = row()
        .key("version-row")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .items_center()
        .child(crate::settings_about::mark(t))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(title)
                .child(status),
        );
    if let Some(b) = &m.button {
        head = head.child(action_button(t, b));
    }
    let mut out = col()
        .key("check-updates")
        .w_full()
        .items_stretch()
        .child(head);
    if !m.band.is_empty() || m.progress.is_some() {
        let mut band = col()
            .key("band")
            .w_full()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .border_sides([0.5, 0.0, 0.0, 0.0], c.border);
        if m.danger {
            band = band.fill(c.destructive.alpha(0.08));
        }
        for (i, line) in m.band.iter().enumerate() {
            let (font, ink) = if m.danger && i == 0 {
                (sans(12.0, 400.0, 16.0), c.foreground)
            } else if m.danger {
                (ui::type_::mono(12.0, 400.0, 16.0), c.muted_foreground)
            } else {
                (sans(12.0, 400.0, 16.0), c.muted_foreground)
            };
            band = band.child(
                text(line.clone())
                    .font(font)
                    .color(ink)
                    .wrap()
                    .key(format!("band-{i}")),
            );
        }
        if let Some(p) = m.progress {
            band = band.child(progress(t, p));
        }
        out = out.child(band);
    }
    described(
        t,
        "version",
        "Version",
        "Current build and update status.",
        vec![],
        vec![card(t, "version-card", vec![out])],
    )
}

/// `UpdatesGroup`: the release channel, then the Nightly notice.
pub fn updates_group(s: &State, t: &'static Tokens) -> El {
    let current = s.update_channel();
    let chosen = CHANNELS
        .iter()
        .position(|r| r.channel == current)
        .unwrap_or(1);
    let busy = matches!(s.updater.phase, updater::Phase::Checking);
    let options: Vec<(&str, Option<usize>)> = CHANNELS.iter().map(|r| (r.label, None)).collect();
    let control = segmented(
        t,
        "release-channel",
        "Release channel",
        &options,
        chosen,
        false,
        move |i, e| {
            let row = CHANNELS[i];
            if !row.channel.selectable() || busy {
                return e
                    .disabled(true)
                    .opacity(0.5)
                    .label(if row.channel.selectable() {
                        row.label.to_owned()
                    } else {
                        format!("{} ({STABLE_HINT})", row.label)
                    });
            }
            e.on_press(move |s: &mut State| s.set_update_channel(row.channel))
        },
    );
    let description = format!("{} {STABLE_HINT}.", current.row().description);
    let channel_row = setting(
        t,
        "release-channel-row",
        "Release channel",
        &description,
        Some(control),
    );
    let mut content = vec![card(
        t,
        "updates-card",
        vec![channel_row, automatic_switch(s, t)],
    )];
    if current == updater::Channel::Nightly {
        content.push(toned_notice(
            t,
            "nightly-notice",
            Tone::Warning,
            updater::NIGHTLY_NOTICE,
        ));
    }
    described(
        t,
        "updates",
        "Updates",
        "Release channel and automatic update checks.",
        vec![],
        content,
    )
}

/// The switch on its own, for a desktop build that has no updater yet. The same row sits in
/// [`updates_group`] when the updater is installed.
pub fn automatic_group(s: &State, t: &'static Tokens) -> El {
    described(
        t,
        "updates",
        "Updates",
        "Release channel and automatic update checks.",
        vec![],
        vec![card(t, "updates-card", vec![automatic_switch(s, t)])],
    )
}

fn automatic_switch(s: &State, t: &'static Tokens) -> El {
    let on = s.automatic_checks_on();
    switch_row(
        t,
        "auto-update",
        "Check for updates automatically",
        "Troupe checks for a new version from time to time.",
        on,
        move |e| e.on_press(move |s: &mut State| s.set_automatic_checks(!on)),
    )
}
