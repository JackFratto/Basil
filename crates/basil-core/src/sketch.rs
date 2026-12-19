//! Flat overlay geometry: world-space triangles a renderer draws on top of the scene, unlit and
//! without depth testing, farthest first. Tool handles, snap markers and placement previews are
//! built from it. Widths and radii given in pixels stay the same size on screen at any distance.
//!
//! Pure geometry of the camera observation, so what a tool draws is testable without a GPU.

use crate::camera::{CameraObservation, Viewport};
use crate::coords::Vec3;
use glam::DQuat;
use std::f64::consts::TAU;

/// One flat-colored triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlatTri {
    pub vertices: [Vec3; 3],
    /// sRGB and opacity.
    pub color: [f32; 4],
}

impl FlatTri {
    pub fn centroid(&self) -> Vec3 {
        (self.vertices[0] + self.vertices[1] + self.vertices[2]) / 3.0
    }
}

/// Builds [`FlatTri`]s for one camera.
pub struct Sketch<'a> {
    obs: &'a CameraObservation,
    vp: &'a Viewport,
    pub tris: Vec<FlatTri>,
}

const ROUND: usize = 20;

/// `rgb` with opacity `a`.
pub fn rgba(rgb: [f32; 3], a: f32) -> [f32; 4] {
    [rgb[0], rgb[1], rgb[2], a]
}

/// `rgb` darkened (`k` < 1) or lightened toward white (`k` > 1).
pub fn shade(rgb: [f32; 4], k: f32) -> [f32; 4] {
    let f = |c: f32| {
        if k <= 1.0 {
            c * k
        } else {
            c + (1.0 - c) * (k - 1.0)
        }
    };
    [f(rgb[0]), f(rgb[1]), f(rgb[2]), rgb[3]]
}

impl<'a> Sketch<'a> {
    pub fn new(obs: &'a CameraObservation, vp: &'a Viewport) -> Self {
        Sketch {
            obs,
            vp,
            tris: Vec::new(),
        }
    }

    pub fn observation(&self) -> &CameraObservation {
        self.obs
    }

    pub fn viewport(&self) -> &Viewport {
        self.vp
    }

