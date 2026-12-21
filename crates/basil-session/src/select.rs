//! Box selection: which elements a box dragged out on screen catches.
//!
//! As in the CAD tools architects use, a box dragged left to right is a **window**: it catches what lies
//! wholly inside it. Dragged right to left it is a **crossing**: it catches everything it
//! touches. Only what is shown can be caught (SEL-001).

use basil_core::{CameraObservation, Engine, Entity, EntityId, Vec3, Viewport};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A selection box being dragged out with the primary button, in viewport pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marquee {
    /// Where the drag started.
    pub from: (f64, f64),
    /// Where the pointer is now.
    pub to: (f64, f64),
    /// Shift was held at the press: what it catches is added to the selection.
    pub add: bool,
}

impl Marquee {
    /// Dragged right to left: everything the box touches is caught (else only what lies wholly
    /// inside it).
    pub fn crossing(&self) -> bool {
        self.to.0 < self.from.0
    }

    /// `[min_x, min_y, max_x, max_y]`.
    pub fn rect(&self) -> [f64; 4] {
        [
            self.from.0.min(self.to.0),
            self.from.1.min(self.to.1),
            self.from.0.max(self.to.0),
            self.from.1.max(self.to.1),
        ]
    }
}

/// How a selection combines with what is already selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SelectMode {
    /// Only these (a plain click or box).
    #[default]
    Replace,
    /// These as well (Shift + a box).
    Add,
    /// Each one in if it was out, out if it was in (Shift + a click).
    Toggle,
}

/// The elements a box catches (`rect` is `[min_x, min_y, max_x, max_y]` in viewport px), in
/// scene order: wholly inside it, or touching it with `crossing`. Only shown elements count:
/// not hidden, and existing at the current time (or, with `ghosts`, drawn as ghosts).
pub fn caught(engine: &Engine, rect: [f64; 4], crossing: bool, ghosts: bool) -> Vec<EntityId> {
    let (obs, vp) = (engine.observe(), engine.viewport());
    let t = engine.time();
    engine
        .scene()
        .entities()
        .iter()
        .filter(|e| !engine.is_hidden(e.id) && (ghosts || e.lifespan.contains(t)))
        .filter(|e| {
            if crossing {
                e.solids()
                    .any(|pose| touches(&box_hull(pose.world_corners(), &obs, &vp), rect))
            } else {
                inside(e, &obs, &vp, rect)
            }
        })
        .map(|e| e.id)
        .collect()
}

/// Every corner of `e` is in front of the camera and inside `rect` on screen.
pub fn inside(e: &Entity, obs: &CameraObservation, vp: &Viewport, rect: [f64; 4]) -> bool {
    e.solids()
        .flat_map(basil_core::Pose::world_corners)
        .all(|c| {
            in_front(c, obs)
                && obs.project_to_screen(c, vp).is_some_and(|(x, y)| {
                    x >= rect[0] && x <= rect[2] && y >= rect[1] && y <= rect[3]
                })
        })
}

/// A point the camera sees (in front of a perspective eye; anywhere in a parallel view).
fn in_front(p: Vec3, obs: &CameraObservation) -> bool {
    obs.is_parallel() || (p - obs.eye).dot(obs.forward) > obs.near.abs().max(1e-6)
}

/// The convex hull of `e` on screen, of the part in front of the camera (empty if none is).
pub fn screen_hull(e: &Entity, obs: &CameraObservation, vp: &Viewport) -> Vec<(f64, f64)> {
    if e.route.is_none() {
        return box_hull(e.world_corners(), obs, vp);
    }
    convex_hull(
        e.solids()
            .flat_map(|pose| box_hull(pose.world_corners(), obs, vp))
            .collect(),
    )
}

fn box_hull(corners: [Vec3; 8], obs: &CameraObservation, vp: &Viewport) -> Vec<(f64, f64)> {
    if obs.is_parallel() {
        return convex_hull(
            corners
                .iter()
                .filter_map(|c| obs.project_to_screen(*c, vp))
                .collect(),
        );
    }
    let near = obs.near.abs().max(1e-6);
    let depth = |p: Vec3| (p - obs.eye).dot(obs.forward) - near;
    let mut points = Vec::new();
    // Each corner in front, and where each segment between corners comes into view. (Any such
    // segment lies in the box, so where it crosses the near plane is part of the box's visible
    // section; with the box's edges among them, these points span all of it.)
    for (i, a) in corners.iter().enumerate() {
        if depth(*a) > 0.0 {
            points.extend(obs.project_to_screen(*a, vp));
        }
        for b in corners.iter().skip(i + 1) {
            let (da, db) = (depth(*a), depth(*b));
            if (da > 0.0) != (db > 0.0) {
                let p = *a + (*b - *a) * (da / (da - db));
                // Nudged into view, so the projection is defined.
                points.extend(obs.project_to_screen(p + obs.forward * (near * 1e-6), vp));
            }
        }
    }
    convex_hull(points)
}

/// Andrew's monotone chain.
fn convex_hull(mut points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    points.retain(|p| p.0.is_finite() && p.1.is_finite());
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut hull: Vec<(f64, f64)> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &(f64, f64)>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in iter {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// Whether a convex polygon (or segment, or point) overlaps `rect`: no separating axis among
/// the rectangle's sides and the polygon's edge normals.
pub fn touches(polygon: &[(f64, f64)], rect: [f64; 4]) -> bool {
    if polygon.is_empty() {
        return false;
    }
    let corners = [
        (rect[0], rect[1]),
        (rect[2], rect[1]),
        (rect[2], rect[3]),
        (rect[0], rect[3]),
    ];
    let project = |pts: &[(f64, f64)], axis: (f64, f64)| {
        pts.iter()
            .map(|p| p.0 * axis.0 + p.1 * axis.1)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    };
    let mut axes = vec![(1.0, 0.0), (0.0, 1.0)];
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        let n = (b.1 - a.1, a.0 - b.0);
        if n.0 != 0.0 || n.1 != 0.0 {
            axes.push(n);
        }
    }
    axes.iter().all(|&axis| {
        let (p0, p1) = project(polygon, axis);
        let (r0, r1) = project(&corners, axis);
        p0 <= r1 && r0 <= p1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_touches_what_overlaps_it() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(touches(&square, [5.0, 5.0, 20.0, 20.0]));
        assert!(touches(&square, [-5.0, -5.0, 20.0, 20.0]), "inside the box");
        assert!(touches(&square, [2.0, 2.0, 3.0, 3.0]), "the box inside it");
        assert!(!touches(&square, [11.0, 0.0, 20.0, 10.0]));
        // A diamond's corner region: near its bounding box, but outside it.
        let diamond = [(5.0, 0.0), (10.0, 5.0), (5.0, 10.0), (0.0, 5.0)];
        assert!(!touches(&diamond, [0.0, 0.0, 1.5, 1.5]));
        assert!(touches(&diamond, [0.0, 0.0, 3.0, 3.0]));
    }

    #[test]
    fn the_hull_of_points_is_their_outline() {
        let hull = convex_hull(vec![
            (0.0, 0.0),
            (4.0, 0.0),
            (2.0, 1.0),
            (4.0, 4.0),
            (0.0, 4.0),
            (2.0, 2.0),
        ]);
        assert_eq!(hull.len(), 4);
        assert!(!hull.contains(&(2.0, 2.0)) && !hull.contains(&(2.0, 1.0)));
    }
}
