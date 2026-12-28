//! The glow's three passes on a real GPU device, so a Rune pin that breaks its shaders or its
//! pipelines fails here instead of leaving the empty chat blank.

use super::*;

const W: u32 = 256;
const H: u32 = 128;
const RED: [f32; 3] = [1.0, 0.0, 0.0];

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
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
    let Some((device, queue)) = device() else {
        assert!(
            std::env::var_os("TROUPE_REQUIRE_GPU").is_none(),
            "TROUPE_REQUIRE_GPU is set and no adapter was found"
        );
        eprintln!("skipped: no wgpu adapter on this machine");
        return;
    };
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
