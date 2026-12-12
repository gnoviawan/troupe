//! The read loop: stamps liveness on every inbound frame, consumes the CAP-3
//! lifecycle signals and the CAP-11 binary-frame protocol error, and hands text
//! requests to [`dispatch_connection_text`]. It never awaits a handler, so
//! pongs and requests keep flowing while a handler runs.

use futures_util::Stream;

use super::super::*;
use super::conn::{dispatch_connection_text, ConnState, HandlerEnv};
use super::executor::KeyedExecutor;
use super::outbound::OutboundSender;
use super::watchdog::Liveness;

/// Run the read loop until the peer closes, the stream errors, or the
/// connection is closing.
pub(super) async fn run_reader<St>(
    mut stream: St,
    mut conn: ConnState,
    env: HandlerEnv,
    out_tx: OutboundSender,
    liveness: Arc<Liveness>,
    executor: Arc<KeyedExecutor>,
) where
    St: Stream<Item = Result<Message, axum::Error>> + Unpin,
{
    // CAP-11: set once a binary frame poisons the connection. The error reply +
    // Close(1003) are already queued; further text requests must NOT dispatch
    // (they would execute before the close lands) — the loop just waits for
    // the write loop to finish the handshake.
    let mut protocol_error = false;
    // A revocation close is owned by the writer once queued. Keep the reader
    // alive for one watchdog tick so the writer is not aborted before it can
    // flush everything ahead of that close; the next tick is the bounded
    // teardown point for a peer that stops draining.
    let mut device_close_queued = false;
    // Independent of targeted cancellation: recheck cheap in-memory registry
    // state every second so a missed close still disconnects a revoked or
    // otherwise no-longer-approved signed device within two seconds.
    let mut device_state_watch = tokio::time::interval(std::time::Duration::from_secs(1));
    device_state_watch.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    device_state_watch.tick().await;
    let route_dir = conn.challenge.as_ref().map(|c| c.remote_auth().dir().to_path_buf()).unwrap_or_default();
    let mut routes = crate::web::auth::routes::subscribe(&route_dir);
    loop {
        let frame = tokio::select! {
            biased;
            () = async {
                if device_close_queued {
                    std::future::pending::<()>().await;
                } else {
                    conn.device_cancellation.cancelled().await;
                }
            } => {
                // Revocation and an access change both wake this token; the
                // live registry decides between 4001 revoked and 1012 reconnect.
                let (code, reason) = crate::web::auth::devices::device_wake_close(conn.remote_auth.as_deref(), conn.principal.as_ref());
                let close = Outbound::Close(axum::extract::ws::CloseFrame {
                    code,
                    reason: reason.into(),
                });
                let queued = tokio::time::timeout(std::time::Duration::from_secs(1), out_tx.enqueue(close)).await;
                if queued != Ok(EnqueueOutcome::Enqueued) {
                    break;
                }
                device_close_queued = true;
                continue;
            }
            () = async {
                if device_close_queued {
                    std::future::pending::<()>().await;
                } else {
                    conn.remote_writes_cancellation.cancelled().await;
                }
            } => {
                // "Allow full control" turned off: this remote socket's write
                // came from it, so it reconnects and re-authenticates view-only.
                log::info!("Remote /ws socket closing so it reconnects after Allow full control turned off");
                let close = Outbound::Close(axum::extract::ws::CloseFrame {
                    code: crate::web::auth::devices::DEVICE_ACCESS_CHANGED_CLOSE_CODE,
                    reason: crate::web::auth::devices::DEVICE_ACCESS_CHANGED_REASON.into(),
                });
                let queued = tokio::time::timeout(std::time::Duration::from_secs(1), out_tx.enqueue(close)).await;
                if queued != Ok(EnqueueOutcome::Enqueued) {
                    break;
                }
                device_close_queued = true;
                continue;
            }
            _ = device_state_watch.tick() => {
                if device_close_queued { break; }
                let no_longer_approved = conn.principal.as_ref()
                    .and_then(|principal| principal.signed_device())
                    .and_then(|(device_id, _, authenticated_approval)| conn.remote_auth.as_ref().map(|auth| (device_id.to_string(), authenticated_approval.clone(), auth.clone())))
                    .is_some_and(|(device_id, authenticated_approval, auth)| crate::web::auth::principal::device_socket_must_close(auth.live_state(&device_id), &authenticated_approval));
                if no_longer_approved {
                    let close = Outbound::Close(axum::extract::ws::CloseFrame {
                        code: 4001,
                        reason: crate::web::auth::principal::DEVICE_REVOKED_CODE.into(),
                    });
                    let queued = tokio::time::timeout(std::time::Duration::from_secs(1), out_tx.enqueue(close)).await;
                    if queued != Ok(EnqueueOutcome::Enqueued) {
                        break;
                    }
                    device_close_queued = true;
                    continue;
                }
                let access_changed = crate::web::auth::devices::principal_access_changed(conn.remote_auth.as_deref(), conn.principal.as_ref());
                if access_changed {
                    log::info!("Signed /ws socket closing so the device reconnects with its changed access");
                    let close = Outbound::Close(axum::extract::ws::CloseFrame {
                        code: crate::web::auth::devices::DEVICE_ACCESS_CHANGED_CLOSE_CODE,
                        reason: crate::web::auth::devices::DEVICE_ACCESS_CHANGED_REASON.into(),
                    });
                    let queued = tokio::time::timeout(std::time::Duration::from_secs(1), out_tx.enqueue(close)).await;
                    if queued != Ok(EnqueueOutcome::Enqueued) {
                        break;
                    }
                    device_close_queued = true;
                }
                continue;
            }
            changed = routes.changed() => {
                if changed.is_err() { break; }
                let payload = serde_json::to_value(troupe_protocol::ws::RoutesChanged { routes: routes.borrow_and_update().clone() }).expect("route event serializes");
                if crate::web::auth::routes::permitted(conn.principal.as_ref(), conn.remote_auth.as_deref()) {
                    out_tx.enqueue(Outbound::Event(SequencedEvent::new(None, 0, "routes.changed", payload))).await;
                }
                continue;
            }
            frame = stream.next() => match frame {
                Some(frame) => frame,
                None => break,
            },
        };
        let msg = match frame {
            Ok(msg) => msg,
            Err(error) => {
                warn!("[ws] read error: {error}");
                break;
            }
        };
        // Any frame from the client (text request, a Pong answering our
        // keepalive Ping, or a client Ping) proves the connection is live.
        liveness.touch();
        if device_close_queued {
            continue;
        }
        match msg {
            Message::Text(text) => {
                if protocol_error {
                    continue;
                }
                // CAP-3: consume id-less `background`/`foreground` lifecycle
                // control frames before the strict `WsRequest` parse (which
                // requires `id`). They are fire-and-forget (no reply) and toggle
                // the keepalive ceiling; an unauthenticated connection's signal
                // is ignored (no flag set, no dispatch, no error).
                if handle_lifecycle_signal(&text, conn.authed, liveness.backgrounded()) {
                    continue;
                }
                // Any other text frame resets the background flag (CAP-3:
                // "resets on foreground or any normal frame") and dispatches as
                // a normal request.
                liveness.backgrounded().store(false, Ordering::Relaxed);
                if !dispatch_connection_text(&text, &mut conn, &env, &executor).await {
                    break; // the connection is closing.
                }
            }
            Message::Binary(_) => {
                // Protocol error (CAP-11): the structured `unsupported` reply
                // MUST reach the client before the Close(1003) handshake. Do
                // NOT break here — ending this loop would let the supervisor
                // abort the write loop mid-queue, racing the queued reply +
                // close away. The write loop owns the handshake: `Outbound::Close`
                // flushes after the reply (FIFO) and ends the connection. The
                // latch suppresses duplicate replies on repeated binary frames.
                if protocol_error {
                    continue;
                }
                protocol_error = true;
                let replied = out_tx
                    .reply(WsReply::err(
                        "binary-frame",
                        WsErrorCode::Unsupported,
                        "binary frames are not supported by this protocol",
                    ))
                    .await;
                if replied {
                    out_tx
                        .enqueue(Outbound::Close(axum::extract::ws::CloseFrame {
                            code: 1003,
                            reason: "binary frames are not supported".into(),
                        }))
                        .await;
                }
            }
            // Axum auto-answers pings; Close ends the loop.
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => {}
        }
    }
}
