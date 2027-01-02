//! The `/terminal/ws` machine with no network: the test plays the host.

use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::terminal::WebTerminalRequestType;

use crate::ledger_tests::pass_minutes;
use crate::machine::{Effect, Event, Machine, SocketEvent};
use crate::reconnect_tests::config;
use crate::terminal::{Command, Output, TerminalClient};

struct Host {
    client: TerminalClient,
    now: f64,
    socket: Option<Attempt>,
    opens: Vec<String>,
    sent: Vec<Value>,
    closed: Vec<Attempt>,
}

impl Host {
    fn new() -> Self {
        Self {
            client: TerminalClient::new(config()),
            now: 0.0,
            socket: None,
            opens: Vec::new(),
            sent: Vec::new(),
            closed: Vec::new(),
        }
    }

    fn step(&mut self, event: Event<Command>) -> Vec<Output> {
        let mut out = Vec::new();
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, url } => {
                    self.opens.push(url);
                    self.socket = Some(socket);
                }
                Effect::Send { text, .. } => self.sent.push(serde_json::from_str(&text).unwrap()),
                Effect::Close { socket } => self.closed.push(socket),
                Effect::Sign { .. } | Effect::WakeAt(_) => {}
                Effect::Output(o) => out.push(o),
            }
        }
        out
    }

    fn frame(&mut self, frame: Value) -> Vec<Output> {
        let socket = self.socket.unwrap();
        self.step(Event::Socket(SocketEvent::Text(socket, frame.to_string())))
    }

    fn request(&self, kind: &str) -> Value {
        self.sent
            .iter()
            .rev()
            .find(|r| r["type"] == kind)
            .cloned()
            .unwrap_or_else(|| panic!("no {kind} sent"))
    }

    fn connect(&mut self) {
        self.step(Event::Start);
        self.step(Event::Socket(SocketEvent::Opened(self.socket.unwrap())));
        let id = self.request("authenticate")["id"].clone();
        self.frame(json!({ "id": id, "success": true, "data": {} }));
    }

    fn route(&mut self, base_url: &str) {
        self.step(Event::Command(Command::Route { host_id: "host-1".into(), base_url: base_url.into() }));
    }

    fn attach(&mut self) -> Value {
        self.step(Event::Command(Command::Attach {
            terminal_id: "term-1".into(),
            claim: "claim-1".into(),
            log_epoch: None,
            last_seq: 0,
        }));
        self.request("attach")["id"].clone()
    }
}

#[test]
fn the_terminal_authenticate_carries_the_host_local_credential() {
    let mut host = Host::new();
    host.client = TerminalClient::new(crate::machine::Config {
        host_local: Some(crate::machine::HostLocalCredential::new(|| Some("credential".into()))),
        device: None,
        ..config()
    });
    host.step(Event::Start);
    host.step(Event::Socket(SocketEvent::Opened(host.socket.unwrap())));
    assert_eq!(
        host.request("authenticate")["payload"]["hostLocalToken"],
        "credential",
        "the desktop app proves itself on /terminal/ws as it does on /ws"
    );
}

fn data(seq: u64) -> Value {
    json!({ "type": "data", "terminalId": "term-1", "seq": seq, "data": [104, 105] })
}

#[test]
fn a_late_refusal_for_a_replaced_attach_leaves_the_new_one_alone() {
    let mut host = Host::new();
    host.connect();
    let first = host.attach();
    host.step(Event::Command(Command::Detach {
        terminal_id: "term-1".into(),
    }));
    host.attach();

    let late =
        host.frame(json!({ "id": first, "success": false, "error": "no", "code": "FORBIDDEN" }));
    assert_eq!(late, vec![]);

    assert_eq!(
        host.frame(data(1)),
        vec![Output::Data {
            terminal_id: "term-1".into(),
            seq: 1,
            bytes: b"hi".to_vec()
        }]
    );
}

/// An app from before this doesn't ask, and the host then sends numbers. This one must ask each time it
/// attaches, also after a reconnect, and show the same whatever host answers.
#[test]
fn the_app_asks_for_base64_and_shows_what_either_host_sends() {
    let snapshot = json!({ "cwd": "/w", "gitBranch": null, "gitStatus": null, "exitCode": null, "exited": false });
    let shown = |kind: &str, bytes: Value, more: Value| {
        let mut host = Host::new();
        host.connect();
        host.attach();
        assert_eq!(host.request("attach")["payload"]["output"], "base64");
        let chunks = json!([{ "seq": 1, "data": bytes }, { "seq": 2, "data": more }]);
        let mut out = host.frame(json!({ "type": format!("replay{kind}"), "terminalId": "term-1", "chunks": chunks, "gap": false, "reset": false,
            "logEpoch": "e", "latestSeq": 2, "snapshot": snapshot }));
        out.extend(host.frame(json!({ "type": format!("data{kind}"), "terminalId": "term-1", "seq": 3, "data": more })));
        host.step(Event::Socket(SocketEvent::Closed { socket: host.socket.unwrap(), code: Some(1006) }));
        host.sent.clear();
        host.now += 120.0;
        host.step(Event::Tick);
        host.step(Event::Socket(SocketEvent::Opened(host.socket.unwrap())));
        let id = host.request("authenticate")["id"].clone();
        host.frame(json!({ "id": id, "success": true, "data": {} }));
        let again = &host.request("attach")["payload"];
        assert_eq!((&again["output"], &again["lastSeq"]), (&json!("base64"), &json!(3)));
        out.retain(|output| matches!(output, Output::Replay { .. } | Output::Data { .. }));
        out
    };
    let old = shown("", json!([104, 105]), json!([0, 255, 10]));
    let Output::Replay { bytes, .. } = &old[0] else { panic!("{old:?}") };
    assert_eq!(bytes, b"hi\x00\xff\n");
    assert_eq!(old.len(), 2);
    assert_eq!(shown("_base64", json!("aGk="), json!("AP8K")), old);
}

impl Host {
    fn call(&mut self, call: u64, kind: WebTerminalRequestType, payload: Value) -> Vec<Output> {
        self.step(Event::Command(Command::Call { call, kind, payload, ledgered: true }))
    }

