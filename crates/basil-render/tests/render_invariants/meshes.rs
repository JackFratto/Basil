//! How meshes are drawn: where their triangles are, and otherwise as boxes are.

use super::*;
use basil_core::{Geometry, Mesh};

/// A wall 8 m wide, 0.5 m thick and 6 m high with a doorway 4 m wide and 4 m high in its middle:
/// a closed mesh with shared corners, centered on the origin.
fn portal() -> Mesh {
    let (xs, zs) = ([-4.0f32, -2.0, 2.0, 4.0], [-3.0f32, 1.0, 3.0]);
    let filled = |c: i32, r: i32| (0..3).contains(&c) && (0..2).contains(&r) && (c, r) != (1, 0);
    // Front corners first (toward -Y), then back corners.
    let positions = [-0.25, 0.25]
        .iter()
        .flat_map(|y| zs.into_iter().flat_map(move |z| xs.map(|x| [x, *y, z])))
        .collect();
    let mut triangles = Vec::new();
    let mut quad = |[a, b, c, d]: [i32; 4]| {
        triangles.extend([[a, b, c], [a, c, d]].map(|t| t.map(|i| i as u32)));
    };
    for (c, r) in (0..2).flat_map(|r| (0..3).map(move |c| (c, r))) {
        if !filled(c, r) {
            continue;
        }
        let at = |c: i32, r: i32| r * 4 + c;
        let corners = [at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1)];
        quad(corners);
        let [a, b, d, e] = corners.map(|i| i + 12);
        quad([e, d, b, a]);
        for (i, (dc, dr)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate() {
            if !filled(c + dc, r + dr) {
                let (p, q) = (corners[i], corners[(i + 1) % 4]);
                quad([p, p + 12, q + 12, q]);
            }
        }
    }
    Mesh::new(positions, triangles).unwrap()
}

fn mesh_entity(id: u32, origin: DVec3, mesh: &Mesh, color: [f32; 3]) -> Entity {
    Entity {
        geometry: Geometry::Mesh(mesh.clone()),
        ..entity(id, origin, DVec3::ONE, color, Lifespan::ALWAYS)
    }
}

/// `e`'s box as a mesh of the same size.
fn as_mesh(e: &Entity) -> Entity {
    let h = (e.size() * 0.5).as_vec3();
    let positions = (0..8)
        .map(|i| [(1, h.x), (2, h.y), (4, h.z)].map(|(bit, h)| if i & bit == 0 { -h } else { h }))
        .collect();
    let quads: [[u32; 4]; 6] = [
        [0, 1, 5, 4],
        [3, 2, 6, 7],
        [2, 0, 4, 6],
        [1, 3, 7, 5],
        [2, 3, 1, 0],
        [4, 5, 7, 6],
    ];
    let triangles = quads
        .iter()
        .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
        .collect();
    Entity {
        geometry: Geometry::Mesh(Mesh::new(positions, triangles).unwrap()),
        ..e.clone()
    }
}

/// The mean luminance of the 9 by 9 pixels around the world point `p` (washes are blotchy and
/// shade is hatched, so one pixel says little).
fn patch_at(img: &[u8], e: &Engine, p: DVec3) -> f32 {
    let (x, y) = e.observe().project_to_screen(p, &e.viewport()).unwrap();
    let (x, y) = (x.round() as u32, y.round() as u32);
    let sum: f32 = (y - 4..=y + 4)
        .flat_map(|y| (x - 4..=x + 4).map(move |x| (x, y)))
        .map(|(x, y)| luminance(pixel(img, W, x, y)))
        .sum();
    sum / 81.0
}

const WALL: [f32; 3] = [0.8, 0.3, 0.2];
/// Where [`portal`] stands: its doorway is on the ground, around the look-at target.
const DOOR: DVec3 = DVec3::new(0.0, 0.0, 3.0);

/// Everything in one color, so Wireframe washes faces too.
fn colored(mode: ViewMode, color: [f32; 3]) -> FrameOptions {
    FrameOptions {
        mode,
        color_by: Some(ColorBy {
            key: "none".into(),
            colors: [].into(),
            fallback: color,
        }),
        ..FrameOptions::default()
    }
}

