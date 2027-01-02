use std::borrow::Cow;

use model::acp::pdf_block::MAX_PDF_BYTES;
use serde_json::json;

use super::Attachment;
use super::attach::*;
use super::attach_claude::{self as claude, *};

const CLAUDE: Caps = Caps { image: true, embed: true, temp_files: false, claude: true, opencode: false };

fn file(name: &str, mime: Option<&str>, size: usize) -> Incoming {
    Incoming { name: name.into(), mime: mime.map(str::to_owned), size, path: None }
}

fn image(mime: &str) -> Plan {
    Plan::Image { mime: mime.into() }
}

#[test]
fn claude_is_known_by_its_config_or_its_package() {
    assert!(is_claude("acp-registry:claude-acp", None));
    assert!(is_claude("x", Some(&json!({ "command": "/bin/claude-agent-acp" }))));
    assert!(is_claude("x", Some(&json!({ "command": "npx", "args": ["@agentclientprotocol/claude-agent-acp@0.120.1"] }))));
    assert!(!is_claude("acp-registry:codex-acp", Some(&json!({ "name": "claude-agent-acp", "command": "codex-acp" }))));
    assert!(!is_claude("x", None));
}

#[test]
fn only_four_image_types_go_inline() {
    assert_eq!(plan_file(&file("a.png", None, 9), CLAUDE), image("image/png"));
    assert_eq!(plan_file(&file("a", Some("IMAGE/JPG"), 9), CLAUDE), image("image/jpeg"));
    assert_eq!(plan_file(&file("a.jfif", Some("application/octet-stream"), 9), CLAUDE), image("image/jpeg"));
    assert_eq!(plan_file(&file("a.gif", None, 9), CLAUDE), image("image/gif"));
    assert_eq!(plan_file(&file("a.webp", None, MAX_IMAGE_BYTES + 1), CLAUDE), Plan::Refuse(TOO_LARGE));
    for name in ["a.bmp", "a.avif", "a.ico", "a.HEIC", "a.tiff"] {
        assert_eq!(plan_file(&file(name, None, 9), CLAUDE), Plan::Refuse(IMAGE_TYPE), "{name}");
        assert!(reads_picked(name));
    }
    assert_eq!(plan_file(&file("a.bmp", None, 9), Caps { claude: false, opencode: false, ..CLAUDE }), image("image/bmp"));
    assert!(!reads_picked("/x/a.png") && !reads_picked("/x/a.md"));
}

#[test]
fn an_svg_embeds_as_text() {
    let svg = "image/svg+xml".to_owned();
    assert_eq!(plan_file(&file("a.svg", Some("image/svg+xml"), 9), CLAUDE), Plan::Embed { mime: svg.clone() });
    assert_eq!(plan_file(&file("a.svg", None, MAX_EMBED_BYTES + 1), CLAUDE), Plan::Refuse(TOO_LARGE));
    let local = Incoming { path: Some("/x/a.svg".into()), ..file("a.svg", None, MAX_EMBED_BYTES + 1) };
    assert_eq!(plan_file(&local, CLAUDE), Plan::Link { mime: svg, path: "/x/a.svg".into() });
}

#[test]
fn a_pdf_embeds_as_a_blob_up_to_the_cap() {
    let pdf = Plan::EmbedBlob { mime: "application/pdf".into() };
    assert_eq!(plan_file(&file("a.PDF", None, MAX_PDF_BYTES), CLAUDE), pdf);
    assert_eq!(plan_file(&file("scan", Some("application/pdf"), 9), CLAUDE), pdf);
    assert_eq!(plan_file(&file("a.pdf", None, MAX_PDF_BYTES + 1), CLAUDE), Plan::Refuse(PDF_TOO_LARGE));
    assert_eq!(plan_file(&file("a.pdf", None, 9), Caps { embed: false, ..CLAUDE }), Plan::Refuse(NO_EMBED));
    assert_eq!(plan_file(&file("a.zip", None, 9), CLAUDE), Plan::Refuse(claude::UNSUPPORTED));
    assert_eq!(read_limit("a.pdf", None), MAX_PDF_BYTES);
    assert_eq!(refusal_toasts(&[claude::UNSUPPORTED, PDF_TOO_LARGE, PDF_TOO_LARGE]), [PDF_TOO_LARGE, claude::UNSUPPORTED]);
}

