//! The paint half of [`egui`](https://github.com/emilk/egui)'s wgpu bindings, drawing on Rune's
//! GPU device. The windowing, setup and capture modules are not vendored: Rune owns the window.

pub use wgpu;

mod renderer;

pub use renderer::*;
