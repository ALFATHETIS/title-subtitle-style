//! The game's own fonts: the font library movie (`DefineFont3` tags) the UI store hands over at
//! start, caught at the UI's movie loader and kept in memory.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};


const DEFINE_FONT_3: u16 = 75;
const END: u16 = 0;
/// The UI's movie address builder (`+0x1a30040`, game 1.0.2.1) and its first bytes.
pub const LOADER_RVA: usize = 0x01A3_0040;
pub const LOADER_HEAD: [u8; 11] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40];
/// The font library is the one movie handed over between these sizes (0.9 MB in 1.0.2.1).
const SMALLEST_FONT_MOVIE: usize = 256 << 10;
const LARGEST_FONT_MOVIE: usize = 16 << 20;

/// `memory:$<hex address>,<decimal length>,...` -> `(address, length)`.
pub fn parse_answer(text: &str) -> Option<(usize, usize)> {
    let (fields, _) = text.strip_prefix("memory:$")?.split_once(':')?;
    let mut f = fields.split(',');
    let address = usize::from_str_radix(f.next()?, 16).ok()?;
    let len = f.next()?.parse().ok()?;
    (address != 0).then_some((address, len))
}

/// Each tag of an uncompressed movie as `(code, body)`, stopping at `End` or a broken tag.
pub fn tags(movie: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let ok = matches!(movie.get(..3), Some(b"GFX") | Some(b"FWS")) && movie.len() > 8;
    let bits = movie.get(8).map_or(0, |b| usize::from(b >> 3));
    let mut at = if ok { 8 + (5 + 4 * bits).div_ceil(8) + 4 } else { movie.len() };
    std::iter::from_fn(move || {
        let head = u16::from_le_bytes(movie.get(at..at + 2)?.try_into().ok()?);
        let code = head >> 6;
        let (body, len) = if head & 0x3F == 0x3F {
            (at + 6, u32::from_le_bytes(movie.get(at + 2..at + 6)?.try_into().ok()?) as usize)
        } else {
            (at + 2, usize::from(head & 0x3F))
        };
        let end = body.checked_add(len)?;
        if code == END || end > movie.len() {
            return None;
        }
        at = end;
        Some((code, &movie[body..end]))
    })
}

/// The name of each `DefineFont3` face, in movie order.
pub fn face_names(movie: &[u8]) -> Vec<String> {
    tags(movie)
        .filter(|(code, _)| *code == DEFINE_FONT_3)
        .filter_map(|(_, tag)| {
            let n = usize::from(*tag.get(4)?);
            Some(String::from_utf8_lossy(tag.get(5..5 + n)?).trim_end_matches('\0').to_owned())
        })
        .collect()
}


/// DefineFont3 coordinates: 1024 units per em, in twentieths.
const EM_UNITS: f32 = 20480.0;
/// Segments a quadratic curve is flattened into.
const CURVE_STEPS: usize = 4;

/// One glyph in em units (y down, baseline at 0), its contours closed implicitly.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub contours: Vec<Vec<[f32; 2]>>,
    pub advance: f32,
}

pub struct Font {
    name: String,
    glyphs: std::collections::HashMap<char, Glyph>,
}

impl Font {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        self.glyphs.get(&c)
    }
}

struct BitReader<'a> {
    bytes: &'a [u8],
    bit: usize,
}

impl BitReader<'_> {
    fn unsigned(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = *self.bytes.get(self.bit / 8)?;
            value = (value << 1) | u32::from((byte >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }
        Some(value)
    }

    fn signed(&mut self, count: u32) -> Option<i32> {
        let v = self.unsigned(count)?;
        Some(if count > 0 && v & (1 << (count - 1)) != 0 { (i64::from(v) - (1i64 << count)) as i32 } else { v as i32 })
    }
}

