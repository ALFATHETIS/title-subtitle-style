//! Renders subtitle lines from the game's glyph outlines into an RGBA image: weight by growing or
//! shrinking the letters, outline by growing them further, drawn under the fill.

use crate::font::Font;
use crate::layout::advance;
use crate::style::{Backdrop, Outline, Style, Weight, backdrop_rgba, fill_rgba, outline_em, outline_rgba};

/// Supersampling per axis.
const SS: usize = 3;
/// Line box in em: above and below the baseline, and line to line.
const ASCENT: f32 = 0.9;
const DESCENT: f32 = 0.5;
const LINE: f32 = 1.3;

/// Shadow offset right and down, its blur, and its strength (em, em, em, 0..1).
const SHADOW_DX: f32 = 0.06;
const SHADOW_DY: f32 = 0.08;
const SHADOW_BLUR: f32 = 0.05;
const SHADOW_ALPHA: f32 = 0.7;
/// Room around the lines inside the box, and its corner radius (em).
const BOX_PAD: f32 = 0.3;
const BOX_RADIUS: f32 = 0.3;

/// `top` laid over `under`, both straight RGBA in 0..1.
fn over(top: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    let a = top[3] + under[3] * (1.0 - top[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mut out = [0.0, 0.0, 0.0, a];
    for k in 0..3 {
        out[k] = (top[k] * top[3] + under[k] * under[3] * (1.0 - top[3])) / a;
    }
    out
}

/// Box blur of a `w`×`h` grid by radius `r` pixels, rows then columns, twice: close to a soft blur.
fn blur(v: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 {
        return;
    }
    let mut tmp = vec![0f32; w.max(h)];
    for _ in 0..2 {
        for y in 0..h {
            let row = &mut v[y * w..(y + 1) * w];
            for x in 0..w {
                let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
                tmp[x] = row[a..=b].iter().sum::<f32>() / (2 * r + 1) as f32;
            }
            row.copy_from_slice(&tmp[..w]);
        }
        for x in 0..w {
            for y in 0..h {
                let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
                tmp[y] = (a..=b).map(|yy| v[yy * w + x]).sum::<f32>() / (2 * r + 1) as f32;
            }
            for y in 0..h {
                v[y * w + x] = tmp[y];
            }
        }
    }
}

/// Coverage (0..1) of pixel (`x`, `y`) by a `w`×`h` rectangle with corners rounded by `r`.
fn rounded(x: usize, y: usize, w: usize, h: usize, r: f32) -> f32 {
    let mut hits = 0;
    for sy in 0..2 {
        for sx in 0..2 {
            let px = x as f32 + 0.25 + 0.5 * sx as f32;
            let py = y as f32 + 0.25 + 0.5 * sy as f32;
            let cx = px.clamp(r, w as f32 - r);
            let cy = py.clamp(r, h as f32 - r);
            if (px - cx).powi(2) + (py - cy).powi(2) <= r * r {
                hits += 1;
            }
        }
    }
    hits as f32 / 4.0
}

/// Straight RGBA, `x0`/`baseline` where the first line's pen starts.
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub x0: f32,
    pub baseline: f32,
}

/// How far the letters grow (positive) or shrink for a weight, in pixels.
pub fn weight_px(weight: Weight, px: f32) -> f32 {
    match weight {
        // Strokes are only a few pixels wide: a light touch keeps the letters' own colour.
        Weight::Thin => -(px / 90.0).max(0.3),
        Weight::Normal => 0.0,
        Weight::Bold => (px / 32.0).max(0.75),
    }
}

/// 1-D squared Euclidean distance transform (Felzenszwalb–Huttenlocher), in place.
fn edt_1d(f: &mut [f64], v: &mut [usize], z: &mut [f64], d: &mut [f64]) {
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            if s <= z[k] {
                // k == 0 and the new parabola wins everywhere.
                v[0] = q;
                z[0] = f64::NEG_INFINITY;
                z[1] = f64::INFINITY;
                break;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f64::INFINITY;
            break;
        }
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        d[q] = (q as f64 - p as f64).powi(2) + f[p];
    }
    f.copy_from_slice(&d[..n]);
}

