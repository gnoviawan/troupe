use super::*;
use troupe_protocol::ws::{PushConfigPayload, PushConfigReply, PushSubscribePayload, PushSubscribeReply, PushUnsubscribePayload, PushUnsubscribeReply};

pub(super) async fn handle_push(id: String, request: &str, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(auth) = env.remote_auth() else { return WsReply::err_with_code(id, "AUTH_UNAVAILABLE", "device registry unavailable"); };
    let Some(principal) = env.principal.get() else { return WsReply::err_with_code(id, "AUTH_NOT_A_DEVICE", "device principal required"); };
    let result = (|| -> Result<Value, &'static str> {
        let device_id = crate::web::push::subscriptions::authorize(&auth, principal)?;
        if serde_json::to_vec(payload).map_err(|_| "PUSH_INVALID")?.len() > 8192 { return Err("PUSH_TOO_LARGE"); }
        match request {
            "push.config" => {
                let _: PushConfigPayload = serde_json::from_value(payload.clone()).map_err(|_| "PUSH_INVALID")?;
                let registry = auth.registry.read();
                let device = registry.devices.iter().find(|device| device.id == device_id).ok_or("DEVICE_REVOKED")?;
                if device.revoked { return Err("DEVICE_REVOKED"); }
                match device.approval {
                    crate::web::auth::registry::Approval::Approved => {},
                    crate::web::auth::registry::Approval::Pending => return Err("DEVICE_PENDING"),
                    crate::web::auth::registry::Approval::Rejected => return Err("DEVICE_REJECTED"),
                }
                let key = crate::web::push::vapid::VapidKey::load_or_create(&auth.storage_dir, &std::env::var("TROUPE_VAPID_SUBJECT").unwrap_or_else(|_| "https://troupe.dev".into())).map_err(|_| "PUSH_STORAGE")?;
                log::info!("Remote push configuration served");
                serde_json::to_value(PushConfigReply { public_key: key.public_key(), supported: troupe_protocol::True }).map_err(|_| "PUSH_STORAGE")
            }
            "push.subscribe" => {
                let payload: PushSubscribePayload = serde_json::from_value(payload.clone()).map_err(|_| "PUSH_INVALID")?;
                let subscription_id = auth.push.lock().subscribe(&auth, principal, payload)?;
                Ok(serde_json::to_value(PushSubscribeReply { id: subscription_id }).expect("push reply serializes"))
            }
            _ => {
                let payload: PushUnsubscribePayload = serde_json::from_value(payload.clone()).map_err(|_| "PUSH_INVALID")?;
                auth.push.lock().unsubscribe(&auth, principal, &payload.id)?;
                Ok(serde_json::to_value(PushUnsubscribeReply {}).expect("push reply serializes"))
            }
        }
    })();
    match result {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(code) => { log::warn!("Remote push request refused: {code}"); WsReply::err_with_code(id, code, "push request refused") }
    }
}
