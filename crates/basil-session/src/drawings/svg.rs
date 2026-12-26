//! A page as SVG, for the screen and for drawing programs.

use super::page::{Align, At, Hatch, Item, Page, Pen, Picture, Rgb};
use std::fmt::Write;

pub fn write(page: &Page) -> String {
    let [w, h] = page.size;
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}mm" height="{h}mm" font-family="Helvetica, Arial, sans-serif" text-rendering="geometricPrecision"><rect width="{w}" height="{h}" fill="white"/>"#
    );
    let mut clips = 0;
    for item in &page.items {
        // Writing to a String can't fail.
        let _ = item_to(&mut out, item, &mut clips, page.size);
    }
    out.push_str("</svg>");
    out
}

fn item_to(out: &mut String, item: &Item, clips: &mut usize, page: [f64; 2]) -> std::fmt::Result {
    match item {
        Item::Shape { loops, look } => {
            let d = path(loops, true);
            if let Some(hatch) = &look.hatch {
                // The fill goes below the lines, and the outline above.
                if let Some(fill) = look.fill {
                    write!(out, r#"<path d="{d}" fill="{}"/>"#, hex(fill))?;
                }
                *clips += 1;
                write!(
                    out,
                    r#"<clipPath id="h{clips}"><path d="{d}"/></clipPath><path clip-path="url(#h{clips})" d="{}" fill="none"{}/>"#,
                    path(&hatch_lines(loops, hatch, page), false),
                    pen(&hatch.pen),
                )?;
                if let Some(p) = &look.pen {
                    write!(out, r#"<path d="{d}" fill="none"{}/>"#, pen(p))?;
                }
            } else {
                let fill = look.fill.map_or("none".into(), hex);
                let line = look.pen.as_ref().map(pen).unwrap_or_default();
                write!(out, r#"<path d="{d}" fill="{fill}"{line}/>"#)?;
            }
        }
        Item::Lines { lines, pen: p } => {
            write!(
                out,
                r#"<path d="{}" fill="none"{}/>"#,
                path(lines, false),
                pen(p)
            )?;
        }
        Item::Text(t) if t.text.is_empty() => {}
        Item::Text(t) => {
            let anchor = match t.align {
                Align::Left => "",
                Align::Middle => r#" text-anchor="middle""#,
                Align::Right => r#" text-anchor="end""#,
            };
            let turn = if t.upwards {
                format!(r#" transform="rotate(-90 {:.2} {:.2})""#, t.at[0], t.at[1])
            } else {
                String::new()
            };
            let weight = if t.bold { r#" font-weight="700""# } else { "" };
            write!(
                out,
                r#"<text x="{:.2}" y="{:.2}" font-size="{:.2}" fill="{}"{weight}{anchor}{turn}>{}</text>"#,
                t.at[0],
                t.at[1],
                t.size,
                hex(t.color),
                escape(&t.text),
            )?;
        }
        Item::Picture {
            at: [x, y],
            size: [w, h],
            picture,
        } => write!(
            out,
            r#"<image x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" href="data:image/png;base64,{}"/>"#,
            base64(&png(picture)),
        )?,
        Item::Clip {
            at: [x, y],
            size: [w, h],
        } => {
            *clips += 1;
            write!(
                out,
                r#"<clipPath id="h{clips}"><rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}"/></clipPath><g clip-path="url(#h{clips})">"#
            )?;
        }
        Item::Unclip => out.push_str("</g>"),
    }
    Ok(())
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML has no way to write the other control characters.
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn pen(p: &Pen) -> String {
    let mut out = format!(
        r#" stroke="{}" stroke-width="{:.3}""#,
        hex(p.color),
        p.width
    );
    if !p.dash.is_empty() {
        let dash: Vec<String> = p.dash.iter().map(f64::to_string).collect();
        let _ = write!(out, r#" stroke-dasharray="{}""#, dash.join(" "));
    }
    out
}

fn path(lines: &[Vec<At>], closed: bool) -> String {
    let mut d = String::new();
    for line in lines {
        for (i, [x, y]) in line.iter().enumerate() {
            let step = if i == 0 { 'M' } else { 'L' };
            let _ = write!(d, "{step}{x:.2} {y:.2}");
        }
        if closed {
            d.push('Z');
        }
    }
    d
}

/// The lines of a hatch across the box around `loops`, to be clipped to them. They are at the
/// same places on the whole page, so shapes side by side look like one. There are none off the
/// page (its width and height), however far a shape goes on.
pub fn hatch_lines(loops: &[Vec<At>], hatch: &Hatch, page: [f64; 2]) -> Vec<Vec<At>> {
    let points = || loops.iter().flatten();
    let range = |i: usize| {
        let (low, high) = points().fold((f64::INFINITY, f64::NEG_INFINITY), |r, p| {
            (r.0.min(p[i]), r.1.max(p[i]))
        });
        (low.max(0.0), high.min(page[i]))
    };
    let ((left, right), (top, bottom)) = (range(0), range(1));
    if left > right || top > bottom {
        return Vec::new();
    }
    // Lines at 45°: x + y is the same all along one, or x - y if it leans back.
    let step = hatch.gap * std::f64::consts::SQRT_2;
    let (low, high) = if hatch.back {
        (left - bottom, right - top)
    } else {
        (left + top, right + bottom)
    };
    let first = (low / step).ceil() as i64;
    let last = (high / step).floor() as i64;
    let line = |i: i64| {
        let k = i as f64 * step;
        if hatch.back {
            vec![[k + top, top], [k + bottom, bottom]]
        } else {
            vec![[k - top, top], [k - bottom, bottom]]
        }
    };
    (first..=last).map(line).collect()
}

/// A picture as a PNG file with a palette.
fn png(picture: &Picture) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        let start = out.len() + 4;
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(kind);
        out.extend(data);
        let check = crc(&out[start..]);
        out.extend(check.to_be_bytes());
    };
    let mut header = Vec::with_capacity(13);
    header.extend((picture.width as u32).to_be_bytes());
    header.extend((picture.height as u32).to_be_bytes());
    // Eight bits a pixel, each an index into a palette.
    header.extend([8, 3, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"PLTE", &picture.palette.concat());
    // Each row starts with a zero: it isn't filtered.
    let mut rows = Vec::with_capacity(picture.pixels.len() + picture.height);
    for row in picture.pixels.chunks(picture.width.max(1)) {
        rows.push(0);
        rows.extend(row);
    }
    chunk(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 6),
    );
    chunk(b"IEND", &[]);
    out
}

/// The checksum PNG puts after each chunk (CRC-32).
fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc: u32, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |c, _| {
            if c & 1 == 1 {
                (c >> 1) ^ 0xedb8_8320
            } else {
                c >> 1
            }
        })
    })
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let bits = (0..3).fold(0u32, |bits, i| {
            bits << 8 | u32::from(three.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            if i <= three.len() {
                let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
                out.push(char::from(letter));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_png_files() {
        let picture = Picture {
            width: 3,
            height: 2,
            palette: vec![[255, 255, 255], [10, 20, 30]],
            pixels: vec![0, 1, 0, 1, 1, 0],
        };
        let file = png(&picture);
        let decoder = png::Decoder::new(std::io::Cursor::new(&file));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(&pixels[..6], &picture.pixels[..]);
        assert_eq!(base64(b"Basil"), "QmFzaWw=");
        assert_eq!(base64(b"Basils"), "QmFzaWxz");
    }
}
