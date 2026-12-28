//! The editor's renderer (egui-wgpu, vendored in `apps/rune/vendor/egui-wgpu`) on a real
//! device: two meshes in one frame land where they should, so the vertex and index slices that
//! `update_buffers` uploads with `Queue::write_buffer` line up. egui's own renderer panics when
//! `Queue::write_buffer_with` gives no staging view, which stopped the canvas on every Mac
//! (#2644); the source check keeps a re-vendor from bringing it back.

use egui::TextureOptions;
use egui::epaint::{
    ClippedPrimitive, Color32, ColorImage, ImageDelta, Mesh, Primitive, Rect, TextureId, pos2,
};

const WORKSPACE_MANIFEST: &str = include_str!("../../../Cargo.toml");
const VENDORED_RENDERER: &str = include_str!("../../../vendor/egui-wgpu/src/renderer.rs");

#[test]
fn the_vendored_renderer_never_asks_for_a_staging_view() {
    // Code only: line and block comments go, so the README-style notes in the renderer don't
    // count, and any use of the method, however spelled or split, does.
    let mut code = String::new();
    let mut rest = VENDORED_RENDERER;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("//") {
            rest = after.split_once('\n').map_or("", |(_, next)| next);
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, next)| next);
            code.push(' ');
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            code.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    assert!(
        !code.contains("write_buffer_with"),
        "egui's renderer panics when Queue::write_buffer_with gives no view (#2644)"
    );
    let manifest: toml::Table = WORKSPACE_MANIFEST
        .parse()
        .expect("the workspace manifest parses");
    let path = manifest["patch"]["crates-io"]["egui-wgpu"]["path"].as_str();
    assert_eq!(path, Some("vendor/egui-wgpu"));
}

const SIZE: u32 = 64;

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    rune::gpu::register_wgsl_compiler();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .ok()?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

#[test]
fn two_meshes_in_one_frame_draw_where_they_should() {
    let Some((device, queue)) = device() else {
        assert!(
            std::env::var_os("TROUPE_REQUIRE_GPU").is_none(),
            "TROUPE_REQUIRE_GPU is set and no adapter was found"
        );
        eprintln!("skipped: no wgpu adapter on this machine");
        return;
    };
    let mut renderer = egui_wgpu::Renderer::new(
        &device,
        crate::blit::Blit::SOURCE_FORMAT,
        egui_wgpu::RendererOptions::default(),
    );
    let white = ImageDelta::full(
        ColorImage::filled([1, 1], Color32::WHITE),
        TextureOptions::NEAREST,
    );
    renderer.update_texture(&device, &queue, TextureId::default(), &white);

    // Left half red, right half blue: two meshes, so the second one's slices start past the first's.
    let half = SIZE as f32 / 2.0;
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(SIZE as f32, SIZE as f32));
    let jobs: Vec<ClippedPrimitive> = [(0.0, Color32::RED), (half, Color32::BLUE)]
        .into_iter()
        .map(|(x, color)| {
            let mut mesh = Mesh::default();
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(x, 0.0), pos2(x + half, SIZE as f32)),
                color,
            );
            ClippedPrimitive {
                clip_rect: full,
                primitive: Primitive::Mesh(mesh),
            }
        })
        .collect();

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: crate::blit::Blit::SOURCE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [SIZE, SIZE],
        pixels_per_point: 1.0,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let extra = renderer.update_buffers(&device, &queue, &mut encoder, &jobs, &screen);
    assert!(extra.is_empty());
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, &jobs, &screen);
    }
    let row = SIZE * 4; // 256 bytes: already a multiple of COPY_BYTES_PER_ROW_ALIGNMENT
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * SIZE),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let bytes = readback
        .slice(..)
        .get_mapped_range()
        .expect("mapped")
        .to_vec();
    let pixel = |x: u32, y: u32| {
        let i = (y * row + x * 4) as usize;
        [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
    };
    assert_eq!(pixel(SIZE / 4, SIZE / 2), [255, 0, 0, 255], "left half");
    assert_eq!(
        pixel(SIZE * 3 / 4, SIZE / 2),
        [0, 0, 255, 255],
        "right half"
    );
}
