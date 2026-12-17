// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video-editor` (docs/VIDEO.md, "Overlays"): a title's picture, drawn as the phone's `TitleRenderer` draws
//! it. Its words in Inter Display (vendored in `assets/fonts`, OFL-1.1; the phone uses its system font, San
//! Francisco, which Inter is close to in shape and in its lines' height), bold where it asks, as high as its size
//! says of the frame's height, in the frame's own pixels; wrapped at nine tenths of the frame's width less its
//! padding, `\n` between lines, each line aligned leading, centred or trailing in the block of words; with padding
//! around (0.45 × the font with a box, 0.15 × without) and, where it has one, a box behind: black at 55 %, its
//! corners rounded by 0.6 × the padding. Drawn in sRGB, the words over the box as Core Graphics lays them (in its
//! encoded values), then made linear Rec. 2020 light with its white at the reference white, as a picture's is, and
//! its colour premultiplied by its coverage, for `VideoPass::over_premultiplied`.

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use rustybuzz::{Face, UnicodeBuffer};
use tonality_color::mat;
use tonality_engine::RgbaF32;
use tonality_video::overlay::Title;

const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/InterDisplay-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../../assets/fonts/InterDisplay-Bold.ttf");

/// The box behind the words: how opaque its black is.
const BOX_OPACITY: f32 = 0.55;

/// A title's words laid out for a frame: where each line's glyphs go, and the picture's size.
#[derive(Debug)]
pub struct Layout {
    /// The picture's size in the frame's pixels: the block of words and its padding (as the phone sizes it, cut to
    /// whole pixels).
    pub width: u32,
    pub height: u32,
    /// The font's size in pixels (its em).
    pub font: f64,
    /// The room around the words, in pixels.
    pub pad: f64,
    /// The block of words: as wide as its widest line, as high as its lines (each rounded up to a pixel).
    pub block: [f64; 2],
    /// One line's height: the font's ascent, descent and gap.
    pub line_height: f64,
    pub lines: Vec<Line>,
    bold: bool,
    ascent: f64,
}

/// A line of a title: its glyphs, each at its pen position from the line's start (in pixels, x right and y down
/// from the baseline), and how wide it is, its trailing spaces left out.
#[derive(Debug)]
pub struct Line {
    pub text: String,
    pub glyphs: Vec<(u16, [f64; 2])>,
    pub width: f64,
}

fn face(bold: bool) -> Face<'static> {
    Face::from_slice(if bold { BOLD } else { REGULAR }, 0).expect("the vendored font reads")
}

/// `text` shaped (kerned and with its ligatures, as Core Text shapes it) at `scale` pixels to a font unit: its
/// glyphs at their pen positions, and its advance.
fn shape(face: &Face, text: &str, scale: f64) -> (Vec<(u16, [f64; 2])>, f64) {
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let shaped = rustybuzz::shape(face, &[], buffer);
    let mut pen = 0.0;
    let glyphs = shaped
        .glyph_infos()
        .iter()
        .zip(shaped.glyph_positions())
        .map(|(info, p)| {
            let at = [
                pen + f64::from(p.x_offset) * scale,
                -f64::from(p.y_offset) * scale,
            ];
            pen += f64::from(p.x_advance) * scale;
            (info.glyph_id as u16, at)
        })
        .collect();
    (glyphs, pen)
}

/// How wide `text` is set, its trailing spaces left out (as a line's width is measured and aligned).
fn width(face: &Face, text: &str, scale: f64) -> f64 {
    shape(face, text.trim_end(), scale).1
}