    /// The host's answer to the last write: its first run still goes on.
    fn still_running(&mut self) {
        let id = self.request("write")["id"].clone();
        self.frame(json!({ "id": id, "success": true, "data": { "receipt": "in_progress" } }));
    }

    /// The socket dies with `minutes` until the next one is up. What of `kind` goes out on it, and the replies.
    fn come_back_after(&mut self, minutes: u64, kind: &str) -> (usize, Vec<Output>) {
        let before = self.sent.iter().filter(|frame| frame["type"] == kind).count();
        let mut out = self.step(Event::Socket(SocketEvent::Closed { socket: self.socket.unwrap(), code: Some(1006) }));
        pass_minutes(minutes);
        self.now += 10.0;
        out.extend(self.step(Event::Tick));
        out.extend(self.step(Event::Socket(SocketEvent::Opened(self.socket.unwrap()))));
        let id = self.request("authenticate")["id"].clone();
        out.extend(self.frame(json!({ "id": id, "success": true, "data": {} })));
        out.retain(|output| matches!(output, Output::Reply { .. }));
        (self.sent.iter().filter(|frame| frame["type"] == kind).count() - before, out)
    }
}

/// A laptop closed right after Return, and opened again an hour later: the host ran the command,
/// the reply never came, and the host has forgotten the id. Sent again, the command would run twice.
#[test]
fn a_command_typed_an_hour_ago_does_not_run_a_second_time() {
    let mut host = Host::new();
    host.connect();
    host.attach();
    host.call(7, WebTerminalRequestType::Write, json!({ "terminalId": "term-1", "data": "git push\r" }));

    let (again, replies) = host.come_back_after(61, "write");

    assert_eq!(again, 0);
    let [Output::Reply { call: 7, result: Err(error) }] = &replies[..] else { panic!("{replies:?}") };
    assert_eq!(error.code, "OUTCOME_UNKNOWN");
    assert!(error.message.contains("Check the terminal"), "{}", error.message);
}

#[test]
fn a_reconnect_within_the_hosts_memory_sends_the_write_again() {
    let mut host = Host::new();
    host.connect();
    host.attach();
    host.call(7, WebTerminalRequestType::Write, json!({ "terminalId": "term-1", "data": "ls\r" }));
    let first = host.request("write")["commandId"].clone();
    assert_eq!(host.come_back_after(30, "write"), (1, vec![]));
    assert_eq!(host.request("write")["commandId"], first);
    // Lost once more. The time counts from the first send, as the host's does.
    let (again, replies) = host.come_back_after(21, "write");
    assert_eq!((again, replies.len()), (0, 1));
}

/// What was typed while the socket was down never reached the host, so it can't have run.
#[test]
fn input_that_was_never_sent_goes_out_however_long_it_took() {
    let mut host = Host::new();
    host.connect();
    host.attach();
    host.step(Event::Socket(SocketEvent::Closed { socket: host.socket.unwrap(), code: Some(1006) }));
    assert!(host.call(7, WebTerminalRequestType::Write, json!({ "terminalId": "term-1", "data": "ls\r" })).is_empty());
    host.now += 10.0;
    host.step(Event::Tick);
    assert_eq!(host.come_back_after(24 * 60, "write"), (1, vec![]));
}

/// Closing a terminal twice does no harm, and a refusal would bring its tab back.
#[test]
fn a_terminal_closed_before_a_long_break_is_still_closed() {
    let mut host = Host::new();
    host.connect();
    host.call(7, WebTerminalRequestType::Kill, json!({ "terminalId": "term-1" }));
    assert_eq!(host.come_back_after(24 * 60, "kill"), (1, vec![]));
}

/// The host says that the first run still goes on: it remembers the command from then on.
#[test]
fn a_command_that_still_ran_a_while_ago_is_asked_about_again() {
    let mut host = Host::new();
    host.connect();
    host.attach();
    host.call(7, WebTerminalRequestType::Write, json!({ "terminalId": "term-1", "data": "x" }));
    assert_eq!(host.come_back_after(45, "write"), (1, vec![]));
    host.still_running();
    assert_eq!(host.come_back_after(45, "write"), (1, vec![]));
}

/// The host said so before the computer slept, and the answer is read an hour later: by then the host can have
/// forgotten the command.
#[test]
fn an_old_answer_that_a_command_still_runs_is_not_taken_for_a_new_one() {
    let mut host = Host::new();
    host.connect();
    host.attach();
    host.call(7, WebTerminalRequestType::Write, json!({ "terminalId": "term-1", "data": "x" }));
    pass_minutes(61);
    host.still_running();
    let (again, replies) = host.come_back_after(0, "write");
    assert_eq!((again, replies.len()), (0, 1));
}

/// The computer sleeps in the second before the app asks again, and the socket still looks alive after it.
#[test]
fn a_command_that_waits_to_ask_again_is_given_up_after_an_hour_too() {
    let mut host = Host::new();
    host.connect();
    host.attach();
    host.call(7, WebTerminalRequestType::Write, json!({ "terminalId": "term-1", "data": "x" }));
    host.still_running();
    let sent = host.sent.len();
    pass_minutes(61);
    host.now += 2.0;
    let out = host.step(Event::Tick);
    assert!(host.sent[sent..].iter().all(|frame| frame["type"] != "write"), "sent again");
    assert!(matches!(&out[..], [Output::Reply { call: 7, result: Err(error) }] if error.code == "OUTCOME_UNKNOWN"), "{out:?}");
}

#[test]
fn a_refusal_for_the_current_attach_loses_the_terminal() {
    let mut host = Host::new();
    host.connect();
    let id = host.attach();

    let out = host.frame(json!({ "id": id, "success": false, "error": "no", "code": "FORBIDDEN" }));

    assert!(matches!(&out[..], [Output::Lost { terminal_id, .. }] if terminal_id == "term-1"));
}