    /// World size of one logical pixel at `p`'s depth.
    pub fn pixel(&self, p: Vec3) -> f64 {
        pixel_size(self.obs, self.vp, p)
    }

    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        if [a, b, c].iter().all(|v| v.is_finite()) {
            self.tris.push(FlatTri {
                vertices: [a, b, c],
                color,
            });
        }
    }

    /// A planar quad with corners in order.
    pub fn quad(&mut self, q: [Vec3; 4], color: [f32; 4]) {
        self.tri(q[0], q[1], q[2], color);
        self.tri(q[0], q[2], q[3], color);
    }

    /// A stroke `width` px wide from `a` to `b`, turned to face the camera. The part behind
    /// the camera is cut off.
    pub fn line(&mut self, a: Vec3, b: Vec3, width: f64, color: [f32; 4]) {
        let near = self.obs.near * 2.0;
        let depth = |p: Vec3| (p - self.obs.eye).dot(self.obs.forward);
        let (da, db) = (depth(a), depth(b));
        if da < near && db < near {
            return;
        }
        let cut = |p: Vec3, dp: f64, q: Vec3, dq: f64| {
            if dp < near {
                p + (q - p) * ((near - dp) / (dq - dp))
            } else {
                p
            }
        };
        let (a, b) = (cut(a, da, b, db), cut(b, db, a, da));
        let dir = b - a;
        let side = |p: Vec3| {
            let s = dir.cross(self.obs.eye - p).normalize_or_zero();
            s * (0.5 * width * self.pixel(p))
        };
        let (sa, sb) = (side(a), side(b));
        if sa == Vec3::ZERO || sb == Vec3::ZERO {
            return;
        }
        self.quad([a - sa, b - sb, b + sb, a + sa], color);
    }

    /// Consecutive strokes through `points` (closing back to the first if `closed`).
    pub fn polyline(&mut self, points: &[Vec3], closed: bool, width: f64, color: [f32; 4]) {
        for w in points.windows(2) {
            self.line(w[0], w[1], width, color);
        }
        if closed && points.len() > 2 {
            self.line(points[points.len() - 1], points[0], width, color);
        }
    }

    /// Screen-facing points around `c`: `n` corners of a regular polygon `radius` px out,
    /// starting at `phase` radians from screen-right (counter-clockwise on screen).
    pub fn around(&self, c: Vec3, radius: f64, n: usize, phase: f64) -> Vec<Vec3> {
        let r = radius * self.pixel(c);
        (0..n)
            .map(|i| {
                let a = phase + i as f64 * TAU / n as f64;
                c + (self.obs.right * a.cos() + self.obs.up * a.sin()) * r
            })
            .collect()
    }

    /// A filled, screen-facing disc.
    pub fn disc(&mut self, c: Vec3, radius: f64, color: [f32; 4]) {
        self.polygon(c, radius, ROUND, 0.0, color);
    }

    /// A filled, screen-facing regular polygon (`n` = 4 with `phase` π/4 is an upright square
    /// whose corners are `radius` px out).
    pub fn polygon(&mut self, c: Vec3, radius: f64, n: usize, phase: f64, color: [f32; 4]) {
        let ring = self.around(c, radius, n, phase);
        for i in 0..ring.len() {
            self.tri(c, ring[i], ring[(i + 1) % ring.len()], color);
        }
    }

    /// A dashed stroke from `a` to `b`: `dash` px on, `gap` px off (measured at the middle of
    /// the line, so dashes shorten into the distance like the line itself).
    pub fn dashed(
        &mut self,
        a: Vec3,
        b: Vec3,
        width: f64,
        (dash, gap): (f64, f64),
        color: [f32; 4],
    ) {
        let px = (b - a).length() / self.pixel((a + b) * 0.5).max(1e-12);
        let period = (dash + gap).max(1.0);
        // As many whole dashes as fit, the pattern centered so both ends match.
        let n = ((px + gap) / period).floor().clamp(0.0, 400.0) as usize;
        if n < 2 {
            self.line(a, b, width, color);
            return;
        }
        let offset = (px - (n as f64 * period - gap)) * 0.5;
        for i in 0..n {
            let t0 = (offset + i as f64 * period) / px;
            let t1 = t0 + dash / px;
            self.line(a + (b - a) * t0, a + (b - a) * t1, width, color);
        }
    }

    /// A screen-facing regular polygon outline (`n` = 3 triangle, 4 square, more ≈ circle).
    pub fn outline(
        &mut self,
        c: Vec3,
        radius: f64,
        n: usize,
        phase: f64,
        width: f64,
        color: [f32; 4],
    ) {
        let pts = self.around(c, radius, n, phase);
        self.polyline(&pts, true, width, color);
    }

    /// A cone from a circular base (`radius` meters) to `tip`, shaded so it reads as solid.
    pub fn cone(&mut self, base: Vec3, tip: Vec3, radius: f64, color: [f32; 4]) {
        let axis = (tip - base).normalize_or_zero();
        if axis == Vec3::ZERO {
            return;
        }
        let (b1, b2) = axis.any_orthonormal_pair();
        let toward = (self.obs.eye - base).normalize_or_zero();
        let n = 16;
        let ring: Vec<Vec3> = (0..n)
            .map(|i| {
                let a = i as f64 * TAU / n as f64;
                b1 * a.cos() + b2 * a.sin()
            })
            .collect();
        for i in 0..n {
            let (u, v) = (ring[i], ring[(i + 1) % n]);
            let mid = (u + v).normalize_or_zero();
            let normal = (mid + axis * 0.6).normalize_or_zero();
            let k = 0.72 + 0.4 * normal.dot(toward).max(0.0) as f32;
            self.tri(base + u * radius, base + v * radius, tip, shade(color, k));
            self.tri(
                base,
                base + v * radius,
                base + u * radius,
                shade(color, 0.62),
            );
        }
    }

    /// A cone like [`Sketch::cone`] but flat, grown by `spread` px all round: the halo drawn
    /// under one so it reads over any drawing.
    pub fn cone_halo(&mut self, base: Vec3, tip: Vec3, radius: f64, spread: f64, color: [f32; 4]) {
        let axis = (tip - base).normalize_or_zero();
        if axis == Vec3::ZERO {
            return;
        }
        let (base, tip) = (
            base - axis * (spread * self.pixel(base)),
            tip + axis * (spread * 1.6 * self.pixel(tip)),
        );
        let radius = radius + spread * 1.6 * self.pixel(base);
        let (b1, b2) = axis.any_orthonormal_pair();
        let n = 16;
        let ring: Vec<Vec3> = (0..n)
            .map(|i| {
                let a = i as f64 * TAU / n as f64;
                base + (b1 * a.cos() + b2 * a.sin()) * radius
            })
            .collect();
        for i in 0..n {
            self.tri(ring[i], ring[(i + 1) % n], tip, color);
            self.tri(base, ring[(i + 1) % n], ring[i], color);
        }
    }

    /// A box (scale handle), its faces shaded by how they face the viewer.
    pub fn cuboid(&mut self, center: Vec3, size: Vec3, rotation: DQuat, color: [f32; 4]) {
        let toward = (self.obs.eye - center).normalize_or_zero();
        let h = size * 0.5;
        for axis in 0..3 {
            for sign in [-1.0, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = sign;
                let (u, v) = (Vec3::new(n.y, n.z, n.x), Vec3::new(n.z, n.x, n.y));
                let corner = |su: f64, sv: f64| center + rotation * ((n + u * su + v * sv) * h);
                let world_n = rotation * n;
                let k = 0.66 + 0.45 * world_n.dot(toward).max(0.0) as f32;
                self.quad(
                    [
                        corner(-1.0, -1.0),
                        corner(1.0, -1.0),
                        corner(1.0, 1.0),
                        corner(-1.0, 1.0),
                    ],
                    shade(color, k),
                );
            }
        }
    }
}

