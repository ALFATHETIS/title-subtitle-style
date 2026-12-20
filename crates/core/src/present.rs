//! Our own subtitle: the current line rendered off the drawing thread, and where and whether it
//! shows each frame. Each build puts the image on screen its own way.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::font::Font;
use crate::style::{Height, Size, Style, Weight, bottom, size_scale};
use crate::timing::{LineTimer, current_segment, reading_time};
use crate::{layout, raster, style, timing};

/// Letter size (pixels per em) as a share of the screen height: the game's subtitles are
/// robin_pro at 52 units on 2160-unit-high screens (measured from its own text boxes).
pub const SIZE: f32 = 52.0 / 2160.0;
/// Widest line as a share of the screen width.
const WIDTH: f32 = 0.62;
/// The game's subtitle face, and its bold.
pub const FACE: &str = "robin_pro_regular";
pub const BOLD_FACE: &str = "robin_pro_bold";

/// The face for a weight: Bold is the game's own bold face, not thickened letters.
pub fn face_for(weight: Weight) -> &'static str {
    if weight == Weight::Bold { BOLD_FACE } else { FACE }
}

/// Pixels per em on a screen `out_h` pixels high.
pub fn px_for(out_h: f32, size: Size) -> f32 {
    (out_h * SIZE * size_scale(size)).round()
}

/// Top-left of a `w`×`h` image centred across the screen with its bottom at `height`.
pub fn place(w: u32, h: u32, out_w: f32, out_h: f32, height: Height) -> (f32, f32) {
    ((out_w - w as f32) / 2.0, out_h * bottom(height) - h as f32)
}

/// Which picture: its lines and segments, its newest line, settings change, screen height. A new key is a new picture.
pub type Key = (u64, usize, u32, u32);

/// The picture to show this frame and where.
pub struct Shown {
    pub key: Key,
    pub img: Arc<raster::Image>,
    pub x: f32,
    pub y: f32,
}

struct Line {
    node: usize,
    id: u64,
    raw: String,
    segments: Vec<(f32, String)>,
    timer: LineTimer,
    done: bool,
}

/// The line of each of the game's subtitle boxes; the game can show two at once.
#[derive(Default)]
pub struct Lines {
    list: Vec<Line>,
}

impl Lines {
    /// Box `node` shows `raw`. The same text again changes nothing (a line that has ended stays
    /// gone); new text replaces only that box's line. Whether the line is new.
    pub fn set(&mut self, node: usize, raw: &str) -> bool {
        if self.list.iter().any(|l| l.node == node && l.raw == raw) {
            return false;
        }
        self.list.retain(|l| l.node != node);
        self.list.push(Line {
            node,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            raw: raw.to_owned(),
            segments: layout::segments(raw),
            timer: LineTimer::default(),
            done: false,
        });
        true
    }

    /// Moves every line's time on by `dt` seconds; the lines showing now as `(id, segment, text)`,
    /// oldest first. Nothing shows while paused, and time stands still.
    pub fn advance(&mut self, dt: f32, paused: bool, speaking: Option<bool>) -> Vec<(u64, usize, String)> {
        let mut shown = Vec::new();
        for l in self.list.iter_mut().filter(|l| !l.done) {
            l.timer.advance(dt, paused, speaking);
            if paused {
                continue;
            }
            let elapsed = l.timer.shown;
            let last_start = l.segments.last().map_or(0.0, |s| s.0);
            if l.timer.ended(last_start + reading_time(current_segment(&l.segments, elapsed))) {
                l.done = true;
                continue;
            }
            let text = current_segment(&l.segments, elapsed);
            if !text.trim().is_empty() {
                let index = l.segments.iter().rposition(|(s, _)| *s <= elapsed).unwrap_or(0);
                shown.push((l.id, index, text.to_owned()));
            }
        }
        shown
    }
}

static LINES: Mutex<Option<Lines>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static RENDERED: Mutex<Option<(Key, Arc<raster::Image>)>> = Mutex::new(None);
static SHOWING: Mutex<Option<(Key, Arc<raster::Image>)>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
static FONTS: OnceLock<Vec<Font>> = OnceLock::new();
static LAST_FRAME: Mutex<Option<Instant>> = Mutex::new(None);

/// The subtitle face for `weight`, parsed once the game has loaded its font library.
pub fn font_for(weight: Weight) -> Option<&'static Font> {
    let fonts = match FONTS.get() {
        Some(f) => f,
        None => {
            let lib = crate::font::library()?;
            let found = crate::font::parse_fonts(lib).into_iter().filter(|f| f.name() == FACE || f.name() == BOLD_FACE).collect();
            FONTS.get_or_init(|| found)
        }
    };
    let name = face_for(weight);
    fonts.iter().find(|f| f.name() == name).or_else(|| fonts.iter().find(|f| f.name() == FACE))
}

/// We draw the subtitles once the game's font is in hand; until then the game draws them.
pub fn draws_itself() -> bool {
    font_for(Weight::Normal).is_some()
}

/// The game shows a subtitle line in its box `node`.
pub fn new_line(node: usize, raw: &str) {
    let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if lines.get_or_insert_with(Lines::default).set(node, raw) {
        timing::note_playing();
    }
}

/// Draws `text` for a screen `out_w`×`out_h` in style `st`, or `None` without the game's font.
pub fn render(text: &str, out_w: f32, out_h: f32, st: Style) -> Option<raster::Image> {
    let f = font_for(st.weight)?;
    let px = px_for(out_h, st.size);
    let lines = layout::wrap(f, text, px, out_w * WIDTH);
    // The bold face is already bold: draw it as it is.
    let as_drawn = if f.name() == BOLD_FACE { Style { weight: Weight::Normal, ..st } } else { st };
    Some(raster::render(f, &lines, px, as_drawn))
}

