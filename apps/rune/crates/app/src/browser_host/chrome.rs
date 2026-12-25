//! The pane's chrome around the screencast: the zoom pill and More menu of
//! the toolbar (`BrowserZoomControl`, `BrowserMoreMenu`), the find bar, the
//! in-pane consent strip (`BrowserConsentStrip`), the page's script dialog
//! drawn over the viewport, and the file chooser.

use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use model::browser::{
    BrowserDialogKind, MAX_BROWSER_ZOOM, MIN_BROWSER_ZOOM, ViewportOrientation, ViewportPreset,
    dialog_title, display_host, find_status, resolve_viewport_dimensions,
};
use rune::{El, Tx, col, icon, row, text, text_input};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::menu::{MENU_HIGHLIGHT, MENU_PICKED};
use ui::overlay::{Dialog, Menu, MenuItem, Popover};
use ui::type_::{MONO_XS, MONO_XS_MEDIUM, TEXT_BASE, TEXT_SM, TEXT_SM_SEMIBOLD, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use super::controls::{MORE_MENU_PREFIX, ZOOM_POPOVER_PREFIX, ZOOM_PRESETS};
use crate::State;

fn shortcut(letter: char) -> String {
    if rune::KeyPlatform::current() == rune::KeyPlatform::Mac {
        format!("⌘{letter}")
    } else {
        format!("Ctrl+{letter}")
    }
}

impl State {
    /// `BrowserZoomControl`: a pill with the page zoom, shown only off 100 %
    /// on the desktop viewport; it opens Reset, a stepper and presets.
    pub(super) fn browser_zoom_pill(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        layer: &mut Vec<El>,
    ) -> Option<El> {
        let tab = self.browser.session.tabs.get(tab_id)?;
        if (tab.zoom_factor - 1.0).abs() < 0.001
            || tab.viewport_preset != ViewportPreset::Desktop
            || self.browser_read_only(tab_id)
        {
            return None;
        }
        let c = &t.colors;
        let key = format!("{ZOOM_POPOVER_PREFIX}{tab_id}");
        let percent = (tab.zoom_factor * 100.0).round() as i64;
        let open_key = key.clone();
        // React's `rounded-full bg-control-fill shadow-control hover:bg-control-fill-hover`: the
        // secondary button as a pill, at the `xs` height (React's 22 px is off the button scale).
        let trigger = Button::new(format!("{percent}%"))
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .round()
            .leading(
                icon(if tab.zoom_factor > 1.0 { &i::ZOOM_IN } else { &i::ZOOM_OUT }, 12.0)
                    .color(c.secondary_foreground),
            )
            .build(t)
            .key(format!("browser-zoom-pill-{tab_id}"))
            .label(format!("Page zoom {percent}%"))
            .help("Adjust page zoom")
            .on_press(move |s: &mut State| s.overlays.open(open_key.clone()));
        let reset_id = tab_id.to_owned();
        let header = row()
            .w_full()
            .justify_between()
            .items_center()
            .child(text("Page zoom").font(TEXT_XS_MEDIUM).color(c.foreground))
            .child(
                Button::new("Reset")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .ink(c.secondary_foreground)
                    .build(t)
                    .key(format!("browser-zoom-reset-{tab_id}"))
                    .on_press(move |s: &mut State| s.browser_reset_zoom(&reset_id)),
            );
        let presets = row().w_full().gap(4.0).children(ZOOM_PRESETS.iter().map(|&preset| {
            let active = (tab.zoom_factor - preset).abs() < 0.01;
            let id = tab_id.to_owned();
            row()
                .key(format!("browser-zoom-preset-{}-{tab_id}", (preset * 100.0) as i64))
                .role("button")
                .grow(1.0)
                .h(26.0)
                .center()
                .radius(6.0)
                .fill(if active { c.foreground.alpha(MENU_PICKED) } else { c.foreground.alpha(0.0) })
                .hover(c.foreground.alpha(MENU_HIGHLIGHT))
                .press(c.foreground.alpha(MENU_PICKED))
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .child(
                    text(format!("{}%", (preset * 100.0).round() as i64))
                        .font(MONO_XS_MEDIUM)
                        .color(if active { c.foreground } else { c.muted_foreground }),
                )
                .on_press(move |s: &mut State| s.browser_set_zoom(&id, preset))
        }));
        let close_key = key.clone();
        Some(
            Popover::new(key, trigger)
                .label("Page zoom")
                .width(256.0)
                .padding(12.0)
                .open(self.overlays.is_open(&format!("{ZOOM_POPOVER_PREFIX}{tab_id}")))
                .on_close(move |s: &mut State| s.close(&close_key))
                .child(
                    col()
                        .w_full()
                        .gap(12.0)
                        .child(header)
                        .child(row().w_full().center().child(self.browser_zoom_stepper(t, tab_id, false)))
                        .child(presets),
                )
                .build(t, layer),
        )
    }

    /// `BrowserZoomStepper`: −, the percent (resets), +.
    pub(super) fn browser_zoom_stepper(&self, t: &'static Tokens, tab_id: &str, phone: bool) -> El {
        let zoom = self.browser.session.tabs.get(tab_id).map_or(1.0, |tb| tb.zoom_factor);
        let disabled = self.browser_read_only(tab_id);
        let size = if phone { ButtonSize::Touch } else { ButtonSize::IconXs };
        let (out_id, in_id, reset_id) = (tab_id.to_owned(), tab_id.to_owned(), tab_id.to_owned());
        let zoom_out = Button::icon_only(&i::MINUS, "Zoom out", size)
            .variant(ButtonVariant::Outline)
            .disabled(disabled || zoom <= MIN_BROWSER_ZOOM + 0.001)
            .build(t)
            .key(format!("browser-zoom-out-{tab_id}"))
            .on_press(move |s: &mut State| s.browser_step_zoom(&out_id, false));
        let zoom_in = Button::icon_only(&i::PLUS, "Zoom in", size)
            .variant(ButtonVariant::Outline)
            .disabled(disabled || zoom >= MAX_BROWSER_ZOOM - 0.001)
            .build(t)
            .key(format!("browser-zoom-in-{tab_id}"))
            .on_press(move |s: &mut State| s.browser_step_zoom(&in_id, true));
        // A ghost `xs` button; the floor width keeps the stepper still as the figure changes.
        let percent = Button::new(format!("{}%", (zoom * 100.0).round() as i64))
            .variant(ButtonVariant::Ghost)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .key(format!("browser-zoom-percent-{tab_id}"))
            .label("Reset zoom")
            .min_w(44.0)
            .on_press(move |s: &mut State| s.browser_reset_zoom(&reset_id));
        row()
            .gap(4.0)
            .items_center()
            .child(zoom_out)
            .child(percent)
            .child(zoom_in)
    }

    /// The responsive viewport toolbar shown while Tablet or Mobile is active.
    pub(super) fn browser_viewport_bar(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        phone: bool,
    ) -> Option<El> {
        let tab = self.browser.session.tabs.get(tab_id)?;
        if tab.viewport_preset == ViewportPreset::Desktop {
            return None;
        }
        let c = &t.colors;
        // React's bar is 38 px; the segmented track (28 px segments in a 3 px inset) needs 34.
        let target_h = if phone { 44.0 } else { 38.0 };
        const PRESETS: [ViewportPreset; 3] = [ViewportPreset::Desktop, ViewportPreset::Tablet, ViewportPreset::Mobile];
        let names = PRESETS.map(|p| p.label());
        let glyphs: [&'static rune::Icon; 3] = [&i::MONITOR, &i::TABLET, &i::SMARTPHONE];
        let active = PRESETS.iter().position(|p| *p == tab.viewport_preset).unwrap_or(0);
        let pick_id = tab_id.to_owned();
        let preset_row = ui::base::panel_styles::Segmented::new("Viewport preset", &names, active)
            .icons(&glyphs)
            .build(t, &format!("browser-viewport-{tab_id}"), false, move |s: &mut State, i: usize| {
                s.browser_set_viewport_preset(&pick_id, PRESETS[i]);
            });
        let dims = resolve_viewport_dimensions(
            tab.viewport_preset,
            tab.viewport_orientation,
            tab.custom_viewport_width,
        );
        let size = if let (Some(w), Some(h)) = (dims.target_width, dims.target_height) {
            format!("{w} × {h}")
        } else {
            "Auto".to_owned()
        };
        let rotate_id = tab_id.to_owned();
        // React's `bg-control-fill shadow-control hover:bg-control-fill-hover` rotate button; here
        // it also carries the dimensions as its label.
        let orientation = Button::new(size)
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .leading(icon(&i::ROTATE_CW, 12.0).color(c.muted_foreground))
            .build(t)
            .key(format!("browser-viewport-orientation-{tab_id}"))
            .label(format!(
                "Rotate viewport (currently {})",
                if tab.viewport_orientation == ViewportOrientation::Portrait {
                    "portrait"
                } else {
                    "landscape"
                }
            ))
            .help("Rotate portrait / landscape")
            .on_press(move |s: &mut State| s.browser_toggle_viewport_orientation(&rotate_id));
        Some(
            row()
                .key(format!("browser-viewport-bar-{tab_id}"))
                .w_full()
                .h(target_h)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .fill(c.background)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(preset_row)
                .child(orientation)
                .child(rune::el().grow(1.0))
                .child(self.browser_zoom_stepper(t, tab_id, phone)),
        )
    }

    /// `BrowserMoreMenu`: zoom, find, copy and open the address, hard reload.
    pub(super) fn browser_more_menu(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        phone: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let key = format!("{MORE_MENU_PREFIX}{tab_id}");
        let tab = self.browser.session.tabs.get(tab_id);
        let has_url = tab.is_some_and(|tb| !tb.url.is_empty());
        let read_only = self.browser_read_only(tab_id);
        let zoom = tab.map_or(1.0, |tb| tb.zoom_factor);
        let open_key = key.clone();
        let size = if phone { 44.0 } else { 26.0 };
        let trigger = ui::shell::rail_button(t, &i::MORE_HORIZONTAL, "More browser actions", size, 14.0, false)
            .key(format!("browser-more-button-{tab_id}"))
            .on_press(move |s: &mut State| s.overlays.open(open_key.clone()));
        let close_key = key.clone();
        let item = |label: &str, run: fn(&mut State, &str)| {
            let (id, k) = (tab_id.to_owned(), key.clone());
            MenuItem::new(label.to_owned()).on_select(move |s: &mut State| {
                s.close(&k);
                run(s, &id);
            })
        };
        let can_drive = has_url && !read_only;
        let mut menu = Menu::new(key.clone())
            .name("More browser actions")
            .width(240.0)
            .open(self.overlays.is_open(&key))
            .on_close(move |s: &mut State| s.close(&close_key))
            .label(format!("Zoom {}%", (zoom * 100.0).round() as i64))
            .item(
                item("Zoom in", |s, id| s.browser_step_zoom(id, true))
                    .icon(&i::ZOOM_IN)
                    .disabled(!can_drive || zoom >= MAX_BROWSER_ZOOM - 0.001),
            )
            .item(
                item("Zoom out", |s, id| s.browser_step_zoom(id, false))
                    .icon(&i::ZOOM_OUT)
                    .disabled(!can_drive || zoom <= MIN_BROWSER_ZOOM + 0.001),
            )
            .item(
                item("Reset zoom", |s, id| s.browser_reset_zoom(id))
                    .disabled(!can_drive || (zoom - 1.0).abs() < 0.001),
            )
            .separator()
            .item(
                item("Find in page…", |s, id| s.browser_open_find(id))
                    .icon(&i::SEARCH)
                    .shortcut(shortcut('F'))
                    .disabled(!can_drive),
            )
            .separator()
            .item(
                item("Copy address", |s, id| {
                    if let Some(url) = s.browser.session.tabs.get(id).map(|t| t.url.clone()) {
                        s.browser.pending_copy.push(url);
                    }
                })
                .disabled(!has_url),
            )
            .item(
                item("Open in default browser", |s, id| {
                    if let Some(url) = s.browser.session.tabs.get(id).map(|t| t.url.clone()) {
                        s.browser.pending_open_url.push(url);
                    }
                })
                .icon(&i::EXTERNAL_LINK)
                .disabled(!has_url),
            )
            .separator();
        // React offers the debug console in dev builds only, and a release
        // server refuses `browser_tab_debug_eval`.
        if cfg!(debug_assertions) {
            menu = menu.item(
                item("Debug console", |s, id| s.browser_toggle_debug_console(id))
                    .icon(&i::BUG)
                    .disabled(!can_drive),
            );
        }
        menu.item(
            item("Hard reload", |s, id| s.browser_history(id, "hardReload"))
                .icon(&i::REFRESH_CW)
                .shortcut(if rune::KeyPlatform::current() == rune::KeyPlatform::Mac {
                    "⇧⌘R".to_owned()
                } else {
                    "Ctrl+Shift+R".to_owned()
                })
                .disabled(!can_drive),
        )
        .build(t, layer, trigger)
    }

    /// The find bar under the toolbar: query, `n/m`, previous, next, close.
    /// Return finds the next match, Shift+Return the previous, Escape closes.
    pub(super) fn browser_find_bar(&self, t: &'static Tokens, tab_id: &str, phone: bool) -> Option<El> {
        let find = self.browser.panes.get(tab_id)?.find.as_ref()?;
        let c = &t.colors;
        let (edit_id, submit_id, key_id) = (tab_id.to_owned(), tab_id.to_owned(), tab_id.to_owned());
        let (prev_id, next_id, close_id) = (tab_id.to_owned(), tab_id.to_owned(), tab_id.to_owned());
        let input = text_input(&find.edit, if ui::pointer::coarse() { TEXT_BASE } else { TEXT_XS })
            .single_line()
            .align_y(rune::Align::Center)
            .key(format!("browser-find-input-{tab_id}"))
            .role("searchbox")
            .label("Find in page")
            .placeholder("Find in page".to_owned(), c.muted_foreground)
            .color(c.foreground)
            .grow(1.0)
            .min_w(0.0)
            .px(8.0)
            .py(4.0)
            .radius(6.0)
            .fill(c.secondary.alpha(0.5))
            .autofocus()
            .on_submit(move |s: &mut State, tx: &mut Tx| {
                let backward = tx.mods().shift;
                s.browser_find(&submit_id, backward);
            })
            .on_edit_menu(move |s: &mut State| {
                let rt = s.browser.panes.get_mut(&edit_id).expect("browser pane");
                &mut rt.find.get_or_insert_with(Default::default).edit
            });
        let status = find_status(find.current, find.total, find.searched);
        let size = if phone { ButtonSize::Touch } else { ButtonSize::IconXs };
        let nav = |glyph: &'static rune::Icon, label: &str, k: String| {
            Button::icon_only(glyph, label, size)
                .variant(ButtonVariant::Ghost)
                .disabled(find.edit.text.is_empty())
                .build(t)
                .key(k)
        };
        let prev = nav(&i::CHEVRON_UP, "Previous match", format!("browser-find-prev-{tab_id}"))
            .on_press(move |s: &mut State| s.browser_find(&prev_id, true));
        let next = nav(&i::CHEVRON_DOWN, "Next match", format!("browser-find-next-{tab_id}"))
            .on_press(move |s: &mut State| s.browser_find(&next_id, false));
        let close = Button::icon_only(&i::X, "Close find bar", size)
            .variant(ButtonVariant::Ghost)
            .build(t)
            .key(format!("browser-find-close-{tab_id}"))
            .on_press(move |s: &mut State| s.browser_close_find(&close_id));
        Some(
            row()
                .key(format!("browser-find-{tab_id}"))
                .role("search")
                .w_full()
                .h(if phone { 52.0 } else { 36.0 })
                .px(8.0)
                .gap(6.0)
                .items_center()
                .fill(c.background)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .on_key(move |s: &mut State, key: &rune::KeyEvent, _tx: &mut Tx| {
                    if key.key == rune::Key::Escape {
                        s.browser_close_find(&key_id);
                        return true;
                    }
                    false
                })
                .child(icon(&i::SEARCH, 13.0).color(c.muted_foreground))
                .child(input)
                .child(
                    text(status)
                        .key(format!("browser-find-status-{tab_id}"))
                        .font(MONO_XS)
                        .color(c.muted_foreground),
                )
                .child(prev)
                .child(next)
                .child(close),
        )
    }

    /// `BrowserConsentStrip`: the hosted consent ticket docked between the
    /// toolbar and the page. Only host fields show; the answers arm a moment
    /// after the strip appears.
    pub(super) fn browser_consent_strip(&self, t: &'static Tokens, tab_id: &str, phone: bool) -> Option<El> {
        let (host_tab, ticket) = self.browser_consent_host()?;
        if host_tab != tab_id {
            return None;
        }
        let c = &t.colors;
        let s_of = |k: &str| ticket.get(k).and_then(Value::as_str).unwrap_or_default();
        let request = s_of("requestId").to_owned();
        let action = ticket.get("action").and_then(Value::as_str).unwrap_or("navigate");
        let file = s_of("targetKind") == "file";
        let origin = s_of("origin");
        let target_url = s_of("targetUrl");
        let bytes = ticket
            .get("targetUrlBytes")
            .and_then(Value::as_u64)
            .unwrap_or(target_url.len() as u64);
        let address = if bytes as usize > target_url.chars().count() {
            format!("{target_url} ({bytes} bytes)")
        } else {
            target_url.to_owned()
        };
        let session = s_of("sessionId").to_owned();
        let agent = self
            .shown_agent_name(&crate::composer::Host::Chat(session))
            .unwrap_or_else(|| "The agent".to_owned());
        let profile = if s_of("profile") == "ephemeral" {
            "Ephemeral profile, discarded when the session ends"
        } else {
            "Global agent profile, shared across all projects"
        };
        let title = ui::chat::consent::title(action, file);
        let small = TEXT_XS;
        let mut facts = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                row()
                    .gap(6.0)
                    .items_center()
                    .flex_wrap()
                    .child(text(title).font(TEXT_XS_MEDIUM).color(c.foreground))
                    .child(
                        row()
                            .h(20.0)
                            .px(8.0)
                            .items_center()
                            .radius(10.0)
                            .fill(c.primary.alpha(0.15))
                            .child(text(profile).font(TEXT_XS_MEDIUM).color(c.primary)),
                    ),
            )
            .child(
                text(ui::chat::consent::summary(&agent, action, origin, file))
                    .font(small)
                    .color(c.muted_foreground)
                    .wrap(),
            );
        if file {
            let name = ticket.get("fileName").and_then(Value::as_str).unwrap_or(origin);
            facts = facts.child(text(format!("File: {name}")).font(TEXT_XS_MEDIUM).color(c.foreground).wrap_anywhere());
        }
        facts = facts.child(
            text(address)
                .font(MONO_XS)
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        );
        if let Some(f) = ticket.get("file") {
            let line = format!(
                "File: {} ({} bytes)",
                f.get("name").and_then(Value::as_str).unwrap_or_default(),
                f.get("bytes").and_then(Value::as_u64).unwrap_or(0)
            );
            facts = facts.child(text(line).font(small).color(c.foreground).single_line().truncate());
        }
        if let Some(said) = ticket.get("element").and_then(Value::as_str) {
            facts = facts.child(
                text(format!("Agent says: \u{201c}{said}\u{201d}"))
                    .font(small)
                    .color(c.muted_foreground)
                    .single_line()
                    .truncate(),
            );
        }
        let armed = self.consent_drawn(crate::consent_host::Surface::Strip, &request);
        let options: Vec<String> = ticket
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|o| o.as_str().map(str::to_owned))
            .collect();
        let buttons: Vec<El> = options
            .iter()
            .map(|option| {
                let variant = match option.as_str() {
                    "deny" => ButtonVariant::Ghost,
                    "allow_session" => ButtonVariant::Default,
                    _ => ButtonVariant::Outline,
                };
                let (request, opt) = (request.clone(), option.clone());
                Button::new(ui::chat::consent::option_label(option, action, file))
                    .variant(variant)
                    .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                    .disabled(!armed)
                    .build(t)
                    .key(format!("browser-consent-strip-{option}"))
                    .on_press(move |s: &mut State| s.browser_consent_answer(crate::consent_host::Surface::Strip, request.clone(), opt.clone()))
            })
            .collect();
        let body = if phone {
            col()
                .w_full()
                .gap(8.0)
                .child(facts)
                .child(row().w_full().gap(8.0).flex_wrap().children(buttons))
        } else {
            row().w_full().gap(8.0).items_center().child(facts).children(buttons)
        };
        Some(
            col()
                .key(format!("browser-consent-strip-{tab_id}"))
                .role("alert")
                .label(title)
                .w_full()
                .px(12.0)
                .py(6.0)
                .fill(c.card)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(body),
        )
    }

    /// The page's script dialog, modal over this tab's viewport only, the
    /// way a browser shows a tab-modal dialog. An agent's tab shows what the
    /// page asked; the agent answers it.
    pub(crate) fn browser_dialog_overlay(&self, t: &'static Tokens, tab_id: &str, phone: bool) -> Option<El> {
        let tab = self.browser.session.tabs.get(tab_id)?;
        let dialog = tab.dialog.as_ref()?;
        let rt = self.browser.panes.get(tab_id)?;
        let c = &t.colors;
        let read_only = self.browser_read_only(tab_id);
        let title = dialog_title(dialog.kind, &display_host(&tab.url));
        let message = if dialog.kind == BrowserDialogKind::BeforeUnload && dialog.message.is_empty() {
            "Changes you made may not be saved.".to_owned()
        } else {
            dialog.message.clone()
        };
        let mut card = col()
            .key(format!("browser-dialog-{tab_id}"))
            .role("alertdialog")
            .label(title.clone())
            .w_full()
            .max_w(if phone { 360.0 } else { 420.0 })
            .padding(17.0)
            .gap(12.0)
            .radius(12.0)
            .fill(c.card)
            .border(1.0, c.border)
            .child(text(title).font(TEXT_SM_SEMIBOLD).color(c.foreground).wrap_anywhere())
            .child(
                col()
                    .w_full()
                    .max_h(240.0)
                    .scroll(rune::ScrollSpec { stick_bottom: false })
                    .child(text(message).font(TEXT_SM).color(c.foreground).wrap_anywhere())
                    .thin_bar(t),
            );
        let size = if phone { ButtonSize::Touch } else { ButtonSize::Sm };
        if read_only {
            card = card.child(
                text("The agent driving this tab will answer it. Stop the agent to answer it yourself.")
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .wrap(),
            );
        } else {
            if dialog.kind == BrowserDialogKind::Prompt {
                let (edit_id, submit_id) = (tab_id.to_owned(), tab_id.to_owned());
                card = card.child(
                    text_input(&rt.prompt_edit, if ui::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
                        .single_line()
                        .align_y(rune::Align::Center)
                        .key(format!("browser-dialog-input-{tab_id}"))
                        .role("textbox")
                        .label("Answer")
                        .color(c.foreground)
                        .w_full()
                        .px(8.0)
                        .py(6.0)
                        .radius(6.0)
                        .border(1.0, c.border)
                        .autofocus()
                        .on_submit(move |s: &mut State, _tx: &mut Tx| s.browser_answer_dialog(&submit_id, true))
                        .on_edit_menu(move |s: &mut State| {
                            &mut s.browser.panes.get_mut(&edit_id).expect("browser pane").prompt_edit
                        }),
                );
            }
            let (ok_id, cancel_id) = (tab_id.to_owned(), tab_id.to_owned());
            let (ok_label, cancel_label) = match dialog.kind {
                BrowserDialogKind::BeforeUnload => ("Leave", "Stay"),
                _ => ("OK", "Cancel"),
            };
            let mut ok = Button::new(ok_label).size(size).build(t).key(format!("browser-dialog-ok-{tab_id}"));
            if dialog.kind != BrowserDialogKind::Prompt {
                ok = ok.autofocus();
            }
            let ok = ok.on_press(move |s: &mut State| s.browser_answer_dialog(&ok_id, true));
            let mut footer = row().w_full().justify_end().gap(8.0);
            if dialog.kind != BrowserDialogKind::Alert {
                footer = footer.child(
                    Button::new(cancel_label)
                        .variant(ButtonVariant::Outline)
                        .size(size)
                        .build(t)
                        .key(format!("browser-dialog-cancel-{tab_id}"))
                        .on_press(move |s: &mut State| s.browser_answer_dialog(&cancel_id, false)),
                );
            }
            card = card.child(footer.child(ok));
        }
        let esc_id = tab_id.to_owned();
        let kind = dialog.kind;
        Some(
            col()
                .key(format!("browser-dialog-layer-{tab_id}"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .padding(16.0)
                .center()
                .fill(c.overlay.alpha(0.5))
                .on_key(move |s: &mut State, key: &rune::KeyEvent, _tx: &mut Tx| {
                    if key.key == rune::Key::Escape {
                        // Escape answers like the page's own Cancel; an alert has only OK.
                        s.browser_answer_dialog(&esc_id, kind == BrowserDialogKind::Alert);
                        return true;
                    }
                    false
                })
                .child(ui::paint::shadows(card, &t.shadows.elevation_lg)),
        )
    }

    /// The file chooser the context menu opened: project files for the
    /// page's file input, typed relative to the project.
    pub(super) fn browser_file_pick_dialog(&self, t: &'static Tokens, layer: &mut Vec<El>) {
        let Some((tab_id, rt)) = self.browser.panes.iter().find(|(_, rt)| rt.file_pick.is_some()) else {
            return;
        };
        let Some(pick) = rt.file_pick.as_ref() else { return };
        let c = &t.colors;
        let root = self.browser_project_root(tab_id).unwrap_or_default();
        let (edit_id, submit_id, ok_id, cancel_id, close_id) =
            (tab_id.clone(), tab_id.clone(), tab_id.clone(), tab_id.clone(), tab_id.clone());
        let input = text_input(&pick.edit, if ui::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
            .single_line()
            .align_y(rune::Align::Center)
            .key("browser-file-pick-input")
            .role("textbox")
            .label("Files")
            .placeholder("docs/report.pdf, images/logo.png".to_owned(), c.muted_foreground)
            .color(c.foreground)
            .w_full()
            .px(8.0)
            .py(6.0)
            .radius(6.0)
            .border(1.0, c.border)
            .autofocus()
            .on_submit(move |s: &mut State, _tx: &mut Tx| s.browser_submit_file_pick(&submit_id))
            .on_edit_menu(move |s: &mut State| {
                let rt = s.browser.panes.get_mut(&edit_id).expect("browser pane");
                &mut rt.file_pick.as_mut().expect("file chooser open").edit
            });
        let cancel = Button::new("Cancel")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .build(t)
            .key("browser-file-pick-cancel")
            .on_press(move |s: &mut State| s.browser_cancel_file_pick(&cancel_id));
        let choose = Button::new("Choose")
            .size(ButtonSize::Sm)
            .disabled(pick.edit.text.trim().is_empty())
            .build(t)
            .key("browser-file-pick-choose")
            .on_press(move |s: &mut State| s.browser_submit_file_pick(&ok_id));
        let mut dialog = Dialog::new("browser-file-pick", "Choose files to upload")
            .description("Name files inside this project, separated by commas.")
            .width(440.0)
            .child(input);
        if !root.is_empty() {
            dialog = dialog.child(
                text(format!("Relative to {root}"))
                    .font(MONO_XS)
                    .color(c.muted_foreground)
                    .wrap_anywhere(),
            );
        }
        dialog
            .footer(cancel)
            .footer(choose)
            .open(true)
            .on_close(move |s: &mut State| s.browser_cancel_file_pick(&close_id))
            .build(t, layer);
    }
}
