//! What a browser keeps of the Rune client while its bundle directory is updated in place, file
//! by file (#3012, from #857): the host says "not modified" only while what the browser has is
//! what the directory has. A compressed copy is written long after its file, so the two are of
//! different builds for a while.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use proptest::prelude::*;
use proptest::sample::select;

use super::*;

const FILES: [&str; 3] = ["index.html", "app.js", "app_bg.wasm"];
/// A file itself, and its compressed copies.
const COPIES: [&str; 3] = ["", ".br", ".gz"];

#[derive(Clone, Debug)]
enum Step {
    /// The build writes a file or a copy of it anew.
    Write(&'static str, &'static str),
    /// It takes a copy away.
    Remove(&'static str, &'static str),
    /// A browser loads the file, by what it has of it.
    Load { browser: usize, file: &'static str, accepts: &'static str },
}

fn a_step() -> impl Strategy<Value = Step> {
    let accepts = select(&["", "gzip", "br", "gzip, deflate, br", "br;q=0, gzip", "gzip;q=0.5, br;q=0.2"][..]);
    prop_oneof![
        3 => (select(&FILES[..]), select(&COPIES[..])).prop_map(|(file, copy)| Step::Write(file, copy)),
        1 => (select(&FILES[..]), select(&COPIES[1..])).prop_map(|(file, copy)| Step::Remove(file, copy)),
        5 => (0..2usize, select(&FILES[..]), accepts)
            .prop_map(|(browser, file, accepts)| Step::Load { browser, file, accepts }),
    ]
}

/// What a browser has of a file: the copy it got (`""`, `".br"` or `".gz"`), its bytes and its tag.
type Kept = (String, Vec<u8>, HeaderValue);

async fn body(response: Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn not_modified_means_the_browser_has_what_the_directory_has(steps in prop::collection::vec(a_step(), 1..40)) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = Source::dir(dir.path().to_owned());
        let mut builds = 0;
        let mut write = |name: &str| {
            builds += 1;
            let path = dir.path().join(name);
            std::fs::write(&path, format!("{name} of build {builds}")).unwrap();
            // Two writes at one moment and of one length can't be told apart (see `Tag`).
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + builds);
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
        };
        FILES.iter().for_each(|file| write(file));
        let mut kept: BTreeMap<(usize, &str), Kept> = BTreeMap::new();
        for step in &steps {
            match step {
                Step::Write(file, copy) => write(&format!("{file}{copy}")),
                Step::Remove(file, copy) => {
                    let _ = std::fs::remove_file(dir.path().join(format!("{file}{copy}")));
                }
                Step::Load { browser, file, accepts } => {
                    let mut request = HeaderMap::new();
                    request.insert(header::ACCEPT_ENCODING, HeaderValue::from_static(accepts));
                    let had = kept.get(&(*browser, *file)).cloned();
                    if let Some((_, _, tag)) = &had {
                        request.insert(header::IF_NONE_MATCH, tag.clone());
                    }
                    let response = bundle_response(&source, &Method::GET, file, &request);
                    let tag = response.headers()[header::ETAG].clone();
                    if response.status() == StatusCode::OK {
                        let copy = match response.headers().get(header::CONTENT_ENCODING).map(HeaderValue::as_bytes) {
                            None => "",
                            Some(b"br") => ".br",
                            Some(_) => ".gz",
                        };
                        kept.insert((*browser, *file), (copy.to_owned(), runtime.block_on(body(response)), tag));
                    } else {
                        prop_assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
                        prop_assert!(had.is_some(), "a browser that has nothing is told to use it");
                    }
                    let (copy, bytes, _) = &kept[&(*browser, *file)];
                    let on_disk = std::fs::read(dir.path().join(format!("{file}{copy}"))).unwrap_or_default();
                    prop_assert_eq!(String::from_utf8_lossy(bytes), String::from_utf8_lossy(&on_disk));
                }
            }
        }
    }
}
