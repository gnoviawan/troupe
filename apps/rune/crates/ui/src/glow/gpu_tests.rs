//! The glow's three passes on a real GPU device, so a Rune pin that breaks its shaders or its
//! pipelines fails here instead of leaving the empty chat blank.

use super::*;

const W: u32 = 256;
const H: u32 = 128;
const RED: [f32; 3] = [1.0, 0.0, 0.0];

/// The machine's adapter; without one a test is skipped, or fails where CI says there must be one.
fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let found = adapter();
    if found.is_none() {
        assert!(
            std::env::var_os("TROUPE_REQUIRE_GPU").is_none(),
            "TROUPE_REQUIRE_GPU is set and no adapter was found"
        );
        eprintln!("skipped: no wgpu adapter on this machine");
    }
    found
}

fn adapter() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .ok()?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

/// The glow at `elapsed` seconds, blitted over a clear frame: tight RGBA rows.
fn frame(device: &wgpu::Device, queue: &wgpu::Queue, pipes: &Pipes, elapsed: f32) -> Vec<u8> {
    let (size, scene) = ([W, H], [W / 4, H / 4]);
    let slot = SlotGpu {
        picture: Some(make_picture(device, pipes, size, scene)),
        ..Default::default()
    };
    let picture = slot.picture.as_ref().expect("just made");
    let extent = wgpu::Extent3d {
        width: W,
        height: H,
        depth_or_array_layers: 1,
    };
    let screen = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SOURCE,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = screen.create_view(&wgpu::TextureViewDescriptor::default());
    let row = W * 4; // 1024 bytes: already a multiple of COPY_BYTES_PER_ROW_ALIGNMENT
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let ink = RED;
    draw_passes(
        pipes,
        &slot,
        &mut encoder,
        queue,
        Draw {
            size,
            scene,
            elapsed,
            ink,
            ratio: 1.0,
        },
    );
    queue.write_buffer(&picture.place, 0, &pack(&[-1.0, 1.0, 1.0, -1.0]));
    pass(&mut encoder, "screen", &view, |pass| {
        pass.set_pipeline(&pipes.blit);
        pass.set_bind_group(0, &picture.blit_group, &[]);
        pass.draw(0..4, 0..1);
    });
    encoder.copy_texture_to_buffer(
        screen.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let bytes = readback.slice(..).get_mapped_range().expect("mapped");
    bytes.to_vec()
}

#[test]
fn the_glow_draws_faint_glyphs_in_its_ink_and_moves() {
    let Some((device, queue)) = device() else { return };
    let atlas = super::super::atlas::build().expect("Paper Mono");
    let pipes = Pipes::new(&device, &queue, SOURCE, true, &atlas);
    let first = frame(&device, &queue, &pipes, 0.0);
    let later = frame(&device, &queue, &pipes, 5.0);

    let faintest = (GLYPH_ALPHA * 255.0).ceil() as u8;
    for (name, rgba) in [("first", &first), ("later", &later)] {
        let mut lit = 0;
        for px in rgba.chunks_exact(4) {
            assert_eq!((px[1], px[2]), (0, 0), "{name}: only the ink's colour: {px:?}");
            assert!(px[3] <= faintest, "{name}: no stronger than GLYPH_ALPHA: {px:?}");
            assert!(px[0].abs_diff(px[3]) <= 1, "{name}: premultiplied ink: {px:?}");
            lit += u32::from(px[3] > 0);
        }
        let share = lit as f32 / (W * H) as f32;
        assert!(share > 0.01 && share < 0.9, "{name}: glyphs, not a blank or a flood: {share}");
    }
    assert_ne!(first, later, "the field moves");
}

/// A glow prepared frame by frame, as the window's compositor does it.
struct Glow {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: Gpu,
    key: DeviceKey,
}

impl Glow {
    fn new() -> Option<Self> {
        let (device, queue) = device()?;
        Some(Self { device, queue, gpu: Gpu::new(), key: DeviceKey::next() })
    }

    /// `count` frames of `dt` seconds; returns how many pictures they drew.
    fn frames(&mut self, show: Show, count: usize, dt: f32) -> usize {
        let before = self.slot().map_or(0, |slot| slot.drawn);
        for _ in 0..count {
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            self.gpu.prepare(Prep {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                format: SOURCE,
                srgb_blend: true,
                key: self.key,
                dt,
                ppp: 1.0,
                max_texture: 8192,
                places: &[Place { mark: 1, rect: [0.0, 0.0, 64.0, 32.0], ink: RED, show }],
            });
            self.queue.submit([encoder.finish()]);
        }
        self.slot().map_or(0, |slot| slot.drawn) - before
    }

    fn slot(&self) -> Option<&SlotGpu> {
        self.gpu.slots.get(&1)
    }

    fn elapsed(&self) -> f32 {
        self.slot().map_or(0.0, |slot| slot.elapsed)
    }
}

#[test]
fn a_hidden_glow_draws_nothing_and_goes_on_where_it_was() {
    let Some(mut glow) = Glow::new() else { return };
    assert!(glow.frames(Show::Moving, 10, 1.0 / 30.0) >= 9);
    assert!(glow.gpu.moving());
    let at = glow.elapsed();
    assert_eq!(glow.frames(Show::Hidden, 50, 1.0 / 30.0), 0, "nobody sees it");
    assert!(!glow.gpu.moving(), "and it asks for no frame");
    assert_eq!(glow.elapsed(), at, "its time stands still");
    // The first frame after a rest brings the whole rest as its `dt`.
    glow.frames(Show::Moving, 1, 60.0);
    assert_eq!(glow.elapsed(), at, "it shows again where it was");
    assert!(glow.gpu.moving());
    assert!(glow.gpu.animating(), "without a timer it asks for its frames");
    super::super::sync_tier(Some(rune::RenderTier::HardwareGpu));
    assert!(!glow.gpu.animating(), "and with one it does not");
    assert!(glow.frames(Show::Moving, 10, 1.0 / 30.0) >= 9, "and moves on");
}

#[test]
fn a_glow_hidden_from_the_start_draws_once_it_shows() {
    let Some(mut glow) = Glow::new() else { return };
    assert_eq!(glow.frames(Show::Hidden, 5, 1.0 / 30.0), 0);
    assert_eq!(glow.frames(Show::Moving, 1, 1.0 / 30.0), 1);
}

#[test]
fn a_still_glow_draws_one_picture_and_rests() {
    let Some(mut glow) = Glow::new() else { return };
    assert_eq!(glow.frames(Show::Still, 30, 1.0 / 30.0), 1);
    assert!(!glow.gpu.moving());
}

/// The window's timer and the display are a little early or late, and a picture that waits for
/// the next frame because of it halves the rate.
#[test]
fn a_moving_glow_draws_about_thirty_pictures_a_second_at_any_frame_rate() {
    let Some(mut glow) = Glow::new() else { return };
    for fps in [30.3_f32, 30.0, 60.0, 60.2, 120.0, 144.0] {
        let drawn = glow.frames(Show::Moving, (fps * 2.0) as usize, 1.0 / fps);
        assert!((56..=72).contains(&drawn), "{fps} frames a second: {drawn} pictures in 2 s");
    }
}