/// A DefineFont3 glyph shape as closed polylines in font units.
fn shape(bytes: &[u8]) -> Option<Vec<Vec<[f32; 2]>>> {
    let mut b = BitReader { bytes, bit: 0 };
    let fill_bits = b.unsigned(4)?;
    let line_bits = b.unsigned(4)?;
    let mut contours: Vec<Vec<[f32; 2]>> = Vec::new();
    let (mut x, mut y) = (0i32, 0i32);
    let p = |x: i32, y: i32| [x as f32, y as f32];
    loop {
        if b.unsigned(1)? == 0 {
            let flags = b.unsigned(5)?;
            if flags == 0 {
                break;
            }
            if flags & 1 != 0 {
                let n = b.unsigned(5)?;
                x = b.signed(n)?;
                y = b.signed(n)?;
                contours.push(vec![p(x, y)]);
            }
            if flags & 2 != 0 {
                b.unsigned(fill_bits)?;
            }
            if flags & 4 != 0 {
                b.unsigned(fill_bits)?;
            }
            if flags & 8 != 0 {
                b.unsigned(line_bits)?;
            }
            if flags & 16 != 0 {
                return None;
            }
            continue;
        }
        if contours.is_empty() {
            contours.push(vec![p(x, y)]);
        }
        let current = contours.last_mut()?;
        if b.unsigned(1)? == 1 {
            let n = b.unsigned(4)? + 2;
            let (dx, dy) = if b.unsigned(1)? == 1 {
                (b.signed(n)?, b.signed(n)?)
            } else if b.unsigned(1)? == 1 {
                (0, b.signed(n)?)
            } else {
                (b.signed(n)?, 0)
            };
            x += dx;
            y += dy;
            current.push(p(x, y));
        } else {
            let n = b.unsigned(4)? + 2;
            let (cx, cy) = (x + b.signed(n)?, y + b.signed(n)?);
            let (ax, ay) = (cx + b.signed(n)?, cy + b.signed(n)?);
            let (sx, sy) = (x as f32, y as f32);
            for i in 1..=CURVE_STEPS {
                let t = i as f32 / CURVE_STEPS as f32;
                let u = 1.0 - t;
                current.push([
                    u * u * sx + 2.0 * u * t * cx as f32 + t * t * ax as f32,
                    u * u * sy + 2.0 * u * t * cy as f32 + t * t * ay as f32,
                ]);
            }
            x = ax;
            y = ay;
        }
    }
    for c in &mut contours {
        if c.len() > 1 && c.first() == c.last() {
            c.pop();
        }
    }
    contours.retain(|c| c.len() >= 3);
    Some(contours)
}

fn font(tag: &[u8]) -> Option<Font> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(tag.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(tag.get(at..at + 4)?.try_into().ok()?));
    let flags = *tag.get(2)?;
    let name_len = usize::from(*tag.get(4)?);
    let name = String::from_utf8_lossy(tag.get(5..5 + name_len)?).trim_end_matches('\0').to_owned();
    let mut at = 5 + name_len;
    let count = usize::from(u16_at(at)?);
    at += 2;
    let table = at;
    let wide_offsets = flags & 0x08 != 0;
    let wide_codes = flags & 0x04 != 0;
    let offset = |i: usize| -> Option<usize> {
        if wide_offsets { Some(u32_at(table + 4 * i)? as usize) } else { Some(usize::from(u16_at(table + 2 * i)?)) }
    };
    let mut glyphs = std::collections::HashMap::new();
    if count == 0 {
        return Some(Font { name, glyphs });
    }
    let code_table = table + offset(count)?;
    let layout = code_table + count * if wide_codes { 2 } else { 1 };
    for i in 0..count {
        let code = if wide_codes { u32::from(u16_at(code_table + 2 * i)?) } else { u32::from(*tag.get(code_table + i)?) };
        let advance = if flags & 0x80 != 0 { f32::from(u16_at(layout + 6 + 2 * i)? as i16) } else { EM_UNITS * 0.6 };
        let Some(c) = char::from_u32(code) else { continue };
        let start = table + offset(i)?;
        let Some(contours) = shape(tag.get(start..)?) else { continue };
        let contours = contours.into_iter().map(|k| k.into_iter().map(|[x, y]| [x / EM_UNITS, y / EM_UNITS]).collect()).collect();
        glyphs.insert(c, Glyph { contours, advance: advance / EM_UNITS });
    }
    Some(Font { name, glyphs })
}

