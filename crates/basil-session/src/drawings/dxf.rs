//! Plans for CAD, as DXF release 12, which every CAD program reads. Coordinates are the model's own,
//! in meters, so the file lands where the building is.
//!
//! Layers are named as in the US National CAD Standard: discipline, kind of element, and a letter
//! for new work (N), existing to remain (E), existing to demolish (D) and temporary (T).

use super::Drawings;
use super::outline::P2;
use super::plan::{Drawn, Plan};
use super::steps::Part;
use crate::Kind;
use basil_core::outline::signed_area2;
use std::collections::BTreeMap;
use std::fmt::Write;

/// A layer's color, as CAD programs number them.
fn color(part: Part) -> u8 {
    match part {
        Part::New => 5,
        Part::Removed => 1,
        Part::Temporary | Part::TakenDown => 30,
        Part::Other => 3,
        Part::Existing => 8,
    }
}

fn group(kind: Kind) -> &'static str {
    match kind {
        Kind::Footing => "S-FNDN",
        Kind::Column => "S-COLS",
        Kind::Beam => "S-BEAM",
        Kind::Brace => "S-BRAC",
        Kind::Slab => "S-SLAB",
        Kind::Wall | Kind::Partition | Kind::Cladding => "A-WALL",
        Kind::Stair => "A-STRS",
        Kind::Door => "A-DOOR",
        Kind::Window | Kind::CurtainWall => "A-GLAZ",
        Kind::Roof => "A-ROOF",
        Kind::Railing => "A-HRAL",
        Kind::Covering => "A-FLOR",
        Kind::Furniture => "A-FURN",
        Kind::Space => "A-AREA",
        Kind::Duct => "M-DUCT",
        Kind::Pipe => "P-PIPE",
        Kind::CableTray => "E-CABL",
        Kind::Busbar | Kind::Panel => "E-POWR",
        Kind::Equipment => "M-EQPM",
        Kind::Crane => "A-CRAN",
        Kind::Scaffold => "A-SCAF",
        Kind::Shoring => "S-SHOR",
        Kind::Hoarding => "A-HOAR",
        Kind::Generic => "A-ELEM",
    }
}

/// The layer for an element: `"A-WALL-N"`, or `"A-WALL-FL02-N"` if the file has several floors.
fn layer(d: &Drawn, floor: Option<usize>, overhead: bool) -> String {
    let mut name = group(d.kind).to_string();
    if let Some(floor) = floor {
        let _ = write!(name, "-FL{:02}", floor + 1);
    }
    if overhead {
        name.push_str("-OVHD");
    }
    name.push_str(match d.part {
        Part::New => "-N",
        // Also new, but another phase's.
        Part::Other => "-OTHR-N",
        Part::Existing => "-E",
        Part::Removed => "-D",
        Part::Temporary | Part::TakenDown => "-T",
    });
    name
}

struct Writer {
    entities: String,
    /// Each layer's color and line.
    layers: BTreeMap<String, (u8, &'static str)>,
    /// Where the drawing's coordinates start in the model's.
    origin: P2,
}

/// A group code and its value, each on its own line.
fn put(out: &mut String, code: u8, value: impl std::fmt::Display) {
    let _ = writeln!(out, "{code}\n{value}");
}

impl Writer {
    fn outline(&mut self, layer: &str, points: &[P2], z: f64) {
        let out = &mut self.entities;
        put(out, 0, "POLYLINE");
        put(out, 8, layer);
        put(out, 66, 1);
        // Closed.
        put(out, 70, 1);
        for (code, v) in [(10, 0.0), (20, 0.0), (30, z)] {
            put(out, code, format_args!("{v:.4}"));
        }
        for [x, y] in points {
            put(out, 0, "VERTEX");
            put(out, 8, layer);
            let at = [(10, x + self.origin[0]), (20, y + self.origin[1]), (30, z)];
            for (code, v) in at {
                put(out, code, format_args!("{v:.4}"));
            }
        }
        put(out, 0, "SEQEND");
        put(out, 8, layer);
    }

