//! Browser screenshot capture and annotation-mode control: the socket calls,
//! overlay outbox replies, cropping and clipboard writes behind the toolbar.

use base64::Engine;
use image::ImageEncoder;
use model::browser::{
    AnnotateTool, AnnotationKind, PendingAnnotationItem, RulerAxis, RulerGuideItem, SessionEvent,
    copyable_ruler_guides, format_annotations_for_clipboard, step_session,
};
use serde_json::{Value, json};
use ui::overlay::ToastKind;

use super::state::{CaptureRect, ScreenshotPurpose};
use super::{BrowserWsPending, now_u64};
use crate::State;
use crate::sync::Pending;

fn tool_name(tool: AnnotateTool) -> &'static str {
    match tool {
        AnnotateTool::Comment => "comment",
        AnnotateTool::Rectangle => "rectangle",
        AnnotateTool::Ruler => "ruler",
        AnnotateTool::ScreenshotArea => "screenshot-area",
    }
}

fn axis_name(axis: RulerAxis) -> &'static str {
    axis.as_str()
}

fn annotation_tool(tab: &model::browser::BrowserTab) -> Value {
    let mut command = json!({ "type": "set_tool", "tool": tool_name(tab.annotate_tool) });
    if tab.annotate_tool == AnnotateTool::Ruler {
        command["axis"] = json!(axis_name(tab.ruler_axis));
    }
    command
}

fn decode_png_base64(encoded: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

/// Pixel-aligned source crop rectangle, matching `computeCropSourceRect` in
/// `browser-screenshot.ts`: viewport width wins because it includes browser zoom,
/// then device pixel ratio multiplied by the pane's zoom factor.
#[must_use]
pub(crate) fn crop_source_rect(
    img_width: u32,
    img_height: u32,
    rect: CaptureRect,
    zoom_factor: f64,
) -> (u32, u32, u32, u32) {
    let scale = if let Some(width) = rect.viewport_width.filter(|width| *width > 0.0) {
        f64::from(img_width) / width
    } else {
        rect.dpr.filter(|dpr| *dpr > 0.0).unwrap_or(1.0) * zoom_factor
    };
    let raw_x = (rect.x * scale).round();
    let raw_y = (rect.y * scale).round();
    let sx = raw_x.clamp(0.0, f64::from(img_width.saturating_sub(1))) as u32;
    let sy = raw_y.clamp(0.0, f64::from(img_height.saturating_sub(1))) as u32;
    let sw = ((rect.width * scale).round() + raw_x.min(0.0))
        .clamp(1.0, f64::from(img_width.saturating_sub(sx))) as u32;
    let sh = ((rect.height * scale).round() + raw_y.min(0.0))
        .clamp(1.0, f64::from(img_height.saturating_sub(sy))) as u32;
    (sx, sy, sw.max(1), sh.max(1))
}

/// Crops a PNG screenshot to `rect`, returning PNG bytes. A decode, bounds or
/// encode failure returns `None` so the caller never copies the full viewport
/// in place of the requested area.
pub(crate) fn crop_png_bytes(bytes: &[u8], rect: CaptureRect, zoom_factor: f64) -> Option<Vec<u8>> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (sx, sy, sw, sh) = crop_source_rect(image.width(), image.height(), rect, zoom_factor);
    let cropped = image::imageops::crop_imm(&image, sx, sy, sw, sh).to_image();
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(cropped.as_raw(), sw, sh, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

fn parse_capture_rect(value: &Value) -> Option<CaptureRect> {
    let rect = value.get("rect")?;
    let number = |key: &str| {
        rect.get(key)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
    };
    Some(CaptureRect {
        x: number("x")?,
        y: number("y")?,
        width: number("width")?,
        height: number("height")?,
        viewport_width: value
            .get("viewportWidth")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n > 0.0),
        dpr: value
            .get("dpr")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n > 0.0),
    })
}

