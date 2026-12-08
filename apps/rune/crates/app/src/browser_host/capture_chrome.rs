//! The screenshot menu and annotation toolbar in the browser pane chrome.

use model::browser::{AnnotateTool, RulerAxis, copyable_ruler_guides};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem, Popover};
use ui::type_::{mono, sans};

use crate::State;

const SCREENSHOT_MENU_PREFIX: &str = "browser-screenshot-menu-";
const RULER_MENU_PREFIX: &str = "browser-ruler-menu-";
const QUEUE_POPOVER_PREFIX: &str = "browser-annotation-queue-";

fn shortcut(letter: char) -> String {
    if rune::KeyPlatform::current() == rune::KeyPlatform::Mac {
        format!("⇧⌘{letter}")
    } else {
        format!("Ctrl+Shift+{letter}")
    }
}

fn small_button(
    t: &'static Tokens,
    glyph: &'static rune::Icon,
    label: &str,
    key: String,
    active: bool,
) -> El {
    let c = &t.colors;
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(28.0)
        .px(7.0)
        .gap(4.0)
        .items_center()
        .radius(7.0)
        .fill(if active {
            c.secondary
        } else {
            c.background.alpha(0.0)
        })
        .child(icon(glyph, 12.0).color(if active {
            c.foreground
        } else {
            c.muted_foreground
        }))
        .child(text(label).font(sans(12.0, 500.0, 16.0)).color(if active {
            c.foreground
        } else {
            c.muted_foreground
        }))
}