    fn text(&mut self, layer: &str, text: &str, [x, y]: P2, z: f64) {
        self.layers.entry(layer.into()).or_insert((7, "CONTINUOUS"));
        let out = &mut self.entities;
        put(out, 0, "TEXT");
        put(out, 8, layer);
        let at = [(10, x + self.origin[0]), (20, y + self.origin[1]), (30, z)];
        for (code, v) in at {
            put(out, code, format_args!("{v:.4}"));
        }
        put(out, 40, 0.25);
        put(out, 1, plain(text));
    }
}

/// Text on one line in the letters release 12 has. A line break would start another instruction.
fn plain(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if c.is_control() {
            out.push(' ');
        } else if c.is_ascii() {
            out.push(c);
        } else {
            let _ = write!(out, "\\U+{:04X}", c as u32);
        }
        out
    })
}

pub(super) fn write(set: &Drawings, plans: &[Plan]) -> String {
    let mut w = Writer {
        entities: String::new(),
        layers: BTreeMap::new(),
        origin: [set.origin.x, set.origin.y],
    };
    for plan in plans {
        let floor = (plans.len() > 1).then_some(plan.floor);
        let z = set.floors[plan.floor].z;
        for d in &plan.drawn {
            let area = |loops: &[Vec<P2>]| loops.iter().map(|l| signed_area2(l).abs()).sum::<f64>();
            // A wall shows below the cut just where it is cut. Something wider than its cut, such
            // as a stair, has both outlines.
            let wider = area(&d.seen) > area(&d.cut) * 1.01;
            let below = if wider { &d.seen[..] } else { &[] };
            for (loops, overhead) in [(&d.cut[..], false), (below, false), (&d.over[..], true)] {
                if loops.is_empty() {
                    continue;
                }
                let name = layer(d, floor, overhead);
                for points in loops {
                    w.outline(&name, points, z);
                }
                let line = if overhead || d.part.comes_out() {
                    "DASHED"
                } else {
                    "CONTINUOUS"
                };
                w.layers.entry(name).or_insert((color(d.part), line));
            }
        }
        for area in &plan.work_areas {
            w.outline("A-ANNO-WORK", area, z);
            w.layers.insert("A-ANNO-WORK".into(), (1, "DASHED"));
        }
        for (name, [min, max]) in &plan.rooms {
            let middle = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
            w.text("A-AREA-IDEN", name, middle, z);
        }
        for d in &plan.drawn {
            if let Some(note) = set.note_on(d.id) {
                w.text("A-ANNO-NOTE", note, d.center, z);
            }
        }
    }

    let mut out = String::new();
    // 999 is a comment. Release 12 has no way to say what a unit is.
    put(&mut out, 0, "SECTION");
    put(&mut out, 2, "HEADER");
    put(&mut out, 9, "$ACADVER");
    put(&mut out, 1, "AC1009");
    put(&mut out, 0, "ENDSEC");
    put(&mut out, 0, "SECTION");
    put(&mut out, 2, "TABLES");
    put(&mut out, 0, "TABLE");
    put(&mut out, 2, "LTYPE");
    put(&mut out, 70, 2);
    for (name, looks, dashes) in [
        ("CONTINUOUS", "Solid", &[][..]),
        ("DASHED", "__ __ __", &[0.3, -0.15][..]),
    ] {
        put(&mut out, 0, "LTYPE");
        put(&mut out, 2, name);
        put(&mut out, 70, 64);
        put(&mut out, 3, looks);
        put(&mut out, 72, 65);
        put(&mut out, 73, dashes.len());
        let length: f64 = dashes.iter().map(|d: &f64| d.abs()).sum();
        put(&mut out, 40, format_args!("{length:.2}"));
        for dash in dashes {
            put(&mut out, 49, format_args!("{dash:.2}"));
        }
    }
    put(&mut out, 0, "ENDTAB");
    put(&mut out, 0, "TABLE");
    put(&mut out, 2, "LAYER");
    put(&mut out, 70, w.layers.len());
    for (name, (color, line)) in &w.layers {
        put(&mut out, 0, "LAYER");
        put(&mut out, 2, name);
        put(&mut out, 70, 0);
        put(&mut out, 62, color);
        put(&mut out, 6, line);
    }
    put(&mut out, 0, "ENDTAB");
    put(&mut out, 0, "ENDSEC");
    put(&mut out, 0, "SECTION");
    put(&mut out, 2, "ENTITIES");
    out.push_str(&w.entities);
    put(&mut out, 0, "ENDSEC");
    put(&mut out, 0, "EOF");
    out
}
