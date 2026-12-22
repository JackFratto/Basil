//! Element types ([`props::TYPE`]) and how every host UI shows them: a small duotone glyph in a
//! color, next to the element's name. Colors are grouped by discipline (structure in blues, finishes in
//! warm tones, services in teals, greens and golds, temporary works in safety orange), and the
//! glyph tells types within a discipline apart.

use basil_core::props::{self, types};
use basil_core::{Entity, PropertyValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Footing,
    Column,
    Beam,
    Brace,
    Slab,
    Wall,
    Stair,
    Door,
    Window,
    Partition,
    Cladding,
    CurtainWall,
    Roof,
    Railing,
    Covering,
    Furniture,
    Space,
    Duct,
    Pipe,
    CableTray,
    Busbar,
    Panel,
    Equipment,
    Crane,
    Scaffold,
    Shoring,
    Hoarding,
    /// No type, or one this list doesn't know.
    Generic,
}

impl Kind {
    /// Every type an element can be given, in menu order (then [`Kind::Generic`]).
    pub const ALL: [Kind; 28] = [
        Kind::Footing,
        Kind::Column,
        Kind::Beam,
        Kind::Brace,
        Kind::Slab,
        Kind::Wall,
        Kind::Stair,
        Kind::Door,
        Kind::Window,
        Kind::Partition,
        Kind::Cladding,
        Kind::CurtainWall,
        Kind::Roof,
        Kind::Railing,
        Kind::Covering,
        Kind::Furniture,
        Kind::Space,
        Kind::Duct,
        Kind::Pipe,
        Kind::CableTray,
        Kind::Busbar,
        Kind::Panel,
        Kind::Equipment,
        Kind::Crane,
        Kind::Scaffold,
        Kind::Shoring,
        Kind::Hoarding,
        Kind::Generic,
    ];

    /// The element's type, from its [`props::TYPE`] property.
    pub fn of(e: &Entity) -> Kind {
        match e.properties.get(props::TYPE) {
            Some(PropertyValue::Text { value }) => Kind::from_label(value).unwrap_or(Kind::Generic),
            _ => Kind::Generic,
        }
    }

    /// The type named `label` (case-insensitive, surrounding spaces ignored).
    pub fn from_label(label: &str) -> Option<Kind> {
        let label = label.trim();
        Kind::ALL
            .into_iter()
            .find(|k| *k != Kind::Generic && k.label().eq_ignore_ascii_case(label))
    }

