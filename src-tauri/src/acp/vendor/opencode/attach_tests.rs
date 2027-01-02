use super::*;
use crate::acp::vendor::opencode::tests::Rig;
use crate::acp::vendor::opencode::commands;

fn file(rig: &Rig, name: &str, size: u64) -> PathBuf {
    let path = PathBuf::from(rig.cwd()).join(name);
    std::fs::File::create(&path).unwrap().set_len(size).unwrap();
    path
}

fn link(path: &Path) -> Value {
    let uri = url::Url::from_file_path(path).unwrap();
    json!({ "type": "resource_link", "uri": uri.as_str(), "name": name_of(path), "mimeType": "text/plain" })
}

fn send(rig: &mut Rig, method: &str, prompt: Value) -> Out {
    rig.host(5, method, json!({ "sessionId": "ses_1", "prompt": prompt }))
}

fn sent(out: &Out) -> &[Value] {
    list(&out.agent[0]["params"], "prompt")
}

fn words(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

#[test]
fn a_file_over_the_limit_goes_as_its_path() {
    let mut rig = Rig::new();
    let big = file(&rig, "big.log", MAX_BYTES + 1);
    let fits = file(&rig, "fits.log", MAX_BYTES);
    let out = send(&mut rig, "session/prompt", json!([words("look"), link(&big), link(&fits)]));
    let blocks = sent(&out);
    assert_eq!(blocks[0], words("look"));
    assert_eq!(blocks[1]["type"], "text");
    assert!(blocks[1]["text"].as_str().unwrap().contains(&*big.to_string_lossy()));
    assert!(!commands::for_model(&blocks[1]));
    assert_eq!(blocks[2], link(&fits));
    assert_eq!(out.host.len(), 1, "one notice");
    assert!(out.host[0].to_string().contains("big.log was sent as a path"));
}

#[test]
fn the_path_stays_out_of_a_commands_arguments() {
    let mut rig = Rig::new();
    let big = file(&rig, "big.log", MAX_BYTES + 1);
    let out = send(&mut rig, "session/prompt", json!([words("/review now"), link(&big)]));
    assert!(commands::for_model(&sent(&out)[1]));
    assert_eq!(visible(&out.agent[0]["params"]["prompt"]), "/review now");
}

#[test]
fn a_steer_is_guarded_without_a_notice() {
    let mut rig = Rig::new();
    let big = file(&rig, "big.log", MAX_BYTES + 1);
    let out = send(&mut rig, "_session/steering", json!([words("and"), link(&big)]));
    assert_eq!(sent(&out)[1]["type"], "text");
    assert!(out.host.is_empty());
}

#[test]
fn a_raw_hash_in_a_link_is_escaped() {
    let mut rig = Rig::new();
    let path = file(&rig, "c#.txt", 3);
    // The file the raw link would name.
    file(&rig, "c", 3);
    let mut raw = link(&path);
    raw["uri"] = json!(raw["uri"].as_str().unwrap().replace("%23", "#"));
    let out = send(&mut rig, "session/prompt", json!([words("look"), raw]));
    assert_eq!(sent(&out)[1], link(&path));
}

#[cfg(unix)]
#[test]
fn a_raw_question_mark_in_a_link_is_escaped() {
    let mut rig = Rig::new();
    let path = file(&rig, "q?x.txt", 3);
    let mut raw = link(&path);
    raw["uri"] = json!(raw["uri"].as_str().unwrap().replace("%3F", "?"));
    let out = send(&mut rig, "session/prompt", json!([words("look"), raw]));
    assert_eq!(sent(&out)[1], link(&path));
}

#[test]
fn a_real_fragment_stays() {
    let mut rig = Rig::new();
    let path = file(&rig, "a.txt", 3);
    let mut part = link(&path);
    part["uri"] = json!(format!("{}#L1", part["uri"].as_str().unwrap()));
    let out = send(&mut rig, "session/prompt", json!([words("look"), part]));
    assert_eq!(sent(&out)[1], part);
}

#[test]
fn an_empty_image_is_left_out() {
    let mut rig = Rig::new();
    let out = send(&mut rig, "session/prompt", json!([words("look"), { "type": "image", "mimeType": "image/png", "data": "" }]));
    assert_eq!(sent(&out), [words("look")]);
    assert_eq!(out.host.len(), 1);
}
