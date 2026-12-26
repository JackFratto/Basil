//! A page as a list of things to draw, in millimeters from its top-left corner. Every file format
//! writes the same page, so a PDF shows what the screen did.

use std::sync::Arc;

/// A point on the page (mm, y down).
pub type At = [f64; 2];
/// sRGB, 0 to 255.
pub type Rgb = [u8; 3];

pub const BLACK: Rgb = [0, 0, 0];
pub const WHITE: Rgb = [255, 255, 255];

/// Dashes and gaps (mm), or none for a solid line.
pub type Dash = &'static [f64];

/// A pen. Its width is in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub color: Rgb,
    pub width: f64,
    pub dash: Dash,
}

impl Pen {
    pub const fn new(color: Rgb, width: f64) -> Pen {
        Pen {
            color,
            width,
            dash: &[],
        }
    }

    #[must_use]
    pub const fn dashed(self, dash: Dash) -> Pen {
        Pen { dash, ..self }
    }
}

/// Parallel lines across a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hatch {
    pub pen: Pen,
    /// Millimeters between lines.
    pub gap: f64,
    /// Leaning left instead of right.
    pub back: bool,
}

/// How a shape looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub fill: Option<Rgb>,
    pub hatch: Option<Hatch>,
    pub pen: Option<Pen>,
}

impl Look {
    pub fn fill(color: Rgb) -> Look {
        Look {
            fill: Some(color),
            ..Look::default()
        }
    }

    pub fn line(pen: Pen) -> Look {
        Look {
            pen: Some(pen),
            ..Look::default()
        }
    }

    #[must_use]
    pub fn with(self, pen: Pen) -> Look {
        Look {
            pen: Some(pen),
            ..self
        }
    }

    #[must_use]
    pub fn hatched(self, hatch: Hatch) -> Look {
        Look {
            hatch: Some(hatch),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Middle,
    Right,
}

/// A line of text. `size` is the em height (mm), and `at` is on the baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub at: At,
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub color: Rgb,
    pub align: Align,
    /// Reading upwards, for a dimension beside a plan.
    pub upwards: bool,
}

impl Text {
    pub fn bold(&mut self) -> &mut Text {
        self.bold = true;
        self
    }

    pub fn color(&mut self, color: Rgb) -> &mut Text {
        self.color = color;
        self
    }

    pub fn middle(&mut self) -> &mut Text {
        self.align = Align::Middle;
        self
    }

    pub fn right(&mut self) -> &mut Text {
        self.align = Align::Right;
        self
    }

    pub fn upwards(&mut self) -> &mut Text {
        self.upwards = true;
        self
    }
}

/// Pixels as indices into a palette of at most 256 colors.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub palette: Vec<Rgb>,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub enum Item {
    /// Closed loops drawn as one shape. What any of them winds around is inside.
    Shape {
        loops: Vec<Vec<At>>,
        look: Look,
    },
    /// Open lines.
    Lines {
        lines: Vec<Vec<At>>,
        pen: Pen,
    },
    Text(Text),
    /// A picture filling a box from `at`.
    Picture {
        at: At,
        size: [f64; 2],
        picture: Arc<Picture>,
    },
    /// Until the matching `Unclip`, nothing shows outside a box from `at`.
    Clip {
        at: At,
        size: [f64; 2],
    },
    Unclip,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    /// Width and height (mm).
    pub size: [f64; 2],
    pub items: Vec<Item>,
}

impl Page {
    pub fn shape(&mut self, loops: Vec<Vec<At>>, look: Look) {
        if !loops.is_empty() {
            self.items.push(Item::Shape { loops, look });
        }
    }

    pub fn rect(&mut self, [x, y]: At, [w, h]: [f64; 2], look: Look) {
        let loops = vec![vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]];
        self.shape(loops, look);
    }

    pub fn circle(&mut self, center: At, radius: f64, look: Look) {
        self.shape(vec![circle(center, radius)], look);
    }

    pub fn line(&mut self, a: At, b: At, pen: Pen) {
        self.lines(vec![vec![a, b]], pen);
    }

    pub fn lines(&mut self, lines: Vec<Vec<At>>, pen: Pen) {
        if !lines.is_empty() {
            self.items.push(Item::Lines { lines, pen });
        }
    }

    /// Add a line of plain black text. Change what it returns for another look.
    pub fn text(&mut self, at: At, text: impl Into<String>, size: f64) -> &mut Text {
        self.items.push(Item::Text(Text {
            at,
            text: text.into(),
            size,
            bold: false,
            color: BLACK,
            align: Align::Left,
            upwards: false,
        }));
        match self.items.last_mut() {
            Some(Item::Text(text)) => text,
            _ => unreachable!("a text was just added"),
        }
    }
}

/// A circle as a polygon, fine enough to look round on the largest sheet.
pub fn circle([x, y]: At, radius: f64) -> Vec<At> {
    const SIDES: u32 = 64;
    (0..SIDES)
        .map(|i| {
            let (sin, cos) = (f64::from(i) / f64::from(SIDES) * std::f64::consts::TAU).sin_cos();
            [x + radius * cos, y + radius * sin]
        })
        .collect()
}

/// Widths of Helvetica's characters from space to `~`, in thousandths of the text's size (from
/// Adobe's font metrics; Arial's are the same).
const REGULAR: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// How wide `text` is at `size` (both mm).
pub fn width(text: &str, size: f64, bold: bool) -> f64 {
    let widths = if bold { &BOLD } else { &REGULAR };
    let of = |c: char| {
        let known = (c as usize).checked_sub(32).and_then(|i| widths.get(i));
        // Letters with accents are about as wide as the letters without.
        known.copied().unwrap_or(556)
    };
    text.chars().map(of).map(f64::from).sum::<f64>() / 1000.0 * size
}

/// `text`, cut short with an ellipsis if it is wider than `room`.
pub fn fit(text: &str, size: f64, bold: bool, room: f64) -> String {
    if width(text, size, bold) <= room {
        return text.into();
    }
    let room = room - width("…", size, bold) * 1.8;
    let mut used = 0.0;
    let kept: String = text
        .chars()
        .take_while(|c| {
            used += width(c.encode_utf8(&mut [0; 4]), size, bold);
            used <= room
        })
        .collect();
    format!("{}…", kept.trim_end())
}

/// `text` broken into lines no wider than `room`, at its own line breaks and between words.
pub fn wrap(text: &str, size: f64, room: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.trim().lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let longer = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width(&longer, size, false) <= room || line.is_empty() {
                line = longer;
            } else {
                lines.push(fit(&line, size, false, room));
                line = word.into();
            }
        }
        // A word longer than the line itself can't break anywhere.
        lines.push(fit(&line, size, false, room));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_wraps_and_fits_the_room_it_has() {
        let note = "Keep the north entrance open.\n\nShut the water off on Saturday, from 6:00.";
        let lines = wrap(note, 3.0, 30.0);
        assert!(lines.iter().all(|l| width(l, 3.0, false) <= 30.0));
        assert_eq!(
            lines.concat().replace(' ', ""),
            note.replace([' ', '\n'], "")
        );
        assert!(lines.contains(&String::new()), "a blank line stays");

        assert_eq!(fit("Level 1", 3.0, false, 30.0), "Level 1");
        let cut = fit("A name that is far too long", 3.0, true, 20.0);
        assert!(cut.ends_with('…') && width(&cut, 3.0, true) <= 20.0);
        let endless = wrap(&"x".repeat(200), 3.0, 30.0);
        assert!(endless.len() == 1 && width(&endless[0], 3.0, false) <= 30.0);
    }
}
