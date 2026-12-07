//! Code-block Download and the Copy action's Copied tick.

use std::rc::Rc;

use rune::{Cx, El, Env, Runtime, col};

use super::{Download, Hooks, prose};

const REPLY: &str = "```rust\nfn main() {}\n```\n";

#[derive(Default)]
struct S {
    downloads: Vec<Download>,
    copied: Option<String>,
    reply: String,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let copied = s.copied.clone();
    let hooks = Hooks::<S> {
        on_download: Some(Rc::new(|s: &mut S, file: Download, _| s.downloads.push(file))),
        copied: Some(Rc::new(move |key: &str| copied.as_deref() == Some(key))),
        on_copy: Some(Rc::new(|s: &mut S, key: &str, text: String, tx: &mut rune::Tx| {
            tx.copy(text);
            s.copied = Some(key.to_owned());
        })),
        ..Hooks::default()
    };
    col().key("root").w_full().h_full().child(prose(t, "md-m1", if s.reply.is_empty() { REPLY } else { &s.reply }, false, &hooks))
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
}

fn press(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} drawn"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn label(rt: &Runtime<S>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

#[test]
fn a_code_block_download_saves_its_source_as_a_file_in_its_language() {
    let rt = &mut Runtime::new(S::default(), view, (760.0, 800.0), Env::new(true, 1.0));
    settle(rt);
    press(rt, "code-download-md-m1-seg0-0");
    assert_eq!(rt.state.downloads.len(), 1);
    let file = &rt.state.downloads[0];
    assert_eq!((file.filename.as_str(), file.mime.as_str()), ("file.rust", "text/plain;charset=utf-8"));
    assert_eq!(file.contents, "fn main() {}");
}

#[test]
fn copy_shows_the_copied_tick_after_copying() {
    let clipboard = rune::clipboard::memory();
    let rt = &mut Runtime::new(S::default(), view, (760.0, 800.0), Env::new(true, 1.0));
    rt.use_clipboard(&clipboard);
    settle(rt);
    let key = "copy:md-m1-seg0:code:0-action";
    assert_eq!(label(rt, key).as_deref(), Some("Copy"));
    press(rt, key);
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("fn main() {}"));
    assert_eq!(rt.state.copied.as_deref(), Some("copy:md-m1-seg0:code:0"));
    assert_eq!(label(rt, key).as_deref(), Some("Copied"), "the button reads Copied while its tick is fresh");
}

#[test]
fn a_code_block_download_names_the_file_after_its_fence_language() {
    // Troupe's `CodeDownloadAction`: `language && language !== 'text' ? language : 'txt'`.
    for (fence, name) in [("rust", "file.rust"), ("tsx", "file.tsx"), ("text", "file.txt"), ("", "file.txt")] {
        let reply = format!("```{fence}\nx\n```\n");
        let rt = &mut Runtime::new(S { reply, ..S::default() }, view, (760.0, 800.0), Env::new(true, 1.0));
        settle(rt);
        press(rt, "code-download-md-m1-seg0-0");
        assert_eq!(rt.state.downloads.iter().map(|d| d.filename.as_str()).collect::<Vec<_>>(), [name], "```{fence}");
    }
}