/// Squared distance from each cell to the nearest cell where `target` is true.
fn edt(mask: &[bool], w: usize, h: usize, target: bool) -> Vec<f64> {
    const FAR: f64 = 1e12;
    let mut g: Vec<f64> = mask.iter().map(|&m| if m == target { 0.0 } else { FAR }).collect();
    let n = w.max(h);
    let (mut v, mut z, mut d, mut col) = (vec![0usize; n], vec![0f64; n + 1], vec![0f64; n], vec![0f64; n]);
    for x in 0..w {
        for y in 0..h {
            col[y] = g[y * w + x];
        }
        edt_1d(&mut col[..h], &mut v, &mut z, &mut d);
        for y in 0..h {
            g[y * w + x] = col[y];
        }
    }
    for y in 0..h {
        edt_1d(&mut g[y * w..(y + 1) * w], &mut v, &mut z, &mut d);
    }
    g
}

/// Non-zero fill of closed polygons (supersampled pixel units) into a `w`×`h` mask.
fn fill(polys: &[Vec<[f32; 2]>], w: usize, h: usize) -> Vec<bool> {
    let mut mask = vec![false; w * h];
    let mut xs: Vec<(f32, i32)> = Vec::new();
    for row in 0..h {
        let y = row as f32 + 0.5;
        xs.clear();
        for poly in polys {
            for i in 0..poly.len() {
                let [x0, y0] = poly[i];
                let [x1, y1] = poly[(i + 1) % poly.len()];
                if (y0 <= y) != (y1 <= y) {
                    let x = x0 + (y - y0) / (y1 - y0) * (x1 - x0);
                    xs.push((x, if y1 > y0 { 1 } else { -1 }));
                }
            }
        }
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut wind = 0;
        for i in 0..xs.len() {
            let before = wind;
            wind += xs[i].1;
            if before == 0 && wind != 0 {
                let start = xs[i].0;
                let end = xs[i + 1..].iter().scan(wind, |wn, e| {
                    *wn += e.1;
                    Some((*wn, e.0))
                }).find(|(wn, _)| *wn == 0).map_or(w as f32, |(_, x)| x);
                let a = (start - 0.5).ceil().max(0.0) as usize;
                let b = ((end - 0.5).floor() as isize).min(w as isize - 1);
                for x in a as isize..=b {
                    mask[row * w + x as usize] = true;
                }
            }
        }
    }
    mask
}