    /// The value stored in [`props::TYPE`] (and shown to people).
    pub fn label(self) -> &'static str {
        match self {
            Kind::Footing => types::FOOTING,
            Kind::Column => types::COLUMN,
            Kind::Beam => types::BEAM,
            Kind::Brace => types::BRACE,
            Kind::Slab => types::SLAB,
            Kind::Wall => types::WALL,
            Kind::Stair => types::STAIR,
            Kind::Door => types::DOOR,
            Kind::Window => types::WINDOW,
            Kind::Partition => types::PARTITION,
            Kind::Cladding => types::CLADDING,
            Kind::CurtainWall => types::CURTAIN_WALL,
            Kind::Roof => types::ROOF,
            Kind::Railing => types::RAILING,
            Kind::Covering => types::COVERING,
            Kind::Furniture => types::FURNITURE,
            Kind::Space => types::SPACE,
            Kind::Duct => types::DUCT,
            Kind::Pipe => types::PIPE,
            Kind::CableTray => types::CABLE_TRAY,
            Kind::Busbar => types::BUSBAR,
            Kind::Panel => types::PANEL,
            Kind::Equipment => types::EQUIPMENT,
            Kind::Crane => types::CRANE,
            Kind::Scaffold => types::SCAFFOLD,
            Kind::Shoring => types::SHORING,
            Kind::Hoarding => types::HOARDING,
            Kind::Generic => "Generic",
        }
    }

    /// A stable identifier for styling and tests: `"cable-tray"`.
    pub fn id(self) -> String {
        self.label().to_ascii_lowercase().replace(' ', "-")
    }

    /// `0xRRGGBB`, dark enough to read on a light panel.
    pub fn color(self) -> u32 {
        match self {
            // Structure: blues and greys.
            Kind::Footing => 0x7a6c5d,
            Kind::Column => 0x2b5ea7,
            Kind::Beam => 0x3a7bd5,
            Kind::Brace => 0x5865d8,
            Kind::Slab => 0x6b7a8f,
            Kind::Wall => 0x46546b,
            Kind::Stair => 0x7b52c4,
            // Architecture and finishes: warm tones, glass in cyan.
            Kind::Door => 0x8f5428,
            Kind::Window => 0x1f9bb8,
            Kind::Partition => 0x8a7446,
            Kind::Cladding => 0xa8683a,
            Kind::CurtainWall => 0x2a83a6,
            Kind::Roof => 0x9a4f3f,
            Kind::Railing => 0x7a5a48,
            Kind::Covering => 0x9b7a55,
            Kind::Furniture => 0xa85a55,
            Kind::Space => 0x8a8068,
            // Services: air in teal, water in green, power in golds, plant in olive.
            Kind::Duct => 0x12897f,
            Kind::Pipe => 0x3a9845,
            Kind::CableTray => 0xb8740c,
            Kind::Busbar => 0xb08300,
            Kind::Panel => 0x8a6d00,
            Kind::Equipment => 0x5c7c1e,
            // Temporary works: safety orange.
            Kind::Crane => 0xd0601a,
            Kind::Scaffold => 0xe0531f,
            Kind::Shoring => 0xc0471c,
            Kind::Hoarding => 0xa34a2a,
            Kind::Generic => 0x7d8590,
        }
    }

    /// `"#2b5ea7"`.
    pub fn css_color(self) -> String {
        format!("#{:06x}", self.color())
    }

    /// The glyph, duotone: a line drawing over the element's body filled at low opacity, both
    /// in the type's color. 16 × 16 view box.
    pub fn glyph(self) -> Glyph {
        let (fill, line) = match self {
            // A column stub on a wide pad; the pad is the body.
            Kind::Footing => ("M2 9h12v4H2z", "M6 2v7M10 2v7M2 9h12v4H2z"),
            // A shaft between a cap and a base plate.
            Kind::Column => ("M6 3.5h4v9H6z", "M6 3.5h4v9H6zM4 2.5h8M4 13.5h8"),
            // A member spanning two supports.
            Kind::Beam => (
                "M1.5 5.5h13v3h-13z",
                "M1.5 5.5h13v3h-13zM3.5 8.5v5M12.5 8.5v5",
            ),
            // Two posts and a diagonal; the braced triangle is the body.
            Kind::Brace => ("M3 13.5L13 2.5v11z", "M3 2.5v11M13 2.5v11M3 13.5l10-11"),
            // A plate in perspective; the top face is the body.
            Kind::Slab => (
                "M2 7l6-3 6 3-6 3z",
                "M2 7l6-3 6 3-6 3zM2 7v2l6 3 6-3V7M8 10v2",
            ),
            // Coursed blockwork.
            Kind::Wall => (
                "M2 3h12v10H2z",
                "M2 3h12v10H2zM2 6.3h12M2 9.7h12M6 3v3.3M10 6.3v3.4M6 9.7V13",
            ),
            // A flight of steps in profile.
            Kind::Stair => ("M2 14h3v-3h3V8h3V5h3V2v12z", "M2 14h3v-3h3V8h3V5h3V2v12z"),
            // A leaf in its frame, with a handle.
            Kind::Door => ("M4 2h8v12H4z", "M4 14V2h8v12M2 14h12M9.6 8.2v.1"),
            // A glazed frame with mullion and transom; the glass is the body.
            Kind::Window => ("M3 3h10v10H3z", "M3 3h10v10H3zM8 3v10M3 8h10"),
            // A stud frame; one bay is boarded.
            Kind::Partition => ("M6.3 3h3.4v10H6.3z", "M3 3h10v10H3zM6.3 3v10M9.7 3v10"),
            // A hatched facing.
            Kind::Cladding => ("M3 3h10v10H3z", "M3 3h10v10H3zM3 8l5-5M3 13L13 3M8 13l5-5"),
            // A tall glazed grid; the glass is the body.
            Kind::CurtainWall => (
                "M2.5 2h11v12h-11z",
                "M2.5 2h11v12h-11zM6.2 2v12M9.8 2v12M2.5 6h11M2.5 10h11",
            ),
            // A gable over the tops of its walls.
            Kind::Roof => (
                "M1.5 8.5L8 3l6.5 5.5z",
                "M1.5 8.5L8 3l6.5 5.5zM4 8.5v5M12 8.5v5",
            ),
            // Balusters under a handrail.
            Kind::Railing => (
                "M2 3.5h12v2.2H2z",
                "M2 3.5h12v2.2H2zM3.5 5.7v7.8M6.5 5.7v7.8M9.5 5.7v7.8M12.5 5.7v7.8M2 13.5h12",
            ),
            // Tiles laid on a bed.
            Kind::Covering => ("M2 5h12v4H2z", "M2 5h12v4H2zM6 5v4M10 5v4M2 12h12"),
            // A chair in profile; the seat is the body.
            Kind::Furniture => ("M4 8h8v2.5H4z", "M4 2.5V14M4 8h8v2.5H4M12 10.5V14"),
            // The corners of a room, with no walls drawn.
            Kind::Space => ("M3 3h10v10H3z", "M3 6V3h3M10 3h3v3M13 10v3h-3M6 13H3v-3"),
            // A duct with the airflow.
            Kind::Duct => ("M1.5 4.5h13v7h-13z", "M1.5 4.5h13v7h-13zM4 8h6M8 6l2 2-2 2"),
            // A pipe elbow with a flanged joint; the bore is the body.
            Kind::Pipe => (
                "M1.5 4H9a5 5 0 0 1 5 5v5.5h-4V9a1 1 0 0 0-1-1H1.5z",
                "M1.5 4H9a5 5 0 0 1 5 5v5.5M1.5 8H9a1 1 0 0 1 1 1v5.5M5 2.5v7",
            ),
            // A tray in section, carrying cables.
            Kind::CableTray => ("M2 7.5h12V12H2z", "M2 4v8h12V4M5 9.5v.1M8 9.5v.1M11 9.5v.1"),
            // A lightning bolt.
            Kind::Busbar => ("M9 1.5L4 9h4l-1 5.5L12 7H8z", "M9 1.5L4 9h4l-1 5.5L12 7H8z"),
            // A board with a bolt on it.
            Kind::Panel => ("M4 2h8v12H4z", "M4 2h8v12H4zM8.8 4.5L6.6 8.3h2.8L7.2 11.5"),
            // A unit with a fan; the fan is the body.
            Kind::Equipment => (
                "M10.5 8a2.5 2.5 0 1 1-5 0a2.5 2.5 0 1 1 5 0z",
                "M2 4h12v8H2zM10.5 8a2.5 2.5 0 1 1-5 0a2.5 2.5 0 1 1 5 0zM8 5.5v5",
            ),
            // A tower crane lifting a load.
            Kind::Crane => (
                "M10.5 8.5h3V11h-3z",
                "M5 14V2.5M2.5 4.5h11M5 2.5L2.5 4.5M5 2.5l8.5 2M12 4.5v4M10.5 8.5h3V11h-3zM3 14h4",
            ),
            // Standards and ledgers around a boarded lift.
            Kind::Scaffold => (
                "M3 6h10v4H3z",
                "M3 2v12M13 2v12M3 6h10M3 10h10M3 14h10M3 10l10-4",
            ),
            // An adjustable prop between head and base plates; the collar is the body.
            Kind::Shoring => ("M6.5 7h3v2h-3z", "M8 3v10M5 2.5h6M5 13.5h6M6.5 7h3v2h-3z"),
            // Boarding on posts.
            Kind::Hoarding => (
                "M2.5 5h11v6h-11z",
                "M2.5 3v11M13.5 3v11M2.5 5h11v6h-11zM6 5v6M10 5v6",
            ),
            // A box; the top face is the body.
            Kind::Generic => (
                "M2.5 5L8 2l5.5 3L8 8z",
                "M8 2l5.5 3v6L8 14l-5.5-3V5zM2.5 5L8 8l5.5-3M8 8v6",
            ),
        };
        Glyph { fill, line }
    }
}

