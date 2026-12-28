//! The page debug console drawer opened from the browser's More menu.

use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use rune::{El, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;
use ui::type_::{MONO_XS, MONO_XS_MEDIUM, TEXT_XS, TEXT_XS_SEMIBOLD};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

impl State {
    /// Renders the expression console for one hosted browser page.
    pub(super) fn browser_debug_console(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        phone: bool,
    ) -> Option<El> {
        let rt = self.browser.panes.get(tab_id)?;
        if !rt.debug_open {
            return None;
        }
        let c = &t.colors;
        let edit_id = tab_id.to_owned();
        let submit_id = tab_id.to_owned();
        let close_id = tab_id.to_owned();
        let input = text_input(&rt.debug_edit, if ui::pointer::coarse() { ui::type_::mono(16.0, 400.0, 24.0) } else { MONO_XS })
            .single_line()
            .align_y(rune::Align::Center)
            .key(format!("browser-debug-input-{tab_id}"))
            .role("textbox")
            .label("Debug console expression")
            .placeholder(
                "Evaluate JavaScript in the page…".to_owned(),
                c.muted_foreground,
            )
            .color(c.foreground)
            .grow(1.0)
            .min_w(0.0)
            .px(8.0)
            .py(4.0)
            .radius(6.0)
            .fill(c.secondary.alpha(0.5))
            .on_submit(move |s: &mut State, _tx: &mut Tx| s.browser_eval_debug(&submit_id))
            .on_edit_menu(move |s: &mut State| {
                let rt = s.browser.panes.get_mut(&edit_id).expect("browser pane");
                &mut rt.debug_edit
            });
        let mut entries = col().w_full().gap(2.0).padding(4.0);
        for (idx, (input_row, ok, body)) in rt.debug_entries.iter().enumerate() {
            let color = if *input_row {
                c.muted_foreground
            } else if *ok {
                c.foreground
            } else {
                c.destructive
            };
            entries = entries.child(
                row()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text(if *input_row { "›" } else { "←" })
                            .font(MONO_XS_MEDIUM)
                            .color(c.muted_foreground),
                    )
                    .child(
                        text(body.clone())
                            .key(format!("browser-debug-entry-{idx}-{tab_id}"))
                            .font(MONO_XS)
                            .color(color)
                            .w_full()
                            .min_w(0.0),
                    ),
            );
        }
        if rt.debug_entries.is_empty() {
            entries = entries.child(
                text("Run JavaScript against the visible page. Results stay local to this console drawer.")
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
            );
        }
        let close = Button::icon_only(
            &i::X,
            "Close debug console",
            if phone {
                ButtonSize::Touch
            } else {
                ButtonSize::IconXs
            },
        )
        .variant(ButtonVariant::Ghost)
        .build(t)
        .key(format!("browser-debug-close-{tab_id}"))
        .on_press(move |s: &mut State| s.browser_toggle_debug_console(&close_id));
        Some(
            col()
                .key(format!("browser-debug-console-{tab_id}"))
                .w_full()
                .h(if phone { 220.0 } else { 180.0 })
                .fill(c.background)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                .child(
                    row()
                        .w_full()
                        .h(if phone { 44.0 } else { 34.0 })
                        .px(8.0)
                        .gap(6.0)
                        .items_center()
                        .child(icon(&i::BUG, 12.0).color(c.muted_foreground))
                        .child(
                            text("Debug console")
                                .font(TEXT_XS_SEMIBOLD)
                                .color(c.foreground),
                        )
                        .child(rune::el().grow(1.0))
                        .child(close),
                )
                .child(
                    col()
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(rune::ScrollSpec { stick_bottom: true })
                        .child(entries)
                        .thin_bar(t),
                )
                .child(row().w_full().px(8.0).pb(6.0).child(input)),
        )
    }
}
