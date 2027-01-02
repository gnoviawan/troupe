//! Draws the glow into effect slots. Pictures are rendered before the UI pass,
//! then blitted in painter order so the slot's fade, clip and transform apply.
//!
//! Each slot has its own uniform buffer. Queue writes land before the submit
//! that runs every pass, so two slots must not share a buffer.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use rune::compose::DeviceKey;
use rune::render::EffectSite;

use super::atlas::Atlas;
use super::shaders::{ASCII, BLIT, FIELD, UNIFORM_FLOATS};
use super::{DT_CAP, FRAME_SEC, GLYPH_ALPHA, Place, Show, end_frame, live_marks, pixel_size};

/// When the next picture is due. A little under [`FRAME_SEC`]: a frame that comes just before it
/// would otherwise leave the picture to the next frame, at half the rate.
const DUE: f32 = FRAME_SEC * 0.9;

const SOURCE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[cfg(test)]
#[path = "gpu_tests.rs"]
mod tests;

/// What one frame gives the glow while the UI pass is not yet open.
pub struct Prep<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub format: wgpu::TextureFormat,
    pub srgb_blend: bool,
    pub key: DeviceKey,
    pub dt: f32,
    pub ppp: f32,
    pub max_texture: u32,
    pub places: &'a [Place],
}

struct Pipes {
    format: wgpu::TextureFormat,
    srgb: bool,
    field: wgpu::RenderPipeline,
    ascii: wgpu::RenderPipeline,
    blit: wgpu::RenderPipeline,
    field_layout: wgpu::BindGroupLayout,
    ascii_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    scene_sampler: wgpu::Sampler,
    glyph_sampler: wgpu::Sampler,
    blit_sampler: wgpu::Sampler,
    glyphs: wgpu::TextureView,
}

#[derive(Default)]
struct SlotGpu {
    elapsed: f32,
    since: f32,
    /// It was hidden in the last frame.
    hidden: bool,
    ink: [f32; 3],
    reduced_done: bool,
    /// Pictures drawn, for tests.
    #[cfg(test)]
    drawn: usize,
    picture: Option<Picture>,
}

struct Picture {
    size: [u32; 2],
    scene: [u32; 2],
    uniform: wgpu::Buffer,
    field_group: wgpu::BindGroup,
    ascii_group: wgpu::BindGroup,
    /// Kept so the render targets live as long as their views.
    _scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    _out: wgpu::Texture,
    out_view: wgpu::TextureView,
    blit_group: wgpu::BindGroup,
    place: wgpu::Buffer,
}

/// GPU resources for every glow slot.
pub struct Gpu {
    /// The device the pipelines were built on.
    key: Option<DeviceKey>,
    pipes: Option<Pipes>,
    atlas: Option<Atlas>,
    slots: HashMap<u32, SlotGpu>,
    broken: bool,
    ready_logged: bool,
    wants: Cell<bool>,
    moving: Cell<bool>,
    painted: RefCell<Vec<u32>>,
}

impl Default for Gpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Gpu {
    pub fn new() -> Self {
        Self {
            key: None,
            pipes: None,
            atlas: None,
            slots: HashMap::new(),
            broken: false,
            ready_logged: false,
            wants: Cell::new(false),
            moving: Cell::new(false),
            painted: RefCell::new(Vec::new()),
        }
    }

    /// True when a slot should be drawn, so the UI pass must stop at effect slots.
    pub fn wants_paint(&self) -> bool {
        self.wants.get()
    }

    /// True while a visible slot is still moving. Reduced motion draws once and rests.
    pub fn moving(&self) -> bool {
        !page_hidden() && self.moving.get()
    }

    /// True while a moving slot needs the host to ask for its frames: no timer wakes the window.
    pub fn animating(&self) -> bool {
        self.moving() && !super::timed()
    }

