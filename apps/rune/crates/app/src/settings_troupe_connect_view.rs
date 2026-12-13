//! The token screen lobby's "Waiting for approval" rows (`HostedFleetLobby`). Settings draws
//! its own join requests in Remote access > Your computers (`settings_remote_access_view`).

use rune::{El, TextEdit, col, row, text};
use theme::Tokens;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

fn field(t: &'static Tokens, edit: &TextEdit, label: &str, phone: bool, width: Option<f32>) -> El {
    let f = ui::panel_field(t, edit, label, phone).h(if phone { 40.0 } else { 32.0 });
    match width {
        Some(w) => f.w(w),
        None => f.grow(1.0).min_w(0.0),
    }
}

/// The "Waiting for approval" rows (`pendingRequests`): each headless request with its
/// 6-digit code field and Approve. Settings and the token screen's lobby share them.
pub(crate) fn pending_request_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let c = &t.colors;
    s.troupe_connect
        .model
        .pending_requests
        .iter()
        .map(|req| {
            let req_id = req.request_id.clone();
            let edit = s
                .troupe_connect
                .approval_codes
                .get(&req.request_id)
                .unwrap_or(&s.session.composer.empty.edit);
            let code_ok = edit.text.trim().len() == 6;
            let input = field(
                t,
                edit,
                &format!("Verification code for {}", req.display_name),
                phone,
                Some(120.0),
            )
            .key(format!("approve-code-{}", req.request_id))
            .on_edit({
                let req_id = req_id.clone();
                move |s: &mut State| {
                    s.troupe_connect
                        .approval_codes
                        .entry(req_id.clone())
                        .or_insert_with(|| TextEdit::new(""))
                }
            });
            let approving = s.troupe_connect.approving_requests.contains(&req_id);
            let approve_btn = Button::new("Approve")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(!code_ok || approving)
                .build(t)
                .key(format!("approve-btn-{}", req.request_id))
                .on_press(move |s: &mut State| {
                    s.troupe_connect_approve_pending(&req_id);
                });
            row()
                .key(format!("pending-{}", req.request_id))
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .flex_wrap()
                .items_center()
                .justify_between()
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(req.display_name.clone())
                                .font(sans(14.0, 500.0, 20.0))
                                .color(c.foreground),
                        )
                        .child(
                            text(req.host_id.clone())
                                .font(mono(12.0, 400.0, 16.0))
                                .color(c.muted_foreground),
                        ),
                )
                .child(row().gap(8.0).items_center().child(input).child(approve_btn))
        })
        .collect()
}