/// A host after an update can answer in a way this client can't read. The request ends all the
/// same, and says that nobody knows whether it ran.
#[test]
fn a_terminal_reply_no_type_reads_still_ends_its_request() {
    for (reply, result) in [
        (json!({ "success": true }), Ok(Value::Null)),
        (json!({ "success": "no", "code": "NEW_CODE", "error": "why" }), Err("NEW_CODE")),
        (json!({ "success": false }), Err("OUTCOME_UNKNOWN")),
        (json!({}), Err("OUTCOME_UNKNOWN")),
    ] {
        let mut host = Host::new();
        host.connect();
        let kind = troupe_protocol::terminal::WebTerminalRequestType::CommandEditorSubmit;
        host.step(Event::Command(Command::Call { call: 7, kind, payload: json!({}), ledgered: false }));
        let mut frame = reply.clone();
        frame["id"] = host.request("command_editor_submit")["id"].clone();
        let out = host.frame(frame);
        let [Output::Reply { call: 7, result: got }] = &out[..] else { panic!("{reply}: {out:?}") };
        assert_eq!(got.as_ref().map_err(|error| error.code.as_str()), result.as_ref().map_err(|code| *code), "{reply}");
    }
}

/// The terminal's output came before the answer: it is attached.
#[test]
fn an_attach_answered_without_data_still_counts() {
    let mut host = Host::new();
    host.connect();
    let id = host.attach();
    assert_eq!(host.frame(json!({ "id": id, "success": true })), vec![]);
    let sent = host.sent.len();
    host.frame(json!({ "type": "gap", "terminalId": "term-1", "lastSeq": 3 }));
    assert_eq!(host.sent.len(), sent + 1, "and it can ask for what it missed");
}

/// The app attaches a lost terminal again from where its output stands, or the text would show twice.
#[test]
fn a_lost_terminal_says_where_its_output_stands() {
    let mut host = Host::new();
    host.connect();
    let id = host.attach();
    host.frame(json!({
        "type": "replay", "terminalId": "term-1", "chunks": [], "gap": false, "reset": false, "logEpoch": "e1", "latestSeq": 4,
        "snapshot": { "cwd": null, "gitBranch": null, "gitStatus": null, "exitCode": null, "exited": false }
    }));
    host.frame(json!({ "id": id, "success": true, "data": {} }));
    host.frame(data(5));
    host.frame(data(7));
    let id = host.request("attach")["id"].clone();
    let out = host.frame(json!({ "id": id, "success": false, "error": "no", "code": "UNAUTHORIZED" }));
    assert!(matches!(&out[..], [Output::Lost { log_epoch: Some(epoch), last_seq: 5, .. }] if epoch == "e1"), "{out:?}");
}

/// A busy terminal on a slow connection: each chunk after a hole asked for the whole recent output again, which made the
/// connection slower still.
#[test]
fn output_after_a_hole_asks_for_what_is_missing_once() {
    let mut host = Host::new();
    host.connect();
    let id = host.attach();
    host.frame(json!({ "id": id, "success": true, "data": {} }));
    host.frame(data(1));
    let attaches = |host: &Host| host.sent.iter().filter(|r| r["type"] == "attach").count();
    let before = attaches(&host);
    for seq in 3..=20 {
        assert_eq!(host.frame(data(seq)), vec![], "chunk 2 is missing");
    }
    assert_eq!(attaches(&host) - before, 1, "one request is on its way already");
    let id = host.request("attach")["id"].clone();
    host.frame(json!({
        "type": "replay", "terminalId": "term-1", "chunks": [], "gap": false, "reset": false, "logEpoch": "e1", "latestSeq": 20,
        "snapshot": { "cwd": null, "gitBranch": null, "gitStatus": null, "exitCode": null, "exited": false }
    }));
    host.frame(json!({ "id": id, "success": true, "data": {} }));
    assert_eq!(attaches(&host) - before, 1, "its answer held all of them");
}

#[test]
fn an_idle_terminal_socket_is_not_replaced() {
    let mut host = Host::new();
    host.connect();
    host.attach();

    let mut out = Vec::new();
    for _ in 0..120 {
        host.now += 1.0;
        out.extend(host.step(Event::Tick));
    }

    assert_eq!(out, vec![]);
    assert_eq!(host.closed, vec![]);
}

/// A phone hides the page and its network drops the socket without a close.
#[test]
fn a_page_back_after_half_a_minute_attaches_on_a_new_socket_where_it_was() {
    let mut host = Host::new();
    host.connect();
    let id = host.attach();
    host.frame(json!({ "id": id, "success": true, "data": { "logEpoch": "e1", "lastSeq": 0, "chunks": [] } }));
    host.frame(data(1));
    host.frame(data(2));
    let first = host.socket.unwrap();

    host.now = 30.0;
    host.step(Event::Command(Command::Returned { away_s: 30.0 }));
    assert_eq!(host.closed, vec![], "a short look elsewhere keeps the socket");

    host.now = 150.0;
    host.step(Event::Command(Command::Returned { away_s: 120.0 }));
    assert_eq!(host.closed, [first]);
    host.now = 160.0;
    host.step(Event::Tick);
    assert_eq!(host.opens.len(), 2);
    let second = host.socket.unwrap();
    host.step(Event::Socket(SocketEvent::Opened(second)));
    let id = host.request("authenticate")["id"].clone();
    host.frame(json!({ "id": id, "success": true, "data": {} }));
    let attach = host.request("attach");
    assert_eq!((attach["payload"]["terminalId"].as_str(), attach["payload"]["lastSeq"].as_u64()), (Some("term-1"), Some(2)), "{attach}");
}

#[test]
fn a_call_handle_already_in_use_is_refused() {
    let mut host = Host::new();
    host.connect();
    let call = || {
        Event::Command(Command::Call {
            call: 2,
            kind: troupe_protocol::terminal::WebTerminalRequestType::GetCwd,
            payload: json!({ "terminalId": "term-1" }),
            ledgered: false,
        })
    };
    host.step(call());

    let out = host.step(call());

    assert!(
        matches!(&out[..], [Output::Reply { call: 2, result: Err(e) }] if e.code == "DUPLICATE_CALL"),
        "{out:?}"
    );
}

const FIRST: &str = "ws://127.0.0.1:8190/terminal/ws";
const SECOND: &str = "ws://192.168.1.20:8190/terminal/ws";

#[test]
fn a_new_route_while_dialing_gives_up_that_socket_and_dials_the_new_address() {
    let mut host = Host::new();
    host.step(Event::Start);
    let dialing = host.socket.unwrap();

    host.route("http://192.168.1.20:8190");

    assert_eq!(host.closed, [dialing]);
    assert_eq!(host.opens, [FIRST, SECOND]);
}