    /// Updates pictures for `prep.places`. The UI pass then calls [`Gpu::paint`].
    pub fn prepare(&mut self, prep: Prep<'_>) {
        self.wants.set(false);
        self.moving.set(false);
        if prep.places.is_empty() || page_hidden() {
            return;
        }
        if !self.ensure(
            prep.device,
            prep.queue,
            prep.format,
            prep.srgb_blend,
            prep.key,
        ) {
            // The slot stays empty. The UI pass still runs so the rest of the frame draws.
            self.wants.set(true);
            return;
        }
        self.wants.set(true);
        let mut moving = false;
        let pipes = self.pipes.take().expect("ensure just built the pipelines");
        for place in prep.places {
            if place.show == Show::Hidden {
                self.slots.entry(place.mark).or_default().hidden = true;
                continue;
            }
            if place.show == Show::Moving {
                moving = true;
            }
            let Some((size, scene, ratio)) =
                pixel_size(place.rect[2], place.rect[3], prep.ppp, prep.max_texture)
            else {
                continue;
            };
            let slot = self.slots.entry(place.mark).or_default();
            // The rest before this frame is no time of the glow's.
            let rested = std::mem::take(&mut slot.hidden);
            let dt = if rested {
                0.0
            } else if prep.dt.is_finite() {
                prep.dt.clamp(0.0, DT_CAP)
            } else {
                0.0
            };
            if place.show == Show::Moving {
                slot.elapsed += dt;
            }
            slot.since += dt;
            let ink = working_ink(place.ink, prep.srgb_blend);
            let size_changed = slot
                .picture
                .as_ref()
                .is_none_or(|p| p.size != size || p.scene != scene);
            let ink_changed = slot.ink != ink;
            let due = place.show == Show::Moving && (slot.picture.is_none() || slot.since >= DUE);
            let still = place.show == Show::Still && !slot.reduced_done;
            if size_changed || ink_changed || due || still {
                if size_changed || slot.picture.is_none() {
                    slot.picture = Some(make_picture(prep.device, &pipes, size, scene));
                }
                let elapsed = if place.show == Show::Still { 0.0 } else { slot.elapsed };
                draw_passes(
                    &pipes,
                    slot,
                    prep.encoder,
                    prep.queue,
                    Draw {
                        size,
                        scene,
                        elapsed,
                        ink,
                        ratio,
                    },
                );
                #[cfg(test)]
                {
                    slot.drawn += 1;
                }
                slot.since = 0.0;
                slot.ink = ink;
                slot.reduced_done = place.show == Show::Still;
            }
        }
        self.moving.set(moving);
        self.pipes = Some(pipes);
    }

    /// Blits this slot when it is one of ours. Other effect marks are left alone.
    pub fn paint(
        &self,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        site: &EffectSite<'_>,
    ) {
        let Some(pipes) = &self.pipes else { return };
        let Some(picture) = self.slots.get(&site.mark).and_then(|s| s.picture.as_ref()) else {
            return;
        };
        queue.write_buffer(&picture.place, 0, &pack(&slot_ndc(site)));
        pass.set_pipeline(&pipes.blit);
        pass.set_bind_group(0, &picture.blit_group, &[]);
        pass.draw(0..4, 0..1);
        self.painted.borrow_mut().push(site.mark);
    }

    /// Forgets slots that left the screen, including ones that finished fading out.
    pub fn end_frame(&mut self) {
        let painted = std::mem::take(&mut *self.painted.borrow_mut());
        end_frame(&painted);
        let keep = live_marks();
        self.slots.retain(|mark, _| keep.contains(mark));
    }

