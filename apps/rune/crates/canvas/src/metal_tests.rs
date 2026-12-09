//! egui-wgpu on Rune's native Metal backend, the device the desktop canvas slot draws with on
//! macOS. That backend has no `Queue::write_buffer_with`, so the first frame used to panic in
//! `Renderer::update_buffers` (#2644); the vendored egui-wgpu uploads with `write_buffer`.

const SIDE: u32 = 64;

#[test]
fn egui_wgpu_draws_on_runes_metal_backend() {
    let instance = rune_gpu::metal::instance();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("a Metal adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("a Metal device");

    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());

    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIDE as f32, SIDE as f32))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        ui.ctx().debug_painter().rect_filled(ui.ctx().content_rect(), 0.0, egui::Color32::RED);
    });
    for (id, deltas) in &out.textures_delta.set {
        for delta in deltas.iter() {
            renderer.update_texture(&device, &queue, *id, delta);
        }
    }
    out.textures_delta.clear();
    let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
    assert!(!jobs.is_empty());

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [SIDE, SIDE], pixels_per_point: 1.0 };

    let mut encoder = device.create_command_encoder(&Default::default());
    renderer.update_buffers(&device, &queue, &mut encoder, &jobs, &screen);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, &jobs, &screen);
    }
    let bytes_per_row = SIDE * 4;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(bytes_per_row * SIDE),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(SIDE) },
        },
        target.size(),
    );
    queue.submit([encoder.finish()]);

    readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("readback maps"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU finishes");
    let pixels = readback.slice(..).get_mapped_range().expect("mapped readback");
    let center = ((SIDE / 2 * bytes_per_row) + SIDE / 2 * 4) as usize;
    assert_eq!(&pixels[center..center + 4], &[255, 0, 0, 255]);
}