fn parse_annotation(value: &Value) -> Option<(PendingAnnotationItem, Option<CaptureRect>)> {
    let measurement = value.get("measurement");
    let axis = measurement
        .and_then(|m| m.get("axis"))
        .and_then(Value::as_str)
        .and_then(|axis| match axis {
            "horizontal" => Some(RulerAxis::Horizontal),
            "vertical" => Some(RulerAxis::Vertical),
            _ => None,
        });
    let number_in =
        |owner: Option<&Value>, key: &str| owner.and_then(|m| m.get(key)).and_then(Value::as_f64);
    let rect_value = value.get("boundingBox");
    let rect = if let Some(rect_value) = rect_value.filter(|v| v.is_object()) {
        let number = |key: &str| rect_value.get(key).and_then(Value::as_f64);
        Some(CaptureRect {
            x: number("x")?,
            y: number("y")?,
            width: number("width")?,
            height: number("height")?,
            viewport_width: value.get("viewportWidth").and_then(Value::as_f64),
            dpr: None,
        })
    } else {
        None
    };
    let kind = match value.get("kind").and_then(Value::as_str) {
        Some("rectangle") => AnnotationKind::Rectangle,
        Some("guide") => AnnotationKind::Guide,
        Some("measurement") => AnnotationKind::Measurement,
        _ => AnnotationKind::Feedback,
    };
    let gap = number_in(measurement, "gapPx");
    let meta = rect
        .map(|r| format!("{}×{}px", r.width, r.height))
        .or_else(|| gap.map(|gap| format!("{gap}px spacing")));
    Some((
        PendingAnnotationItem {
            id: value.get("id")?.as_str()?.to_owned(),
            num: 0,
            kind,
            element: value.get("element")?.as_str()?.to_owned(),
            element_path: value.get("elementPath")?.as_str()?.to_owned(),
            comment: value.get("comment")?.as_str()?.to_owned(),
            meta,
            axis,
            position_px: number_in(measurement, "positionPx"),
            delta_px: number_in(measurement, "deltaPx"),
            gap_px: gap,
            crop_data_url: None,
            crop_base64: None,
            crop_path: None,
        },
        rect,
    ))
}

impl State {
    fn browser_annotation_payload(&self, tab_id: &str, command: Value) -> Option<Value> {
        let rt = self.browser.panes.get(tab_id)?;
        let host_tab_id = rt.host_tab_id.as_deref()?;
        Some(self.browser_tab_payload(tab_id, host_tab_id, json!({ "command": command })))
    }

    /// Sends one typed command to the page's injected annotation overlay.
    pub(crate) fn browser_annotation_command(&mut self, tab_id: &str, command: Value) {
        let Some(payload) = self.browser_annotation_payload(tab_id, command) else {
            return;
        };
        self.raw_call(
            "browser_tab_annotation_cmd",
            payload,
            Pending::Browser(BrowserWsPending::AnnotationCmd {
                tab_id: tab_id.to_owned(),
            }),
        );
    }