/// A paragraph broken into lines no wider than `most`, as Core Text breaks by words: at each place Unicode lets a
/// line break (`unicode_linebreak`, UAX #14), the last one whose line still fits; a word wider than a line alone
/// broken between its characters. The byte ranges of its lines; an empty paragraph is one empty line.
fn wrap(face: &Face, paragraph: &str, most: f64, scale: f64) -> Vec<(usize, usize)> {
    let fits = |from: usize, to: usize| width(face, &paragraph[from..to], scale) <= most + 1e-6;
    let mut lines = Vec::new();
    let (mut start, mut end) = (0, 0);
    for (at, _) in unicode_linebreak::linebreaks(paragraph) {
        if fits(start, at) {
            end = at;
            continue;
        }
        if end > start {
            lines.push((start, end));
            start = end;
            if fits(start, at) {
                end = at;
                continue;
            }
        }
        // A word wider than a line: as many of its characters as fit (one at least), again and again.
        while !fits(start, at) {
            let mut cut = paragraph[start..at]
                .char_indices()
                .map(|(i, c)| start + i + c.len_utf8())
                .take_while(|&to| fits(start, to))
                .last()
                .unwrap_or(0);
            if cut <= start {
                cut = start + paragraph[start..].chars().next().map_or(1, char::len_utf8);
            }
            lines.push((start, cut));
            start = cut;
        }
        end = at;
    }
    if end > start || lines.is_empty() {
        lines.push((start, end.max(start)));
    }
    lines
}

/// `t` laid out for a frame `frame` pixels wide and high, as the phone's `TitleRenderer.layout` lays it.
pub fn layout(t: &Title, frame: [u32; 2]) -> Layout {
    let [fw, fh] = frame.map(f64::from);
    let size = if t.size.is_finite() { t.size } else { 0.06 };
    let font = (size.clamp(0.01, 0.5) * fh).max(4.0);
    let face = face(t.bold);
    let scale = font / f64::from(face.units_per_em());
    let ascent = f64::from(face.ascender()) * scale;
    let line_height = f64::from(face.ascender() - face.descender() + face.line_gap()) * scale;
    let pad = font * if t.boxed { 0.45 } else { 0.15 };
    let most = (fw * 0.9 - 2.0 * pad).max(font);
    // An empty title is a space, as the phone draws it: one line, as high as one.
    let text = if t.text.is_empty() { " " } else { &t.text };
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        for (from, to) in wrap(&face, paragraph, most, scale) {
            let words = paragraph[from..to].trim_end();
            let (glyphs, width) = shape(&face, words, scale);
            lines.push(Line {
                text: words.to_string(),
                glyphs,
                width,
            });
        }
    }
    let widest = lines.iter().map(|l| l.width).fold(0.0, f64::max);
    let block = [widest.ceil(), (lines.len() as f64 * line_height).ceil()];
    Layout {
        width: (block[0] + 2.0 * pad) as u32,
        height: (block[1] + 2.0 * pad) as u32,
        font,
        pad,
        block,
        line_height,
        lines,
        bold: t.bold,
        ascent,
    }
}

/// A glyph's outline into the rasteriser: font units (y up) to the canvas's pixels (y down) from `origin`.
struct Pen<'a> {
    raster: &'a mut ab_glyph_rasterizer::Rasterizer,
    origin: [f64; 2],
    scale: f64,
    start: ab_glyph_rasterizer::Point,
    last: ab_glyph_rasterizer::Point,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> ab_glyph_rasterizer::Point {
        ab_glyph_rasterizer::point(
            (self.origin[0] + f64::from(x) * self.scale) as f32,
            (self.origin[1] - f64::from(y) * self.scale) as f32,
        )
    }
}

impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.at(x, y);
        self.last = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.raster.draw_line(self.last, p);
        self.last = p;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, p) = (self.at(x1, y1), self.at(x, y));
        self.raster.draw_quad(self.last, c, p);
        self.last = p;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1, c2, p) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.raster.draw_cubic(self.last, c1, c2, p);
        self.last = p;
    }

    fn close(&mut self) {
        if self.last != self.start {
            self.raster.draw_line(self.last, self.start);
        }
        self.last = self.start;
    }
}

/// How much of the pixel whose centre is `p` a rectangle `size` wide and high from the origin, its corners rounded
/// by `radius`, covers (0 to 1, its edge softened over a pixel).
fn rounded_cover(p: [f64; 2], size: [f64; 2], radius: f64) -> f64 {
    let r = radius.min(size[0] / 2.0).min(size[1] / 2.0).max(0.0);
    // The distance outside the rectangle shrunk by `r`, less `r`: negative inside.
    let q = [0, 1].map(|i| (p[i] - size[i] / 2.0).abs() - (size[i] / 2.0 - r));
    let outside = q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - r;
    (0.5 - outside).clamp(0.0, 1.0)
}

