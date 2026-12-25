//! How good the ground looks and feels, measured (docs/plans/active/smooth-terrain.md, M1 to
//! M5). Everything is read from what a person would see: heights, the mesh's triangles, and the
//! ground after a real brush stroke. For the numbers:
//! `cargo test -p basil-session --test terrain_quality -- --nocapture --test-threads 1`.

#![cfg(not(target_arch = "wasm32"))]

use basil_core::{CameraCommand, Command, InputEvent, Modifiers, PointerButton, Terrain, Voxels};
use basil_render::{GroundStyle, TerrainMesh};
use basil_session::{Action, BrushKind, Session};
use glam::DVec3;
use std::collections::HashMap;
use std::time::Instant;

/// The sample site, as the terrain tools edit it.
fn site() -> Terrain {
    let mut t = basil_sample::reference_terrain(DVec3::ZERO);
    t.voxels = Some(t.voxelized());
    t
}

/// The ground drawn smooth.
fn smooth(t: &Terrain) -> TerrainMesh {
    TerrainMesh::build(t, GroundStyle::Smooth)
}

/// The ground as a card model of 0.5 m sheets.
fn card(t: &Terrain) -> TerrainMesh {
    TerrainMesh::build(t, GroundStyle::Card { step: 500 })
}

/// One triangle: its corners relative to the mesh origin, and its outward unit normal.
struct Face {
    at: [DVec3; 3],
    normal: DVec3,
}

/// `m`'s triangles, without those too thin to have a direction.
fn faces(m: &TerrainMesh) -> Vec<Face> {
    m.chunks
        .iter()
        .flat_map(|c| {
            c.indices.as_chunks::<3>().0.iter().filter_map(|tri| {
                let v = tri.map(|i| c.vertices[i as usize]);
                let at = v.map(|v| glam::Vec3::from(v.pos).as_dvec3());
                let n = (at[1] - at[0]).cross(at[2] - at[0]);
                if n.length() < 1e-7 {
                    return None;
                }
                let n = n.normalize();
                let shown = v
                    .iter()
                    .map(|v| glam::Vec3::from(v.normal).as_dvec3())
                    .sum::<DVec3>();
                Some(Face {
                    at,
                    normal: if n.dot(shown) < 0.0 { -n } else { n },
                })
            })
        })
        .collect()
}

/// The edges inside `m` (not around its border, where the model is cut) whose two faces turn by
/// more than `degrees`: how many, and their length together (meters).
fn creases(m: &TerrainMesh, degrees: f64) -> (usize, f64) {
    type Key = [i64; 3];
    let key = |p: DVec3| -> Key { p.to_array().map(|v| (v * 1000.0).round() as i64) };
    let mut edges: HashMap<(Key, Key), (f64, Vec<DVec3>)> = HashMap::new();
    let border = |p: DVec3| {
        let [w, h] = m.size.map(f64::from);
        p.x < 0.3 || p.y < 0.3 || p.x > w - 0.3 || p.y > h - 0.3
    };
    for f in faces(m) {
        for k in 0..3 {
            let (a, b) = (f.at[k], f.at[(k + 1) % 3]);
            if border(a) && border(b) {
                continue;
            }
            let (ka, kb) = (key(a), key(b));
            edges
                .entry((ka.min(kb), ka.max(kb)))
                .or_insert_with(|| ((b - a).length(), Vec::new()))
                .1
                .push(f.normal);
        }
    }
    let limit = degrees.to_radians().cos();
    edges
        .values()
        .filter(|(_, n)| {
            n.iter()
                .enumerate()
                .any(|(i, a)| n[i + 1..].iter().any(|b| a.dot(*b) < limit))
        })
        .fold((0, 0.0), |(n, sum), (len, _)| (n + 1, sum + len))
}

/// M1: the ground's height at every column against the survey.
#[test]
fn m1_heights_match_the_survey() {
    let t = site();
    let v: &Voxels = t.voxels.as_ref().unwrap();
    let (mut worst, mut sum) = (0.0f64, 0.0);
    for j in 0..v.rows {
        for i in 0..v.columns {
            let [x, y] = v.center(i, j);
            let error = (t.ground_at(x, y).unwrap() - t.height_at(x, y).unwrap()).abs();
            worst = worst.max(error);
            sum += error;
        }
    }
    let n = f64::from(v.columns) * f64::from(v.rows);
    println!(
        "M1 height error over {n} columns: worst {:.3} mm, mean {:.3} mm",
        worst * 1000.0,
        sum / n * 1000.0
    );
    assert!(worst <= 0.0005 + 1e-9, "{worst} m off the survey");
}

/// M2: hard creases in the ground as it is drawn smooth.
#[test]
fn m2_smooth_ground_has_no_hard_creases() {
    let m = smooth(&site());
    let (count, length) = creases(&m, 30.0);
    println!("M2 creases over 30°: {count} edges, {length:.0} m of them");
    assert_eq!(count, 0);
    // (The card model is all creases, so they are found where there are some.)
    assert!(creases(&card(&site()), 30.0).0 > 10_000);
}