    fn ensure(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        srgb: bool,
        key: DeviceKey,
    ) -> bool {
        if self.broken {
            return false;
        }
        if self.key == Some(key)
            && self
                .pipes
                .as_ref()
                .is_some_and(|p| p.format == format && p.srgb == srgb)
        {
            return true;
        }
        if self.atlas.is_none() {
            match super::atlas::build() {
                Ok(atlas) => self.atlas = Some(atlas),
                Err(reason) => {
                    self.broken = true;
                    log::warn!(
                        "[glow] could not read the glyph font; the ASCII glow stays empty: {reason}"
                    );
                    return false;
                }
            }
        }
        let Some(atlas) = self.atlas.as_ref() else {
            return false;
        };
        self.pipes = Some(Pipes::new(device, queue, format, srgb, atlas));
        if self.key.replace(key) != Some(key) {
            // A picture lives on the device that made it.
            for slot in self.slots.values_mut() {
                slot.picture = None;
            }
        }
        if !self.ready_logged {
            self.ready_logged = true;
            log::info!("[glow] ASCII glow surface ready");
        }
        true
    }
}

impl Pipes {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        srgb: bool,
        atlas: &Atlas,
    ) -> Self {
        let uniform = |binding, stages| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: stages,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let field_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ascii glow field"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let ascii_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ascii glow glyphs"),
            entries: &[
                uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                samp(1),
                tex(2),
                samp(3),
                tex(4),
            ],
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ascii glow blit"),
            entries: &[
                tex(0),
                samp(1),
                uniform(2, wgpu::ShaderStages::VERTEX_FRAGMENT),
            ],
        });
        let field = pipeline(
            device,
            &field_layout,
            Pipe {
                source: FIELD,
                vs: "vertexMain",
                fs: "fragmentMain",
                format: SOURCE,
                blend: None,
                topology: wgpu::PrimitiveTopology::TriangleList,
            },
        );
        let ascii = pipeline(
            device,
            &ascii_layout,
            Pipe {
                source: ASCII,
                vs: "vertexMain",
                fs: "fragmentMain",
                format: SOURCE,
                blend: None,
                topology: wgpu::PrimitiveTopology::TriangleList,
            },
        );
        let blit = pipeline(
            device,
            &blit_layout,
            Pipe {
                source: BLIT,
                vs: "vs",
                fs: "fs",
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                topology: wgpu::PrimitiveTopology::TriangleStrip,
            },
        );
        let scene_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ascii glow scene"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let glyph_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ascii glow glyphs"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ascii glow blit"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let glyphs = upload_atlas(device, queue, atlas);
        Self {
            format,
            srgb,
            field,
            ascii,
            blit,
            field_layout,
            ascii_layout,
            blit_layout,
            scene_sampler,
            glyph_sampler,
            blit_sampler,
            glyphs,
        }
    }
}

fn make_picture(device: &wgpu::Device, pipes: &Pipes, size: [u32; 2], scene: [u32; 2]) -> Picture {
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ascii glow uniforms"),
        size: (UNIFORM_FLOATS * 4) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let place = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ascii glow place"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let (scene_tex, scene_view) = target(device, scene, "ascii glow field");
    let (out_tex, out_view) = target(device, size, "ascii glow picture");
    let field_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ascii glow field"),
        layout: &pipes.field_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }],
    });
    let ascii_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ascii glow glyphs"),
        layout: &pipes.ascii_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&pipes.scene_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&scene_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&pipes.glyph_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&pipes.glyphs),
            },
        ],
    });
    let blit_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ascii glow blit"),
        layout: &pipes.blit_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&out_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&pipes.blit_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: place.as_entire_binding(),
            },
        ],
    });
    Picture {
        size,
        scene,
        uniform,
        field_group,
        ascii_group,
        _scene: scene_tex,
        scene_view,
        _out: out_tex,
        out_view,
        blit_group,
        place,
    }
}

struct Draw {
    size: [u32; 2],
    scene: [u32; 2],
    elapsed: f32,
    ink: [f32; 3],
    ratio: f32,
}

