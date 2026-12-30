# Vendored egui-wgpu

The renderer of `storytold/egui`'s `crates/egui-wgpu` at
`6d518fc799681571963842f95b55a6b68431b15a`, the rev the workspace patches every other egui crate
to (`apps/rune/Cargo.toml`). It draws on Rune's own GPU crate, `rune-gpu`.

## The changes

- The `wgpu` dependency is `rune-gpu` under the name `wgpu`. Rune draws with `rune-gpu` and hands
  its device to effect slots, and `rune-gpu` keeps wgpu's API. `Cargo.toml` names the Rune rev,
  because a crate outside the workspace cannot read the workspace's dependencies.
  `scripts/rune/check-pin.mjs` keeps it equal to `rune.pin`.
- Two `sampler_descriptor` parameters in `renderer.rs` spell out the label type,
  `wgpu::SamplerDescriptor<wgpu::Label<'_>>`. In `rune-gpu` the descriptor takes a type there,
  not a lifetime.
- `Renderer::update_buffers` gathers each frame's vertices and indices into a `Vec` and uploads
  them with `Queue::write_buffer`. Upstream writes them into a staging view from
  `Queue::write_buffer_with` and panics when it gets none. Rune's Metal backend gave none, so the
  canvas editor panicked on its first paint on every Mac (troupe#2644).
- Only the renderer is here. The windowing, setup and capture modules, their features and their
  dependencies are left out, because Rune owns the window and they use wgpu calls that `rune-gpu`
  does not have.

Compare the renderer from the Troupe root, with `EGUI` set to an egui checkout at the rev:

```sh
git diff --no-index "$EGUI/crates/egui-wgpu/src/renderer.rs" apps/rune/vendor/egui-wgpu/src/renderer.rs
```

## When the egui rev moves

Copy the new rev's `renderer.rs` and `egui.wgsl`, then apply the changes again. The crate stays
vendored while Rune draws with `rune-gpu`: egui's own crate takes wgpu.