#[test]
fn a_new_route_leaves_a_live_socket_and_the_next_dial_uses_it() {
    let mut host = Host::new();
    host.connect();

    host.route("http://192.168.1.20:8190");

    assert_eq!(host.closed, vec![]);
    assert_eq!(host.opens, [FIRST]);

    host.step(Event::Socket(SocketEvent::Closed { socket: host.socket.unwrap(), code: Some(1006) }));
    host.now = 10.0;
    host.step(Event::Tick);
    assert_eq!(host.opens, [FIRST, SECOND]);
}

#[test]
fn a_route_the_next_dial_already_uses_changes_nothing() {
    let mut host = Host::new();
    host.step(Event::Start);

    host.route("http://127.0.0.1:8190");
    assert_eq!(host.opens, [FIRST]);

    host.route("http://192.168.1.20:8190");
    host.route("http://192.168.1.20:8190");
    assert_eq!(host.opens, [FIRST, SECOND]);
}

#[test]
fn a_terminal_that_waits_for_the_link_dials_only_the_address_it_reports() {
    let mut host = Host::new();
    host.client = TerminalClient::new(config()).awaiting_route(true);
    host.step(Event::Start);
    host.now = 60.0;
    host.step(Event::Tick);
    assert!(host.opens.is_empty(), "{:?}", host.opens);

    host.route("http://192.168.1.20:8190");
    assert_eq!(host.opens, [SECOND]);
}

