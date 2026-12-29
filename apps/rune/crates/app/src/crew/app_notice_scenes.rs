//! Scenes of the row for an app that needs a sign-in, for the snapshot runner.

use serde_json::json;

use crate::State;

/// `--scene crew-member-app-signing-in`: Gmail's sign-in is open in the browser, and Sheets is
/// looked at again after one.
pub fn signing_in_scene(s: &mut State) {
    super::member_app_sign_in_scene(s);
    let acp = &mut s.session.chat.acp;
    acp.mcp_oauth_connecting.insert("gmail".into(), json!(true));
    acp.mcp_probe_status.insert("sheets".into(), json!("authRequired"));
    acp.mcp_probing.insert("sheets".into(), json!(true));
}