/// [`engine`] with the camera at half the distance.
fn close_up(entities: Vec<Entity>) -> Engine {
    let mut e = engine(DVec3::ZERO, entities);
    e.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(9.0, -12.0, 7.0),
            target: DVec3::new(0.0, 0.0, 2.0),
        },
    })
    .unwrap();
    e
}

#[test]
fn meshes_draw_only_where_their_triangles_are() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = close_up(vec![mesh_entity(1, DOOR, &portal(), WALL)]);
    let empty = close_up(vec![]);
    for mode in ViewMode::ALL {
        let img = draw_with(&mut r, &e, &colored(mode, WALL));
        let bare = draw_with(&mut r, &empty, &colored(mode, WALL));
        save(&format!("mesh_portal_{mode:?}"), &img, W, H);
        let change = |p: DVec3| patch_at(&bare, &e, p) - patch_at(&img, &e, p);
        // Through the doorway: what is behind the wall, untouched.
        let through = change(DVec3::new(0.0, 0.0, 2.0));
        assert!(
            through.abs() < 1.0,
            "{mode:?}: the doorway is filled ({through})"
        );
        for on in [
            DVec3::new(-3.0, -0.25, 2.0),
            DVec3::new(3.0, -0.25, 2.0),
            DVec3::new(0.0, -0.25, 5.0),
        ] {
            let wall = change(on);
            assert!(wall > 15.0, "{mode:?}: no wall at {on} ({wall})");
        }
    }
}

#[test]
fn a_mesh_of_a_box_is_filled_like_the_box() {
    let Some(mut r) = renderer(W, H) else { return };
    // Solid, not built yet, and glass, one of them turned.
    let mut boxes = scene(DVec3::ZERO);
    boxes[0].rotation = glam::DQuat::from_rotation_z(0.4);
    boxes[1].lifespan = Lifespan::between(Timestamp(100), Timestamp(200));
    boxes[2].appearance = Some(basil_core::Appearance::glass([0.5, 0.7, 0.8], 0.3));
    let meshes: Vec<Entity> = boxes.iter().map(as_mesh).collect();
    for mode in ViewMode::ALL {
        let mut fills = |entities: &[Entity]| {
            let e = engine(DVec3::ZERO, entities.to_vec());
            let mut frame = FrameData::from_engine(&e, &colored(mode, WALL));
            frame.edges.clear();
            frame.hidden_edges.clear();
            frame.ghost_edges.clear();
            without_outlines(&mut r, frame)
        };
        let (a, b) = (fills(&boxes), fills(&meshes));
        save(&format!("mesh_boxes_{mode:?}"), &b, W, H);
        assert_images_match(&a, &b, &format!("{mode:?}: boxes drawn as meshes"));
    }
}

fn without_outlines(r: &mut WgpuRenderer, mut frame: FrameData) -> Vec<u8> {
    for solids in [&mut frame.boxes, &mut frame.ghosts, &mut frame.glass] {
        solids.pens.clear();
    }
    r.render(&frame).unwrap();
    r.read_pixels().unwrap()
}

/// The ink that `e`'s outlines leave at points along the line from `a` to `b`, away from its
/// ends, looking `across` it (as [`ink_at`]).
fn ink_along(
    r: &mut WgpuRenderer,
    (e, mode): (&Engine, ViewMode),
    (a, b): ([f64; 3], [f64; 3]),
    across: (i32, i32),
) -> Vec<f32> {
    let options = colored(mode, WALL);
    let img = draw_with(r, e, &options);
    let base = without_outlines(r, FrameData::from_engine(e, &options));
    let (obs, vp) = (e.observe(), e.viewport());
    (3..=17)
        .map(|i| DVec3::from(a).lerp(DVec3::from(b), f64::from(i) / 20.0))
        .map(|p| obs.project_to_screen(p, &vp).unwrap())
        .map(|(x, y)| ink_at(&img, &base, x, y, across))
        .collect()
}

