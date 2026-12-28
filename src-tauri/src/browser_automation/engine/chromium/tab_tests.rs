use std::future::{pending, ready};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::{sleep, Instant};

use super::{ack_once_delivered, FrameDelivered};
use crate::browser_automation::engine::cdp::CdpMethod;

/// What the ack sent, and how long after the frame reached the sink.
async fn ack_after(delivered: FrameDelivered) -> (CdpMethod, Value, Duration) {
    let start = Instant::now();
    ack_once_delivered(delivered, 7, |method, params| async move {
        (method, params, start.elapsed())
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn a_frame_never_delivered_is_acked_when_the_wait_runs_out() {
    assert_eq!(
        ack_after(Box::pin(pending::<()>())).await,
        (
            CdpMethod::PageScreencastFrameAck,
            json!({ "sessionId": 7 }),
            Duration::from_millis(250)
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_delivered_frame_is_acked_without_waiting() {
    assert_eq!(
        ack_after(Box::pin(ready(()))).await,
        (
            CdpMethod::PageScreencastFrameAck,
            json!({ "sessionId": 7 }),
            Duration::ZERO
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_frame_is_acked_as_soon_as_delivery_finishes() {
    assert_eq!(
        ack_after(Box::pin(sleep(Duration::from_millis(40)))).await,
        (
            CdpMethod::PageScreencastFrameAck,
            json!({ "sessionId": 7 }),
            Duration::from_millis(40)
        )
    );
}
