//! How good the ground looks and feels, measured (docs/plans/active/smooth-terrain.md, M1 to
//! M7). Everything is read from what a person would see: heights, the mesh's triangles, and the
//! ground after a real brush stroke. For the numbers:
//! `cargo test -p basil-session --test terrain_quality -- --nocapture --test-threads 1`.

#![cfg(not(target_arch = "wasm32"))]

use basil_core::{CameraCommand, Command, InputEvent, Modifiers, PointerButton, Terrain, Voxels};
use basil_render::{GroundStyle, TerrainMesh};
use basil_session::{Action, BrushKind, PadSides, Session};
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

/// Which 0.5 m sheet of card ground at height `z` is on.
fn sheet(z: f64) -> i64 {
    ((z + 4e-4) / 0.5).floor() as i64
}

/// The pointer to `p`, then the primary button down there, or up.
fn pointer(s: &mut Session, p: DVec3, down: Option<bool>) {
    let e = s.engine();
    let (x, y) = e
        .observe()
        .project_to_screen(p, &e.viewport())
        .expect("in view");
    let modifiers = Modifiers::default();
    let button = PointerButton::Primary;
    s.input(&InputEvent::PointerMove { x, y, modifiers })
        .expect("a pointer event");
    match down {
        Some(true) => s.input(&InputEvent::PointerDown {
            x,
            y,
            button,
            modifiers,
        }),
        Some(false) => s.input(&InputEvent::PointerUp { button }),
        None => Ok(()),
    }
    .expect("a pointer event");
}

fn click(s: &mut Session, p: DVec3) {
    pointer(s, p, Some(true));
    pointer(s, p, Some(false));
}

/// How far the outlines of a card model's sheets stray from where `exact` (the sheet at a place in
/// plan) changes, within 14 m of the middle: the worst, and the mean over their length.
fn strays(m: &TerrainMesh, exact: impl Fn(f64, f64) -> i64) -> (f64, f64) {
    let (mut worst, mut sum, mut length) = (0.0f64, 0.0, 0.0);
    for f in faces(m) {
        let at = f.at.map(|p| p + m.origin);
        let level = (0..3)
            .map(|k| (at[k], at[(k + 1) % 3]))
            .find(|(p, q)| (p.z - q.z).abs() < 1e-6 && p.distance(*q) > 1e-6);
        let Some((p, q)) = level.filter(|_| f.normal.z.abs() < 0.1) else {
            continue;
        };
        let middle = (p + q) * 0.5;
        if middle.truncate().length() > 14.0 {
            continue;
        }
        // The nearest change of sheet, by rings of points around.
        let here = exact(middle.x, middle.y);
        let changes = |r: f64| {
            (0..32).any(|a| {
                let (sin, cos) = (f64::from(a) * std::f64::consts::TAU / 32.0).sin_cos();
                exact(middle.x + r * cos, middle.y + r * sin) != here
            })
        };
        let stray = (1..100)
            .map(|k| f64::from(k) * 0.01)
            .find(|r| changes(*r))
            .unwrap_or(1.0);
        worst = worst.max(stray);
        sum += stray * p.distance(q);
        length += p.distance(q);
    }
    assert!(length > 50.0, "{length} m of outlines");
    (worst, sum / length)
}