#[test]
fn the_cap_fits_one_socket_frame_twice() {
    let encoded = MAX_PDF_BYTES.div_ceil(3) * 4;
    assert!(2 * encoded < 14 * 1024 * 1024, "room is left under the 16 MiB frame");
}

#[test]
fn a_pdf_needs_its_header_and_room() {
    assert_eq!(check_pdf(b"%PDF-1.4", 0), Ok(()));
    assert_eq!(check_pdf(b"\n%PDF-1.4", MAX_PDF_BYTES - 9), Ok(()));
    assert_eq!(check_pdf(b"%PDF-1.4", MAX_PDF_BYTES - 7), Err(PDF_TOO_LARGE));
    assert_eq!(check_pdf(b"", 0), Err(NOT_PDF));
    assert_eq!(check_pdf(b"<html>", 0), Err(NOT_PDF));
}

#[test]
fn a_staged_pdf_round_trips_and_goes_only_to_claude() {
    let pdf = Attachment::FileBlob { id: "a".into(), name: "a b.pdf".into(), mime_type: "application/pdf".into(), base64: "JVBERi0=".into() };
    assert_eq!(serde_json::from_value::<Attachment>(serde_json::to_value(&pdf).unwrap()).unwrap(), pdf);
    assert_eq!(pdf.block(), json!({ "type": "resource", "resource": { "uri": "attachment:///a%20b.pdf", "mimeType": "application/pdf", "blob": "JVBERi0=" } }));
    assert_eq!((pdf.size(), pdf.has_preview(), pdf_bytes(std::slice::from_ref(&pdf))), (Some(5), false, 5));
    assert!(matches!(for_send(std::slice::from_ref(&pdf), true), Ok(Cow::Borrowed(_))));
    assert_eq!(for_send(&[pdf], false), Err(PDF_ONLY_CLAUDE));
}

#[test]
fn send_mends_or_stops_images_staged_for_another_agent() {
    let staged = |mime: &str, bytes: &[u8]| Attachment::Image { id: "i".into(), name: "n".into(), mime_type: mime.into(), base64: super::base64(bytes) };
    let svg = [staged("image/svg+xml", b"<svg/>")];
    assert_eq!(for_send(&svg, true).unwrap()[0].block()["resource"]["text"], "<svg/>");
    assert!(matches!(for_send(&svg, false), Ok(Cow::Borrowed(_))));
    assert_eq!(for_send(&[staged("image/jpg", b"x")], true).unwrap()[0].mime_type(), "image/jpeg");
    assert_eq!(for_send(&[staged("image/bmp", b"x")], true), Err(STAGED_IMAGE_TYPE));
}

#[test]
fn a_launch_sends_a_pdf_only_to_claude() {
    let pdf = Attachment::FileBlob { id: "a".into(), name: "a.pdf".into(), mime_type: "application/pdf".into(), base64: "JVBERi0=".into() };
    let send = super::Send::Blocks { wire: vec![pdf.block()], display: None };
    assert_eq!(launch_refusal(&send, "acp-registry:claude-acp", None), None);
    assert_eq!(launch_refusal(&send, "mine", Some(&json!({ "command": "claude-agent-acp" }))), None);
    assert_eq!(launch_refusal(&send, "acp-registry:codex-acp", None), Some(PDF_ONLY_CLAUDE));
    assert_eq!(launch_refusal(&super::Send::Text { text: "hi".into() }, "x", None), None);
}