/// Paper white: the halo under marks drawn over the model.
pub const PAPER: [f32; 3] = [0.975, 0.975, 0.965];
/// How far a halo extends past its mark on each side (px).
pub const HALO_PX: f64 = 1.5;

/// A pen that draws each mark twice, a paper halo in one layer and the mark in the layer
/// above it, so marks stay legible over any drawing, element color or each other. Fills
/// ([`Sketch::quad`] and friends on [`Inked::ink`]) take no halo.
pub struct Inked<'a> {
    pub halo: Sketch<'a>,
    pub ink: Sketch<'a>,
    /// The halo's color: the sheet the drawing is on.
    paper: [f32; 3],
}

impl<'a> Inked<'a> {
    /// A pen with [`PAPER`] halos.
    pub fn new(obs: &'a CameraObservation, vp: &'a Viewport) -> Self {
        Self::on(obs, vp, PAPER)
    }

    /// A pen whose halos are `paper` (sRGB), the sheet the drawing is on (the theme's).
    pub fn on(obs: &'a CameraObservation, vp: &'a Viewport, paper: [f32; 3]) -> Self {
        Inked {
            halo: Sketch::new(obs, vp),
            ink: Sketch::new(obs, vp),
            paper,
        }
    }

    fn paper(&self, color: [f32; 4]) -> [f32; 4] {
        rgba(self.paper, color[3] * 0.9)
    }

    pub fn line(&mut self, a: Vec3, b: Vec3, width: f64, color: [f32; 4]) {
        let paper = self.paper(color);
        self.halo.line(a, b, width + 2.0 * HALO_PX, paper);
        self.ink.line(a, b, width, color);
    }

    pub fn polyline(&mut self, points: &[Vec3], closed: bool, width: f64, color: [f32; 4]) {
        let paper = self.paper(color);
        self.halo
            .polyline(points, closed, width + 2.0 * HALO_PX, paper);
        self.ink.polyline(points, closed, width, color);
    }

