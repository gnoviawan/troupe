use client::http::{HttpError, RawWindow};
use client::session::block_on;

use super::*;

const WINDOW: usize = 2 * 1024 * 1024;

/// Read `path` as the native host does, answering each window asked for with the next of
/// `replies`. The windows asked for, and the finished read.
fn read(path: &str, replies: Vec<Result<RawWindow, HttpError>>) -> (Vec<String>, MediaFetched) {
    let mut replies = replies.into_iter();
    let mut asked = Vec::new();
    let done = block_on(read_windows(path.to_owned(), |window| {
        asked.push(window);
        std::future::ready(replies.next().expect("a reply for every window asked for"))
    }));
    (asked, done)
}

fn not_found() -> HttpError {
    HttpError::Refused {
        status: 404,
        code: "NOT_FOUND".into(),
        message: "missing".into(),
    }
}

#[test]
fn a_large_file_is_read_in_windows_and_joined() {
    let (asked, done) = read(
        "/p/clip.mp4",
        vec![
            Ok(RawWindow::Part(vec![1; WINDOW])),
            Ok(RawWindow::Part(vec![2; 3])),
        ],
    );
    assert_eq!(
        asked,
        vec![
            "/fs/raw?path=%2Fp%2Fclip.mp4&offset=0&length=2097152",
            "/fs/raw?path=%2Fp%2Fclip.mp4&offset=2097152&length=2097152",
        ]
    );
    assert_eq!(
        done,
        (
            "/p/clip.mp4".to_owned(),
            Ok([vec![1; WINDOW], vec![2; 3]].concat())
        )
    );
}

#[test]
fn a_file_an_exact_number_of_windows_long_ends_on_416() {
    let (asked, done) = read(
        "/p/clip.mp4",
        vec![
            Ok(RawWindow::Part(vec![1; WINDOW])),
            Ok(RawWindow::Part(vec![2; WINDOW])),
            Ok(RawWindow::PastEnd),
        ],
    );
    assert_eq!(
        asked,
        vec![
            "/fs/raw?path=%2Fp%2Fclip.mp4&offset=0&length=2097152",
            "/fs/raw?path=%2Fp%2Fclip.mp4&offset=2097152&length=2097152",
            "/fs/raw?path=%2Fp%2Fclip.mp4&offset=4194304&length=2097152",
        ]
    );
    assert_eq!(
        done,
        (
            "/p/clip.mp4".to_owned(),
            Ok([vec![1; WINDOW], vec![2; WINDOW]].concat())
        )
    );
}

#[test]
fn a_200_is_the_whole_file_even_one_window_long() {
    let (asked, done) = read("/p/a.png", vec![Ok(RawWindow::Whole(vec![7; WINDOW]))]);
    assert_eq!(
        asked,
        vec!["/fs/raw?path=%2Fp%2Fa.png&offset=0&length=2097152"]
    );
    assert_eq!(done, ("/p/a.png".to_owned(), Ok(vec![7; WINDOW])));
}

#[test]
fn a_failed_later_window_fails_the_read() {
    let (asked, done) = read(
        "/p/clip.mp4",
        vec![Ok(RawWindow::Part(vec![1; WINDOW])), Err(not_found())],
    );
    assert_eq!(asked.len(), 2);
    assert_eq!(done, ("/p/clip.mp4".to_owned(), Err(not_found())));
}

#[test]
fn a_file_of_a_group_is_read_by_its_id() {
    let key = model::crew_group_files::key("shop-team", "4f0c");
    let (asked, done) = read(&key, vec![Ok(RawWindow::Whole(vec![7]))]);
    assert_eq!(
        asked,
        vec!["/fs/group-file?group=shop-team&file=4f0c&offset=0&length=2097152"]
    );
    assert_eq!(done, (key, Ok(vec![7])));
}

#[test]
fn a_file_a_teammate_made_is_read_by_its_id_and_never_by_a_path() {
    let (asked, _) = read("crew-made:made-1/-/5f1c2a90b7d34e68", vec![Ok(RawWindow::Whole(vec![1]))]);
    assert_eq!(asked, ["/fs/made-file?id=made-1&mark=5f1c2a90b7d34e68&offset=0&length=2097152"]);
    let (asked, _) = read("crew-made:made-3/12/2b7de1409c5fa836", vec![Ok(RawWindow::Whole(vec![1]))]);
    assert_eq!(asked, ["/fs/made-file?id=made-3&item=12&mark=2b7de1409c5fa836&offset=0&length=2097152"]);
}

#[test]
fn whether_a_made_file_can_be_reached_takes_one_byte() {
    let (asked, (_, bytes)) = read("crew-made-look:crew-made:made-5/-/4bd2170e6fa5c983", vec![Ok(RawWindow::Part(vec![7]))]);
    assert_eq!(asked, ["/fs/made-file?id=made-5&mark=4bd2170e6fa5c983&offset=0&length=1"]);
    assert_eq!(bytes, Ok(vec![7]));
}