/// Every DefineFont3 face of a movie.
pub fn parse_fonts(movie: &[u8]) -> Vec<Font> {
    tags(movie).filter(|(code, _)| *code == DEFINE_FONT_3).filter_map(|(_, tag)| font(tag)).collect()
}

static MOVIE: OnceLock<Box<[u8]>> = OnceLock::new();
/// The game's movie address builder, as it was: written by the host's hook before it goes live.
pub static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

/// The game's font library, once the game has loaded it.
pub fn library() -> Option<&'static [u8]> {
    MOVIE.get().map(|m| &m[..])
}

/// Keeps `bytes` as the font library if it is one (a movie of plausible size with font faces).
pub fn keep_library(bytes: &[u8]) -> bool {
    if MOVIE.get().is_some() || !(SMALLEST_FONT_MOVIE < bytes.len() && bytes.len() <= LARGEST_FONT_MOVIE) {
        return false;
    }
    if face_names(bytes).is_empty() {
        return false;
    }
    MOVIE.set(bytes.into()).is_ok()
}

#[repr(C)]
pub struct Location {
    kind: u32,
    name: usize,
}

/// A UI runtime string: a tagged pointer to a block whose text starts 12 bytes in.
unsafe fn ui_text(string: usize) -> Option<String> {
    let block = string & !3;
    if block < 0x10000 {
        return None;
    }
    let from = (block + 12) as *const u8;
    let mut bytes = Vec::new();
    for i in 0..512 {
        // SAFETY: NUL-terminated text, read up to its NUL.
        let b = unsafe { from.add(i).read() };
        if b == 0 {
            return String::from_utf8(bytes).ok();
        }
        bytes.push(b);
    }
    None
}

type BuildAddress = unsafe extern "win64" fn(usize, *mut usize, *const Location);

/// Detour for the game's movie address builder (RVA [`LOADER_RVA`]): runs it, then keeps the font
/// library the first time the game hands one over in memory. The host stores the original in
/// [`ORIGINAL`] before the hook goes live.
///
/// # Safety
/// Called only by the game in place of the builder, with the builder's own arguments.
pub unsafe extern "win64" fn build_address(this: usize, out: *mut usize, location: *const Location) {
    // SAFETY: the trampoline to the game's own function, with its own arguments.
    unsafe {
        let original: BuildAddress = std::mem::transmute(ORIGINAL.load(Ordering::Acquire));
        original(this, out, location);
    }
    if MOVIE.get().is_some() || out.is_null() || location.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the caller's request record and answer string, live for this call.
        let (kind, answer) = unsafe { ((*location).kind, ui_text(out.read())) };
        let Some((address, len)) = answer.as_deref().and_then(parse_answer) else { return };
        if kind != 0 || !(SMALLEST_FONT_MOVIE < len && len <= LARGEST_FONT_MOVIE) || address < 0x10000 {
            return;
        }
        // SAFETY: the store has just read the movie into the bytes the answer names.
        let bytes = unsafe { std::slice::from_raw_parts(address as *const u8, len) };
        keep_library(bytes);
    });
}