/// M6: what is drawn on sloping ground meets its contours cleanly: a stroke of Raise across them,
/// and a round pad whose sides run out into them.
#[test]
fn m6_edits_meet_the_contours_of_a_slope() {
    let (nx, ny) = (0.35f64.cos(), 0.35f64.sin());
    for fall in [0.03, 0.08] {
        let ground = move |x: f64, y: f64| 5.13 + fall * (x * nx + y * ny);
        // Where that is seen, on its sheet.
        let seen = |x: f64, y: f64| DVec3::new(x, y, sheet(ground(x, y)) as f64 * 0.5);
        let slope = || {
            let mut s = Session::new();
            for c in [
                Command::SetViewport {
                    width: 1280.0,
                    height: 1280.0,
                },
                Command::SetTerrain {
                    terrain: Some(Terrain::from_fn([-30.0, -30.0], 1.0, 61, 61, ground)),
                },
                Command::Camera {
                    command: CameraCommand::LookAt {
                        eye: DVec3::new(0.0, -30.0, 40.0),
                        target: DVec3::new(0.0, 0.0, 5.0),
                    },
                },
            ] {
                s.dispatch(&c).unwrap();
            }
            s
        };

        let mut s = slope();
        let brush = BrushKind::Raise;
        s.perform(&Action::Brush { brush }).unwrap();
        let (a, b) = ([-9.0, 2.0], [9.0, -3.0]);
        pointer(&mut s, seen(a[0], a[1]), Some(true));
        pointer(&mut s, seen(b[0], b[1]), Some(false));
        let radius = s.brush_state().unwrap().radius;
        let m = card(s.engine().scene().terrain().unwrap());
        let (worst, mean) = strays(&m, |x, y| {
            let (p, way) = ([x - a[0], y - a[1]], [b[0] - a[0], b[1] - a[1]]);
            let t = (p[0] * way[0] + p[1] * way[1]) / (way[0] * way[0] + way[1] * way[1]);
            let t = t.clamp(0.0, 1.0);
            let away = (p[0] - way[0] * t).hypot(p[1] - way[1] * t);
            sheet(ground(x, y)) + i64::from(away <= radius)
        });
        println!("M6 stroke on {fall}: worst {worst:.2} m, mean {mean:.3} m");
        assert!(worst <= 0.10 && mean <= 0.02, "stroke: {worst}, {mean}");

        // The outline stays on its first point's sheet; the pad is two sheets up from there.
        let mut s = slope();
        let sides = PadSides::OneToTwo;
        s.perform(&Action::PadSides { sides }).unwrap();
        s.perform(&Action::DrawTerrain { color: None }).unwrap();
        let first = seen(5.0, 0.0);
        for k in 0..=16 {
            let (sin, cos) = (f64::from(k % 16) * std::f64::consts::TAU / 16.0).sin_cos();
            click(&mut s, DVec3::new(5.0 * cos, 5.0 * sin, first.z));
        }
        click(&mut s, first + DVec3::Z);
        let t = s.engine().scene().terrain().unwrap();
        let top = first.z + 1.0;
        assert!((t.ground_at(0.0, 0.0).unwrap() - top).abs() < 1e-6, "{top}");
        let (worst, mean) = strays(&card(t), |x, y| {
            let fall = (x.hypot(y) - 5.0).max(0.0) / 2.0;
            sheet(ground(x, y).clamp(top - fall, top + fall))
        });
        println!("M6 pad on {fall}: worst {worst:.2} m, mean {mean:.3} m");
        assert!(worst <= 0.15 && mean <= 0.02, "pad: {worst}, {mean}");
    }
}

