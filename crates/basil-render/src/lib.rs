//! # basil-render
//!
//! - [`Renderer`]: the backend-neutral interface. Swapping in a different backend is a migration
//!   that must pass the REN invariants in `tests/render_invariants.rs`.
//! - [`FrameData`]: camera-relative f32 frame description built from the engine. This is the
//!   only place where f64 world coordinates become f32.
//! - [`WgpuRenderer`]: the wgpu backend (WebGL2 in browsers today; WebGPU, Metal, Vulkan, and
//!   DX12 available through the same code).

mod edges;
mod frame;
mod mesh;
mod wgpu_backend;

pub use frame::{
    ANNOTATION_COLOR, AnnotationLine, BoxInstance, CONTOUR_INTERVAL, ColorBy, DEFAULT_SURFACE,
    FrameData, FrameOptions, GROUP_COLOR, GridParams, HIGHLIGHT_COLOR, HIGHLIGHT_PX, HullOverlay,
    INDEX_CONTOUR_INTERVAL, INK_COLOR, LineInstance, MarkerParams, MeshPen, OverlayBox,
    PAPER_COLOR, SUN_DIRECTION, ShadowParams, ShapeRun, SketchVertex, Solids, TerrainDraw,
    TerrainMesh, TerrainVertex, ViewMode, WIRE_COLOR, hull_outline,
};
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