/// A duotone glyph in a 16 × 16 view box. Draw `fill` filled at [`Glyph::FILL_OPACITY`], then
/// `line` stroked at [`Glyph::STROKE`] with round caps and joins; both in the type's color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Glyph {
    /// SVG path data for the body.
    pub fill: &'static str,
    /// SVG path data for the line drawing.
    pub line: &'static str,
}

impl Glyph {
    pub const FILL_OPACITY: f32 = 0.2;
    pub const STROKE: f32 = 1.25;

    /// A standalone SVG (`size` px square) in `color`, for hosts that draw markup.
    pub fn svg(self, color: &str, size: u32) -> String {
        format!(
            r#"<svg viewBox="0 0 16 16" width="{size}" height="{size}" aria-hidden="true"><path d="{}" fill="{color}" opacity="{}"/><path d="{}" fill="none" stroke="{color}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
            self.fill,
            Glyph::FILL_OPACITY,
            self.line,
            Glyph::STROKE,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn labels_round_trip_and_every_type_looks_different() {
        for k in Kind::ALL {
            if k != Kind::Generic {
                assert_eq!(Kind::from_label(k.label()), Some(k));
                assert_eq!(Kind::from_label(&k.label().to_uppercase()), Some(k));
            }
        }
        assert_eq!(Kind::from_label("generic"), None, "untyped is not a type");
        let icons: HashSet<_> = Kind::ALL.iter().map(|k| k.glyph().line).collect();
        let colors: HashSet<_> = Kind::ALL.iter().map(|k| k.color()).collect();
        let ids: HashSet<_> = Kind::ALL.iter().map(|k| k.id()).collect();
        assert_eq!(icons.len(), Kind::ALL.len());
        assert_eq!(colors.len(), Kind::ALL.len());
        assert_eq!(ids.len(), Kind::ALL.len());
    }

    #[test]
    fn architectural_types_are_recognized() {
        for label in [
            "Roof",
            "Curtain wall",
            "Railing",
            "Covering",
            "Furniture",
            "Space",
        ] {
            assert_eq!(Kind::from_label(label).map(Kind::label), Some(label));
        }
    }

    #[test]
    fn type_comes_from_the_property() {
        let mut e = Entity::boxed(1, "Thing", glam::DVec3::ZERO, glam::DVec3::ONE, [0.5; 3]);
        assert_eq!(Kind::of(&e), Kind::Generic);
        e.properties
            .insert(props::TYPE.into(), PropertyValue::text(" cable TRAY "));
        assert_eq!(Kind::of(&e), Kind::CableTray);
        e.properties
            .insert(props::TYPE.into(), PropertyValue::text("Spaceship"));
        assert_eq!(Kind::of(&e), Kind::Generic);
    }
}