#[test]
fn meshes_are_outlined_where_their_faces_meet() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = close_up(vec![mesh_entity(1, DOOR, &portal(), WALL)]);
    // On the front of the wall, y = -0.25. Across a line up the screen is (1, 0).
    let (upright, level) = ((1, 0), (0, 1));
    let front = |x: f64, z: f64| [x, -0.25, z];
    // The pen is light and dry inside the outline, and hidden lines cross here and there, so
    // single samples vary.
    let mean = |ink: &[f32]| ink.iter().sum::<f32>() / ink.len() as f32;
    for mode in ViewMode::ALL {
        for (what, a, b, across) in [
            ("left jamb", front(-2.0, 0.0), front(-2.0, 4.0), upright),
            ("right side", front(4.0, 0.0), front(4.0, 6.0), upright),
            ("lintel", front(-2.0, 4.0), front(2.0, 4.0), level),
            ("top", front(-4.0, 6.0), front(4.0, 6.0), level),
        ] {
            let ink = ink_along(&mut r, (&e, mode), (a, b), across);
            assert!(mean(&ink) > 5.0, "{mode:?}: no line at the {what}: {ink:?}");
        }
        // Where the wall is cut into triangles, and across the doorway's threshold, where only
        // its bounds have an edge.
        for (what, a, b, across) in [
            ("seam", front(-2.0, 4.0), front(-2.0, 6.0), upright),
            ("diagonal", front(-4.0, 0.0), front(-2.0, 4.0), upright),
            ("threshold", front(-1.6, 0.0), front(1.6, 0.0), level),
        ] {
            let ink = ink_along(&mut r, (&e, mode), (a, b), across);
            assert!(
                mean(&ink) < 2.5,
                "{mode:?}: there is a line at the {what}: {ink:?}"
            );
        }
    }
}

/// An upright column 6 m high and 3 m across, with 24 sides.
fn column() -> Mesh {
    let ring = |z: f32| {
        (0..24).map(move |i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            [1.5 * a.cos(), 1.5 * a.sin(), z]
        })
    };
    let ends = [[0.0, 0.0, -3.0], [0.0, 0.0, 3.0]];
    let positions = ring(-3.0).chain(ring(3.0)).chain(ends).collect();
    let triangles = (0..24u32)
        .flat_map(|i| {
            let j = (i + 1) % 24;
            let (a, b, c, d) = (i, j, j + 24, i + 24);
            [[a, b, c], [a, c, d], [48, b, a], [49, d, c]]
        })
        .collect();
    Mesh::new(positions, triangles).unwrap()
}

#[test]
fn a_column_is_outlined_by_its_silhouette() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = close_up(vec![mesh_entity(1, DOOR, &column(), WALL)]);
    for mode in ViewMode::ALL {
        let options = colored(mode, WALL);
        let img = draw_with(&mut r, &e, &options);
        let base = without_outlines(&mut r, FrameData::from_engine(&e, &options));
        save(&format!("mesh_column_{mode:?}"), &img, W, H);
        // Across the middle of the column: a line on each side, and none of its 24 sides' edges.
        let inked: Vec<u32> = (0..W)
            .filter(|x| {
                let at = |img| luminance(pixel(img, W, *x, H / 2));
                at(&base) - at(&img) > 12.0
            })
            .collect();
        let lines = inked.chunk_by(|a, b| b - a <= 2).count();
        assert_eq!(lines, 2, "{mode:?}: ink at {inked:?}");
    }
}

#[test]
fn a_side_in_pieces_is_one_line() {
    let Some(mut r) = renderer(W, H) else { return };
    // A sheet whose left side has a corner every meter, seen from straight ahead.
    let left = (0..=8).map(|i| [-3.0, 0.0, i as f32 - 4.0]);
    let positions = left.chain([[3.0, 0.0, -4.0], [3.0, 0.0, 4.0]]).collect();
    let mut triangles: Vec<_> = (0..8).map(|i| [i, 9, i + 1]).collect();
    triangles.push([8, 9, 10]);
    let sheet = Mesh::new(positions, triangles).unwrap();
    for id in 1..=8 {
        let mut e = engine(DVec3::ZERO, vec![mesh_entity(id, DOOR, &sheet, WALL)]);
        let command = CameraCommand::LookAt {
            eye: DVec3::new(0.0, -14.0, 3.0),
            target: DOOR,
        };
        e.dispatch(&Command::Camera { command }).unwrap();
        let options = colored(ViewMode::Inspect, WALL);
        let img = draw_with(&mut r, &e, &options);
        let base = without_outlines(&mut r, FrameData::from_engine(&e, &options));
        let (obs, vp) = (e.observe(), e.viewport());
        let [top, bottom] = [6.0, 0.0].map(|z| {
            let p = DVec3::new(-3.0, 0.0, z);
            obs.project_to_screen(p, &vp).unwrap()
        });
        // The middle of the ink in each row of pixels.
        let middles: Vec<f32> = (top.1 as u32 + 6..bottom.1 as u32 - 6)
            .map(|y| {
                let (mut ink, mut moment) = (0.0, 0.0);
                for x in top.0 as u32 - 6..=top.0 as u32 + 6 {
                    let at = |img| luminance(pixel(img, W, x, y));
                    let dark = (at(&base) - at(&img)).max(0.0);
                    ink += dark;
                    moment += dark * x as f32;
                }
                moment / ink
            })
            .collect();
        let jump = middles
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            jump < 0.3,
            "sheet {id}: the line jumps {jump} px: {middles:?}"
        );
    }
}