    pub fn disc(&mut self, c: Vec3, radius: f64, color: [f32; 4]) {
        let paper = self.paper(color);
        self.halo.disc(c, radius + HALO_PX, paper);
        self.ink.disc(c, radius, color);
    }

    /// A filled regular polygon (see [`Sketch::polygon`]) on a halo of the same shape.
    pub fn polygon(&mut self, c: Vec3, radius: f64, n: usize, phase: f64, color: [f32; 4]) {
        let grow = HALO_PX / (std::f64::consts::PI / n as f64).cos();
        let paper = self.paper(color);
        self.halo.polygon(c, radius + grow, n, phase, paper);
        self.ink.polygon(c, radius, n, phase, color);
    }

    pub fn cone(&mut self, base: Vec3, tip: Vec3, radius: f64, color: [f32; 4]) {
        let paper = self.paper(color);
        self.halo.cone_halo(base, tip, radius, HALO_PX, paper);
        self.ink.cone(base, tip, radius, color);
    }

    /// Halo layer first, then ink.
    pub fn layers(self) -> [Vec<FlatTri>; 2] {
        [self.halo.tris, self.ink.tris]
    }
}

/// World size of one logical pixel at `p` ([`CameraObservation::pixel_size`]).
pub fn pixel_size(obs: &CameraObservation, vp: &Viewport, p: Vec3) -> f64 {
    obs.pixel_size(p, vp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraCommand, CameraModel, TurntableCamera};

    fn camera() -> (CameraObservation, Viewport) {
        let m = TurntableCamera::default();
        let vp = Viewport::new(1000.0, 700.0);
        let s = m
            .apply(
                &m.initial(),
                &CameraCommand::LookAt {
                    eye: Vec3::new(10.0, -14.0, 8.0),
                    target: Vec3::ZERO,
                },
                &vp,
            )
            .unwrap();
        (m.observe(&s, &vp), vp)
    }

    #[test]
    fn strokes_have_their_pixel_width_on_screen() {
        let (obs, vp) = camera();
        let mut s = Sketch::new(&obs, &vp);
        let (a, b) = (Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 1.0, 0.5));
        s.line(a, b, 6.0, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(s.tris.len(), 2);
        // Across the stroke at `a`, the two quad corners are 6 px apart on screen.
        let q = s.tris[0].vertices;
        let (p0, p1) = (
            obs.project_to_screen(q[0], &vp).unwrap(),
            obs.project_to_screen(s.tris[1].vertices[2], &vp).unwrap(),
        );
        let w = (p0.0 - p1.0).hypot(p0.1 - p1.1);
        assert!((w - 6.0).abs() < 0.3, "{w}");
    }

    #[test]
    fn strokes_behind_the_camera_are_cut_off() {
        let (obs, vp) = camera();
        let mut s = Sketch::new(&obs, &vp);
        let through = obs.eye + obs.forward * 5.0;
        s.line(
            obs.eye - obs.forward * 50.0,
            through,
            2.0,
            [0.0, 0.0, 0.0, 1.0],
        );
        assert_eq!(s.tris.len(), 2);
        for t in &s.tris {
            for v in t.vertices {
                assert!((v - obs.eye).dot(obs.forward) >= obs.near * 1.99);
            }
        }
        s.line(
            obs.eye - obs.forward * 5.0,
            obs.eye - obs.forward,
            2.0,
            [0.0; 4],
        );
        assert_eq!(s.tris.len(), 2, "wholly behind: nothing");
    }

    #[test]
    fn discs_are_round_on_screen() {
        let (obs, vp) = camera();
        let mut s = Sketch::new(&obs, &vp);
        let c = Vec3::new(1.0, 2.0, 0.5);
        s.disc(c, 10.0, [1.0; 4]);
        let center = obs.project_to_screen(c, &vp).unwrap();
        for t in &s.tris {
            let p = obs.project_to_screen(t.vertices[1], &vp).unwrap();
            let r = (p.0 - center.0).hypot(p.1 - center.1);
            assert!((r - 10.0).abs() < 0.2, "{r}");
        }
    }
}