impl State {
    /// Runs the annotate-mode letter shortcut `key` (C comment, R rectangle,
    /// M ruler, P pause, H hide pins outside ruler mode) and reports whether it was one. React
    /// skips them when a modifier is held or the focused target is an input,
    /// textarea or editable region. Rune sees page focus only through the
    /// overlay's outbox reports, so a letter is a shortcut only once a report
    /// for the current focus says nothing there takes text (the overlay's
    /// own comment field counts as text); otherwise it reaches the page.
    pub(crate) fn browser_annotate_letter(&mut self, tab_id: &str, key: &rune::KeyEvent) -> bool {
        let annotating = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|tab| tab.annotate_mode);
        let page_idle = self
            .browser
            .panes
            .get(tab_id)
            .is_some_and(|rt| rt.page_takes_text == Some(false));
        if !annotating || !page_idle || key.mods.cmd || key.mods.ctrl || key.mods.alt {
            return false;
        }
        let rune::Key::Text(typed) = &key.key else {
            return false;
        };
        let ruler = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|tab| tab.annotate_tool == AnnotateTool::Ruler);
        // In ruler mode the page overlay owns H and V: its window keydown adds
        // a horizontal or vertical guide (agentation-toolbar entry.tsx), so the
        // key reaches the page instead of hiding pins.
        if ruler && matches!(typed.as_str(), "h" | "H" | "v" | "V") {
            return false;
        }
        match typed.as_str() {
            "c" | "C" => self.browser_select_annotation_tool(tab_id, AnnotateTool::Comment),
            "r" | "R" => self.browser_select_annotation_tool(tab_id, AnnotateTool::Rectangle),
            "m" | "M" => self.browser_select_annotation_tool(tab_id, AnnotateTool::Ruler),
            "p" | "P" => self.browser_toggle_annotation_pause(tab_id),
            "h" | "H" => self.browser_toggle_pins_hidden(tab_id),
            _ => return false,
        }
        true
    }

    /// `Screenshot` popover: area capture and visible-viewport capture.
    pub(super) fn browser_capture_menu(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        phone: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let key = format!("{SCREENSHOT_MENU_PREFIX}{tab_id}");
        let c = &t.colors;
        let has_url = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|tab| !tab.url.trim().is_empty());
        let size = if phone { 44.0 } else { 28.0 };
        let open_key = key.clone();
        let trigger = row()
            .key(format!("browser-screenshot-button-{tab_id}"))
            .role("button")
            .label("Screenshot options")
            .w(size)
            .h(size)
            .center()
            .gap(0.0)
            .radius(7.0)
            .opacity(if has_url { 1.0 } else { 0.4 })
            .focusable(has_url)
            .child(icon(&i::CAMERA, 14.0).color(c.muted_foreground))
            .child(icon(&i::CHEVRON_DOWN, 9.0).color(c.muted_foreground))
            .on_press(move |s: &mut State| {
                if has_url {
                    s.overlays.open(open_key.clone());
                }
            });
        let close_key = key.clone();
        let item = |label: &str, shortcut: String, run: fn(&mut State, &str)| {
            let (id, close) = (tab_id.to_owned(), key.clone());
            MenuItem::new(label.to_owned())
                .shortcut(shortcut)
                .disabled(!has_url)
                .on_select(move |s: &mut State| {
                    s.close(&close);
                    run(s, &id);
                })
        };
        Menu::new(key.clone())
            .name("Screenshot options")
            .width(224.0)
            .open(self.overlays.is_open(&key))
            .on_close(move |s: &mut State| s.close(&close_key))
            .item(
                item("Screenshot area", shortcut('A'), |s, id| {
                    s.browser_capture_area(id)
                })
                .icon(&i::CROP),
            )
            .item(
                item("Screenshot visible", shortcut('S'), |s, id| {
                    s.browser_capture_visible(id)
                })
                .icon(&i::MONITOR),
            )
            .build(t, layer, trigger)
    }

    fn annotation_tool_button(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        tool: AnnotateTool,
        glyph: &'static rune::Icon,
        label: &str,
        key: String,
    ) -> El {
        let active = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|tab| tab.annotate_tool == tool);
        let id = tab_id.to_owned();
        small_button(t, glyph, label, key, active).on_press(move |s: &mut State| {
            s.browser_select_annotation_tool(&id, tool);
        })
    }

    fn ruler_menu(&self, t: &'static Tokens, tab_id: &str, layer: &mut Vec<El>) -> El {
        let key = format!("{RULER_MENU_PREFIX}{tab_id}");
        let tab = self.browser.session.tabs.get(tab_id);
        let active = tab.is_some_and(|tab| tab.annotate_tool == AnnotateTool::Ruler);
        let axis = tab.map_or(RulerAxis::Vertical, |tab| tab.ruler_axis);
        let open_key = key.clone();
        let trigger = small_button(
            t,
            &i::RULER,
            "Ruler",
            format!("browser-annotation-ruler-{tab_id}"),
            active,
        )
        .on_press(move |s: &mut State| s.overlays.open(open_key.clone()));
        let close_key = key.clone();
        let item = |item_axis: RulerAxis, label: &str| {
            let (id, close) = (tab_id.to_owned(), key.clone());
            MenuItem::new(label.to_owned())
                .checked(active && item_axis == axis)
                .on_select(move |s: &mut State| {
                    s.close(&close);
                    s.browser_select_ruler_axis(&id, item_axis);
                })
        };
        Menu::new(key.clone())
            .name("Ruler orientation")
            .width(192.0)
            .open(self.overlays.is_open(&key))
            .on_close(move |s: &mut State| s.close(&close_key))
            .item(item(RulerAxis::Vertical, "Vertical ruler").icon(&i::RULER))
            .item(item(RulerAxis::Horizontal, "Horizontal ruler").icon(&i::RULER))
            .build(t, layer, trigger)
    }

    fn annotation_queue(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        layer: &mut Vec<El>,
        count: usize,
    ) -> El {
        let key = format!("{QUEUE_POPOVER_PREFIX}{tab_id}");
        let c = &t.colors;
        let open_key = key.clone();
        let trigger = row()
            .key(format!("browser-annotation-count-{tab_id}"))
            .role("button")
            .label(format!("View {count} pending annotations"))
            .h(28.0)
            .px(8.0)
            .gap(4.0)
            .items_center()
            .radius(7.0)
            .fill(c.secondary)
            .child(
                text(count.to_string())
                    .font(mono(12.0, 500.0, 16.0))
                    .color(c.foreground),
            )
            .child(icon(&i::CHEVRON_DOWN, 10.0).color(c.muted_foreground))
            .on_press(move |s: &mut State| s.overlays.open(open_key.clone()));
        let Some(tab) = self.browser.session.tabs.get(tab_id) else {
            return trigger;
        };
        let mut list = col().w_full().gap(0.0);
        for item in &tab.pending_annotations {
            let id = tab_id.to_owned();
            let annotation_id = item.id.clone();
            list = list.child(
                row()
                    .key(format!("browser-annotation-row-{}", item.id))
                    .w_full()
                    .px(4.0)
                    .py(6.0)
                    .gap(8.0)
                    .items_center()
                    .child(
                        text(format!("{}", item.num))
                            .font(mono(11.0, 600.0, 14.0))
                            .color(c.primary_foreground)
                            .center()
                            .w(20.0)
                            .h(20.0)
                            .radius(10.0)
                            .fill(if item.kind == model::browser::AnnotationKind::Guide {
                                c.destructive
                            } else {
                                c.primary
                            }),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(item.comment.clone())
                                    .font(sans(12.0, 500.0, 16.0))
                                    .color(c.foreground)
                                    .truncate(),
                            )
                            .child(
                                text(if item.element_path.is_empty() {
                                    item.element.clone()
                                } else {
                                    item.element_path.clone()
                                })
                                .font(mono(11.0, 400.0, 14.0))
                                .color(c.muted_foreground)
                                .truncate(),
                            ),
                    )
                    .child(
                        row()
                            .key(format!("browser-annotation-remove-{}", item.id))
                            .role("button")
                            .label(format!("Remove comment {}", item.num))
                            .size(24.0, 24.0)
                            .center()
                            .radius(6.0)
                            .child(icon(&i::TRASH2, 12.0).color(c.muted_foreground))
                            .on_press(move |s: &mut State| {
                                s.browser_remove_annotations(&id, vec![annotation_id.clone()]);
                            }),
                    ),
            );
        }
        let rulers = copyable_ruler_guides(&tab.ruler_guides);
        for (idx, guide) in rulers.iter().enumerate() {
            let id = tab_id.to_owned();
            let guide_id = guide.id.clone();
            let coord = guide.axis.coordinate();
            list = list.child(
                row()
                    .key(format!("browser-guide-row-{}", guide.id))
                    .w_full()
                    .px(4.0)
                    .py(6.0)
                    .gap(8.0)
                    .items_center()
                    .child(
                        text(format!("{}", tab.pending_annotations.len() + idx + 1))
                            .font(mono(11.0, 600.0, 14.0))
                            .color(c.primary_foreground)
                            .center()
                            .w(20.0)
                            .h(20.0)
                            .radius(10.0)
                            .fill(c.destructive),
                    )
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            text(format!(
                                "{} guide · {coord} = {}px",
                                if guide.axis == RulerAxis::Vertical {
                                    "Vertical"
                                } else {
                                    "Horizontal"
                                },
                                guide.position_px
                            ))
                            .font(sans(12.0, 500.0, 16.0))
                            .color(c.foreground),
                        ),
                    )
                    .child(
                        row()
                            .key(format!("browser-guide-remove-{}", guide.id))
                            .role("button")
                            .label(format!(
                                "Remove guide {}",
                                tab.pending_annotations.len() + idx + 1
                            ))
                            .size(24.0, 24.0)
                            .center()
                            .radius(6.0)
                            .child(icon(&i::TRASH2, 12.0).color(c.muted_foreground))
                            .on_press(move |s: &mut State| s.browser_remove_guide(&id, &guide_id)),
                    ),
            );
        }
        let clear_id = tab_id.to_owned();
        let copy_id = tab_id.to_owned();
        let close_key = key.clone();
        Popover::new(key.clone(), trigger)
            .label("Pending annotations")
            .width(384.0)
            .padding(8.0)
            .open(self.overlays.is_open(&key))
            .on_close(move |s: &mut State| s.close(&close_key))
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                text("Annotations")
                                    .font(sans(13.0, 500.0, 18.0))
                                    .color(c.foreground),
                            )
                            .child(
                                text("Clear all")
                                    .key(format!("browser-annotation-clear-{tab_id}"))
                                    .role("button")
                                    .label("Clear all annotations")
                                    .font(sans(12.0, 500.0, 16.0))
                                    .color(c.muted_foreground)
                                    .on_press(move |s: &mut State| {
                                        s.browser_clear_annotations(&clear_id)
                                    }),
                            ),
                    )
                    .child(list)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                text("Copies selectors, ruler guides + saved crop paths")
                                    .font(sans(11.0, 400.0, 14.0))
                                    .color(c.muted_foreground),
                            )
                            .child(
                                row()
                                    .key(format!("browser-annotation-copy-footer-{tab_id}"))
                                    .role("button")
                                    .label(format!("Copy {count} annotations"))
                                    .h(28.0)
                                    .px(8.0)
                                    .gap(4.0)
                                    .items_center()
                                    .radius(7.0)
                                    .fill(c.primary)
                                    .child(icon(&i::COPY, 12.0).color(c.primary_foreground))
                                    .child(
                                        text(format!("Copy ({count})"))
                                            .font(sans(12.0, 500.0, 16.0))
                                            .color(c.primary_foreground),
                                    )
                                    .on_press(move |s: &mut State| {
                                        s.browser_copy_annotations(&copy_id)
                                    }),
                            ),
                    ),
            )
            .build(t, layer)
    }

    /// The annotate-mode toolbar replacing the default browser controls.
    pub(super) fn browser_annotation_toolbar(
        &self,
        t: &'static Tokens,
        tab_id: &str,
        phone: bool,
        layer: &mut Vec<El>,
    ) -> Option<El> {
        let tab = self.browser.session.tabs.get(tab_id)?;
        if !tab.annotate_mode {
            return None;
        }
        let c = &t.colors;
        let id_done = tab_id.to_owned();
        let done = row()
            .key(format!("browser-annotation-done-{tab_id}"))
            .role("button")
            .label("Exit annotate mode")
            .h(28.0)
            .px(8.0)
            .gap(4.0)
            .items_center()
            .radius(7.0)
            .fill(c.secondary)
            .child(icon(&i::X, 12.0).color(c.foreground))
            .child(
                text("Done")
                    .font(sans(12.0, 500.0, 16.0))
                    .color(c.foreground),
            )
            .on_press(move |s: &mut State| s.browser_exit_annotate(&id_done));
        let comment = self.annotation_tool_button(
            t,
            tab_id,
            AnnotateTool::Comment,
            &i::MESSAGE_SQUARE,
            "Comment",
            format!("browser-annotation-comment-{tab_id}"),
        );
        let rectangle = self.annotation_tool_button(
            t,
            tab_id,
            AnnotateTool::Rectangle,
            &i::SQUARE,
            "Rectangle",
            format!("browser-annotation-rectangle-{tab_id}"),
        );
        let ruler = self.ruler_menu(t, tab_id, layer);
        let area_id = tab_id.to_owned();
        let area = small_button(
            t,
            &i::CROP,
            "Area",
            format!("browser-annotation-area-{tab_id}"),
            tab.annotate_tool == AnnotateTool::ScreenshotArea,
        )
        .on_press(move |s: &mut State| {
            model::browser::step_session(
                &mut s.browser.session,
                model::browser::SessionEvent::BumpScreenshotAreaToken(area_id.clone()),
                super::now_u64(),
            );
            s.browser_select_annotation_tool(&area_id, AnnotateTool::ScreenshotArea);
        });
        let visible_id = tab_id.to_owned();
        let visible = small_button(
            t,
            &i::CAMERA,
            "Visible",
            format!("browser-annotation-visible-{tab_id}"),
            false,
        )
        .on_press(move |s: &mut State| s.browser_capture_visible(&visible_id));
        let pause_id = tab_id.to_owned();
        let pause = small_button(
            t,
            &i::PAUSE,
            if tab.animations_paused {
                "Paused"
            } else {
                "Pause"
            },
            format!("browser-annotation-pause-{tab_id}"),
            tab.animations_paused,
        )
        .on_press(move |s: &mut State| s.browser_toggle_annotation_pause(&pause_id));
        let pins_id = tab_id.to_owned();
        let pins = row()
            .key(format!("browser-annotation-pins-{tab_id}"))
            .role("button")
            .label(if tab.pins_hidden {
                "Show annotations & guides"
            } else {
                "Hide annotations & guides"
            })
            .size(28.0, 28.0)
            .center()
            .radius(7.0)
            .fill(if tab.pins_hidden {
                c.secondary
            } else {
                c.background.alpha(0.0)
            })
            .child(
                icon(
                    if tab.pins_hidden {
                        &i::EYE_OFF
                    } else {
                        &i::EYE
                    },
                    13.0,
                )
                .color(c.muted_foreground),
            )
            .on_press(move |s: &mut State| s.browser_toggle_pins_hidden(&pins_id));
        let rulers = copyable_ruler_guides(&tab.ruler_guides);
        let count = tab.pending_annotations.len() + rulers.len();
        let copied_recently = tab
            .last_screenshot_copied_at
            .is_some_and(|at| super::now_u64().saturating_sub(at) < 1600);
        let copied = copied_recently.then(|| {
            row()
                .key(format!("browser-screenshot-copied-{tab_id}"))
                .h(24.0)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .radius(7.0)
                .fill(c.success.alpha(0.12))
                .child(icon(&i::CHECK, 12.0).color(c.success))
                .child(
                    text("Copied")
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.success),
                )
        });
        let copy_id = tab_id.to_owned();
        let copy = row()
            .key(format!("browser-annotation-copy-{tab_id}"))
            .role("button")
            .label(if count > 0 {
                format!("Copy {count} annotations")
            } else {
                "Copy annotations".to_owned()
            })
            .h(28.0)
            .px(8.0)
            .gap(4.0)
            .items_center()
            .radius(7.0)
            .fill(if count > 0 {
                c.primary
            } else {
                c.background.alpha(0.0)
            })
            .opacity(if count > 0 { 1.0 } else { 0.45 })
            .focusable(count > 0)
            .child(icon(&i::COPY, 12.0).color(if count > 0 {
                c.primary_foreground
            } else {
                c.muted_foreground
            }))
            .child(
                text("Copy")
                    .font(sans(12.0, 500.0, 16.0))
                    .color(if count > 0 {
                        c.primary_foreground
                    } else {
                        c.muted_foreground
                    }),
            )
            .on_press(move |s: &mut State| s.browser_copy_annotations(&copy_id));
        let mut left = row()
            .gap(5.0)
            .items_center()
            .min_w(0.0)
            .child(done)
            .child(comment)
            .child(rectangle)
            .child(ruler);
        if !phone {
            left = left.child(area).child(visible);
        }
        let mut right = row().gap(5.0).items_center();
        if let Some(copied) = copied {
            right = right.child(copied);
        }
        right = right.child(pause).child(pins);
        if count > 0 {
            right = right.child(self.annotation_queue(t, tab_id, layer, count));
        }
        right = right.child(copy);
        Some(
            row()
                .key(format!("browser-annotation-toolbar-{tab_id}"))
                .w_full()
                .h(if phone { 44.0 } else { 40.0 })
                .px(8.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .fill(c.background)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(left)
                .child(right),
        )
    }
}
