//! The encrypted channel to a computer behind the relay. The rule: each end opens exactly the next
//! frame of the other, and nothing else. If it broke, the relay could drop, repeat or swap what the
//! computer said, or one bad frame would silence the channel for good.

use proptest::prelude::*;
use serde_json::Value;

use super::tests::build_mock_host_hello;
use super::*;

/// What the relay does with the host's frames. `back`, `ahead` and `at` pick a frame or a byte.
#[derive(Clone, Debug)]
enum Step {
    /// The next frame arrives.
    Next,
    /// One that was opened before, again.
    Again(usize),
    /// One from further on: those before it are held back.
    Early(usize),
    /// The next one, with a changed byte.
    Changed(usize),
    /// The next one, cut short.
    Cut(usize),
    /// The next one's text under another number.
    Renumbered(u64),
    /// One of the client's own frames comes back.
    Mirrored,
    /// The client says something.
    Say(String),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => Just(Step::Next),
        2 => any::<usize>().prop_map(Step::Again),
        2 => (1..4usize).prop_map(Step::Early),
        2 => any::<usize>().prop_map(Step::Changed),
        2 => (1..40usize).prop_map(Step::Cut),
        1 => (1..4u64).prop_map(Step::Renumbered),
        1 => Just(Step::Mirrored),
        4 => ".{0,12}".prop_map(Step::Say),
    ]
}

fn wire(seq: u64, ct: &[u8]) -> String {
    serde_json::to_string(&E2eeEncryptedFrame { kind: "e2ee_msg".into(), seq, ct: B64.encode(ct) }).expect("a frame")
}

proptest! {
    #[test]
    fn each_end_opens_exactly_the_next_frame(texts in prop::collection::vec(".{0,12}", 30), steps in prop::collection::vec(step(), 1..25)) {
        let (hello, spki, derive_host) = build_mock_host_hello("host", "chan");
        let (mut client, reply) = accept_e2ee_hello(&hello, &spki).expect("the hello is good");
        let (host_opens, host_seals) = derive_host(&reply);
        let sealed: Vec<Vec<u8>> = texts.iter().zip(0u64..).map(|(text, seq)| {
            let mut bytes = text.clone().into_bytes();
            host_seals.seal_in_place_append_tag(make_nonce(DIR_HOST_TO_CLIENT, seq), Aad::empty(), &mut bytes).expect("sealed");
            bytes
        }).collect();
        // The oracle: how many of the host's frames were opened, and what the client said.
        let (mut opened, mut said) = (0usize, Vec::new());
        for step in steps {
            let (next, seq) = (&sealed[opened], opened as u64);
            let frame = match step {
                Step::Next => {
                    let text = client.open_text(&wire(seq, next));
                    prop_assert_eq!(text.as_deref(), Ok(texts[opened].as_str()), "frame {}", opened);
                    opened += 1;
                    continue;
                }
                Step::Say(text) => {
                    said.push((client.seal_text(&text).expect("sealed"), text));
                    continue;
                }
                Step::Again(_) if opened == 0 => continue,
                Step::Again(which) => wire((which % opened) as u64, &sealed[which % opened]),
                Step::Early(by) => wire(seq + by as u64, &sealed[opened + by]),
                Step::Changed(at) => {
                    let mut bytes = next.clone();
                    let at = at % bytes.len();
                    bytes[at] ^= 1;
                    wire(seq, &bytes)
                }
                Step::Cut(by) => wire(seq, &next[..next.len().saturating_sub(by)]),
                Step::Renumbered(by) => wire(seq + by, next),
                Step::Mirrored => match said.get(opened) {
                    Some((own, _)) => own.clone(),
                    None => continue,
                },
            };
            let text = client.open_text(&frame);
            prop_assert!(text.is_err(), "opened {:?} from {} while frame {} was next", text, frame, opened);
        }
        // A frame that was refused changed nothing: the next one still opens.
        let text = client.open_text(&wire(opened as u64, &sealed[opened]));
        prop_assert_eq!(text.as_deref(), Ok(texts[opened].as_str()));

        let mut seen = std::collections::BTreeSet::new();
        for ((frame, text), seq) in said.iter().zip(0u64..) {
            let frame: E2eeEncryptedFrame = serde_json::from_str(frame).expect("a frame");
            prop_assert_eq!(frame.seq, seq, "the client counts its frames");
            let mut bytes = B64.decode(&frame.ct).expect("base64");
            let plain = host_opens.open_in_place(make_nonce(DIR_CLIENT_TO_HOST, seq), Aad::empty(), &mut bytes);
            prop_assert_eq!(plain.ok().map(|plain| &*plain), Some(text.as_bytes()));
            prop_assert!(seen.insert(frame.ct), "the same bytes twice: the relay sees that a text came again");
        }
    }
}

/// The frames of `direction` in the vector that the host's test reads too: the text and the frame.
fn read(direction: &str) -> (Value, Vec<(String, String)>) {
    let vector: Value = serde_json::from_str(include_str!("../../../../../crates/troupe-protocol/fixtures/e2ee-vector.json")).expect("JSON");
    let field = |entry: &Value, name: &str| entry[name].as_str().expect("a string").to_owned();
    let frames = vector[direction].as_array().expect("frames").iter().map(|entry| (field(entry, "text"), field(entry, "frame"))).collect();
    (vector, frames)
}

/// A label or a byte order that changed on one end only would pass every test above, and no
/// computer behind the relay could be reached.
#[test]
fn the_client_writes_and_reads_the_same_bytes_as_the_host() {
    let (vector, sent) = read("clientToHost");
    let secret: Vec<u8> = (0..32).map(|at| u8::from_str_radix(&vector["sharedSecretHex"].as_str().expect("hex")[at * 2..at * 2 + 2], 16).expect("hex")).collect();
    let mut session = session_from(&secret, vector["channelId"].as_str().expect("an id")).expect("a session");
    assert_eq!(sent.len(), 3);
    for (text, frame) in sent {
        assert_eq!(session.seal_text(&text), Ok(frame));
    }
    for (text, frame) in read("hostToClient").1 {
        assert_eq!(session.open_text(&frame), Ok(text));
    }
}
