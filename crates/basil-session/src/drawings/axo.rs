//! Isometric pictures of the building, drawn in flat colors with an outline. They are made here
//! and not on the GPU, so an agent without a screen gets the same picture as the browser.

use super::outline::Triangle;
use super::page::{Picture, Rgb};
use basil_core::Vec3;
use std::collections::HashMap;

/// An element in a picture.
pub struct Solid {
    pub triangles: Vec<Triangle>,
    pub color: Rgb,
    /// Its outline.
    pub line: Rgb,
    /// See-through, for what comes out.
    pub ghost: bool,
}

/// Across, up and towards the viewer, who looks from the south-east and above.
fn axes() -> [Vec3; 3] {
    let toward = Vec3::new(1.0, -1.0, 1.0).normalize();
    let across = Vec3::new(1.0, 1.0, 0.0).normalize();
    [across, toward.cross(across), toward]
}

/// The part of the world in a picture: its middle and size, across and up (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub middle: [f64; 2],
    pub size: [f64; 2],
}

impl Window {
    /// What holds every one of `points`.
    pub fn around(points: impl Iterator<Item = Vec3>) -> Window {
        let [across, up, _] = axes();
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in points {
            for (i, v) in [p.dot(across), p.dot(up)].into_iter().enumerate() {
                low[i] = low[i].min(v);
                high[i] = high[i].max(v);
            }
        }
        if low[0] > high[0] {
            (low, high) = ([-1.0; 2], [1.0; 2]);
        }
        Window {
            middle: [0, 1].map(|i| (low[i] + high[i]) * 0.5),
            size: [0, 1].map(|i| (high[i] - low[i]).max(0.1)),
        }
    }
}

/// Pixels between the building and the edge of the picture.
const MARGIN: f64 = 4.0;
/// Faces that turn less than this from one to the next have no line between them (a cosine).
const SMOOTH: f64 = 0.9;
const NOTHING: u32 = u32::MAX;

/// What is nearest at each pixel.
struct Layer {
    face: Vec<u32>,
    depth: Vec<f32>,
}

struct Face {
    solid: u32,
    normal: Vec3,
    color: Rgb,
}

/// Draw `solids` with `window` filling as much of `width` by `height` pixels as it can.
pub fn picture(solids: &[Solid], window: Window, width: usize, height: usize) -> Picture {
    let [across, up, toward] = axes();
    let room = [width, height].map(|n| (n as f64 - MARGIN * 2.0).max(1.0));
    let scale = (room[0] / window.size[0]).min(room[1] / window.size[1]);
    let place = |p: Vec3| {
        [
            (p.dot(across) - window.middle[0]) * scale + width as f64 * 0.5,
            (window.middle[1] - p.dot(up)) * scale + height as f64 * 0.5,
            p.dot(toward) * scale,
        ]
    };
    let mut faces: Vec<Face> = Vec::new();
    let empty = || Layer {
        face: vec![NOTHING; width * height],
        depth: vec![f32::NEG_INFINITY; width * height],
    };
    let (mut solid_layer, mut ghosts) = (empty(), empty());
    for (i, solid) in solids.iter().enumerate() {
        for t in &solid.triangles {
            let Some(normal) = (t[1] - t[0]).cross(t[2] - t[0]).try_normalize() else {
                continue;
            };
            let layer = if solid.ghost {
                &mut ghosts
            } else {
                &mut solid_layer
            };
            // Exported shapes can have a face inside out. Either side is drawn.
            let normal = if normal.dot(toward) < 0.0 {
                -normal
            } else {
                normal
            };
            let face = faces.len() as u32;
            faces.push(Face {
                solid: i as u32,
                normal,
                color: shaded(solid.color, normal),
            });
            fill(layer, [width, height], t.map(place), face);
        }
    }

    // Colors, then lines where one face gives way to another.
    let mut colors: Vec<Rgb> = vec![[255; 3]; width * height];
    for (color, face) in colors.iter_mut().zip(&solid_layer.face) {
        if let Some(face) = faces.get(*face as usize) {
            *color = face.color;
        }
    }
    let lines = edges(&solid_layer, &faces, solids, [width, height]);
    for (color, line) in colors.iter_mut().zip(&lines) {
        if let Some(line) = line {
            *color = *line;
        }
    }
    if solids.iter().any(|s| s.ghost) {
        for i in 0..colors.len() {
            let hidden = ghosts.depth[i] < solid_layer.depth[i] - 0.5;
            if let Some(face) = faces.get(ghosts.face[i] as usize)
                && !hidden
            {
                colors[i] = mixed(colors[i], face.color, 0.35);
            }
        }
        for (i, line) in edges(&ghosts, &faces, solids, [width, height])
            .iter()
            .enumerate()
        {
            // Dashed, as what comes out is in plan.
            let on = (i % width + i / width) % 10 < 6;
            if let Some(line) = line
                && on
                && ghosts.depth[i] >= solid_layer.depth[i] - 2.0
            {
                colors[i] = *line;
            }
        }
    }
    indexed(&colors, width, height)
}

/// Lit from the left and above, so the three sides that show differ.
fn shaded(color: Rgb, normal: Vec3) -> Rgb {
    let light = 0.80 + 0.20 * normal.z.max(0.0) - 0.16 * normal.x.max(0.0);
    // A few steps are enough, and keep the palette small.
    let light = (light * 20.0).round() / 20.0;
    color.map(|c| (f64::from(c) * light).round().clamp(0.0, 255.0) as u8)
}

fn mixed(a: Rgb, b: Rgb, share: f64) -> Rgb {
    [0, 1, 2].map(|i| (f64::from(a[i]) * (1.0 - share) + f64::from(b[i]) * share).round() as u8)
}