/// The host side of a relay `/terminal/ws` channel: signs the E2EE hello with
/// the host key and seals/opens frames like `src-tauri/src/remote/e2ee.rs`.
mod relay {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, UnboundKey};
    use ring::agreement::{
        ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey as AgreementPublicKey, agree_ephemeral,
    };
    use ring::hkdf::{HKDF_SHA256, Salt};
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
    use rune_core::machine::Attempt;
    use serde_json::{Value, json};

    use crate::device::{DeviceAuth, DeviceCredentialStore, MemoryDeviceStore, generate_device_key};
    use crate::e2ee::{
        Aes256KeyLen, DIR_CLIENT_TO_HOST, DIR_HOST_TO_CLIENT, E2EE_VERSION, E2eeClientFrame,
        E2eeEncryptedFrame, E2eeHelloFrame, decode_p256_spki_raw, e2ee_hello_transcript,
        encode_p256_spki, make_nonce,
    };
    use crate::machine::{Effect, Event, Machine, SocketEvent};
    use crate::terminal::TerminalClient;

    const HOST: &str = "host-1";
    const CHANNEL: &str = "chan-term";

    struct RelayHost {
        id: &'static str,
        pair: EcdsaKeyPair,
        spki: String,
        rng: SystemRandom,
    }

    impl RelayHost {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            let pair =
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
            let spki = encode_p256_spki(pair.public_key().as_ref());
            Self { id: HOST, pair, spki, rng }
        }

        fn hello(&self) -> (EphemeralPrivateKey, String) {
            let eph = EphemeralPrivateKey::generate(&ECDH_P256, &self.rng).unwrap();
            let eph_spki = encode_p256_spki(eph.compute_public_key().unwrap().as_ref());
            let sig = self
                .pair
                .sign(&self.rng, e2ee_hello_transcript(self.id, CHANNEL, &eph_spki).as_bytes())
                .unwrap();
            let hello = serde_json::to_string(&E2eeHelloFrame {
                kind: "e2ee_hello".into(),
                version: E2EE_VERSION,
                host_id: self.id.into(),
                channel_id: CHANNEL.into(),
                host_public_spki: self.spki.clone(),
                ephemeral_spki: eph_spki,
                signature: B64.encode(sig.as_ref()),
            })
            .unwrap();
            (eph, hello)
        }
    }

    struct Keys {
        recv: LessSafeKey,
        send: LessSafeKey,
    }

    fn keys(eph: EphemeralPrivateKey, client_reply: &str) -> Keys {
        let reply: E2eeClientFrame = serde_json::from_str(client_reply).unwrap();
        let client_raw = decode_p256_spki_raw(&reply.ephemeral_spki).unwrap();
        let shared =
            agree_ephemeral(eph, &AgreementPublicKey::new(&ECDH_P256, &client_raw), |s| s.to_vec()).unwrap();
        let prk = Salt::new(HKDF_SHA256, CHANNEL.as_bytes()).extract(&shared);
        let key = |info: &[u8]| {
            let mut k = [0u8; 32];
            prk.expand(&[info], Aes256KeyLen).and_then(|okm| okm.fill(&mut k)).unwrap();
            LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &k).unwrap())
        };
        Keys { recv: key(b"troupe-e2ee-c2h-v1"), send: key(b"troupe-e2ee-h2c-v1") }
    }

    impl Keys {
        fn seal(&self, seq: u64, plain: &str) -> String {
            let mut buf = plain.as_bytes().to_vec();
            self.send
                .seal_in_place_append_tag(make_nonce(DIR_HOST_TO_CLIENT, seq), Aad::empty(), &mut buf)
                .unwrap();
            serde_json::to_string(&E2eeEncryptedFrame { kind: "e2ee_msg".into(), seq, ct: B64.encode(&buf) })
                .unwrap()
        }

        fn open(&self, wire: &str) -> Value {
            let frame: E2eeEncryptedFrame = serde_json::from_str(wire).unwrap();
            let mut ct = B64.decode(&frame.ct).unwrap();
            let plain = self
                .recv
                .open_in_place(make_nonce(DIR_CLIENT_TO_HOST, frame.seq), Aad::empty(), &mut ct)
                .unwrap();
            serde_json::from_slice(plain).unwrap()
        }
    }

    fn relay_config(device: DeviceAuth) -> crate::machine::Config {
        let mut config = crate::reconnect_tests::config();
        config.base_url = format!("https://connect.example.com/v1/relay/{HOST}");
        config.token = None;
        config.device = Some(device);
        config
    }

    fn enrolled_device(host_spki: &str) -> DeviceAuth {
        let store = std::sync::Arc::new(MemoryDeviceStore::default());
        enroll(&store, HOST, host_spki);
        DeviceAuth::new(store)
    }

    fn enroll(store: &MemoryDeviceStore, host_id: &str, host_spki: &str) {
        let mut record = generate_device_key().unwrap();
        record.host_public_spki = Some(host_spki.to_owned());
        record.credential = Some("device-credential".into());
        record.device_id = Some("registry-device".into());
        store.try_save(host_id, &record).unwrap();
    }

    fn effects(client: &mut TerminalClient, event: Event<crate::terminal::Command>) -> Vec<Effect<crate::terminal::Output>> {
        client.step(event, 0.0).into_iter().collect()
    }

    fn open(client: &mut TerminalClient) -> Attempt {
        let fx = effects(client, Event::Start);
        let Some(Effect::Open { socket, url }) = fx.into_iter().find(|e| matches!(e, Effect::Open { .. })) else {
            panic!("the terminal client did not open a socket");
        };
        assert_eq!(url, format!("wss://connect.example.com/v1/relay/{HOST}/terminal/ws"));
        let fx = effects(client, Event::Socket(SocketEvent::Opened(socket)));
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Send { .. })),
            "nothing may be sent before the E2EE handshake: {fx:?}"
        );
        socket
    }

    /// #2844 review: `/terminal/ws` over the relay runs the E2EE handshake pinned
    /// to the host key and authenticates with the device credential, sealed.
    #[test]
    fn a_relay_terminal_socket_is_end_to_end_encrypted_and_device_signed() {
        let host = RelayHost::new();
        let mut client = TerminalClient::new(relay_config(enrolled_device(&host.spki)));
        let socket = open(&mut client);

        let (eph, hello) = host.hello();
        let fx = effects(&mut client, Event::Socket(SocketEvent::Text(socket, hello)));
        let Some(Effect::Send { text: reply, .. }) = fx.first() else {
            panic!("expected the e2ee_client reply, got {fx:?}");
        };
        assert!(reply.contains("e2ee_client"));
        assert!(
            !fx.iter().skip(1).any(|e| matches!(e, Effect::Send { .. })),
            "no plaintext authenticate before the challenge: {fx:?}"
        );
        let keys = keys(eph, reply);

        let challenge = json!({
            "type": "authChallenge",
            "payload": {
                "version": 2,
                "hostId": HOST,
                "publicSpki": host.spki,
                "nonce": "nonce-1",
                "expiresAt": u64::MAX,
                "carrier": "terminal/ws",
            }
        });
        let fx = effects(
            &mut client,
            Event::Socket(SocketEvent::Text(socket, keys.seal(0, &challenge.to_string()))),
        );
        let sends: Vec<&String> = fx
            .iter()
            .filter_map(|e| match e {
                Effect::Send { text, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(sends.len(), 1, "{fx:?}");
        assert!(!sends[0].contains("device-credential"), "the credential left in plaintext");
        let auth = keys.open(sends[0]);
        assert_eq!(auth["type"], "authenticate");
        assert_eq!(auth["payload"]["credential"], "device-credential");
        assert_eq!(auth["payload"]["version"], 2);
        assert!(auth["payload"].get("token").is_none());
    }

    /// The terminal never redeems a pairing code or a grant: `/ws` enrolls the device. Until then
    /// it stays off the relay, which counts each socket against this device's address.
    #[test]
    fn an_unenrolled_device_dials_the_relay_once_ws_has_enrolled_it() {
        let store = std::sync::Arc::new(MemoryDeviceStore::default());
        let mut client = TerminalClient::new(relay_config(DeviceAuth::new(store.clone())));
        let mut dials = |event, now| {
            client.step(event, now).into_iter().filter(|e| matches!(e, Effect::Open { .. })).count()
        };
        assert_eq!(dials(Event::Start, 0.0), 0);
        let before: usize = (1..60).map(|second| dials(Event::Tick, f64::from(second))).sum();
        assert_eq!(before, 0);

        enroll(&store, HOST, &RelayHost::new().spki);

        let after: usize = (60..72).map(|second| dials(Event::Tick, f64::from(second))).sum();
        assert_eq!(after, 1);
    }

    /// A key refused on `/ws` while this socket was opening is gone by the hello.
    #[test]
    fn a_key_dropped_while_the_relay_socket_opened_sends_nothing() {
        let host = RelayHost::new();
        let device = enrolled_device(&host.spki);
        let mut client = TerminalClient::new(relay_config(device.clone()));
        let socket = open(&mut client);
        device.refused(HOST, "DEVICE_REVOKED");
        let (_, hello) = host.hello();
        let fx = effects(&mut client, Event::Socket(SocketEvent::Text(socket, hello)));
        assert!(fx.iter().any(|e| matches!(e, Effect::Close { socket: s } if *s == socket)));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Send { .. })), "{fx:?}");
    }

    /// A hello signed by another key is refused.
    #[test]
    fn a_relay_hello_from_another_key_is_refused() {
        let host = RelayHost::new();
        let impostor = RelayHost::new();
        let mut client = TerminalClient::new(relay_config(enrolled_device(&host.spki)));
        let socket = open(&mut client);
        let (_, hello) = impostor.hello();
        let fx = effects(&mut client, Event::Socket(SocketEvent::Text(socket, hello)));
        assert!(fx.iter().any(|e| matches!(e, Effect::Close { .. })));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Send { .. })), "{fx:?}");
    }

    /// Move the client to [`HOST`] at `base_url`; the socket it dials there, the URL and the
    /// sockets it closed.
    fn reroute(client: &mut TerminalClient, base_url: &str) -> (Attempt, String, Vec<Attempt>) {
        let route = crate::terminal::Command::Route { host_id: HOST.into(), base_url: base_url.into() };
        let (mut dialed, mut closed) = (None, Vec::new());
        for effect in effects(client, Event::Command(route)) {
            match effect {
                Effect::Open { socket, url } => dialed = Some((socket, url)),
                Effect::Close { socket } => closed.push(socket),
                _ => {}
            }
        }
        let (socket, url) = dialed.expect("the client dials the new address");
        (socket, url, closed)
    }

    /// Open `socket` and run the host's side of the E2EE handshake on it.
    fn handshake(host: &RelayHost, client: &mut TerminalClient, socket: Attempt) -> Keys {
        effects(client, Event::Socket(SocketEvent::Opened(socket)));
        let (eph, hello) = host.hello();
        let fx = effects(client, Event::Socket(SocketEvent::Text(socket, hello)));
        let Some(Effect::Send { text: reply, .. }) = fx.first() else {
            panic!("expected the e2ee_client reply, got {fx:?}");
        };
        keys(eph, reply)
    }

    fn challenge(host: &RelayHost) -> String {
        challenge_of(HOST, host)
    }

    fn challenge_of(host_id: &str, host: &RelayHost) -> String {
        json!({
            "type": "authChallenge",
            "payload": {
                "version": 2,
                "hostId": host_id,
                "publicSpki": host.spki,
                "nonce": "nonce-1",
                "expiresAt": u64::MAX,
                "carrier": "terminal/ws",
            }
        })
        .to_string()
    }

    /// The one frame the client sends when `text` arrives on `socket`.
    fn answer(client: &mut TerminalClient, socket: Attempt, text: String) -> String {
        let fx = effects(client, Event::Socket(SocketEvent::Text(socket, text)));
        match &fx[..] {
            [Effect::Send { socket: on, text }] if *on == socket => text.clone(),
            _ => panic!("expected one frame on {socket:?}, got {fx:?}"),
        }
    }

    #[test]
    fn a_route_onto_a_relay_and_off_it_changes_how_the_terminal_authenticates() {
        let host = RelayHost::new();
        let relay = relay_config(enrolled_device(&host.spki));
        let relay_url = relay.base_url.clone();
        let mut client = TerminalClient::new(crate::machine::Config {
            base_url: "http://192.168.1.20:8190".into(),
            ..relay
        });
        client.step(Event::Start, 0.0);

        let (on_relay, url, _) = reroute(&mut client, &relay_url);
        assert_eq!(url, format!("wss://connect.example.com/v1/relay/{HOST}/terminal/ws"));
        let keys = handshake(&host, &mut client, on_relay);
        let sealed = answer(&mut client, on_relay, keys.seal(0, &challenge(&host)));
        assert_eq!(keys.open(&sealed)["type"], "authenticate");

        let (direct, url, closed) = reroute(&mut client, "http://192.168.1.20:8190");
        assert_eq!(url, "ws://192.168.1.20:8190/terminal/ws");
        assert_eq!(closed, [on_relay]);
        effects(&mut client, Event::Socket(SocketEvent::Opened(direct)));
        let plain: Value = serde_json::from_str(&answer(&mut client, direct, challenge(&host))).unwrap();
        assert_eq!(plain["type"], "authenticate");
    }

    /// The relay's path names the computer. A direct address does not, and it can come to belong
    /// to another computer this device is enrolled with.
    #[test]
    fn a_terminal_moved_off_the_relay_signs_for_no_other_computer() {
        let (host, other) = (RelayHost::new(), RelayHost::new());
        let store = std::sync::Arc::new(MemoryDeviceStore::default());
        enroll(&store, HOST, &host.spki);
        enroll(&store, "host-other", &other.spki);
        let mut client = TerminalClient::new(relay_config(DeviceAuth::new(store)));
        client.step(Event::Start, 0.0);
        let (direct, _, _) = reroute(&mut client, "http://192.168.1.20:8190");
        effects(&mut client, Event::Socket(SocketEvent::Opened(direct)));

        let sent = answer(&mut client, direct, challenge_of("host-other", &other));

        let payload = &serde_json::from_str::<Value>(&sent).unwrap()["payload"];
        assert!(payload.get("credential").is_none() && payload.get("signature").is_none(), "{payload}");
    }

    /// `host_pin_props_tests.rs`: every relay address, expected host and challenge. Here the address
    /// alone counts: the computer behind it has proved who it is with its key before it can ask, and
    /// `/ws`, which decides whether there is a link at all, refuses an address and an expected host
    /// that disagree.
    #[test]
    fn a_relay_terminal_signs_only_for_the_computer_behind_its_address() {
        use crate::host_pin_props_tests::{A, B, cases};
        for case in cases() {
            let Some(relay) = case.relay else { continue };
            let hosts = [A, B].map(|id| RelayHost { id, ..RelayHost::new() });
            let store = std::sync::Arc::new(MemoryDeviceStore::default());
            for host in &hosts {
                enroll(&store, host.id, &host.spki);
            }
            let named = |id: &str| hosts.iter().find(|host| host.id == id).expect("a host");
            let mut client = TerminalClient::new(crate::machine::Config {
                base_url: case.base_url(),
                expected_host_id: case.expected.map(str::to_owned),
                ..relay_config(DeviceAuth::new(store.clone()))
            });
            let socket = client.step(Event::Start, 0.0).into_iter().find_map(|effect| match effect {
                Effect::Open { socket, .. } => Some(socket),
                _ => None,
            });
            let socket = socket.expect("a socket");
            let keys = handshake(named(relay), &mut client, socket);
            let challenge = challenge_of(case.challenge, named(case.challenge));
            let fx = effects(&mut client, Event::Socket(SocketEvent::Text(socket, keys.seal(0, &challenge))));
            let sent: Vec<Value> = fx.iter().filter_map(|e| if let Effect::Send { text, .. } = e { Some(keys.open(text)) } else { None }).collect();
            assert!(!fx.iter().any(|e| matches!(e, Effect::Sign { .. })), "{case:?}");
            if relay == case.challenge {
                assert_eq!(sent.len(), 1, "{case:?}");
                assert!(sent[0]["payload"]["signature"].is_string(), "{case:?}");
            } else {
                assert!(sent.is_empty(), "{case:?}: {sent:?}");
            }
            assert!([A, B].iter().all(|id| store.load(id).is_some()), "{case:?}: a credential is gone");
        }
    }

    #[test]
    fn a_given_up_socket_that_opens_late_does_not_disturb_the_relay_socket() {
        let host = RelayHost::new();
        let mut client = TerminalClient::new(relay_config(enrolled_device(&host.spki)));
        let given_up = client.step(Event::Start, 0.0).into_iter().find_map(|e| match e {
            Effect::Open { socket, .. } => Some(socket),
            _ => None,
        });
        let (socket, _, closed) =
            reroute(&mut client, &format!("https://relay-2.example.com/v1/relay/{HOST}"));
        assert_eq!(Some(closed), given_up.map(|socket| vec![socket]));
        let keys = handshake(&host, &mut client, socket);

        effects(&mut client, Event::Socket(SocketEvent::Opened(given_up.unwrap())));

        let sealed = answer(&mut client, socket, keys.seal(0, &challenge(&host)));
        assert_eq!(keys.open(&sealed)["type"], "authenticate");
    }

    /// #2844 review: a late signature for an earlier attempt must not consume
    /// the current attempt's pending payload; the matching one consumes it once.
    #[test]
    fn a_stale_signature_leaves_the_current_attempts_payload() {
        let host = RelayHost::new();
        let mut client = TerminalClient::new(relay_config(enrolled_device(&host.spki)));
        let socket = open(&mut client);
        client.seed_pending_signature_for_test(socket, json!({ "signature": "pending" }));
        let stale = Attempt(socket.0.wrapping_add(1000));
        effects(&mut client, Event::Socket(SocketEvent::Signed { socket: stale, signature: Some("sig".into()) }));
        assert_eq!(client.pending_signature_for_test(), Some(socket));
        effects(&mut client, Event::Socket(SocketEvent::Signed { socket, signature: Some("sig".into()) }));
        assert_eq!(client.pending_signature_for_test(), None);
    }
}

