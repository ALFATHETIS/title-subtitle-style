//! When a line shows and when it goes: its timed segments, a clock that stops while the game is
//! paused, and the end of the line once its voice stops (or a reading time when there is none).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// No line stays longer than this (seconds), voice or not.
pub const LONGEST: f32 = 20.0;
/// A voiced line goes this long (seconds) after its voice stops...
const QUIET: f32 = 0.4;
/// ...but not before it has been up this long.
const SHORTEST: f32 = 1.0;

/// Seconds a line stays when the game gives no other sign: 1.5 s plus 70 ms a character, 2–10 s.
pub fn reading_time(text: &str) -> f32 {
    (1.5 + 0.07 * text.chars().count() as f32).clamp(2.0, 10.0)
}

/// The text of the last segment that has started by `elapsed` seconds.
pub fn current_segment(segments: &[(f32, String)], elapsed: f32) -> &str {
    segments.iter().rev().find(|(start, _)| *start <= elapsed).or(segments.first()).map_or("", |(_, t)| t.as_str())
}

/// One line's time on screen and what its voice has done.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct LineTimer {
    /// Seconds shown, not counting pauses.
    pub shown: f32,
    voiced: bool,
    speaking: bool,
    quiet: f32,
}

impl LineTimer {
    /// `dt` seconds have passed; `speaking` is whether the game plays speech, when known.
    pub fn advance(&mut self, dt: f32, paused: bool, speaking: Option<bool>) {
        if paused {
            return;
        }
        self.shown += dt;
        match speaking {
            Some(true) => {
                self.voiced = true;
                self.speaking = true;
                self.quiet = 0.0;
            }
            Some(false) => {
                self.speaking = false;
                if self.voiced {
                    self.quiet += dt;
                }
            }
            None => self.speaking = false,
        }
    }

    /// The line is done: its voice stopped a moment ago, or, with no voice heard, its reading
    /// time is up; never past [`LONGEST`].
    pub fn ended(&self, reading: f32) -> bool {
        if self.shown > LONGEST {
            return true;
        }
        if self.voiced {
            return !self.speaking && self.quiet >= QUIET && self.shown >= SHORTEST;
        }
        self.shown > reading
    }
}

/// Script ticks this far apart (ms) mean the game has stopped its scripts.
const STALLED_MS: u64 = 150;

/// Paused when the game's pause flags are nonzero and not the value seen while lines arrive, or
/// when script ticks have stopped for [`STALLED_MS`].
pub fn is_paused(flags: u64, playing: Option<u64>, tick_age_ms: u64) -> bool {
    tick_age_ms > STALLED_MS || (flags != 0 && Some(flags) != playing)
}

const NONE: u64 = u64::MAX;
static FLAGS: AtomicU64 = AtomicU64::new(0);
static PLAYING: AtomicU64 = AtomicU64::new(NONE);
static LAST_TICK: Mutex<Option<Instant>> = Mutex::new(None);
/// 0 unknown, 1 quiet, 2 speaking.
static SPEAKING: AtomicU64 = AtomicU64::new(0);

/// Every script tick: the game's pause flags (`MISC::_GET_PAUSE_STATE_FLAGS`) and whether it
/// plays speech (`AUDIO::_IS_ANY_SPEECH_OR_CONVERSATION_PLAYING`), each when it could be read.
pub fn note_tick(flags: Option<u64>, speaking: Option<bool>) {
    *LAST_TICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    if let Some(f) = flags {
        FLAGS.store(f, Ordering::Relaxed);
    }
    SPEAKING.store(speaking.map_or(0, |s| 1 + s as u64), Ordering::Relaxed);
}

/// A line has just arrived: the game is playing, whatever its flags say now.
pub fn note_playing() {
    PLAYING.store(FLAGS.load(Ordering::Relaxed), Ordering::Relaxed);
}

pub fn paused() -> bool {
    let age = LAST_TICK.lock().unwrap_or_else(|e| e.into_inner()).map_or(0, |t| t.elapsed().as_millis() as u64);
    let playing = PLAYING.load(Ordering::Relaxed);
    is_paused(FLAGS.load(Ordering::Relaxed), (playing != NONE).then_some(playing), age)
}