    /// Enters annotate mode with `tool`, injecting the overlay into the current document first.
    pub(crate) fn browser_enter_annotate(
        &mut self,
        tab_id: &str,
        tool: AnnotateTool,
        standalone_area: bool,
    ) {
        if self.browser_read_only(tab_id) {
            return;
        }
        self.browser_cancel_annotate_drag(tab_id);
        step_session(
            &mut self.browser.session,
            SessionEvent::SetAnnotateMode(tab_id.to_owned(), true),
            now_u64(),
        );
        step_session(
            &mut self.browser.session,
            SessionEvent::SetAnnotateTool(tab_id.to_owned(), tool),
            now_u64(),
        );
        step_session(
            &mut self.browser.session,
            SessionEvent::SetStandaloneScreenshotArea(tab_id.to_owned(), standalone_area),
            now_u64(),
        );
        let Some(rt) = self.browser.panes.get(tab_id) else {
            return;
        };
        let Some(host_tab_id) = rt.host_tab_id.clone() else {
            return;
        };
        if rt.annotation_injected {
            self.browser_annotation_command(
                tab_id,
                json!({ "type": "set_active", "active": true }),
            );
            if let Some(tab) = self.browser.session.tabs.get(tab_id).cloned() {
                self.browser_annotation_command(tab_id, annotation_tool(&tab));
            }
            return;
        }
        let epoch = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|tab| tab.epoch);
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, json!({}));
        self.raw_call(
            "browser_tab_annotation_inject",
            payload,
            Pending::Browser(BrowserWsPending::AnnotationInject {
                tab_id: tab_id.to_owned(),
                tool: tool_name(tool).to_owned(),
                epoch,
            }),
        );
    }

    /// Leaves annotate mode; the overlay stays injected for the document but inactive.
    pub(crate) fn browser_exit_annotate(&mut self, tab_id: &str) {
        self.browser_cancel_annotate_drag(tab_id);
        step_session(
            &mut self.browser.session,
            SessionEvent::SetAnnotateMode(tab_id.to_owned(), false),
            now_u64(),
        );
        self.browser_annotation_command(tab_id, json!({ "type": "set_active", "active": false }));
    }

    pub(crate) fn browser_select_annotation_tool(&mut self, tab_id: &str, tool: AnnotateTool) {
        self.browser_cancel_annotate_drag(tab_id);
        step_session(
            &mut self.browser.session,
            SessionEvent::SetAnnotateTool(tab_id.to_owned(), tool),
            now_u64(),
        );
        if let Some(tab) = self.browser.session.tabs.get(tab_id).cloned() {
            self.browser_annotation_command(tab_id, annotation_tool(&tab));
        }
    }

    pub(crate) fn browser_select_ruler_axis(&mut self, tab_id: &str, axis: RulerAxis) {
        step_session(
            &mut self.browser.session,
            SessionEvent::SetRulerAxis(tab_id.to_owned(), axis),
            now_u64(),
        );
        self.browser_select_annotation_tool(tab_id, AnnotateTool::Ruler);
    }

    pub(crate) fn browser_toggle_annotation_pause(&mut self, tab_id: &str) {
        let next = step_session(
            &mut self.browser.session,
            SessionEvent::ToggleAnimationsPaused(tab_id.to_owned()),
            now_u64(),
        )
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
        self.browser_annotation_command(tab_id, json!({ "type": "set_pause", "paused": next }));
    }

    pub(crate) fn browser_toggle_pins_hidden(&mut self, tab_id: &str) {
        let next = step_session(
            &mut self.browser.session,
            SessionEvent::TogglePinsHidden(tab_id.to_owned()),
            now_u64(),
        )
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
        self.browser_annotation_command(
            tab_id,
            json!({ "type": "set_pins_hidden", "hidden": next }),
        );
    }

    pub(crate) fn browser_remove_annotations(&mut self, tab_id: &str, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        step_session(
            &mut self.browser.session,
            SessionEvent::RemovePendingAnnotations(tab_id.to_owned(), ids.clone()),
            now_u64(),
        );
        self.browser_annotation_command(tab_id, json!({ "type": "clear", "ids": ids }));
    }

    pub(crate) fn browser_remove_guide(&mut self, tab_id: &str, guide_id: &str) {
        let guides = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .map(|tab| {
                tab.ruler_guides
                    .iter()
                    .filter(|guide| guide.id != guide_id)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        step_session(
            &mut self.browser.session,
            SessionEvent::SetRulerGuides(tab_id.to_owned(), guides),
            now_u64(),
        );
        self.browser_annotation_command(tab_id, json!({ "type": "clear", "ids": [guide_id] }));
    }

    pub(crate) fn browser_clear_annotations(&mut self, tab_id: &str) {
        step_session(
            &mut self.browser.session,
            SessionEvent::ClearPendingAnnotations(tab_id.to_owned()),
            now_u64(),
        );
        self.browser_annotation_command(tab_id, json!({ "type": "clear" }));
    }

    /// Copies the pending annotation batch as React's markdown.
    pub(crate) fn browser_copy_annotations(&mut self, tab_id: &str) {
        let Some(tab) = self.browser.session.tabs.get(tab_id) else {
            return;
        };
        let count = tab.pending_annotations.len() + copyable_ruler_guides(&tab.ruler_guides).len();
        if count == 0 {
            return;
        }
        let text =
            format_annotations_for_clipboard(&tab.url, &tab.pending_annotations, &tab.ruler_guides);
        self.browser.pending_copy.push(text);
        self.toasts.push(
            self.now,
            ToastKind::Success,
            format!(
                "Copied {count} {}",
                if count == 1 {
                    "annotation"
                } else {
                    "annotations"
                }
            ),
            None,
        );
    }

    /// Starts standalone area capture (or reuses annotate mode when it is already active).
    pub(crate) fn browser_capture_area(&mut self, tab_id: &str) {
        let annotate = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|tab| tab.annotate_mode);
        step_session(
            &mut self.browser.session,
            SessionEvent::BumpScreenshotAreaToken(tab_id.to_owned()),
            now_u64(),
        );
        self.browser_enter_annotate(tab_id, AnnotateTool::ScreenshotArea, !annotate);
    }

    fn browser_request_screenshot(&mut self, tab_id: &str, purpose: ScreenshotPurpose) {
        let Some(rt) = self.browser.panes.get(tab_id) else {
            return;
        };
        let Some(host_tab_id) = rt.host_tab_id.clone() else {
            return;
        };
        let restore_overlay = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .is_some_and(|tab| tab.annotate_mode);
        if restore_overlay {
            self.browser_annotation_command(
                tab_id,
                json!({ "type": "set_capture_hidden", "hidden": true }),
            );
        }
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, json!({}));
        self.raw_call(
            "browser_tab_screenshot",
            payload,
            Pending::Browser(BrowserWsPending::Screenshot {
                tab_id: tab_id.to_owned(),
                purpose,
                restore_overlay,
            }),
        );
    }

    /// Captures the visible viewport and copies it as a PNG.
    pub(crate) fn browser_capture_visible(&mut self, tab_id: &str) {
        self.browser_request_screenshot(tab_id, ScreenshotPurpose::Visible);
    }

    fn finish_area_capture(&mut self, tab_id: &str, token: u64) {
        let Some(tab) = self.browser.session.tabs.get(tab_id).cloned() else {
            return;
        };
        if tab.screenshot_area_token != token {
            return;
        }
        if tab.standalone_screenshot_area {
            step_session(
                &mut self.browser.session,
                SessionEvent::SetStandaloneScreenshotArea(tab_id.to_owned(), false),
                now_u64(),
            );
            self.browser_exit_annotate(tab_id);
        } else if tab.annotate_mode && tab.annotate_tool == AnnotateTool::ScreenshotArea {
            self.browser_select_annotation_tool(tab_id, AnnotateTool::Comment);
        }
    }

    fn browser_annotation_inject_reply(
        &mut self,
        tab_id: &str,
        _tool: &str,
        epoch: Option<u64>,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        // A reply for a document the tab has since left belongs to that
        // document: the overlay it injected is gone with the page.
        let stale = epoch.is_some_and(|sent| {
            self.browser
                .session
                .tabs
                .get(tab_id)
                .and_then(|tab| tab.epoch)
                .is_some_and(|now| now != sent)
        });
        // The host mounts one overlay per document, so a second injection
        // request's reply finds the overlay the first reply already set up.
        // Replaying `set_tool` would drop a drag the user started since.
        let already_set_up = self
            .browser
            .panes
            .get(tab_id)
            .is_some_and(|rt| rt.annotation_injected);
        if stale || already_set_up {
            return;
        }
        match result {
            Ok(_) => {
                if let Some(rt) = self.browser.panes.get_mut(tab_id) {
                    rt.annotation_injected = true;
                }
                // The user may have exited annotate mode, switched tools or
                // hidden pins while the injection round trip was in flight;
                // the reply must apply the tab's current state, not the
                // request's snapshot. A fresh overlay shows pins by default.
                let tab = self.browser.session.tabs.get(tab_id).cloned();
                let pins_hidden = tab.as_ref().is_some_and(|tab| tab.pins_hidden);
                self.browser_annotation_command(
                    tab_id,
                    json!({ "type": "set_host_drag_box", "on": true }),
                );
                self.browser_annotation_command(
                    tab_id,
                    json!({ "type": "set_pins_hidden", "hidden": pins_hidden }),
                );
                let active = tab.as_ref().is_some_and(|tab| tab.annotate_mode);
                self.browser_annotation_command(
                    tab_id,
                    json!({ "type": "set_active", "active": active }),
                );
                if active && let Some(tab) = tab {
                    // `set_tool` clears the overlay's drag start, so the pane drops its box too.
                    self.browser_cancel_annotate_drag(tab_id);
                    self.browser_annotation_command(tab_id, annotation_tool(&tab));
                }
                if let Some(rt) = self.browser.panes.get_mut(tab_id) {
                    rt.annotation_next_poll_ms = 0;
                }
            }
            Err(e) => {
                log::warn!("[browser] annotation injection failed: {}", e.code);
                self.browser_cancel_annotate_drag(tab_id);
                step_session(
                    &mut self.browser.session,
                    SessionEvent::SetAnnotateMode(tab_id.to_owned(), false),
                    now_u64(),
                );
                self.toast_error("Could not start annotation mode.", "");
            }
        }
    }

    fn browser_screenshot_reply(
        &mut self,
        tab_id: &str,
        purpose: ScreenshotPurpose,
        restore_overlay: bool,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        if restore_overlay {
            self.browser_annotation_command(
                tab_id,
                json!({ "type": "set_capture_hidden", "hidden": false }),
            );
        }
        let mut copied = false;
        match result {
            Ok(Some(value)) => {
                let png = value
                    .get("base64")
                    .and_then(Value::as_str)
                    .and_then(decode_png_base64);
                let zoom = self
                    .browser
                    .session
                    .tabs
                    .get(tab_id)
                    .map_or(1.0, |tab| tab.zoom_factor);
                let final_png = match (&purpose, png) {
                    (_, None) => None,
                    (ScreenshotPurpose::Visible, Some(bytes)) => Some(bytes),
                    (ScreenshotPurpose::Area { rect, .. }, Some(bytes)) => {
                        crop_png_bytes(&bytes, *rect, zoom)
                    }
                };
                if let Some(png) = final_png
                    && let Some(image) = rune::clipboard::ClipboardImage::from_png(png)
                {
                    self.browser
                        .pending_copy_rich
                        .push(rune::ClipboardContent::new("").with_image(image));
                    step_session(
                        &mut self.browser.session,
                        SessionEvent::MarkScreenshotCopied(tab_id.to_owned()),
                        now_u64(),
                    );
                    self.toasts.push(
                        self.now,
                        ToastKind::Success,
                        "Screenshot copied to clipboard",
                        None,
                    );
                    copied = true;
                }
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("[browser] screenshot failed: {}", e.code);
            }
        }
        if !copied {
            self.toast_error("Could not capture screenshot.", "");
        }
        if let ScreenshotPurpose::Area { token, .. } = purpose {
            self.finish_area_capture(tab_id, token);
        }
    }

    /// Polls the overlay's DOM outbox while annotate mode is visible.
    pub(crate) fn browser_poll_annotation_outbox(&mut self, tab_id: &str) {
        let now = now_u64();
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        if rt.annotation_outbox_inflight || now < rt.annotation_next_poll_ms {
            return;
        }
        let Some(host_tab_id) = rt.host_tab_id.clone() else {
            return;
        };
        rt.annotation_outbox_inflight = true;
        rt.annotation_next_poll_ms = now + 120;
        let epoch = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|tab| tab.epoch);
        let focus_seq = rt.page_focus_seq;
        rt.annotation_outbox_poll += 1;
        let poll = rt.annotation_outbox_poll;
        let payload = self.browser_tab_payload(tab_id, &host_tab_id, json!({}));
        self.raw_call(
            "browser_tab_annotation_outbox",
            payload,
            Pending::Browser(BrowserWsPending::AnnotationOutbox {
                tab_id: tab_id.to_owned(),
                epoch,
                poll,
                focus_seq,
            }),
        );
    }

    fn apply_guides_changed(&mut self, tab_id: &str, action: &Value) {
        let stream = action.get("stream").and_then(Value::as_str).unwrap_or("");
        let revision = action.get("revision").and_then(Value::as_f64);
        if let (Some(revision), Some(rt)) = (revision, self.browser.panes.get_mut(tab_id))
            && !stream.is_empty()
        {
            if rt
                .guide_revision
                .as_ref()
                .is_some_and(|(seen_stream, seen)| seen_stream == stream && revision <= *seen)
            {
                return;
            }
            rt.guide_revision = Some((stream.to_owned(), revision));
        }
        let Ok(guides) = serde_json::from_value::<Vec<RulerGuideItem>>(
            action.get("guides").cloned().unwrap_or_else(|| json!([])),
        ) else {
            return;
        };
        step_session(
            &mut self.browser.session,
            SessionEvent::SetRulerGuides(tab_id.to_owned(), guides),
            now_u64(),
        );
    }

    fn apply_annotation_action(&mut self, tab_id: &str, action: &Value) {
        match action.get("kind").and_then(Value::as_str).unwrap_or("") {
            "guides_changed" => self.apply_guides_changed(tab_id, action),
            "annotations_removed" => {
                let ids = action
                    .get("ids")
                    .and_then(Value::as_array)
                    .map(|ids| {
                        ids.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                self.browser_remove_annotations(tab_id, ids);
            }
            "screenshot_area_cancelled" => {
                let token = self
                    .browser
                    .session
                    .tabs
                    .get(tab_id)
                    .map_or(0, |tab| tab.screenshot_area_token);
                self.finish_area_capture(tab_id, token);
            }
            "screenshot_area" => {
                if let Some(rect) = parse_capture_rect(action) {
                    let token = self
                        .browser
                        .session
                        .tabs
                        .get(tab_id)
                        .map_or(0, |tab| tab.screenshot_area_token);
                    self.browser_request_screenshot(
                        tab_id,
                        ScreenshotPurpose::Area { rect, token },
                    );
                }
            }
            _ => {}
        }
    }

    pub(super) fn browser_annotation_outbox_reply(
        &mut self,
        tab_id: &str,
        sent_epoch: Option<u64>,
        poll: u64,
        focus_seq: u64,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        let current_epoch = self
            .browser
            .session
            .tabs
            .get(tab_id)
            .and_then(|tab| tab.epoch);
        let Some(rt) = self.browser.panes.get_mut(tab_id) else {
            return;
        };
        if rt.annotation_outbox_poll == poll {
            rt.annotation_outbox_inflight = false;
            if result.is_err() {
                rt.annotation_next_poll_ms = now_u64() + 500;
            }
        }
        // Items the overlay posted on a document the tab has since left
        // belong to that document's queue, not the current one. The epoch
        // travels with the request: a navigation lets a new poll start
        // before the old one answers, so the pane's state cannot say which
        // document a reply came from.
        if sent_epoch != current_epoch {
            log::info!("[browser] dropping annotation outbox from a replaced document");
            return;
        }
        let Ok(Some(value)) = result else {
            if let Err(e) = result {
                log::warn!("[browser] annotation outbox failed: {}", e.code);
            }
            return;
        };
        // Focus may have moved since this poll was sent; the next poll says
        // where it went.
        if focus_seq == rt.page_focus_seq {
            rt.page_takes_text = value.get("editable").and_then(Value::as_bool);
        }
        let items = value
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item in items {
            match item.get("kind").and_then(Value::as_str).unwrap_or("") {
                "annotation" => {
                    if let Some((annotation, _crop)) =
                        item.get("annotation").and_then(parse_annotation)
                    {
                        step_session(
                            &mut self.browser.session,
                            SessionEvent::AddPendingAnnotation(tab_id.to_owned(), annotation),
                            now_u64(),
                        );
                    }
                }
                "action" => {
                    if let Some(action) = item.get("action") {
                        self.apply_annotation_action(tab_id, action);
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn browser_capture_ws_reply(
        &mut self,
        pending: BrowserWsPending,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) -> bool {
        match pending {
            BrowserWsPending::AnnotationInject {
                tab_id,
                tool,
                epoch,
            } => {
                self.browser_annotation_inject_reply(&tab_id, &tool, epoch, result);
                true
            }
            BrowserWsPending::AnnotationOutbox {
                tab_id,
                epoch,
                poll,
                focus_seq,
            } => {
                self.browser_annotation_outbox_reply(&tab_id, epoch, poll, focus_seq, result);
                true
            }
            BrowserWsPending::Screenshot {
                tab_id,
                purpose,
                restore_overlay,
            } => {
                self.browser_screenshot_reply(&tab_id, purpose, restore_overlay, result);
                true
            }
            BrowserWsPending::AnnotationCmd { .. } => {
                if let Err(e) = result {
                    log::warn!("[browser] annotation command failed: {}", e.code);
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;