fn fill(layer: &mut Layer, [width, height]: [usize; 2], t: [[f64; 3]; 3], face: u32) {
    let side = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
        (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
    };
    let area = side(t[0], t[1], t[2][0], t[2][1]);
    if area.abs() < 1e-9 {
        return;
    }
    let range = |i: usize, most: usize| {
        let (low, high) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, p| {
            (r.0.min(p[i]), r.1.max(p[i]))
        });
        let first = (low - 0.5).ceil().max(0.0) as usize;
        let last = (high - 0.5).floor().min(most as f64 - 1.0);
        (last >= 0.0).then_some((first, last as usize))
    };
    let (Some((left, right)), Some((top, bottom))) = (range(0, width), range(1, height)) else {
        return;
    };
    for y in top..=bottom {
        for x in left..=right {
            let at = [x as f64 + 0.5, y as f64 + 0.5];
            let share =
                [(1, 2), (2, 0), (0, 1)].map(|(a, b)| side(t[a], t[b], at[0], at[1]) / area);
            if share.iter().any(|s| *s < 0.0) {
                continue;
            }
            let depth = (0..3).map(|i| share[i] * t[i][2]).sum::<f64>() as f32;
            let i = y * width + x;
            if depth > layer.depth[i] {
                layer.depth[i] = depth;
                layer.face[i] = face;
            }
        }
    }
}

/// The line at each pixel, if one runs through it: where an element ends, and where it turns.
fn edges(
    layer: &Layer,
    faces: &[Face],
    solids: &[Solid],
    [width, height]: [usize; 2],
) -> Vec<Option<Rgb>> {
    let mut lines = vec![None; width * height];
    let face = |i: usize| faces.get(layer.face[i] as usize);
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            let beside = [(x + 1 < width, i + 1), (y + 1 < height, i + width)];
            for (inside, j) in beside {
                if !inside || layer.face[i] == layer.face[j] {
                    continue;
                }
                let (near, far) = if layer.depth[i] >= layer.depth[j] {
                    (i, j)
                } else {
                    (j, i)
                };
                let Some(a) = face(near) else { continue };
                let line = solids[a.solid as usize].line;
                match face(far) {
                    Some(b) if a.solid == b.solid => {
                        if a.normal.dot(b.normal) < SMOOTH {
                            lines[near] = lines[near].or(Some(mixed(line, a.color, 0.35)));
                        }
                    }
                    // Around the building, twice as wide.
                    other => {
                        lines[near] = Some(line);
                        if other.is_none() || layer.depth[near] - layer.depth[far] > 8.0 {
                            lines[far] = Some(line);
                        }
                    }
                }
            }
        }
    }
    lines
}

fn indexed(colors: &[Rgb], width: usize, height: usize) -> Picture {
    let mut palette: Vec<Rgb> = Vec::new();
    let mut known: HashMap<Rgb, u8> = HashMap::new();
    let mut last = ([255; 3], None);
    let pixels = colors.iter().map(|color| {
        if let (c, Some(i)) = last
            && c == *color
        {
            return i;
        }
        let i = *known.entry(*color).or_insert_with(|| {
            if palette.len() < 256 {
                palette.push(*color);
                return (palette.len() - 1) as u8;
            }
            // More colors than a palette holds: the nearest of those it has.
            let far = |p: &Rgb| -> i32 {
                let d = |i: usize| i32::from(p[i]) - i32::from(color[i]);
                (0..3).map(|i| d(i) * d(i)).sum()
            };
            let nearest = palette.iter().enumerate().min_by_key(|(_, p)| far(p));
            nearest.map_or(0, |(i, _)| i as u8)
        });
        last = (*color, Some(i));
        i
    });
    let pixels = pixels.collect();
    Picture {
        width,
        height,
        palette,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::super::outline::triangles;
    use super::*;
    use basil_core::Entity;

    fn solid(at: [f64; 3], size: [f64; 3], color: Rgb, ghost: bool) -> Solid {
        let e = Entity::boxed(1, "Box", at.into(), size.into(), [0.5; 3]);
        Solid {
            triangles: triangles(&e, Vec3::ZERO),
            color,
            line: [0, 0, 0],
            ghost,
        }
    }

    fn count(picture: &Picture, color: impl Fn(Rgb) -> bool) -> usize {
        let of = |i: &&u8| color(picture.palette[**i as usize]);
        picture.pixels.iter().filter(of).count()
    }

    #[test]
    fn what_is_in_front_covers_what_is_behind() {
        let red = |c: Rgb| c[0] > 100 && c[1] < 40;
        let blue = |c: Rgb| c[2] > 100 && c[0] < 40;
        let behind = solid([0.0, 0.0, 1.0], [2.0, 2.0, 2.0], [200, 0, 0], false);
        let window = Window::around(behind.triangles.iter().flatten().copied());
        let alone = picture(&[behind], window, 200, 200);
        assert!(count(&alone, red) > 10_000);

        // Nearer to the viewer, and just as large.
        let front = |ghost| {
            [
                solid([0.0, 0.0, 1.0], [2.0, 2.0, 2.0], [200, 0, 0], false),
                solid([5.0, -5.0, 6.0], [2.0, 2.0, 2.0], [0, 0, 200], ghost),
            ]
        };
        let covered = picture(&front(false), window, 200, 200);
        assert_eq!(count(&covered, red), 0);
        assert!(count(&covered, blue) > 10_000);
        let through = picture(&front(true), window, 200, 200);
        // Red with a third of the blue in front of it, on the darkest side too.
        let both = |c: Rgb| c[0] > 40 && c[2] > 20 && c[1] == 0;
        assert!(
            count(&through, both) > 10_000,
            "what comes out is see-through"
        );
    }
}