#[test]
fn outlines_hold_still_as_the_camera_moves() {
    let Some(mut r) = renderer(W, H) else { return };
    let look = |nudge: f64| {
        let mut e = engine(
            DVec3::ZERO,
            vec![
                mesh_entity(1, DOOR, &portal(), WALL),
                mesh_entity(2, DVec3::new(-6.0, 5.0, 3.0), &column(), WALL),
            ],
        );
        let command = CameraCommand::LookAt {
            eye: DVec3::new(9.0 + nudge, -12.0, 7.0),
            target: DVec3::new(0.0, 0.0, 2.0),
        };
        e.dispatch(&Command::Camera { command }).unwrap();
        e
    };
    for mode in ViewMode::ALL {
        let a = draw_with(&mut r, &look(0.0), &colored(mode, WALL));
        let b = draw_with(&mut r, &look(1e-4), &colored(mode, WALL));
        assert_images_match(&a, &b, &format!("{mode:?}: the camera moved 0.1 mm"));
    }
}

#[test]
pub fn ren_015_hidden_lines_of_meshes() {
    hidden_lines("mesh_hidden_lines", as_mesh);
}

#[test]
fn an_open_sheet_is_drawn_from_either_side() {
    let Some(mut r) = renderer(W, H) else { return };
    let corners = vec![
        [-3.0, 0.0, -2.0],
        [3.0, 0.0, -2.0],
        [3.0, 0.0, 2.0],
        [-3.0, 0.0, 2.0],
    ];
    let toward = Mesh::new(corners.clone(), vec![[0, 1, 2], [0, 2, 3]]).unwrap();
    let away = Mesh::new(corners, vec![[2, 1, 0], [3, 2, 0]]).unwrap();
    for mode in ViewMode::ALL {
        let mut sheet = |mesh: &Mesh| {
            let entities = vec![mesh_entity(1, DOOR, mesh, WALL)];
            draw_with(&mut r, &engine(DVec3::ZERO, entities), &colored(mode, WALL))
        };
        let (a, b) = (sheet(&toward), sheet(&away));
        assert_images_match(&a, &b, &format!("{mode:?}: a sheet wound the other way"));
    }
}

#[test]
fn meshes_cast_and_receive_shadows() {
    let Some(mut r) = renderer(W, H) else { return };
    let wall = mesh_entity(1, DOOR, &portal(), [0.8; 3]);
    let sun = basil_render::SUN_DIRECTION.as_dvec3().normalize();
    let lit = close_up(vec![wall.clone()]);
    let img = draw_mode(&mut r, &lit, ViewMode::Render, false);
    save("mesh_shadow", &img, W, H);
    // On the ground behind the wall, clear of the wall itself on screen: where the sun comes
    // through the doorway, and where the lintel blocks it.
    let ground = |on_wall: DVec3| on_wall - sun * (on_wall.z / sun.z);
    let sunny = patch_at(&img, &lit, ground(DVec3::new(-0.5, 0.0, 2.0)));
    let shaded = patch_at(&img, &lit, ground(DVec3::new(1.0, 0.0, 5.0)));
    assert!(
        shaded + 20.0 < sunny,
        "the lintel's shadow ({shaded:.0}) is darker than the sun through the doorway ({sunny:.0})"
    );
    // A box between the sun and the left pier darkens the pier.
    let pier = DVec3::new(-3.0, -0.25, 3.0);
    let blocker = entity(
        2,
        pier + sun * 5.0,
        DVec3::splat(1.5),
        [0.8; 3],
        Lifespan::ALWAYS,
    );
    let blocked = close_up(vec![wall, blocker]);
    let dark = draw_mode(&mut r, &blocked, ViewMode::Render, false);
    let (sunny, shaded) = (patch_at(&img, &lit, pier), patch_at(&dark, &blocked, pier));
    assert!(
        shaded + 15.0 < sunny,
        "the pier in shadow ({shaded:.0}) is darker than in the sun ({sunny:.0})"
    );
}