fn draw_passes(
    pipes: &Pipes,
    slot: &SlotGpu,
    encoder: &mut wgpu::CommandEncoder,
    queue: &wgpu::Queue,
    draw: Draw,
) {
    let Some(picture) = &slot.picture else { return };
    let words = [
        draw.size[0] as f32,
        draw.size[1] as f32,
        draw.elapsed,
        draw.ratio,
        draw.ink[0],
        draw.ink[1],
        draw.ink[2],
        GLYPH_ALPHA,
        draw.scene[0] as f32,
        draw.scene[1] as f32,
        0.0,
        0.0,
    ];
    queue.write_buffer(&picture.uniform, 0, &pack(&words));
    pass(encoder, "ascii glow field", &picture.scene_view, |pass| {
        pass.set_pipeline(&pipes.field);
        pass.set_bind_group(0, &picture.field_group, &[]);
        pass.draw(0..3, 0..1);
    });
    pass(encoder, "ascii glow glyphs", &picture.out_view, |pass| {
        pass.set_pipeline(&pipes.ascii);
        pass.set_bind_group(0, &picture.ascii_group, &[]);
        pass.draw(0..3, 0..1);
    });
}

fn pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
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
    });
    draw(&mut pass);
}

struct Pipe {
    source: &'static str,
    vs: &'static str,
    fs: &'static str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    topology: wgpu::PrimitiveTopology,
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    pipe: Pipe,
) -> wgpu::RenderPipeline {
    // Rune compiles only its own shaders ahead of time. An app's WGSL needs this compiler.
    rune::gpu::register_wgsl_compiler();
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ascii glow"),
        source: wgpu::ShaderSource::Wgsl(pipe.source.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ascii glow"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ascii glow"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some(pipe.vs),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(pipe.fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: pipe.format,
                blend: pipe.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: pipe.topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn target(
    device: &wgpu::Device,
    size: [u32; 2],
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SOURCE,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn upload_atlas(device: &wgpu::Device, queue: &wgpu::Queue, atlas: &Atlas) -> wgpu::TextureView {
    let full = &atlas.levels[0];
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ascii glow atlas"),
        size: wgpu::Extent3d {
            width: full.width,
            height: full.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: atlas.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SOURCE,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, mip) in atlas.levels.iter().enumerate() {
        let (stride, data) = pad_rows(mip);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(mip.height),
            },
            wgpu::Extent3d {
                width: mip.width,
                height: mip.height,
                depth_or_array_layers: 1,
            },
        );
    }
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn pad_rows(level: &super::atlas::Level) -> (u32, Vec<u8>) {
    let row = level.width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let stride = row.div_ceil(align) * align;
    let mut data = vec![0u8; stride as usize * level.height as usize];
    let tight = (level.width * 4) as usize;
    for y in 0..level.height as usize {
        let src = y * tight;
        let dst = y * stride as usize;
        data[dst..dst + tight].copy_from_slice(&level.rgba[src..src + tight]);
    }
    (stride, data)
}

/// Theme ink is sRGB, as Chromium paints the token. A linear frame converts it.
fn working_ink(ink: [f32; 3], srgb_blend: bool) -> [f32; 3] {
    ink.map(|c| channel(c, srgb_blend))
}

fn channel(c: f32, srgb_blend: bool) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if srgb_blend {
        return c;
    }
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn pack(words: &[f32]) -> Vec<u8> {
    words.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The slot rectangle in the pass's NDC, matching the canvas editor blit.
fn slot_ndc(site: &EffectSite<'_>) -> [f32; 4] {
    let [x, y, w, h] = site.instance.rect;
    let (ox, oy) = (site.origin[0], site.origin[1]);
    let (tw, th) = (site.size[0].max(1) as f32, site.size[1].max(1) as f32);
    let ndc = |px: f32, py: f32| [(px - ox) / tw * 2.0 - 1.0, 1.0 - (py - oy) / th * 2.0];
    let [l, t] = ndc(x, y);
    let [r, b] = ndc(x + w, y + h);
    [l, t, r, b]
}

fn page_hidden() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        return web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.hidden());
    }
    #[cfg(not(target_arch = "wasm32"))]
    false
}