/// The lines, centred on each other, in `font` at `px` pixels per em.
pub fn render(font: &Font, lines: &[String], px: f32, style: Style) -> Image {
    let grow = weight_px(style.weight, px);
    let ring = outline_em(style.outline) * px;
    let text_pad = (grow.max(0.0) + ring).ceil() + 2.0;
    let shadow_room = if style.shadow { ((SHADOW_DY + 2.0 * SHADOW_BLUR) * px).ceil() } else { 0.0 };
    let boxed = style.backdrop != Backdrop::Off;
    let pad = text_pad + if boxed { shadow_room.max((BOX_PAD * px).round()) } else { shadow_room };
    let widths: Vec<f32> = lines.iter().map(|l| crate::layout::width(font, l, px)).collect();
    let text_w = widths.iter().copied().fold(0.0, f32::max);
    let w = (text_w + 2.0 * pad).ceil().max(1.0) as usize;
    let h = ((ASCENT + DESCENT + LINE * (lines.len().max(1) - 1) as f32) * px + 2.0 * pad).ceil() as usize;
    let baseline = pad + ASCENT * px;
    let s = SS as f32;
    let mut polys = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let mut pen = pad + (text_w - widths[i]) / 2.0;
        let base = baseline + LINE * px * i as f32;
        for c in line.chars() {
            if let Some(g) = font.glyph(c) {
                for contour in &g.contours {
                    polys.push(contour.iter().map(|[x, y]| [(pen + x * px) * s, (base + y * px) * s]).collect());
                }
            }
            pen += advance(font, c) * px;
        }
    }
    let (hw, hh) = (w * SS, h * SS);
    let mask = fill(&polys, hw, hh);
    let out = edt(&mask, hw, hh, true); // to the nearest inside cell
    let inside = if grow < 0.0 { Some(edt(&mask, hw, hh, false)) } else { None };
    let fill_r2 = f64::from((grow.abs() * s).powi(2));
    let ring_r2 = f64::from(((grow.max(0.0) + ring) * s).powi(2));
    let filled = |i: usize| match &inside {
        Some(din) => mask[i] && din[i] > fill_r2,
        None => out[i] <= fill_r2,
    };
    let to_f = |c: [u8; 4]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0];
    let (fc, oc) = (to_f(fill_rgba(style.color)), to_f(outline_rgba(style.color)));
    let n = (SS * SS) as f32;
    // The letters (fill over outline), and how much of each pixel they cover.
    let mut text = vec![[0f32; 4]; w * h];
    let mut cover = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut fa, mut oa) = (0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let i = (y * SS + sy) * hw + x * SS + sx;
                    if filled(i) {
                        fa += 1.0;
                    } else if style.outline != Outline::Off && out[i] <= ring_r2 {
                        oa += 1.0;
                    }
                }
            }
            let (fa, oa) = (fa / n, oa / n);
            cover[y * w + x] = fa + oa;
            text[y * w + x] = over([fc[0], fc[1], fc[2], fa], [oc[0], oc[1], oc[2], oa * oc[3]]);
        }
    }
    let mut shadow = vec![0f32; w * h];
    if style.shadow {
        let (dx, dy) = ((SHADOW_DX * px).round() as usize, (SHADOW_DY * px).round() as usize);
        for y in dy..h {
            for x in dx..w {
                shadow[y * w + x] = cover[(y - dy) * w + (x - dx)];
            }
        }
        blur(&mut shadow, w, h, (SHADOW_BLUR * px).round().max(1.0) as usize);
    }
    let bc = to_f(backdrop_rgba(style.backdrop, style.color));
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut px_ = if boxed { [bc[0], bc[1], bc[2], bc[3] * rounded(x, y, w, h, BOX_RADIUS * px)] } else { [0.0; 4] };
            if shadow[i] > 0.0 {
                px_ = over([oc[0], oc[1], oc[2], (shadow[i] * SHADOW_ALPHA).min(1.0)], px_);
            }
            px_ = over(text[i], px_);
            for k in 0..4 {
                rgba[i * 4 + k] = (px_[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    Image { w: w as u32, h: h as u32, rgba, x0: pad, baseline }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::parse_fonts;
    use crate::font::tests_support::{movie, square_font};
    use crate::style::Outline;

    fn font() -> Font {
        parse_fonts(&movie(&[(75, square_font("sq"))])).remove(0)
    }

    fn style(weight: Weight, outline: bool) -> Style {
        Style { weight, outline: if outline { Outline::Medium } else { Outline::Off }, ..Style::default() }
    }

    fn at(img: &Image, x: f32, y: f32) -> [u8; 4] {
        let i = (y as usize * img.w as usize + x as usize) * 4;
        img.rgba[i..i + 4].try_into().unwrap()
    }

    fn solid(img: &Image) -> usize {
        img.rgba.chunks(4).filter(|p| p[3] > 127).count()
    }

    #[test]
    fn inside_a_letter_is_the_fill_colour() {
        let img = render(&font(), &["A".into()], 32.0, style(Weight::Normal, true));
        assert_eq!(at(&img, img.x0 + 8.0, img.baseline + 8.0), [0xFF, 0xEB, 0x3B, 0xFF]);
    }

    #[test]
    fn just_outside_a_letter_is_the_outline_when_on() {
        let img = render(&font(), &["A".into()], 32.0, style(Weight::Normal, true));
        let p = at(&img, img.x0 + 17.5, img.baseline + 8.0);
        assert_eq!(&p[..3], &[0, 0, 0]);
        assert!(p[3] > 150, "outline alpha {}", p[3]);
    }

    #[test]
    fn just_outside_a_letter_is_clear_when_the_outline_is_off() {
        let img = render(&font(), &["A".into()], 32.0, style(Weight::Normal, false));
        assert_eq!(at(&img, img.x0 + 17.5, img.baseline + 8.0)[3], 0);
    }

    #[test]
    fn bold_covers_more_than_normal_and_thin_less() {
        let f = font();
        let n = solid(&render(&f, &["A".into()], 32.0, style(Weight::Normal, false)));
        let b = solid(&render(&f, &["A".into()], 32.0, style(Weight::Bold, false)));
        let t = solid(&render(&f, &["A".into()], 32.0, style(Weight::Thin, false)));
        assert!(b > n && n > t, "thin {t} normal {n} bold {b}");
    }

    #[test]
    fn thin_shrinks_less_than_bold_grows_so_letters_keep_their_colour() {
        assert!(weight_px(Weight::Thin, 38.0).abs() <= 0.5, "{}", weight_px(Weight::Thin, 38.0));
        assert!(weight_px(Weight::Bold, 38.0) >= 1.0);
    }

    #[test]
    fn a_shadow_falls_below_and_right_of_the_letters() {
        let shadowed = Style { shadow: true, ..style(Weight::Normal, false) };
        let img = render(&font(), &["A".into()], 32.0, shadowed);
        // The square glyph spans 0..16 px right and 0..16 px below its baseline-relative origin.
        let p = at(&img, img.x0 + 17.0, img.baseline + 17.0);
        assert!(p[3] > 40, "shadow alpha {}", p[3]);
        assert_eq!(&p[..3], &[0, 0, 0]);
        // Above and left of the letter stays clear.
        assert_eq!(at(&img, img.x0 - 2.0, img.baseline - 2.0)[3], 0);
    }

    #[test]
    fn letters_stay_their_colour_over_the_shadow() {
        let shadowed = Style { shadow: true, ..style(Weight::Normal, false) };
        let img = render(&font(), &["A".into()], 32.0, shadowed);
        assert_eq!(at(&img, img.x0 + 8.0, img.baseline + 8.0), [0xFF, 0xEB, 0x3B, 0xFF]);
    }

    #[test]
    fn a_box_fills_the_space_around_the_lines() {
        let boxed = Style { backdrop: crate::style::Backdrop::Dark, ..style(Weight::Normal, false) };
        let img = render(&font(), &["A".into()], 32.0, boxed);
        let mid_top = at(&img, img.w as f32 / 2.0, 3.0);
        assert_eq!(mid_top, [0, 0, 0, 160]);
        assert_eq!(at(&img, img.x0 + 8.0, img.baseline + 8.0), [0xFF, 0xEB, 0x3B, 0xFF]);
    }

    #[test]
    fn the_box_has_round_corners() {
        let boxed = Style { backdrop: crate::style::Backdrop::Dark, ..style(Weight::Normal, false) };
        let img = render(&font(), &["A".into()], 32.0, boxed);
        assert_eq!(at(&img, 0.0, 0.0)[3], 0);
    }

    #[test]
    fn distances_stay_exact_far_along_a_wide_line() {
        let (w, h) = (4600usize, 3usize);
        let mut mask = vec![false; w * h];
        for y in 0..h {
            for x in 4400..4450 {
                mask[y * w + x] = true;
            }
        }
        let d = edt(&mask, w, h, true);
        assert_eq!(d[w + 4420], 0.0f64);
        assert_eq!(d[w + 4452], 9.0);
        assert_eq!(d[w + 4397], 9.0);
    }

    #[test]
    fn a_missing_character_advances_like_a_space() {
        let img = render(&font(), &["ZA".into()], 32.0, style(Weight::Normal, false));
        assert_eq!(at(&img, img.x0 + 0.6 * 32.0 + 8.0, img.baseline + 8.0)[3], 0xFF);
        assert_eq!(at(&img, img.x0 + 8.0, img.baseline + 8.0)[3], 0);
    }
}