/// `t`'s colour, `#rrggbb`, as sRGB from 0 to 1; white where it can't be read (as the phone reads it).
pub fn colour(t: &Title) -> [f32; 3] {
    let hex = t.colour.strip_prefix('#').unwrap_or(&t.colour);
    match u32::from_str_radix(hex, 16) {
        Ok(v) if hex.len() == 6 => [v >> 16, v >> 8, v].map(|c| (c & 0xff) as f32 / 255.0),
        _ => [1.0; 3],
    }
}

/// `t` drawn for a frame `frame` pixels wide and high, as the phone draws it in sRGB: each pixel its encoded colour
/// premultiplied by its coverage, and the coverage (the box under the words, the words over it, "source over" in
/// sRGB's encoded values, as Core Graphics draws into an sRGB context).
pub fn draw_srgb(t: &Title, frame: [u32; 2]) -> RgbaF32 {
    let l = layout(t, frame);
    let (w, h) = (l.width as usize, l.height as usize);
    let face = face(l.bold);
    let scale = l.font / f64::from(face.units_per_em());
    // The words drawn on a canvas with room around the picture, so a glyph past its edge is cut, not wrapped
    // onto the next row; the canvas's origin is the picture's at `margin`.
    let margin = l.font.ceil() + 2.0;
    let m = margin as usize;
    let mut raster = ab_glyph_rasterizer::Rasterizer::new(w + 2 * m, h + 2 * m);
    // The block of words in the picture: from the padding at its left, and its top as Core Graphics puts it (the
    // block drawn up from the padding at the bottom, the picture cut to whole pixels at its top).
    let top = f64::from(l.height) - l.pad - l.block[1];
    let shift = match t.align.as_str() {
        "leading" => 0.0,
        "trailing" => 1.0,
        _ => 0.5,
    };
    for (i, line) in l.lines.iter().enumerate() {
        let x = margin + l.pad + (l.block[0] - line.width) * shift;
        let baseline = margin + top + i as f64 * l.line_height + l.ascent;
        for &(glyph, at) in &line.glyphs {
            let mut pen = Pen {
                raster: &mut raster,
                origin: [x + at[0], baseline + at[1]],
                scale,
                start: ab_glyph_rasterizer::point(0.0, 0.0),
                last: ab_glyph_rasterizer::point(0.0, 0.0),
            };
            face.outline_glyph(GlyphId(glyph), &mut pen);
        }
    }
    let mut words = vec![0f32; w * h];
    let canvas = w + 2 * m;
    raster.for_each_pixel(|i, a| {
        let (x, y) = (i % canvas, i / canvas);
        if (m..m + w).contains(&x) && (m..m + h).contains(&y) {
            // The rasteriser's running sum leaves a trace of rounding where nothing is drawn: snapped to
            // nothing and to all within half a level in 255, as an 8-bit context would hold it.
            words[(y - m) * w + (x - m)] = match a {
                a if a < 1.0 / 510.0 => 0.0,
                a if a > 1.0 - 1.0 / 510.0 => 1.0,
                a => a,
            };
        }
    });
    let ink = colour(t);
    let radius = l.pad * 0.6;
    let size = [f64::from(l.width), f64::from(l.height)];
    let mut data = vec![0f32; w * h * 4];
    for (i, px) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let under = if t.boxed {
            BOX_OPACITY * rounded_cover([x as f64 + 0.5, y as f64 + 0.5], size, radius) as f32
        } else {
            0.0
        };
        // The words over the box (black, premultiplied: no colour of its own).
        let a = words[i];
        *px = [ink[0] * a, ink[1] * a, ink[2] * a, a + under * (1.0 - a)];
    }
    RgbaF32 {
        width: l.width,
        height: l.height,
        data,
    }
}

