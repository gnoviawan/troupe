//! The window's compositor: canvas editors in their slots, and the ASCII glow in its slots.
//! One pass draws both, in painter order. With no editor and no glow the frame is Rune's own.

use rune::compose::{Compositor, Frame};
use ui::glow::{Gpu, Prep};

pub struct ShellCompositor {
    #[cfg(not(target_arch = "wasm32"))]
    canvas: troupe_canvas::CanvasCompositor,
    glow: Gpu,
}

/// The compositor every Rune entry installs. Desktop and `troupe-dev` wrap it with the
/// live driver when `RUNE_DRIVE_SOCK` is set. The web entry installs it on its own.
pub fn shell_compositor() -> ShellCompositor {
    ShellCompositor {
        #[cfg(not(target_arch = "wasm32"))]
        canvas: troupe_canvas::CanvasCompositor::new(),
        glow: Gpu::new(),
    }
}

impl<S: 'static> Compositor<S> for ShellCompositor {
    fn render(&mut self, f: &mut Frame<'_, S>) {
        #[cfg(not(target_arch = "wasm32"))]
        let editors = self.canvas.prepare(f);
        #[cfg(target_arch = "wasm32")]
        let editors = false;

        let places = ui::glow::placed(|key| f.rt.presented(key).map(|(rect, _)| rect));
        let window = f.rt.window_viewport();
        let ppp = if window.0 > 0.0 {
            f.size.0 as f32 / window.0
        } else {
            1.0
        };
        let max_texture = f.device.limits().max_texture_dimension_2d;
        let srgb_blend = f.srgb_blend();
        let key = f.device_key();
        let dt = f.dt as f32;
        let format = f.format;
        self.glow.prepare(Prep {
            device: f.device,
            queue: f.queue,
            encoder: f.encoder,
            format,
            srgb_blend,
            key,
            dt,
            ppp,
            max_texture,
            places: &places,
        });
        let paint = editors || self.glow.wants_paint();
        if !paint {
            self.glow.end_frame();
            f.draw_ui();
            return;
        }
        let clear = f.rt.clear_color();
        f.ui.set_fade_stops(f.rt.fade_stops());
        f.ui.prepare(
            f.device,
            f.queue,
            &mut f.rt.text.atlas,
            &f.rt.instances,
            f.size,
        );
        let queue = f.queue;
        {
            let glow = &self.glow;
            #[cfg(not(target_arch = "wasm32"))]
            let canvas = &self.canvas;
            f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
                #[cfg(not(target_arch = "wasm32"))]
                if canvas.blit(queue, pass, site) {
                    return;
                }
                glow.paint(queue, pass, site);
            });
        }
        self.glow.end_frame();
    }

    fn animating(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let canvas = Compositor::<S>::animating(&self.canvas);
        #[cfg(target_arch = "wasm32")]
        let canvas = false;
        canvas || self.glow.animating()
    }

    fn draws_own(&self) -> bool {
        // An idle glow is Rune's own frame, so a resting window draws nothing until
        // something changes. A mounted canvas editor keeps drawing, as it did before.
        #[cfg(not(target_arch = "wasm32"))]
        if self.canvas.has_editors() {
            return true;
        }
        self.glow.animating()
    }
}
