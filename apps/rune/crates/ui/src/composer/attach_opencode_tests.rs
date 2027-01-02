use serde_json::json;

use super::*;
use crate::composer::attach::{plan_file, refusal_toasts};

const WEB: Caps = Caps { image: true, embed: true, temp_files: false, claude: false, opencode: true };
const DESK: Caps = Caps { temp_files: true, ..WEB };
const MIB: usize = 1024 * 1024;

fn file(name: &str, mime: Option<&str>, size: usize) -> Incoming {
    Incoming { name: name.into(), mime: mime.map(str::to_owned), size, path: None }
}

fn local(name: &str, size: usize) -> Incoming {
    Incoming { path: Some(format!("/w/{name}")), ..file(name, None, size) }
}

fn image(mime: &str, bytes: usize) -> Attachment {
    Attachment::Image { id: "i".into(), name: "i".into(), mime_type: mime.into(), base64: crate::composer::base64(&vec![b'a'; bytes]) }
}

#[test]
fn only_the_images_opencode_reads_attach() {
    assert_eq!(plan_file(&file("a.png", None, 9), WEB), Plan::Image { mime: "image/png".into() });
    assert_eq!(plan_file(&file("a", Some("image/jpg"), 9), WEB), Plan::Image { mime: "image/jpeg".into() });
    for name in ["a.bmp", "a.avif", "a.ico", "a.heic", "a.tiff"] {
        assert_eq!(plan_file(&file(name, None, 9), WEB), Plan::Refuse(IMAGE_TYPE), "{name}");
        assert!(reads_picked(name));
    }
    assert_eq!(plan_file(&file("a", Some("image/heic"), 9), WEB), Plan::Refuse(IMAGE_TYPE));
    assert_eq!(plan_file(&file("a.svg", None, 9), WEB), Plan::Embed { mime: SVG.into() });
    assert_eq!(plan_file(&file("a.zip", None, 9), WEB), Plan::Refuse(attach_claude::UNSUPPORTED));
    assert_eq!(refusal_toasts(&[IMAGE_TYPE, EMPTY_IMAGE]), [IMAGE_TYPE, EMPTY_IMAGE]);
}

#[test]
fn an_empty_image_is_refused() {
    assert_eq!(plan_file(&file("a.png", None, 0), WEB), Plan::Refuse(EMPTY_IMAGE));
    assert_eq!(for_send(&[image("image/png", 0)]), Err(STAGED_EMPTY_IMAGE));
}

#[test]
fn a_pdf_goes_as_a_blob_or_a_link() {
    assert_eq!(plan_file(&file("a.pdf", None, 9), WEB), Plan::EmbedBlob { mime: PDF_MIME.into() });
    assert_eq!(plan_file(&file("a.pdf", None, 6 * MIB), WEB), Plan::Refuse(PDF_TOO_LARGE));
    assert_eq!(plan_file(&local("a.pdf", 6 * MIB), DESK), Plan::Link { mime: PDF_MIME.into(), path: "/w/a.pdf".into() });
    assert_eq!(plan_file(&local("a.pdf", 21 * MIB), DESK), Plan::Refuse(PDF_TOO_LARGE));
    assert_eq!(check_pdf(b"%PDF-1.7"), Ok(()));
    assert_eq!(check_pdf(b"junk %PDF-1.7"), Err(NOT_PDF));
}

#[test]
fn a_large_image_is_linked_where_it_can_be() {
    assert_eq!(plan_file(&local("a.png", 6 * MIB), DESK), Plan::Link { mime: "image/png".into(), path: "/w/a.png".into() });
    assert_eq!(plan_file(&file("a.png", None, 6 * MIB), DESK), Plan::TempLink { mime: "image/png".into() });
}

#[test]
fn a_send_checks_what_was_staged() {
    assert!(matches!(for_send(&[image("image/png", 9)]), Ok(Cow::Borrowed(_))));
    assert_eq!(for_send(&[image("image/bmp", 9)]), Err(STAGED_IMAGE_TYPE));
    assert!(matches!(for_send(&[image(SVG, 9)]).unwrap()[0], Attachment::FileEmbed { .. }));
    assert_eq!(for_send(&[image("image/png", 3 * MIB), image("image/png", 3 * MIB)]), Err(TOO_MUCH));
    let pdf = Attachment::FileBlob { id: "p".into(), name: "p.pdf".into(), mime_type: PDF_MIME.into(), base64: "JVBERi0=".into() };
    assert!(for_send(&[pdf]).is_ok());
}

#[test]
fn a_launch_on_opencode_takes_a_pdf() {
    let pdf = Attachment::FileBlob { id: "p".into(), name: "p.pdf".into(), mime_type: PDF_MIME.into(), base64: "JVBERi0=".into() };
    let send = crate::composer::Send::Blocks { wire: vec![pdf.block()], display: None };
    let caps = json!({ "_meta": { "troupe/opencode": { "version": "2.7.0" } } });
    assert_eq!(launch_refusal(&send, "acp-registry:opencode", None, Some(&caps)), None);
    assert_eq!(launch_refusal(&send, "acp-registry:opencode", None, Some(&json!({}))), Some(attach_claude::PDF_ONLY_CLAUDE));
}
