//! # basil-render
//!
//! - [`Renderer`]: the backend-neutral interface. Swapping in a different backend is a migration
//!   that must pass the REN invariants in `tests/render_invariants.rs`.
//! - [`FrameData`]: camera-relative f32 frame description built from the engine. This is the
//!   only place where f64 world coordinates become f32.
//! - [`Theme`]: the named [`Palette`]s a frame is drawn in (light, dark, paper).
//! - [`WgpuRenderer`]: the wgpu backend (WebGL2 in browsers today; WebGPU, Metal, Vulkan, and
//!   DX12 available through the same code).

mod frame;
mod terrain;
mod theme;
mod wgpu_backend;

pub use frame::{
    AnnotationLine, BoxInstance, ColorBy, DEFAULT_SURFACE, FrameData, FrameOptions, GROUP_COLOR,
    GridParams, HIGHLIGHT_PX, HullOverlay, LineInstance, MarkerParams, OverlayBox, SUN_DIRECTION,
    ShadowParams, SketchVertex, TerrainDraw, ViewMode, hull_outline,
};
pub use terrain::{CHUNK, LEVEL_INTERVAL, SITE_COLOR, TerrainChunk, TerrainMesh, TerrainVertex};
pub use theme::{Palette, Theme};
pub use wgpu_backend::{PixelLayout, RenderError, WgpuRenderer};

/// The wgpu version this crate is built against, re-exported so hosts create surfaces with it.
pub use ::wgpu;

/// A rendering backend.
pub trait Renderer {
    /// Resize the drawing target in physical pixels (clamped to at least 1×1).
    fn resize(&mut self, width: u32, height: u32);

    /// Current target size in physical pixels.
    fn size(&self) -> (u32, u32);

    /// Draw one frame.
    fn render(&mut self, frame: &FrameData) -> Result<(), RenderError>;
}
