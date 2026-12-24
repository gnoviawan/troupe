//! FigCraft's editor in a real Rune window with the live driver around it, for the pin check in
//! `scripts/rune/drive-canvas.mjs`. It opens `fixtures/sample.figcraft`; "Create" adds one
//! rectangle through the host protocol, and "Tap" counts presses that come from the OS.

#[cfg(not(target_arch = "wasm32"))]
mod live {
    use base64::Engine as _;
    use rune::tok::{self, type_};
    use rune::{AppSpec, Cx, El, Tx, Waker, col, el, row, text};
    use serde_json::{Value, json};
    use troupe_canvas::{CanvasCompositor, Handle, slot_key};

    const SAMPLE: &[u8] = include_bytes!("../../../fixtures/sample.figcraft");
    const MOUNT: u64 = 1;
    const OPEN: u64 = 1;
    const CREATE: u64 = 2;

    #[derive(Default)]
    struct State {
        editor: Option<Handle>,
        status: String,
        taps: u32,
    }

    impl State {
        fn send(&self, id: u64, method: &str, params: Value) {
            if let Some(editor) = &self.editor {
                editor.post(&json!({ "id": id, "method": method, "params": params.to_string(), "mountSeq": MOUNT }));
            }
        }
    }

    fn setup(s: &mut State, wake: Waker) {
        s.status = "mounting".into();
        s.editor = Some(Handle::mount(MOUNT, wake));
    }

    fn poll(s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
        let messages = s.editor.as_ref().map(Handle::take_messages).unwrap_or_default();
        let changed = !messages.is_empty();
        for m in messages {
            if m["method"] == "event.ready" {
                let bytes = base64::engine::general_purpose::STANDARD.encode(SAMPLE);
                s.send(OPEN, "host.openDocument", json!({ "bytes": bytes }));
            } else if m["method"] == "event.crashed" {
                s.status = format!("crashed {}", m["params"]);
            } else if let Some(id) = m["id"].as_u64() {
                s.status = match (id, m["ok"].as_bool()) {
                    (OPEN, Some(true)) => "opened".into(),
                    (CREATE, Some(true)) => "created".into(),
                    _ => format!("failed {m}"),
                };
            }
        }
        changed
    }

    fn create(s: &mut State) {
        s.send(
            CREATE,
            "engine.execute",
            json!({ "command": "node.create", "params": {
                "type": "rectangle", "name": "Pin check", "x": 60, "y": 290, "width": 420, "height": 90,
                "props": { "fill": "#FF5500" }
            }}),
        );
    }

    fn button(key: &str, label: String, press: fn(&mut State)) -> El {
        let t = tok::theme(true);
        el().key(key.to_owned())
            .h(32.0)
            .px(16.0)
            .center()
            .radius(8.0)
            .fill(t.control_off)
            .child(text(label).font(type_::LABEL).color(t.text))
            .on_press(press)
    }

    fn view(s: &State, _cx: &mut Cx<State>) -> El {
        let t = tok::theme(true);
        let bar = row()
            .w_full()
            .h(48.0)
            .gap(12.0)
            .padding(8.0)
            .child(button("create", "Create".into(), create))
            .child(button("tap", format!("Taps {}", s.taps), |s| s.taps += 1))
            .child(text(s.status.clone()).key("status").font(type_::LABEL).color(t.text));
        let slot = match &s.editor {
            Some(editor) => el().key(slot_key(editor.mark())).effect(editor.mark()),
            None => el().key("pending"),
        };
        col().w_full().h_full().fill(t.bg).child(bar).child(slot.w_full().grow(1.0).min_h(0.0))
    }

    pub fn run() {
        let spec = AppSpec {
            setup: Some(setup),
            poll: Some(poll),
            ..AppSpec::new("Canvas live", (1100.0, 720.0), State::default, view)
        };
        automation::install_with(rune::App::new(spec), CanvasCompositor::new()).run();
    }
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    live::run();
}