/// `t` drawn for a frame `frame` pixels wide and high (`draw_srgb`), in linear Rec. 2020 light, its white the
/// reference white (1.0), as a picture's still is, and premultiplied by its coverage, which it carries: the colour
/// made straight, decoded from sRGB, taken to Rec. 2020's primaries, and weighted by its coverage again.
pub fn draw(t: &Title, frame: [u32; 2]) -> RgbaF32 {
    let mut picture = draw_srgb(t, frame);
    let m = mat::inverse(&mat::REC2020_TO_SRGB).map(|row| row.map(|v| v as f32));
    for px in picture.data.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a <= 0.0 {
            *px = [0.0; 4];
            continue;
        }
        let rgb = [px[0], px[1], px[2]].map(|c| tonality_color::lut::srgb_decode(c / a));
        for (k, row) in m.iter().enumerate() {
            px[k] = (row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2]) * a;
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(text: &str, size: f64, boxed: bool, bold: bool) -> Title {
        Title {
            text: text.into(),
            size,
            boxed,
            bold,
            ..Title::default()
        }
    }

    /// The font's size is the share of the frame's height; the padding 0.45 of it with a box, 0.15 without; the
    /// picture the block of words and its padding, cut to whole pixels; one line as high as the font's ascent,
    /// descent and gap (Inter's, close to San Francisco's 1.19).
    #[test]
    fn a_title_is_its_words_and_its_padding() {
        let frame = [1920, 1080];
        let l = layout(&title("Title", 0.1, false, true), frame);
        assert!((l.font - 108.0).abs() < 1e-9);
        assert!((l.pad - 16.2).abs() < 1e-9);
        assert_eq!(l.lines.len(), 1);
        assert!(
            (1.19..1.23).contains(&(l.line_height / l.font)),
            "a line {} of the font",
            l.line_height / l.font
        );
        assert_eq!(l.block[1], (l.line_height).ceil());
        assert_eq!(l.width, (l.block[0] + 2.0 * l.pad) as u32);
        assert_eq!(l.height, (l.block[1] + 2.0 * l.pad) as u32);
        // "Title" in a bold sans serif is about 2.2 ems wide.
        assert!(
            (1.8..2.8).contains(&(l.block[0] / l.font)),
            "{} ems",
            l.block[0] / l.font
        );
        let boxed = layout(&title("Title", 0.1, true, true), frame);
        assert!((boxed.pad - 48.6).abs() < 1e-9);
        assert_eq!(
            boxed.block, l.block,
            "the box changes the room, not the words"
        );
        assert_eq!(boxed.width, (l.block[0] + 97.2) as u32);
        // Bold is wider than regular.
        assert!(layout(&title("Title", 0.1, false, false), frame).block[0] < l.block[0]);
    }

    /// Lines: `\n` between them; a long line wrapped at 0.9 of the frame's width less the padding, by words, no
    /// line wider than that; a word wider than a line broken between its characters; an empty line kept; an empty
    /// title one line.
    #[test]
    fn a_title_wraps_at_nine_tenths_of_the_frame() {
        let frame = [1280, 720];
        let l = layout(&title("Name\nWhat they do", 0.045, true, true), frame);
        assert_eq!(
            l.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["Name", "What they do"]
        );
        assert_eq!(l.block[1], (2.0 * l.line_height).ceil());
        assert_eq!(
            l.block[0],
            l.lines[1].width.ceil(),
            "as wide as its widest line"
        );

        let words = "the quick brown fox jumps over the lazy dog ".repeat(6);
        let t = title(&words, 0.06, true, false);
        let l = layout(&t, frame);
        let most = 1280.0 * 0.9 - 2.0 * l.pad;
        assert!(l.lines.len() >= 3, "{} lines", l.lines.len());
        for line in &l.lines {
            assert!(line.width <= most + 1e-6, "{} > {most}", line.width);
            assert!(!line.text.starts_with(' ') && !line.text.ends_with(' '));
        }
        // Each line as full as it can be: the next line's first word would not have fitted.
        let face = face(false);
        let scale = l.font / f64::from(face.units_per_em());
        for pair in l.lines.windows(2) {
            let next = pair[1].text.split(' ').next().unwrap();
            let longer = format!("{} {next}", pair[0].text);
            assert!(width(&face, &longer, scale) > most, "{longer:?} would fit");
        }
        // The words all there, in order.
        let back: Vec<&str> = l.lines.iter().flat_map(|l| l.text.split(' ')).collect();
        assert_eq!(back, words.split_whitespace().collect::<Vec<_>>());
        assert!(l.width as f64 <= 1280.0 * 0.9 + 1.0);

        let long = layout(&title(&"W".repeat(80), 0.1, false, false), frame);
        assert!(long.lines.len() > 1);
        assert_eq!(long.lines.iter().map(|l| l.text.len()).sum::<usize>(), 80);
        assert_eq!(
            layout(&title("a\n\nb", 0.06, false, false), frame)
                .lines
                .len(),
            3
        );
        let empty = layout(&title("", 0.06, false, false), frame);
        assert_eq!(empty.lines.len(), 1);
        assert!(empty.height > 0 && empty.width > 0);
    }

    /// The lower third as it comes (0.045, a box, bold, leading) at 1920 × 1080: the box about the size the phone
    /// draws it (its words about 6.5 ems wide in San Francisco Bold, two lines of 1.19 ems).
    #[test]
    fn the_lower_third_is_about_the_phones_size() {
        let t = Title {
            text: "Name\nWhat they do".into(),
            style: "lower-third".into(),
            size: 0.045,
            boxed: true,
            bold: true,
            align: "leading".into(),
            ..Title::default()
        };
        let l = layout(&t, [1920, 1080]);
        let font = 0.045 * 1080.0;
        let pad = 0.45 * font;
        // The phone's: about 6.5 ems by 2.39, plus the padding.
        let phone = [6.5 * font + 2.0 * pad, 2.0 * 1.193 * font + 2.0 * pad];
        let ours = [f64::from(l.width), f64::from(l.height)];
        for i in 0..2 {
            assert!(
                (ours[i] / phone[i] - 1.0).abs() < 0.1,
                "{ours:?} against about {phone:?}"
            );
        }
    }

    /// Drawn: the box black at 55 % all over the picture but its rounded corners; the words' colour where they are,
    /// over the box; the corners cut; without a box, transparent but for the words.
    #[test]
    fn a_title_is_drawn_with_its_box_and_words() {
        let frame = [640, 360];
        let t = Title {
            colour: "#ff8000".into(),
            ..title("Hello", 0.1, true, true)
        };
        let p = draw_srgb(&t, frame);
        let l = layout(&t, frame);
        assert_eq!([p.width, p.height], [l.width, l.height]);
        let at = |x: u32, y: u32| {
            let i = (y * p.width + x) as usize * 4;
            [p.data[i], p.data[i + 1], p.data[i + 2], p.data[i + 3]]
        };
        // In the padding at the left, half way down: the box alone.
        assert_eq!(at(3, p.height / 2), [0.0, 0.0, 0.0, 0.55]);
        // The corner pixel: outside its rounding.
        assert_eq!(at(0, 0)[3], 0.0);
        // Some pixels are the words, fully: orange and opaque.
        let full = p
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[3] > 0.999 && (px[0] - 1.0).abs() < 1e-3 && (px[1] - 0.502).abs() < 1e-2
            })
            .count();
        assert!(full > 200, "{full} pixels of words");

        let bare = draw_srgb(&title("Hello", 0.1, false, true), frame);
        let corner = &bare.data[..4];
        assert_eq!(corner, [0.0; 4]);
        let inked = bare
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0.5)
            .count();
        let all = (bare.width * bare.height) as usize;
        assert!(inked > all / 20 && inked < all / 2, "{inked} of {all}");

        // Linear: white is 1.0, the box's black 0 at 0.55.
        let lin = draw(&title("Hello", 0.1, true, true), frame);
        let px = |x: u32, y: u32| {
            let i = (y * lin.width + x) as usize * 4;
            [
                lin.data[i],
                lin.data[i + 1],
                lin.data[i + 2],
                lin.data[i + 3],
            ]
        };
        assert_eq!(px(3, lin.height / 2), [0.0, 0.0, 0.0, 0.55]);
        let white = lin
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0.999 && p[..3].iter().all(|c| (c - 1.0).abs() < 1e-3))
            .count();
        assert!(white > 200);
    }

    #[test]
    fn a_titles_colour_is_read_or_white() {
        let c = |s: &str| {
            colour(&Title {
                colour: s.into(),
                ..Title::default()
            })
        };
        assert_eq!(c("#ff8000"), [1.0, 128.0 / 255.0, 0.0]);
        assert_eq!(c("00ff00"), [0.0, 1.0, 0.0]);
        assert_eq!(c("#fff"), [1.0; 3]);
        assert_eq!(c("red"), [1.0; 3]);
    }
}
