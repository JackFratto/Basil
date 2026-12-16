use crate::coords::Mat4;

/// Near/far clip planes adapted to the distance between eye and pivot. Depth precision follows
/// what the user is looking at: inspecting a bolt and viewing a whole site both work.
pub fn clip_planes(pivot_distance: f64) -> (f64, f64) {
    let near = (pivot_distance * 0.01).clamp(0.01, 1.0e4);
    (near, near * 1.0e5)
}

/// Right-handed parallel (orthographic) projection showing `height` meters vertically, with a
/// [0, 1] depth range from `near` to `far` (either may be behind the eye: it's parallel).
pub fn orthographic(height: f64, aspect: f64, near: f64, far: f64) -> Mat4 {
    let (h, w) = (height * 0.5, height * 0.5 * aspect);
    glam::dcamera::rh::proj::directx::orthographic(-w, w, -h, h, near, far)
}

/// Right-handed perspective projection with a [0, 1] depth range (the wgpu/WebGPU convention).
pub fn perspective(fov_y: f64, aspect: f64, near: f64, far: f64) -> Mat4 {
    glam::dcamera::rh::proj::directx::perspective(fov_y, aspect, near, far)
}