/// A direct `/terminal/ws` endpoint with an enrolled device credential signs the host's
/// challenge like `/ws` does, instead of authenticating as a legacy-token compat device.
mod direct {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
    use rune_core::machine::Attempt;
    use serde_json::{Value, json};
    use troupe_protocol::ws::AuthChallenge;

    use crate::device::{DeviceAuth, DeviceCredentialStore, MemoryDeviceStore, generate_device_key, transcript};
    use crate::machine::{Effect, Event, Machine, SocketEvent};
    use crate::terminal::{Command, TerminalClient};

    const HOST: &str = "host-1";
    const HOST_SPKI: &str = "host-key";

    /// A direct config that still carries the legacy token, with `device`.
    fn direct_config(device: DeviceAuth) -> crate::machine::Config {
        let mut config = crate::reconnect_tests::config();
        config.device = Some(device);
        config
    }

    fn device(enrolled: bool) -> (DeviceAuth, String) {
        let store = std::sync::Arc::new(MemoryDeviceStore::default());
        let mut record = generate_device_key().unwrap();
        let spki = record.public_spki.clone();
        if enrolled {
            record.host_public_spki = Some(HOST_SPKI.into());
            record.credential = Some("device-credential".into());
            record.device_id = Some("registry-device".into());
            store.try_save(HOST, &record).unwrap();
        }
        (DeviceAuth::new(store), spki)
    }