/// M7: edits leave no gaps or specks where the ground is within millimetres of a sheet's level, as
/// it is where a site eases off to level.
#[test]
fn m7_edits_are_clean_on_nearly_level_ground() {
    let ease = |x: f64, y: f64| {
        let d = (x * 0.8 + y * 0.6).max(0.0);
        -0.0004 * d * d
    };
    let eased = || {
        let mut s = Session::new();
        for c in [
            Command::SetViewport {
                width: 1280.0,
                height: 1280.0,
            },
            Command::SetTerrain {
                terrain: Some(Terrain::from_fn([-30.0, -30.0], 1.0, 61, 61, ease)),
            },
            Command::Camera {
                command: CameraCommand::LookAt {
                    eye: DVec3::new(0.0, -30.0, 40.0),
                    target: DVec3::ZERO,
                },
            },
        ] {
            s.dispatch(&c).unwrap();
        }
        s
    };
    let mut s = eased();
    let brush = BrushKind::Raise;
    s.perform(&Action::Brush { brush }).unwrap();
    let (a, b) = (DVec3::new(-9.0, 2.0, 0.0), DVec3::new(9.0, -3.0, 0.0));
    let on = |p: DVec3| p.with_z(sheet(ease(p.x, p.y)) as f64 * 0.5);
    pointer(&mut s, on(a), Some(true));
    pointer(&mut s, on(b), Some(false));
    let radius = s.brush_state().unwrap().radius;
    // Along each side of the stroke stands a step a sheet tall, all the way: no gap.
    let m = card(s.engine().scene().terrain().unwrap());
    let way = (b - a).truncate();
    let length = way.length();
    for side in [-1.0, 1.0] {
        let mut steps: Vec<(f64, f64)> = Vec::new();
        for f in faces(&m).iter().filter(|f| f.normal.z.abs() < 0.1) {
            let at = f.at.map(|p| p + m.origin);
            let along = at.map(|p| (p - a).truncate().dot(way) / length);
            let away = at.map(|p| way.perp_dot((p - a).truncate()) / length * side - radius);
            if away.iter().any(|d| d.abs() > 0.03) {
                continue;
            }
            let ends = |v: [f64; 3]| (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
            let (foot, top) = ends(at.map(|p| p.z));
            assert!((top - foot - 0.5).abs() < 1e-6, "{foot} to {top} at {at:?}");
            steps.push(ends(along));
        }
        steps.sort_by(|p, q| p.0.total_cmp(&q.0));
        // (From where its round end turns into its side.)
        let (mut to, mut gap) = (0.1, 0.0f64);
        for (from, end) in steps {
            gap = gap.max(from.min(length) - to);
            to = to.max(end);
        }
        gap = gap.max(length - 0.1 - to);
        println!(
            "M7 the widest gap in a stroke's edge: {:.1} mm",
            gap * 1000.0
        );
        assert!(gap < 0.002, "a gap of {gap} m");
    }

    // Around a pad's foot, nothing is shaded or inked as beside a step where there is none: there,
    // and on the sample site, where a large one runs out over the level ground by the building.
    let sample = Terrain {
        voxels: None,
        ..site()
    };
    for (terrain, middle, radius, up) in [
        (None, DVec3::ZERO, 5.0, 1.0),
        (Some(sample.clone()), DVec3::new(0.0, -8.0, 0.0), 16.0, 4.0),
        (Some(sample), DVec3::new(-22.0, -20.0, 0.0), 9.0, 1.5),
    ] {
        let mut s = eased();
        if let Some(t) = terrain {
            let terrain = Some(t);
            s.dispatch(&Command::SetTerrain { terrain }).unwrap();
        }
        // (Ground this level has a few of its own: there a millimetre moves a contour by 30 cm.)
        let before = phantoms(&card(s.engine().scene().terrain().unwrap())).len();
        let look = CameraCommand::LookAt {
            eye: middle + DVec3::new(0.0, -40.0, 50.0),
            target: middle,
        };
        s.dispatch(&Command::Camera { command: look }).unwrap();
        s.perform(&Action::PadSides {
            sides: PadSides::OneToTwo,
        })
        .unwrap();
        s.perform(&Action::DrawTerrain { color: None }).unwrap();
        let first = middle + DVec3::X * radius;
        for k in 0..=16 {
            let (sin, cos) = (f64::from(k % 16) * std::f64::consts::TAU / 16.0).sin_cos();
            click(&mut s, middle + DVec3::new(cos, sin, 0.0) * radius);
        }
        let from = s.draw_state().unwrap().point.unwrap();
        assert!((from - first).truncate().length() < 1.0, "{from}");
        click(&mut s, from + DVec3::Z * up);
        let t = s.engine().scene().terrain().unwrap();
        let top = t.ground_at(middle.x, middle.y).unwrap();
        assert!((top - from.z - up).abs() < 1e-6, "{top}");
        let found = phantoms(&card(t));
        println!(
            "M7 shaded as at a step where there is none: {}, and {before} before the pad",
            found.len()
        );
        assert!(found.len() <= before, "{:?}", &found[..found.len().min(6)]);
    }
}

/// The corners of flat triangles that `m` shades as at a step (within 5 cm of one, by how fast it
/// comes nearer, as the shader has it) with none within 25 cm.
fn phantoms(m: &TerrainMesh) -> Vec<DVec3> {
    let mut steps: HashMap<(i64, i64), Vec<[DVec3; 3]>> = HashMap::new();
    let square = |p: DVec3| (p.x.floor() as i64, p.y.floor() as i64);
    for f in faces(m).iter().filter(|f| f.normal.z.abs() < 0.1) {
        let mut squares = f.at.map(square).to_vec();
        squares.dedup();
        for k in squares {
            steps.entry(k).or_default().push(f.at);
        }
    }
    let near_one = |p: DVec3| {
        let (i, j) = square(p);
        (-1..=1).any(|a| {
            (-1..=1).any(|b| {
                steps.get(&(i + a, j + b)).is_some_and(|all| {
                    all.iter().any(|at| {
                        (0..3).any(|k| {
                            let (a, b) = (at[k].truncate(), at[(k + 1) % 3].truncate());
                            let (p, way) = (p.truncate(), b - a);
                            let t = (p - a).dot(way) / way.length_squared().max(1e-12);
                            p.distance(a + way * t.clamp(0.0, 1.0)) < 0.25
                        })
                    })
                })
            })
        })
    };
    let mut out = Vec::new();
    for c in &m.chunks {
        for tri in c.indices.as_chunks::<3>().0 {
            let v = tri.map(|i| c.vertices[i as usize]);
            if v[0].normal[2] < 0.9 {
                continue;
            }
            let at = v.map(|v| glam::Vec3::from(v.pos).as_dvec3());
            for k in 0..3 {
                let (p, q) = (at[k], at[(k + 1) % 3]);
                let apart = p.truncate().distance(q.truncate());
                if apart < 1e-3 {
                    continue;
                }
                for i in 0..2 {
                    let (n, o) = (f64::from(v[k].near[i]), f64::from(v[(k + 1) % 3].near[i]));
                    let rate = ((n - o).abs() / apart).max(1.0);
                    if n.min(o) / rate < 0.05 && !near_one(p) && !near_one(q) {
                        out.push(p + m.origin);
                    }
                }
            }
        }
    }
    out
}