/// Rows of small doorways, some of them not built yet, with a shape for each from `shape`.
fn many(count: u32, mut shape: impl FnMut(u32) -> Mesh) -> Vec<Entity> {
    (0..count)
        .map(|i| {
            let (column, row) = (f64::from(i % 20), f64::from(i / 20));
            let at = DVec3::new(column * 1.5 - 14.0, row * 2.0 - 6.0, 1.0);
            let mut e = mesh_entity(i + 1, at, &shape(i), WALL);
            e.rotation = glam::DQuat::from_rotation_z(f64::from(i) * 0.1);
            if i % 5 == 0 {
                e.lifespan = Lifespan::between(Timestamp(100), Timestamp(200));
            }
            e
        })
        .collect()
}

/// [`portal`] at a sixth of its size, or a little more for a larger `i`.
fn small_portal(i: u32) -> Mesh {
    let scale = 1.0 / 6.0 + i as f32 * 1e-4;
    let full = portal();
    let positions = full.positions().iter().map(|p| p.map(|c| c * scale));
    Mesh::new(positions.collect(), full.triangles().to_vec()).unwrap()
}

#[test]
fn different_shapes_share_draws() {
    let Some(mut r) = renderer(W, H) else { return };
    // A building's parts are mostly different, and thousands of draws are too slow in a browser.
    let e = engine(DVec3::ZERO, many(300, small_portal));
    for mode in ViewMode::ALL {
        draw_with(&mut r, &e, &colored(mode, WALL));
        let draws = r.draw_calls();
        assert!(draws < 30, "{mode:?}: {draws} draws for 300 shapes");
    }
}

#[test]
fn a_shared_mesh_draws_like_separate_ones() {
    let Some(mut r) = renderer(W, H) else { return };
    let shape = small_portal(0);
    let shared = engine(DVec3::ZERO, many(300, |_| shape.clone()));
    let separate = engine(DVec3::ZERO, many(300, |_| small_portal(0)));
    for mode in ViewMode::ALL {
        let a = draw_with(&mut r, &shared, &colored(mode, WALL));
        let b = draw_with(&mut r, &separate, &colored(mode, WALL));
        save(&format!("mesh_many_{mode:?}"), &a, W, H);
        assert_images_match(&a, &b, &format!("{mode:?}: one mesh or 300"));
    }
}

#[test]
fn what_was_drawn_before_leaves_no_trace() {
    // Half the elements share a shape and half have their own. Most are hidden and shown again
    // as time moves on, and then a smaller scene takes their place.
    let shape = small_portal(0);
    let busy = many(300, |i| match i % 2 {
        0 => shape.clone(),
        _ => small_portal(i),
    });
    let state = |entities: &[Entity], hidden: bool, time: i64| {
        let mut e = engine(DVec3::ZERO, entities.to_vec());
        let ids = (20..entities.len() as u32).map(EntityId).collect();
        e.dispatch(&Command::SetHidden { ids, hidden }).unwrap();
        let time = Timestamp(time);
        e.dispatch(&Command::SetTime { time }).unwrap();
        e
    };
    let states = [
        state(&busy, false, 0),
        state(&busy, true, 0),
        state(&busy, true, 150),
        state(&busy, false, 150),
        state(&many(7, small_portal), false, 0),
    ];
    drop(busy);
    let frames = || {
        let modes = |e| ViewMode::ALL.map(|mode| (e, mode));
        states.iter().flat_map(modes)
    };
    let Some(mut r) = renderer(W, H) else { return };
    let in_a_row: Vec<Vec<u8>> = frames()
        .map(|(e, mode)| draw_with(&mut r, e, &colored(mode, WALL)))
        .collect();
    drop(r);
    for (n, ((e, mode), img)) in frames().zip(&in_a_row).enumerate() {
        let mut fresh = renderer(W, H).unwrap();
        let alone = draw_with(&mut fresh, e, &colored(mode, WALL));
        assert_images_match(img, &alone, &format!("frame {n}, {mode:?}"));
    }
}