/// Renders off the drawing thread; the result waits in [`RENDERED`] under its key.
fn request(key: Key, text: String, out_w: f32, out_h: f32, st: Style) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("subtitle-render".into()).spawn(move || {
        let _ = std::panic::catch_unwind(|| {
            if let Some(img) = render(&text, out_w, out_h, st) {
                *RENDERED.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, Arc::new(img)));
            }
        });
        BUSY.store(false, Ordering::Release);
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

/// Every frame on a screen `out_w`×`out_h`: the picture to show, if any. Nothing shows while the
/// game is paused, and the line's time stands still.
pub fn frame(out_w: f32, out_h: f32) -> Option<Shown> {
    let dt = {
        let mut last = LAST_FRAME.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let dt = last.map_or(0.0, |t| (now - t).as_secs_f32().min(0.25));
        *last = Some(now);
        dt
    };
    if !draws_itself() {
        return None;
    }
    let st = style::style();
    let shown = {
        let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
        lines.as_mut()?.advance(dt, timing::paused(), timing::speaking())
    };
    if shown.is_empty() {
        return None;
    }
    let text = shown.iter().map(|s| s.2.as_str()).collect::<Vec<_>>().join("\n");
    let rows = {
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&shown.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), &mut h);
        std::hash::Hasher::finish(&h)
    };
    let newest = shown.iter().map(|s| s.0).max().unwrap_or(0);
    let key = (rows, newest as usize, style::generation(), out_h as u32);
    let mut showing = SHOWING.lock().unwrap_or_else(|e| e.into_inner());
    if showing.as_ref().map(|s| s.0) != Some(key) {
        let ready = RENDERED.lock().unwrap_or_else(|e| e.into_inner()).take_if(|r| r.0 == key);
        match ready {
            Some(r) => *showing = Some(r),
            None => {
                request(key, text, out_w, out_h, st);
                // Keep the previous picture while the next renders, unless its newest line is gone.
                if showing.as_ref().is_none_or(|s| !shown.iter().any(|l| l.0 as usize == s.0.1)) {
                    return None;
                }
            }
        }
    }
    let (key, img) = showing.clone()?;
    let (x, y) = place(img.w, img.h, out_w, out_h, st.height);
    Some(Shown { key, img, x: x.round(), y: y.round() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Height, Size};

    #[test]
    fn bold_uses_the_game_bold_face() {
        assert_eq!(face_for(Weight::Bold), "robin_pro_bold");
        assert_eq!(face_for(Weight::Normal), "robin_pro_regular");
        assert_eq!(face_for(Weight::Thin), "robin_pro_regular");
    }

    #[test]
    fn letters_are_the_game_subtitle_size() {
        assert_eq!(px_for(2160.0, Size::Normal), 52.0);
        assert_eq!(px_for(1080.0, Size::Normal), 26.0);
    }

    #[test]
    fn bigger_sizes_draw_bigger_letters() {
        assert!(px_for(1440.0, Size::ExtraLarge) > px_for(1440.0, Size::Large));
        assert!(px_for(1440.0, Size::Small) < px_for(1440.0, Size::Normal));
    }

    #[test]
    fn the_line_sits_centred_with_its_bottom_at_the_chosen_height() {
        assert_eq!(place(400, 60, 1920.0, 1080.0, Height::Normal), (760.0, 1080.0 * 0.92 - 60.0));
        assert!(place(400, 60, 1920.0, 1080.0, Height::Higher).1 < place(400, 60, 1920.0, 1080.0, Height::Normal).1);
    }

    fn texts(shown: &[(u64, usize, String)]) -> Vec<&str> {
        shown.iter().map(|s| s.2.as_str()).collect()
    }

    #[test]
    fn two_subtitle_boxes_show_both_lines() {
        let mut lines = Lines::default();
        lines.set(1, "Birinci");
        lines.set(2, "Ikinci");
        assert_eq!(texts(&lines.advance(0.1, false, None)), ["Birinci", "Ikinci"]);
    }

    #[test]
    fn a_box_replaces_only_its_own_line() {
        let mut lines = Lines::default();
        lines.set(1, "A");
        lines.set(2, "B");
        lines.set(1, "C");
        assert_eq!(texts(&lines.advance(0.1, false, None)), ["B", "C"]);
    }

    #[test]
    fn a_finished_line_goes_and_the_other_stays() {
        let mut lines = Lines::default();
        lines.set(1, "A");
        lines.advance(1.5, false, None);
        lines.set(2, "B");
        assert_eq!(texts(&lines.advance(1.0, false, None)), ["B"]);
    }

    #[test]
    fn the_same_text_again_keeps_its_time() {
        let mut lines = Lines::default();
        lines.set(1, "A");
        lines.advance(1.5, false, None);
        lines.set(1, "A");
        assert!(lines.advance(1.0, false, None).is_empty());
    }

    #[test]
    fn a_finished_line_sent_again_does_not_come_back() {
        let mut lines = Lines::default();
        lines.set(1, "A");
        lines.advance(2.5, false, None);
        lines.set(1, "A");
        assert!(lines.advance(0.1, false, None).is_empty());
    }

    #[test]
    fn nothing_shows_while_paused_and_lines_wait() {
        let mut lines = Lines::default();
        lines.set(1, "A");
        assert!(lines.advance(5.0, true, None).is_empty());
        assert_eq!(texts(&lines.advance(0.1, false, None)), ["A"]);
    }

    #[test]
    fn nothing_shows_before_any_line() {
        assert!(frame(1920.0, 1080.0).is_none());
    }
}
