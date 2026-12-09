# Vendored egui-wgpu

`storytold/egui`'s `crates/egui-wgpu` at `6d518fc799681571963842f95b55a6b68431b15a`, the rev the
workspace patches every other egui crate to (`apps/rune/Cargo.toml`), with one change.

## The change

`Renderer::update_buffers` gathers each frame's vertices and indices into a `Vec` and uploads
them with `Queue::write_buffer`. Upstream writes them into a staging view from
`Queue::write_buffer_with` and panics when it gets none.

Rune's native Metal backend, which a Rune app on macOS draws with by default, does not implement
`write_buffer_with`: its `create_staging_buffer` returns `None` (`rune-gpu`
`src/metal/submit.rs`, at the pinned rev and on Rune's main as of 2026-12-09). So the canvas
editor (`crates/canvas`) panicked on its first paint on every Mac, with
`Failed to create staging buffer for index data` (troupe#2644). `write_buffer` is implemented by
every backend.

Every other file is byte for byte the upstream one; `Cargo.toml` writes out the upstream
manifest's `workspace = true` fields. Check from the Troupe root, with `EGUI` set to an egui
checkout at the rev:

```sh
git diff --no-index --stat "$EGUI/crates/egui-wgpu/src" apps/rune/vendor/egui-wgpu/src
```

## When to drop it

Point `egui-wgpu` back at the git rev, delete this folder, and delete the vendor check in
`crates/canvas/src/paint_tests.rs` (`the_vendored_renderer_never_asks_for_a_staging_view` and
its `include_str!`s; the two-mesh draw test stays), when Rune's Metal backend
implements `Queue::write_buffer_with`, or when the egui rev in use uploads with `write_buffer`.
When the egui rev moves before then, vendor the new rev's crate and apply the change again.