#[test]
fn a_new_mesh_is_never_drawn_as_one_that_is_gone() {
    let Some(mut r) = renderer(W, H) else { return };
    // Each mesh is dropped before the next is made, so the next may take its place in memory.
    let sheet = |width: f32| {
        let corners = vec![[-width, 0.0, -2.0], [width, 0.0, -2.0], [0.0, 0.0, 2.0]];
        Mesh::new(corners, vec![[0, 1, 2]]).unwrap()
    };
    let mut fresh = Vec::new();
    for width in [1.0, 2.0, 3.0, 4.0] {
        let e = close_up(vec![mesh_entity(1, DOOR, &sheet(width), WALL)]);
        let img = draw_with(&mut r, &e, &colored(ViewMode::Inspect, WALL));
        let red = img
            .chunks(4)
            .filter(|p| p[0] > p[1].saturating_add(30))
            .count();
        fresh.push(red);
    }
    assert!(
        fresh.is_sorted_by(|a, b| a + 50 < *b),
        "each sheet is wider than the last: {fresh:?} red pixels"
    );
}

#[test]
pub fn ren_016_hidden_meshes_leave_no_trace() {
    let Some(mut r) = renderer(W, H) else { return };
    // Two walls share one mesh: hiding one must not take the other with it.
    let shape = portal();
    let shown = mesh_entity(2, DVec3::new(0.0, 6.0, 3.0), &shape, WALL);
    let both = vec![mesh_entity(1, DOOR, &shape, WALL), shown.clone()];
    let mut hidden = engine(DVec3::ZERO, both);
    hidden
        .dispatch(&Command::SetHidden {
            ids: vec![EntityId(1)],
            hidden: true,
        })
        .unwrap();
    let without = engine(DVec3::ZERO, vec![shown]);
    let empty = engine(DVec3::ZERO, vec![]);
    for mode in ViewMode::ALL {
        let options = colored(mode, WALL);
        let a = draw_with(&mut r, &hidden, &options);
        let b = draw_with(&mut r, &without, &options);
        assert_images_match(&a, &b, &format!("{mode:?}: hidden mesh vs. no mesh"));
        let bare = draw_with(&mut r, &empty, &options);
        assert!(a != bare, "{mode:?}: the other wall is still drawn");
    }
}

#[test]
pub fn ren_018_colorings_apply_to_meshes_in_every_mode() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, vec![mesh_entity(1, DOOR, &portal(), WALL)]);
    let (x, y) = e
        .observe()
        .project_to_screen(DVec3::new(-3.0, -0.25, 2.0), &e.viewport())
        .unwrap();
    for mode in ViewMode::ALL {
        let img = draw_with(&mut r, &e, &colored(mode, [0.15, 0.75, 0.25]));
        let c = pixel(&img, W, x as u32, y as u32);
        assert!(
            c[1] as i32 > c[0] as i32 + 15 && c[1] as i32 > c[2] as i32 + 15,
            "{mode:?}: the coloring shows ({c:?})"
        );
    }
}

#[test]
pub fn ren_020_meshes_are_translation_invariant() {
    let Some(mut r) = renderer(W, H) else { return };
    let shape = portal();
    let meshes = |offset: DVec3| {
        let behind = offset + DVec3::new(-6.0, 7.0, 3.0);
        let turned = Entity {
            rotation: glam::DQuat::from_rotation_z(1.1),
            ..mesh_entity(2, behind, &shape, WALL)
        };
        engine(
            offset,
            vec![mesh_entity(1, offset + DOOR, &shape, WALL), turned],
        )
    };
    for mode in ViewMode::ALL {
        // The ground in Render mode is at z = 0, so its offset stays in the plane.
        let height = if mode == ViewMode::Render { 0.0 } else { 1.0e3 };
        let far = DVec3::new(5.0e6, -5.0e6, height);
        let a = draw_with(&mut r, &meshes(DVec3::ZERO), &colored(mode, WALL));
        let b = draw_with(&mut r, &meshes(far), &colored(mode, WALL));
        save(&format!("ren_020_far_{mode:?}"), &b, W, H);
        assert_images_match(&a, &b, &format!("{mode:?}: meshes at 5e6 m offset"));
    }
}
