//! Video playback for the viewer (`VideoViewer.tsx`). The desktop decodes with an ffmpeg
//! subprocess into a `NativeSurface` as NV12 frames, paced on the player's own clock
//! (`docs/rune/decisions.md`, "Video on Linux"); there is no sound yet. The web hands the bytes
//! to a hidden `<video>` element, which plays with sound, and copies each frame into
//! `Pixels`, so the picture is drawn by Rune and menus stay over it.

/// What the footer lists (`VideoMetadata`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meta {
    pub width: u32,
    pub height: u32,
    /// Seconds, when known.
    pub duration: Option<f64>,
}

/// `formatDuration`: `m:ss`, or `h:mm:ss` from an hour.
#[must_use]
pub fn format_duration(seconds: f64) -> String {
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub use imp::Player;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use imp::stage;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::io::{Read, Write};
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use rune::native_surface::{ByteFrame, ColorGamut, ColorInfo, Format, Matrix, Transfer};
    use rune::{El, NativeSurface, SurfaceFit, Waker};

    use super::Meta;

    /// The longest side, and the most pixels, of a clip the viewer plays: 8K. A frame of it is
    /// 50 MB of NV12.
    const MAX_SIDE: u32 = 8192;
    const MAX_PIXELS: u64 = 7680 * 4320;

    struct Shared {
        /// The staged clip: a private temporary file, removed when the player goes.
        file: tempfile::TempPath,
        meta: Meta,
        /// Bytes in one NV12 frame.
        frame_len: usize,
        fps: f64,
        surface: NativeSurface,
        /// Seconds into the clip the last pushed frame shows.
        position: Mutex<f64>,
        playing: AtomicBool,
        /// Bumped by each play and stop; a decode thread whose number is stale ends.
        run: AtomicU64,
        child: Mutex<Option<Child>>,
    }

    pub struct Player(Arc<Shared>);

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends `child` and reaps it.
    fn end(mut child: Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    fn probe(file: &Path) -> Result<(Meta, f64), String> {
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,r_frame_rate:format=duration", "-of", "default=nw=1"])
            .arg(file)
            .output()
            .map_err(|e| format!("ffprobe could not start: {e}"))?;
        if !out.status.success() {
            return Err(format!("ffprobe refused the file: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=').map(str::to_owned));
        let width: u32 = field("width").and_then(|v| v.parse().ok()).ok_or("the file has no video stream")?;
        let height: u32 = field("height").and_then(|v| v.parse().ok()).ok_or("the file has no video stream")?;
        let fps = field("r_frame_rate")
            .and_then(|r| {
                let (n, d) = r.split_once('/')?;
                let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
                (d > 0.0 && n > 0.0).then_some(n / d)
            })
            .unwrap_or(30.0);
        let duration = field("duration").and_then(|v| v.parse().ok());
        // NV12 needs even sides; ffmpeg scales to them below.
        let (even_w, even_h) = (width & !1, height & !1);
        if even_w == 0 || even_h == 0 || even_w > MAX_SIDE || even_h > MAX_SIDE || u64::from(even_w) * u64::from(even_h) > MAX_PIXELS {
            return Err(format!("the video is {width} × {height}, outside what the viewer plays"));
        }
        Ok((Meta { width: even_w, height: even_h, duration }, fps))
    }

    /// Bytes in one NV12 frame of `meta`'s size, when it fits in memory's arithmetic.
    fn frame_len(meta: Meta) -> Option<usize> {
        (meta.width as usize).checked_mul(meta.height as usize)?.checked_mul(3).map(|n| n / 2)
    }

    /// `bytes` in a new temporary file only this user can read, named for the clip's type.
    pub(crate) fn stage(path: &str, bytes: &[u8]) -> std::io::Result<tempfile::TempPath> {
        let ext = path.rsplit_once('.').map(|(_, e)| e).filter(|e| !e.is_empty() && e.len() <= 8 && e.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("bin");
        let mut file = tempfile::Builder::new().prefix("troupe-video-").suffix(&format!(".{ext}")).tempfile()?;
        file.write_all(bytes)?;
        file.flush()?;
        Ok(file.into_temp_path())
    }

    fn decoder(shared: &Shared, from: f64, frames: Option<u32>) -> Result<Child, String> {
        let mut c = Command::new("ffmpeg");
        c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{from:.3}")]).arg("-i").arg(&shared.file);
        if let Some(n) = frames {
            c.args(["-frames:v", &n.to_string()]);
        }
        let (w, h) = (shared.meta.width, shared.meta.height);
        c.args(["-an", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "nv12", "pipe:1"]);
        c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("ffmpeg could not start: {e}"))
    }

    fn frame(meta: Meta, mut planes: Vec<u8>) -> ByteFrame {
        let uv = planes.split_off(meta.width as usize * meta.height as usize);
        ByteFrame {
            width: meta.width,
            height: meta.height,
            format: Format::Nv12Video,
            color: ColorInfo { matrix: Matrix::Bt709, transfer: Transfer::Bt709, gamut: ColorGamut::Srgb },
            planes: [planes, uv],
        }
    }

    impl Player {
        /// Writes the clip to a temporary file, reads its size and length, and shows its
        /// first frame. It takes seconds on a long clip: call it off the UI thread.
        pub fn open(path: &str, bytes: Vec<u8>, wake: Option<Waker>) -> Result<Self, String> {
            let file = stage(path, &bytes).map_err(|e| format!("could not stage the clip: {e}"))?;
            drop(bytes);
            let (meta, fps) = probe(&file)?;
            let frame_len = frame_len(meta).ok_or("the video's frames do not fit in memory")?;
            let surface = NativeSurface::new();
            if let Some(wake) = wake {
                surface.set_waker(wake);
            }
            let shared = Arc::new(Shared {
                file,
                meta,
                frame_len,
                fps,
                surface,
                position: Mutex::new(0.0),
                playing: AtomicBool::new(false),
                run: AtomicU64::new(0),
                child: Mutex::new(None),
            });
            let mut first = decoder(&shared, 0.0, Some(1))?;
            let mut buf = vec![0; frame_len];
            let read = first.stdout.take().map(|mut out| out.read_exact(&mut buf));
            end(first);
            if !matches!(read, Some(Ok(()))) {
                return Err("ffmpeg could not decode the first frame".to_owned());
            }
            let _ = shared.surface.push_bytes(frame(meta, buf), 0);
            log::info!("[viewer] video {}x{} {:.1} fps {:?} s", meta.width, meta.height, fps, meta.duration);
            Ok(Self(shared))
        }

        #[must_use]
        pub fn meta(&self) -> Meta {
            self.0.meta
        }

        #[must_use]
        pub fn playing(&self) -> bool {
            self.0.playing.load(Ordering::Relaxed)
        }

        /// Seconds into the clip.
        #[must_use]
        pub fn position(&self) -> f64 {
            *lock(&self.0.position)
        }

        /// Play from where it stopped (from the start once it ended), or pause.
        pub fn toggle(&self) {
            if self.playing() {
                self.stop();
                return;
            }
            let shared = self.0.clone();
            let run = shared.run.fetch_add(1, Ordering::Relaxed) + 1;
            let mut from = self.position();
            if shared.meta.duration.is_some_and(|d| from >= d - 0.05) {
                from = 0.0;
            }
            let mut child = match decoder(&shared, from, None) {
                Ok(child) => child,
                Err(e) => {
                    log::warn!("[viewer] video play failed: {e}");
                    return;
                }
            };
            let Some(mut out) = child.stdout.take() else {
                end(child);
                return;
            };
            *lock(&shared.child) = Some(child);
            shared.playing.store(true, Ordering::Relaxed);
            let spawned = std::thread::Builder::new().name("troupe-video".into()).spawn(move || {
                let started = Instant::now();
                let mut n: u64 = 0;
                loop {
                    let mut buf = vec![0; shared.frame_len];
                    if out.read_exact(&mut buf).is_err() || shared.run.load(Ordering::Relaxed) != run {
                        break;
                    }
                    // The player's own presentation clock: frame n shows at n / fps.
                    let due = Duration::from_secs_f64(n as f64 / shared.fps);
                    if let Some(wait) = due.checked_sub(started.elapsed()) {
                        std::thread::sleep(wait);
                    }
                    let _ = shared.surface.push_bytes(frame(shared.meta, buf), run << 32 | n);
                    *lock(&shared.position) = from + n as f64 / shared.fps;
                    n += 1;
                }
                if shared.run.load(Ordering::Relaxed) == run {
                    shared.playing.store(false, Ordering::Relaxed);
                    if let Some(child) = lock(&shared.child).take() {
                        end(child);
                    }
                    log::info!("[viewer] video ended after {n} frames");
                }
            });
            if let Err(e) = spawned {
                log::warn!("[viewer] video thread failed: {e}");
                self.stop();
            }
        }

        /// Pauses and ends the decoder.
        pub fn stop(&self) {
            self.0.run.fetch_add(1, Ordering::Relaxed);
            self.0.playing.store(false, Ordering::Relaxed);
            if let Some(child) = lock(&self.0.child).take() {
                end(child);
            }
        }

        /// `el` showing the picture. A surface has no image pixels, so the height
        /// follows the frame. The caller still caps it with `max_h`.
        pub fn show(&self, el: El) -> El {
            let ratio = self.0.meta.width as f32 / self.0.meta.height as f32;
            let el = if ratio.is_finite() && ratio > 0.0 { el.aspect_ratio(ratio) } else { el };
            el.native_surface(&self.0.surface, SurfaceFit::Fit)
        }
    }

    /// The decoder ends before `file` drops and removes the clip.
    impl Drop for Shared {
        fn drop(&mut self) {
            if let Some(child) = lock(&self.child).take() {
                end(child);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::Cell;
    use std::rc::Rc;

    use rune::{El, Pixels, SurfaceFit, Waker};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::{Closure, JsValue};
    use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlVideoElement};

    use super::Meta;

    struct Inner {
        video: HtmlVideoElement,
        url: String,
        pixels: Pixels,
        timer: Cell<Option<i32>>,
        tick: Closure<dyn FnMut()>,
    }

    pub struct Player(Rc<Inner>);

    fn copy(video: &HtmlVideoElement, canvas: &HtmlCanvasElement, pixels: &Pixels) {
        let (w, h) = (video.video_width(), video.video_height());
        if w == 0 || h == 0 {
            return;
        }
        if canvas.width() != w || canvas.height() != h {
            canvas.set_width(w);
            canvas.set_height(h);
        }
        let Some(ctx) = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok()) else {
            return;
        };
        if ctx.draw_image_with_html_video_element(video, 0.0, 0.0).is_err() {
            return;
        }
        if let Ok(data) = ctx.get_image_data(0.0, 0.0, f64::from(w), f64::from(h)) {
            pixels.set(w, h, data.data().0);
        }
    }

    impl Player {
        /// Hands the clip to a hidden `<video>` and shows its first frame once it loads.
        pub fn open(path: &str, bytes: Vec<u8>, _wake: Option<Waker>) -> Result<Self, String> {
            let js = |e: JsValue| format!("{e:?}");
            let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
            let mime = model::editor::media::mime_for_path(path).unwrap_or("video/mp4");
            let array = js_sys::Uint8Array::from(bytes.as_slice());
            let parts = js_sys::Array::of1(&array);
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(mime);
            let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(js)?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;
            let video: HtmlVideoElement = document.create_element("video").map_err(js)?.dyn_into().map_err(|_| "not a video element")?;
            video.set_muted(false);
            video.set_preload("auto");
            video.set_src(&url);
            let canvas: HtmlCanvasElement = document.create_element("canvas").map_err(js)?.dyn_into().map_err(|_| "not a canvas")?;
            let pixels = Pixels::new();
            let tick = {
                let (video, canvas, pixels) = (video.clone(), canvas.clone(), pixels.clone());
                Closure::<dyn FnMut()>::new(move || copy(&video, &canvas, &pixels))
            };
            video.set_onloadeddata(Some(tick.as_ref().unchecked_ref()));
            video.set_onseeked(Some(tick.as_ref().unchecked_ref()));
            Ok(Self(Rc::new(Inner { video, url, pixels, timer: Cell::new(None), tick })))
        }

        #[must_use]
        pub fn meta(&self) -> Meta {
            let v = &self.0.video;
            let duration = v.duration();
            Meta { width: v.video_width(), height: v.video_height(), duration: duration.is_finite().then_some(duration) }
        }

        #[must_use]
        pub fn playing(&self) -> bool {
            !self.0.video.paused() && !self.0.video.ended()
        }

        #[must_use]
        pub fn position(&self) -> f64 {
            self.0.video.current_time()
        }

        pub fn toggle(&self) {
            let inner = &self.0;
            if self.playing() {
                self.stop();
                return;
            }
            let _ = inner.video.play();
            if inner.timer.get().is_none()
                && let Some(window) = web_sys::window()
                && let Ok(id) = window.set_interval_with_callback_and_timeout_and_arguments_0(inner.tick.as_ref().unchecked_ref(), 33)
            {
                inner.timer.set(Some(id));
            }
        }

        pub fn stop(&self) {
            let _ = self.0.video.pause();
            if let (Some(id), Some(window)) = (self.0.timer.take(), web_sys::window()) {
                window.clear_interval_with_handle(id);
            }
        }

        pub fn show(&self, el: El) -> El {
            el.pixels_fit(&self.0.pixels, SurfaceFit::Fit)
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            if let (Some(id), Some(window)) = (self.timer.take(), web_sys::window()) {
                window.clear_interval_with_handle(id);
            }
            let _ = self.video.pause();
            self.video.set_onloadeddata(None);
            self.video.set_onseeked(None);
            self.video.set_src("");
            let _ = web_sys::Url::revoke_object_url(&self.url);
        }
    }
}