    fn sends(fx: &[Effect<crate::terminal::Output>]) -> Vec<Value> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Send { text, .. } => Some(serde_json::from_str(text).unwrap()),
                _ => None,
            })
            .collect()
    }

    fn open(client: &mut TerminalClient) -> (Attempt, Vec<Value>) {
        let fx: Vec<_> = client.step(Event::Start, 0.0).into_iter().collect();
        let Some(Effect::Open { socket, url }) = fx.into_iter().find(|e| matches!(e, Effect::Open { .. })) else {
            panic!("no socket opened");
        };
        assert_eq!(url, "ws://127.0.0.1:8190/terminal/ws");
        let fx: Vec<_> = client.step(Event::Socket(SocketEvent::Opened(socket)), 0.0).into_iter().collect();
        (socket, sends(&fx))
    }

    fn challenge_frame() -> String {
        json!({
            "type": "authChallenge",
            "payload": {
                "version": 2,
                "hostId": HOST,
                "publicSpki": HOST_SPKI,
                "nonce": "nonce-1",
                "expiresAt": u64::MAX,
                "carrier": "terminal/ws",
            }
        })
        .to_string()
    }

    #[test]
    fn a_direct_terminal_with_an_enrolled_device_sends_a_signed_authenticate() {
        let (device, spki) = device(true);
        let mut client = TerminalClient::new(direct_config(device));
        let (socket, early) = open(&mut client);
        assert!(early.is_empty(), "no token authenticate before the host's challenge: {early:?}");

        let fx: Vec<_> =
            client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();
        let sent = sends(&fx);
        assert_eq!(sent.len(), 1, "{fx:?}");
        let auth = &sent[0];
        assert_eq!(auth["type"], "authenticate");
        let payload = &auth["payload"];
        assert_eq!(payload["version"], 2);
        assert_eq!(payload["credential"], "device-credential");
        assert_eq!(payload["deviceId"], "registry-device");
        assert!(payload.get("token").is_none(), "the legacy token rides along: {payload}");
        let challenge = AuthChallenge {
            version: 2,
            host_id: HOST.into(),
            public_spki: HOST_SPKI.into(),
            nonce: "nonce-1".into(),
            expires_at: u64::MAX,
            carrier: "terminal/ws".into(),
        };
        let text = transcript(&challenge, "device-credential", &spki);
        let der = B64.decode(payload["publicSpki"].as_str().unwrap()).unwrap();
        let signature = B64.decode(payload["signature"].as_str().unwrap()).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &der[26..])
            .verify(text.as_bytes(), &signature)
            .expect("signed with the enrolled device key");
    }

    #[test]
    fn a_direct_terminal_without_a_credential_for_the_host_keeps_the_token() {
        let (device, _) = device(false);
        let mut client = TerminalClient::new(direct_config(device));
        let (socket, _) = open(&mut client);
        let fx: Vec<_> =
            client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();
        let sent = sends(&fx);
        assert_eq!(sent.len(), 1, "{fx:?}");
        assert_eq!(sent[0]["payload"]["token"], "t0ken");
        assert!(sent[0]["payload"].get("credential").is_none());
    }

    #[test]
    fn a_direct_terminal_for_another_host_does_not_sign_the_challenge() {
        let (device, _) = device(true);
        // This config is for host-x; its server relays HOST's challenge.
        let mut config = direct_config(device);
        config.expected_host_id = Some("host-x".into());
        let mut client = TerminalClient::new(config);
        let (socket, _) = open(&mut client);
        let fx: Vec<_> =
            client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();
        let sent = sends(&fx);
        assert_eq!(sent.len(), 1, "{fx:?}");
        let payload = &sent[0]["payload"];
        assert!(payload.get("credential").is_none() && payload.get("signature").is_none(), "{payload}");
        assert!(!fx.iter().any(|e| matches!(e, Effect::Sign { .. })), "no signature asked for");
        assert_eq!(payload["token"], "t0ken", "only this route's own token goes");
    }

    /// A page knows only its address. The `/ws` link says whose it is, also when nothing moves.
    #[test]
    fn a_direct_terminal_learns_from_the_link_which_host_it_is_for() {
        let (device, _) = device(true);
        let mut client = TerminalClient::new(direct_config(device));
        let (socket, _) = open(&mut client);
        let route = Command::Route { host_id: "host-x".into(), base_url: "http://127.0.0.1:8190".into() };
        let fx: Vec<_> = client.step(Event::Command(route), 0.05).into_iter().collect();
        assert!(fx.is_empty(), "the socket is at that address already: {fx:?}");

        let fx: Vec<_> =
            client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();

        let payload = &sends(&fx)[0]["payload"];
        assert!(payload.get("credential").is_none() && payload.get("signature").is_none(), "{payload}");
    }

    /// `host_pin_props_tests.rs`: every expected host and challenge at a direct address.
    #[test]
    fn a_direct_terminal_signs_only_for_the_host_the_config_is_for() {
        use crate::host_pin_props_tests::{A, B, cases};
        for case in cases().into_iter().filter(|case| case.relay.is_none()) {
            let store = std::sync::Arc::new(MemoryDeviceStore::default());
            for id in [A, B] {
                let mut record = generate_device_key().unwrap();
                record.host_public_spki = Some(HOST_SPKI.into());
                record.credential = Some(format!("credential-{id}"));
                record.device_id = Some("registry-device".into());
                store.try_save(id, &record).unwrap();
            }
            let mut config = direct_config(DeviceAuth::new(store.clone()));
            config.expected_host_id = case.expected.map(str::to_owned);
            let mut client = TerminalClient::new(config);
            let (socket, _) = open(&mut client);
            let mut challenge: Value = serde_json::from_str(&challenge_frame()).unwrap();
            challenge["payload"]["hostId"] = json!(case.challenge);
            let fx: Vec<_> = client.step(Event::Socket(SocketEvent::Text(socket, challenge.to_string())), 0.1).into_iter().collect();
            let sent = sends(&fx);
            assert_eq!(sent.len(), 1, "{case:?}: {fx:?}");
            let payload = &sent[0]["payload"];
            if case.allowed() {
                assert_eq!(payload["credential"], format!("credential-{}", case.challenge), "{case:?}");
                assert!(payload["signature"].is_string(), "{case:?}");
            } else {
                assert!(payload.get("credential").is_none() && payload.get("signature").is_none(), "{case:?}: {payload}");
            }
            assert!([A, B].iter().all(|id| store.load(id).is_some()), "{case:?}: a credential is gone");
        }
    }

    #[test]
    fn a_direct_terminal_for_the_challenging_host_signs() {
        let (device, _) = device(true);
        let mut config = direct_config(device);
        config.expected_host_id = Some(HOST.into());
        let mut client = TerminalClient::new(config);
        let (socket, _) = open(&mut client);
        let fx: Vec<_> =
            client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();
        let sent = sends(&fx);
        assert_eq!(sent[0]["payload"]["credential"], "device-credential");
    }

    /// #2983: `Signed terminal challenge refused: AUTH_REVOKED` came back every 3-10 s for a
    /// day. The refusal drops the key and halts the terminal link.
    #[test]
    fn a_revoked_key_on_the_terminal_is_dropped_and_nothing_retries() {
        for code in ["AUTH_REVOKED", "DEVICE_REVOKED", "AUTH_NOT_APPROVED", "AUTH_UNKNOWN_CREDENTIAL"] {
            let (device, _) = device(true);
            let mut client = TerminalClient::new(direct_config(device.clone()));
            let (socket, _) = open(&mut client);
            let fx: Vec<_> =
                client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();
            let id = sends(&fx)[0]["id"].clone();
            let refusal = json!({ "id": id, "success": false, "error": code, "code": code }).to_string();
            let fx: Vec<_> = client.step(Event::Socket(SocketEvent::Text(socket, refusal)), 0.2).into_iter().collect();
            assert!(
                fx.iter().any(|e| matches!(e, Effect::Output(crate::terminal::Output::Status(crate::link::Status::Halted { code: c, .. })) if c == code)),
                "{code}: {fx:?}"
            );
            assert!(!device.has_stored_credential_for(HOST), "{code}: the refused key is still saved");
            client.step(Event::Socket(SocketEvent::Closed { socket, code: None }), 0.3);
            for at in [3.0, 10.0, 60.0, 600.0] {
                let fx: Vec<_> = client.step(Event::Tick, at).into_iter().collect();
                assert!(!fx.iter().any(|e| matches!(e, Effect::Open { .. })), "{code}: reopened at {at}: {fx:?}");
            }
        }
    }

    #[test]
    fn a_token_refusal_on_the_terminal_keeps_the_device_key() {
        let (device, _) = device(true);
        let mut config = direct_config(device.clone());
        config.expected_host_id = Some("host-x".into());
        let mut client = TerminalClient::new(config);
        let (socket, _) = open(&mut client);
        let fx: Vec<_> =
            client.step(Event::Socket(SocketEvent::Text(socket, challenge_frame())), 0.1).into_iter().collect();
        let id = sends(&fx)[0]["id"].clone();
        let refusal = json!({ "id": id, "success": false, "error": "no", "code": "AUTH_REVOKED" }).to_string();
        client.step(Event::Socket(SocketEvent::Text(socket, refusal)), 0.2);
        assert!(device.has_stored_credential_for(HOST), "a token authenticate never spends the device key");
    }

    #[test]
    fn a_direct_host_that_sends_no_challenge_gets_the_token_after_the_wait() {
        let (device, _) = device(true);
        let mut client = TerminalClient::new(direct_config(device));
        let (_, early) = open(&mut client);
        assert!(early.is_empty());
        assert!(sends(&client.step(Event::Tick, 1.9).into_iter().collect::<Vec<_>>()).is_empty());
        let sent = sends(&client.step(Event::Tick, 2.0).into_iter().collect::<Vec<_>>());
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["payload"]["token"], "t0ken");
    }
}