pub fn speaking() -> Option<bool> {
    match SPEAKING.load(Ordering::Relaxed) {
        0 => None,
        v => Some(v == 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_line_stays_at_least_two_seconds() {
        assert_eq!(reading_time("Selam."), 2.0);
    }

    #[test]
    fn a_long_line_stays_at_most_ten_seconds() {
        assert_eq!(reading_time(&"a".repeat(300)), 10.0);
    }

    #[test]
    fn reading_time_grows_with_length() {
        assert!((reading_time(&"a".repeat(40)) - 4.3).abs() < 1e-4);
    }

    #[test]
    fn the_segment_on_screen_is_the_last_one_started() {
        let segs = vec![(0.0, "A".to_owned()), (1.5, "B".to_owned())];
        assert_eq!(current_segment(&segs, 0.2), "A");
        assert_eq!(current_segment(&segs, 1.6), "B");
    }

    fn run(t: &mut LineTimer, secs: f32, speaking: Option<bool>) {
        for _ in 0..(secs * 100.0).round() as usize {
            t.advance(0.01, false, speaking);
        }
    }

    #[test]
    fn a_paused_clock_does_not_run() {
        let mut t = LineTimer::default();
        t.advance(0.5, false, None);
        t.advance(3.0, true, None);
        t.advance(0.25, false, None);
        assert_eq!(t.shown, 0.75);
    }

    #[test]
    fn a_line_ends_soon_after_its_voice_stops() {
        let mut t = LineTimer::default();
        run(&mut t, 1.2, Some(true));
        run(&mut t, 0.3, Some(false));
        assert!(!t.ended(5.0));
        run(&mut t, 0.15, Some(false));
        assert!(t.ended(5.0));
    }

    #[test]
    fn a_line_without_a_voice_keeps_its_reading_time() {
        let mut t = LineTimer::default();
        run(&mut t, 1.5, Some(false));
        assert!(!t.ended(2.0));
        run(&mut t, 0.6, Some(false));
        assert!(t.ended(2.0));
    }

    #[test]
    fn without_word_of_the_voice_the_reading_time_rules() {
        let mut t = LineTimer::default();
        run(&mut t, 2.1, None);
        assert!(t.ended(2.0));
    }

    #[test]
    fn a_voiced_line_stays_past_its_reading_time_while_the_voice_goes_on() {
        let mut t = LineTimer::default();
        run(&mut t, 3.0, Some(true));
        assert!(!t.ended(2.0));
    }

    #[test]
    fn no_line_stays_past_the_longest_time() {
        let mut t = LineTimer::default();
        run(&mut t, LONGEST + 0.1, Some(true));
        assert!(t.ended(2.0));
    }

    #[test]
    fn a_very_short_voice_still_shows_its_line_a_second() {
        let mut t = LineTimer::default();
        run(&mut t, 0.1, Some(true));
        run(&mut t, 0.6, Some(false));
        assert!(!t.ended(5.0));
        run(&mut t, 0.35, Some(false));
        assert!(t.ended(5.0));
    }

    #[test]
    fn a_pause_does_not_count_as_quiet() {
        let mut t = LineTimer::default();
        run(&mut t, 1.2, Some(true));
        t.advance(5.0, true, Some(false));
        assert!(!t.ended(5.0));
    }

    #[test]
    fn the_flags_seen_while_lines_arrive_mean_playing() {
        assert!(!is_paused(0x10, Some(0x10), 16));
    }

    #[test]
    fn other_nonzero_flags_mean_paused() {
        assert!(is_paused(0x13, Some(0x10), 16));
        assert!(is_paused(1, None, 16));
    }

    #[test]
    fn zero_flags_mean_playing() {
        assert!(!is_paused(0, None, 16));
        assert!(!is_paused(0, Some(0x10), 16));
    }

    #[test]
    fn stalled_script_ticks_mean_paused() {
        assert!(is_paused(0, None, 400));
    }
}