/// M3: how far a level's outline in the card model strays, in plan, from the exact contour. On
/// a cone, whose contours are circles: 1:2 sides, levels 20 m to 48 m from its middle.
#[test]
fn m3_card_outlines_follow_the_contours() {
    const TOP: f64 = 30.13;
    const FALL: f64 = 0.5;
    let mut t = Terrain::from_fn([-50.0, -50.0], 0.25, 401, 401, |x, y| {
        TOP - FALL * x.hypot(y)
    });
    t.voxels = Some(t.voxelized());
    let m = card(&t);
    let (mut worst, mut sum, mut n) = (0.0f64, 0.0, 0.0);
    for f in faces(&m) {
        if f.normal.z.abs() > 0.1 {
            continue;
        }
        // The top edge of a step is on its level's contour.
        let at = f.at.map(|p| p + m.origin);
        let level = at.iter().fold(f64::MIN, |z, p| z.max(p.z));
        for p in at.iter().filter(|p| level - p.z < 1e-3) {
            let exact = (TOP - level) / FALL;
            if !(20.0..=48.0).contains(&exact) || p.x.abs() > 49.7 || p.y.abs() > 49.7 {
                continue;
            }
            let stray = (p.x.hypot(p.y) - exact).abs();
            worst = worst.max(stray);
            sum += stray;
            n += 1.0;
        }
    }
    assert!(n > 1000.0, "{n} points on outlines");
    println!(
        "M3 outlines against the exact contours, {n} points: worst {:.2} mm, mean {:.2} mm",
        worst * 1000.0,
        sum / n * 1000.0
    );
    assert!(worst <= 0.005, "an outline strays {worst} m");
}

/// M4: the largest step between neighboring columns after one click of Raise on level ground, while
/// it is drawn smooth (on card, a sheet with a clean edge is what is wanted).
#[test]
fn m4_a_dab_leaves_no_wall() {
    let mut s = Session::new();
    for c in [
        Command::SetViewport {
            width: 1280.0,
            height: 720.0,
        },
        Command::SetTerrain {
            terrain: Some(Terrain::from_fn([-20.0, -20.0], 2.0, 21, 21, |_, _| 0.0)),
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(0.0, -14.0, 12.0),
                target: DVec3::ZERO,
            },
        },
    ] {
        s.dispatch(&c).unwrap();
    }
    let style = GroundStyle::Smooth;
    s.perform(&Action::SetGroundStyle { style }).unwrap();
    s.perform(&Action::Brush {
        brush: BrushKind::Raise,
    })
    .unwrap();
    let (x, y) = s
        .engine()
        .observe()
        .project_to_screen(DVec3::ZERO, &s.engine().viewport())
        .unwrap();
    let modifiers = Modifiers::default();
    let button = PointerButton::Primary;
    for e in [
        InputEvent::PointerMove { x, y, modifiers },
        InputEvent::PointerDown {
            x,
            y,
            button,
            modifiers,
        },
        InputEvent::PointerUp { button },
    ] {
        s.input(&e).unwrap();
    }
    let t = s.engine().scene().terrain().unwrap();
    let v = t.voxels.as_ref().unwrap();
    let h = |i: u32, j: u32| {
        let [x, y] = v.center(i, j);
        t.ground_at(x, y).unwrap()
    };
    let (mut step, mut peak) = (0.0f64, 0.0f64);
    for j in 0..v.rows - 1 {
        for i in 0..v.columns - 1 {
            step = step
                .max((h(i, j) - h(i + 1, j)).abs())
                .max((h(i, j) - h(i, j + 1)).abs());
            peak = peak.max(h(i, j));
        }
    }
    assert!(peak > 0.0, "the click raised the ground");
    println!(
        "M4 one Raise dab: {:.0} mm high, steepest step between columns {:.1} mm",
        peak * 1000.0,
        step * 1000.0
    );
    assert!(step <= 0.025, "a {step} m step between columns");
}

/// M5: what a dab costs to draw: the chunks of the mesh it reaches built again, at a corner
/// where four of them meet (the most a small brush can reach), and the whole site for scale.
#[test]
fn m5_a_dab_is_drawn_in_time() {
    let t = site();
    let v = t.voxels.as_ref().unwrap();
    for (name, build) in [("smooth", smooth as fn(&Terrain) -> _), ("card", card)] {
        let whole = Instant::now();
        let m = build(&t);
        let whole = whole.elapsed().as_secs_f64() * 1000.0;
        // A 2 m brush's columns, on the slope south-west of the building.
        let c = 3 * basil_render::CHUNK;
        let region = [c - 5, c - 5, c + 4, c + 4];
        let mut ms: Vec<f64> = (0..60)
            .map(|_| {
                let start = Instant::now();
                let next = m.rebuilt(v, region);
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                assert_eq!(next.chunks.len(), m.chunks.len());
                ms
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        let median = ms[ms.len() / 2];
        let triangles = m.chunks.iter().map(|c| c.indices.len()).sum::<usize>() / 3;
        println!(
            "M5 one dab's mesh, {name}: median {median:.2} ms, worst {:.2} ms; the whole site: \
             {whole:.0} ms, {} vertices, {triangles} triangles",
            ms[ms.len() - 1],
            m.vertex_count()
        );
        // (Well under a frame even on a machine several times slower.)
        assert!(median < 4.0, "{name}: {median} ms");
        // Without a GPU, a frame takes as long as its triangles: a card model, mostly level, needs
        // far fewer than the two a square it had at first (536,000).
        assert!(
            name == "smooth" || triangles < 200_000,
            "{triangles} triangles"
        );
    }
}
