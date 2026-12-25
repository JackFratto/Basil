//! Themes: the named sets of colors a frame is drawn in. A [`Theme`] picks a [`Palette`]; the
//! frame carries the palette ([`FrameOptions::palette`](crate::FrameOptions::palette)), so a
//! renderer never needs to know which theme it is. Hosts style their own UI from the same
//! [`Theme::id`] (the viewer sets it as `data-theme` on the page) so the panels match the
//! drawing.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A named look for the whole app: the drawing and, in each host, its UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Ink on pure white: no paper tone or grain.
    #[default]
    Light,
    /// Light ink on a dark sheet; colors are laid on a light base so they still read.
    Dark,
    /// Ink on natural drawing paper, with its tooth and tone.
    Paper,
}

/// The colors a frame is drawn in (sRGB, 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The sheet: the background of every view mode.
    pub paper: [f32; 3],
    /// How much tooth, fiber and tone the sheet shows: 1 for drawing paper, 0 for a flat color.
    pub grain: f32,
    /// Outlines, hatching, contours and the pivot marker's ring.
    pub ink: [f32; 3],
    /// Plain wireframe.
    pub wire: [f32; 3],
    /// The selection's outline.
    pub highlight: [f32; 3],
    /// Dimensions and other annotations.
    pub annotation: [f32; 3],
    /// What a face's color is laid on. `None` multiplies it into the paper, as a wash on a light
    /// sheet. On a dark sheet that would leave every face nearly black, so a dark palette lays
    /// colors on this light tone instead.
    pub pigment_base: Option<[f32; 3]>,
}

const INK: [f32; 3] = [0.16, 0.16, 0.19];
const WIRE: [f32; 3] = [0.27, 0.27, 0.30];
const HIGHLIGHT: [f32; 3] = [0.05, 0.05, 0.06];
const ANNOTATION: [f32; 3] = [0.10, 0.29, 0.62];

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::Paper];

    /// Stable identifier (`"light"`, `"dark"`, `"paper"`), for settings and styling.
    pub fn id(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Paper => "paper",
        }
    }

    /// The theme with this [`id`](Theme::id).
    pub fn from_id(id: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Light => "Light",
            Theme::Dark => "Dark",
            Theme::Paper => "Paper",
        }
    }

    /// Light ink on a dark sheet.
    pub fn is_dark(self) -> bool {
        self == Theme::Dark
    }

    pub const fn palette(self) -> Palette {
        match self {
            Theme::Light => Palette {
                paper: [1.0, 1.0, 1.0],
                grain: 0.0,
                ink: INK,
                wire: WIRE,
                highlight: HIGHLIGHT,
                annotation: ANNOTATION,
                pigment_base: None,
            },
            Theme::Paper => Palette {
                paper: [0.969, 0.969, 0.957],
                grain: 1.0,
                ink: INK,
                wire: WIRE,
                highlight: HIGHLIGHT,
                annotation: ANNOTATION,
                pigment_base: None,
            },
            Theme::Dark => Palette {
                paper: [0.086, 0.094, 0.110],
                grain: 0.0,
                ink: [0.86, 0.87, 0.90],
                wire: [0.62, 0.64, 0.68],
                highlight: [0.98, 0.98, 1.0],
                annotation: [0.48, 0.70, 1.0],
                pigment_base: Some([0.78, 0.78, 0.78]),
            },
        }
    }
}

impl Default for Palette {
    fn default() -> Self {
        Theme::default().palette()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance of an sRGB color.
    fn luminance(c: [f32; 3]) -> f32 {
        let lin = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn light_is_pure_white_without_grain() {
        let p = Theme::Light.palette();
        assert_eq!(p.paper, [1.0, 1.0, 1.0]);
        assert_eq!(p.grain, 0.0);
        assert_eq!(Palette::default(), p, "the default theme");
    }

    #[test]
    fn ink_reads_on_every_sheet() {
        for t in Theme::ALL {
            let p = t.palette();
            for (what, c, min) in [
                ("ink", p.ink, 7.0),
                ("highlight", p.highlight, 7.0),
                ("wire", p.wire, 4.5),
                ("annotation", p.annotation, 4.5),
            ] {
                let k = contrast(c, p.paper);
                assert!(k >= min, "{}: {what} contrast {k:.1} < {min}", t.id());
            }
            assert_eq!(t.is_dark(), luminance(p.paper) < 0.2, "{}", t.id());
            assert_eq!(p.pigment_base.is_some(), t.is_dark(), "{}", t.id());
        }
    }

    #[test]
    fn ids_round_trip() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_id(t.id()), Some(t));
            let json = serde_json::to_string(&t).unwrap();
            assert_eq!(json, format!("\"{}\"", t.id()));
        }
        assert_eq!(Theme::from_id("sepia"), None);
    }
}
