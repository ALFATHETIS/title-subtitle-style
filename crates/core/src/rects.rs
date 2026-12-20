//! An image as solid rectangles, for hosts that draw rectangles but not pictures: pixels of
//! (nearly) the same colour merge along rows, and equal runs merge down the rows.

use crate::raster::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: [u8; 4],
}

/// A pixel rounded to the colours rectangles share: 5 bits a colour, 16 steps of alpha.
fn quantize(p: &[u8]) -> [u8; 4] {
    let c = |v: u8| (v & 0xF8) | (v >> 5);
    let a = ((u32::from(p[3]) + 8) / 17 * 17) as u8;
    [c(p[0]), c(p[1]), c(p[2]), a]
}

/// The image's visible pixels as non-overlapping rectangles, each in the colour of its first
/// pixel; pixels that round to the same colour share one.
pub fn rects(img: &Image) -> Vec<Rect> {
    let (w, h) = (img.w as usize, img.h as usize);
    let px = |x: usize, y: usize| -> [u8; 4] { img.rgba[(y * w + x) * 4..][..4].try_into().unwrap() };
    let mut done: Vec<Rect> = Vec::new();
    // Rectangles still growing down (they end on the row above), with their rounded colour.
    let mut open: Vec<(Rect, [u8; 4])> = Vec::new();
    for y in 0..h {
        let mut runs = Vec::new();
        let mut x = 0;
        while x < w {
            let first = px(x, y);
            let q = quantize(&first);
            let start = x;
            while x < w && quantize(&px(x, y)) == q {
                x += 1;
            }
            if q[3] > 0 {
                runs.push((Rect { x: start as u32, y: y as u32, w: (x - start) as u32, h: 1, rgba: first }, q));
            }
        }
        let mut next = Vec::with_capacity(runs.len());
        let mut old = open.into_iter().peekable();
        let same = |o: &(Rect, [u8; 4]), r: &(Rect, [u8; 4])| o.0.x == r.0.x && o.0.w == r.0.w && o.1 == r.1;
        for run in runs {
            // Open rectangles are in x order, as are runs: close those that cannot continue here.
            while let Some(o) = old.peek() {
                if o.0.x < run.0.x || (o.0.x == run.0.x && !same(o, &run)) {
                    done.push(old.next().unwrap().0);
                } else {
                    break;
                }
            }
            match old.peek() {
                Some(o) if same(o, &run) => {
                    let mut grown = old.next().unwrap();
                    grown.0.h += 1;
                    next.push(grown);
                }
                _ => next.push(run),
            }
        }
        done.extend(old.map(|o| o.0));
        open = next;
    }
    done.extend(open.into_iter().map(|o| o.0));
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::Image;

    fn image(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend(f(x, y));
            }
        }
        Image { w, h, rgba, x0: 0.0, baseline: 0.0 }
    }

    fn paint(img: &Image, rs: &[Rect]) -> Vec<u8> {
        let mut out = vec![0u8; img.rgba.len()];
        let mut hits = vec![0u8; (img.w * img.h) as usize];
        for r in rs {
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    let i = (y * img.w + x) as usize;
                    hits[i] += 1;
                    out[i * 4..i * 4 + 4].copy_from_slice(&r.rgba);
                }
            }
        }
        assert!(hits.iter().all(|&h| h <= 1), "rectangles overlap");
        out
    }

    #[test]
    fn a_clear_image_needs_no_rectangles() {
        assert!(rects(&image(8, 8, |_, _| [0; 4])).is_empty());
    }

    #[test]
    fn a_solid_block_is_one_rectangle() {
        let img = image(10, 6, |x, y| if (2..8).contains(&x) && (1..5).contains(&y) { [255, 235, 59, 255] } else { [0; 4] });
        assert_eq!(rects(&img), vec![Rect { x: 2, y: 1, w: 6, h: 4, rgba: [255, 235, 59, 255] }]);
    }

    #[test]
    fn every_visible_pixel_is_drawn_once_in_nearly_its_colour() {
        let img = image(40, 20, |x, y| {
            let a = ((x * 7 + y * 13) % 256) as u8;
            [(x * 6) as u8, (y * 12) as u8, 128, if (x + y) % 5 == 0 { 0 } else { a }]
        });
        let out = paint(&img, &rects(&img));
        for (i, (got, want)) in out.chunks(4).zip(img.rgba.chunks(4)).enumerate() {
            if want[3] < 9 {
                assert_eq!(got[3], 0, "pixel {i} should stay clear");
                continue;
            }
            for k in 0..4 {
                assert!((got[k] as i32 - want[k] as i32).abs() <= 9, "pixel {i} channel {k}: {got:?} vs {want:?}");
            }
        }
    }
}
