//! Pages as a PDF: lines stay lines and text stays text, so it prints sharp at any size and can be
//! searched.
//!
//! It uses the fonts every reader has, Helvetica and its bold, so there is nothing to embed. They
//! have the letters of Western Europe; [`can_write`] says whether a text is within them.

use super::page::{Align, At, Item, Page, Pen, Picture, Rgb, width};
use super::svg::hatch_lines;
use miniz_oxide::deflate::compress_to_vec_zlib;
use std::fmt::Write;

/// PDF's own unit is a 72nd of an inch.
const PER_MM: f64 = 72.0 / 25.4;

/// The first objects in the file: the catalog, the list of pages, the fonts, the outline and the
/// title. The rest follow as pages are added.
const CATALOG: usize = 1;
const PAGES: usize = 2;
const REGULAR: usize = 3;
const BOLD: usize = 4;
const OUTLINE: usize = 5;
const TITLE: usize = 6;
const FIXED: usize = 6;

/// A PDF being written, a page at a time.
pub struct PdfWriter {
    out: Vec<u8>,
    /// Where each object starts, by its number less one.
    at: Vec<usize>,
    title: String,
    /// Each page's object, and its name for the outline.
    pages: Vec<(usize, String)>,
}

impl PdfWriter {
    pub fn new(title: &str) -> PdfWriter {
        PdfWriter {
            // The second line tells programs that the file isn't text.
            out: b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec(),
            at: vec![0; FIXED],
            title: title.into(),
            pages: Vec::new(),
        }
    }

    fn next(&mut self) -> usize {
        self.at.push(0);
        self.at.len()
    }

    fn object(&mut self, id: usize, body: &str) {
        self.at[id - 1] = self.out.len();
        self.out
            .extend(format!("{id} 0 obj\n{body}\nendobj\n").bytes());
    }

    fn stream(&mut self, id: usize, dictionary: &str, data: &[u8]) {
        let packed = compress_to_vec_zlib(data, 6);
        self.at[id - 1] = self.out.len();
        let length = packed.len();
        let head =
            format!("{id} 0 obj\n<<{dictionary} /Filter /FlateDecode /Length {length}>>\nstream\n");
        self.out.extend(head.bytes());
        self.out.extend(packed);
        self.out.extend(b"\nendstream\nendobj\n");
    }

    /// Add a page, called `name` in the reader's list of pages.
    pub fn add(&mut self, page: &Page, name: &str) {
        let mut pictures = Vec::new();
        let drawn = content(page, &mut pictures);
        let images: Vec<usize> = pictures.iter().map(|p| self.picture(p)).collect();
        let content = self.next();
        self.stream(content, "", drawn.as_bytes());
        let mut named = String::new();
        for (i, id) in images.iter().enumerate() {
            let _ = write!(named, "/I{i} {id} 0 R ");
        }
        let [w, h] = page.size.map(|mm| mm * PER_MM);
        let id = self.next();
        self.object(
            id,
            &format!(
                "<</Type /Page /Parent {PAGES} 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Contents {content} 0 R /Resources <</Font <</F1 {REGULAR} 0 R /F2 {BOLD} 0 R>> /XObject <<{named}>>>>>>"
            ),
        );
        self.pages.push((id, name.into()));
    }

    fn picture(&mut self, picture: &Picture) -> usize {
        let id = self.next();
        let mut palette = String::new();
        for byte in picture.palette.iter().flatten() {
            let _ = write!(palette, "{byte:02x}");
        }
        let dictionary = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8 /ColorSpace [/Indexed /DeviceRGB {} <{palette}>]",
            picture.width,
            picture.height,
            picture.palette.len().max(1) - 1,
        );
        self.stream(id, &dictionary, &picture.pixels);
        id
    }

    pub fn finish(mut self) -> Vec<u8> {
        let pages = std::mem::take(&mut self.pages);
        let entries: Vec<usize> = pages.iter().map(|_| self.next()).collect();
        for (i, (page, name)) in pages.iter().enumerate() {
            let mut entry = format!(
                "<</Title {} /Parent {OUTLINE} 0 R /Dest [{page} 0 R /Fit]",
                unicode(name)
            );
            if i > 0 {
                let _ = write!(entry, " /Prev {} 0 R", entries[i - 1]);
            }
            if let Some(next) = entries.get(i + 1) {
                let _ = write!(entry, " /Next {next} 0 R");
            }
            self.object(entries[i], &format!("{entry}>>"));
        }
        let ends = entries.first().zip(entries.last());
        let ends = ends.map_or(String::new(), |(a, b)| {
            format!(" /First {a} 0 R /Last {b} 0 R /Count {}", entries.len())
        });
        self.object(OUTLINE, &format!("<</Type /Outlines{ends}>>"));
        let kids: Vec<String> = pages.iter().map(|(id, _)| format!("{id} 0 R")).collect();
        self.object(
            PAGES,
            &format!(
                "<</Type /Pages /Kids [{}] /Count {}>>",
                kids.join(" "),
                kids.len()
            ),
        );
        for (id, name) in [(REGULAR, "Helvetica"), (BOLD, "Helvetica-Bold")] {
            self.object(
                id,
                &format!(
                    "<</Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding>>"
                ),
            );
        }
        let title = format!("<</Title {} /Producer (Basil)>>", unicode(&self.title));
        self.object(TITLE, &title);
        self.object(
            CATALOG,
            &format!(
                "<</Type /Catalog /Pages {PAGES} 0 R /Outlines {OUTLINE} 0 R /PageMode /UseOutlines /ViewerPreferences <</DisplayDocTitle true>>>>"
            ),
        );
        let start = self.out.len();
        let count = self.at.len() + 1;
        let mut end = format!("xref\n0 {count}\n0000000000 65535 f \n");
        for at in &self.at {
            let _ = writeln!(end, "{at:010} 00000 n ");
        }
        let _ = write!(
            end,
            "trailer\n<</Size {count} /Root {CATALOG} 0 R /Info {TITLE} 0 R>>\nstartxref\n{start}\n%%EOF\n"
        );
        self.out.extend(end.bytes());
        self.out
    }
}