#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) use super::tests::{movie, square_font};
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A movie header (`GFX`, version, length, empty RECT, rate, frames) and the given tags.
    pub(crate) fn movie(tags: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut m = b"GFX\x0a\0\0\0\0".to_vec();
        m.extend([0x00, 0, 0x18, 1, 0]); // 1-byte RECT (nbits 0), rate, frame count
        for (code, body) in tags {
            m.extend((code << 6 | 0x3F).to_le_bytes());
            m.extend((body.len() as u32).to_le_bytes());
            m.extend(body);
        }
        m.extend([0, 0]);
        let len = m.len() as u32;
        m[4..8].copy_from_slice(&len.to_le_bytes());
        m
    }

    fn font_tag(name: &str) -> Vec<u8> {
        let mut t = vec![1, 0, 0x00, 0, name.len() as u8];
        t.extend(name.as_bytes());
        t.extend([0, 0]); // no glyphs
        t
    }

    struct Bits(Vec<u8>, usize);
    impl Bits {
        fn put(&mut self, n: u32, v: i64) {
            for i in (0..n).rev() {
                if self.1 % 8 == 0 {
                    self.0.push(0);
                }
                if (v >> i) & 1 == 1 {
                    *self.0.last_mut().unwrap() |= 0x80 >> (self.1 % 8);
                }
                self.1 += 1;
            }
        }
    }

    /// A square from (0,0) to (10240,10240) in font units (half an em).
    fn square_shape() -> Vec<u8> {
        let mut b = Bits(Vec::new(), 0);
        b.put(4, 1); // fill bits
        b.put(4, 0); // line bits
        b.put(1, 0); // style change
        b.put(5, 0b00011); // move to, fill style 0
        b.put(5, 1); // move bits
        b.put(1, 0);
        b.put(1, 0);
        b.put(1, 1); // fill style 0 = 1
        for (vertical, d) in [(false, 10240), (true, 10240), (false, -10240), (true, -10240)] {
            b.put(1, 1); // edge
            b.put(1, 1); // straight
            b.put(4, 13); // 15 bits
            b.put(1, 0); // not general
            b.put(1, vertical as i64);
            b.put(15, d);
        }
        b.put(6, 0); // end of shape
        b.0
    }

    pub(crate) fn square_font(name: &str) -> Vec<u8> {
        let shape = square_shape();
        let mut t = vec![1, 0, 0x80 | 0x04, 0, name.len() as u8]; // layout, wide codes
        t.extend(name.as_bytes());
        t.extend(1u16.to_le_bytes()); // one glyph
        t.extend(4u16.to_le_bytes()); // offset of shape 0 from the table
        t.extend((4 + shape.len() as u16).to_le_bytes()); // code table offset
        t.extend(&shape);
        t.extend(u16::from(b'A').to_le_bytes());
        t.extend([0, 0, 0, 0, 0, 0]); // ascent, descent, leading
        t.extend(10240i16.to_le_bytes()); // advance
        t
    }

    #[test]
    fn a_square_glyph_reads_as_one_four_point_contour() {
        let fonts = parse_fonts(&movie(&[(75, square_font("sq"))]));
        assert_eq!(fonts.len(), 1);
        assert_eq!(fonts[0].name(), "sq");
        let g = fonts[0].glyph('A').expect("glyph A");
        assert_eq!(g.contours, vec![vec![[0.0, 0.0], [0.5, 0.0], [0.5, 0.5], [0.0, 0.5]]]);
        assert_eq!(g.advance, 0.5);
    }

    #[test]
    fn a_character_the_font_lacks_has_no_glyph() {
        let fonts = parse_fonts(&movie(&[(75, square_font("sq"))]));
        assert!(fonts[0].glyph('Z').is_none());
    }

    #[test]
    fn the_store_answer_names_address_and_length() {
        assert_eq!(parse_answer("memory:$00000001234ABCD0,300000,0:font"), Some((0x1_234A_BCD0, 300_000)));
    }

    #[test]
    fn other_answers_are_not_memory() {
        assert_eq!(parse_answer("file:ui/hud.gfx"), None);
    }

    #[test]
    fn face_names_are_listed_in_order() {
        let m = movie(&[(75, font_tag("deco_bold")), (75, font_tag("$font12"))]);
        assert_eq!(face_names(&m), vec!["deco_bold".to_owned(), "$font12".to_owned()]);
    }

    #[test]
    fn a_movie_without_fonts_has_no_faces() {
        assert!(face_names(&movie(&[(1, vec![])])).is_empty());
    }
}