/// The drawing instructions for a page, in millimeters down from its top left.
fn content<'a>(page: &'a Page, pictures: &mut Vec<&'a Picture>) -> String {
    let mut out = format!(
        "{PER_MM:.6} 0 0 {:.6} 0 {:.3} cm\n",
        -PER_MM,
        page.size[1] * PER_MM
    );
    for item in &page.items {
        // Writing to a String can't fail.
        let _ = item_to(&mut out, item, pictures, page.size);
    }
    out
}

fn item_to<'a>(
    out: &mut String,
    item: &'a Item,
    pictures: &mut Vec<&'a Picture>,
    page: [f64; 2],
) -> std::fmt::Result {
    match item {
        Item::Shape { loops, look } => {
            if let Some(fill) = look.fill {
                color(out, fill, "rg")?;
                path(out, loops, true)?;
                out.push_str("f\n");
            }
            if let Some(hatch) = &look.hatch {
                out.push_str("q\n");
                path(out, loops, true)?;
                out.push_str("W n\n");
                pen(out, &hatch.pen)?;
                path(out, &hatch_lines(loops, hatch, page), false)?;
                out.push_str("S\nQ\n");
            }
            if let Some(p) = &look.pen {
                pen(out, p)?;
                path(out, loops, true)?;
                out.push_str("S\n");
            }
        }
        Item::Lines { lines, pen: p } => {
            pen(out, p)?;
            path(out, lines, false)?;
            out.push_str("S\n");
        }
        Item::Text(t) if t.text.is_empty() => {}
        Item::Text(t) => {
            let wide = width(&t.text, t.size, t.bold);
            let back = match t.align {
                Align::Left => 0.0,
                Align::Middle => wide * 0.5,
                Align::Right => wide,
            };
            let [x, y] = t.at;
            // The page is drawn upside down, so text is turned back over.
            let place = if t.upwards {
                format!("0 -1 -1 0 {x:.3} {:.3}", y + back)
            } else {
                format!("1 0 0 -1 {:.3} {y:.3}", x - back)
            };
            color(out, t.color, "rg")?;
            let font = if t.bold { "F2" } else { "F1" };
            writeln!(
                out,
                "BT /{font} {:.3} Tf {place} Tm <{}> Tj ET",
                t.size,
                letters(&t.text)
            )?;
        }
        Item::Picture {
            at: [x, y],
            size: [w, h],
            picture,
        } => {
            writeln!(
                out,
                "q {w:.3} 0 0 {:.3} {x:.3} {:.3} cm /I{} Do Q",
                -h,
                y + h,
                pictures.len()
            )?;
            pictures.push(picture);
        }
        Item::Clip {
            at: [x, y],
            size: [w, h],
        } => writeln!(out, "q {x:.3} {y:.3} {w:.3} {h:.3} re W n")?,
        Item::Unclip => out.push_str("Q\n"),
    }
    Ok(())
}

fn color(out: &mut String, rgb: Rgb, set: &str) -> std::fmt::Result {
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    writeln!(out, "{r:.3} {g:.3} {b:.3} {set}")
}

fn pen(out: &mut String, p: &Pen) -> std::fmt::Result {
    color(out, p.color, "RG")?;
    let dash: Vec<String> = p.dash.iter().map(f64::to_string).collect();
    writeln!(out, "{:.3} w [{}] 0 d", p.width, dash.join(" "))
}

fn path(out: &mut String, lines: &[Vec<At>], closed: bool) -> std::fmt::Result {
    for line in lines {
        for (i, [x, y]) in line.iter().enumerate() {
            let step = if i == 0 { 'm' } else { 'l' };
            write!(out, "{x:.3} {y:.3} {step} ")?;
        }
        if closed {
            out.push_str("h ");
        }
    }
    Ok(())
}

/// The byte for a letter in the encoding the fonts use (Windows-1252), if it has one.
fn byte(c: char) -> Option<u8> {
    Some(match c {
        ' '..='~' | '\u{a0}'..='ÿ' => c as u8,
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '‰' => 0x89,
        'Š' => 0x8a,
        '‹' => 0x8b,
        'Œ' => 0x8c,
        'Ž' => 0x8e,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '™' => 0x99,
        'š' => 0x9a,
        '›' => 0x9b,
        'œ' => 0x9c,
        'ž' => 0x9e,
        'Ÿ' => 0x9f,
        _ => return None,
    })
}

/// Whether a PDF can show every letter of `text`. It shows a question mark for the others.
pub fn can_write(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || byte(c).is_some())
}

fn letters(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "{:02x}", byte(c).unwrap_or(b'?'));
        out
    })
}

/// Text for the reader's own window, which takes any letter.
fn unicode(text: &str) -> String {
    let mut out = String::from("<feff");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04x}");
    }
    out.push('>');
    out
}
