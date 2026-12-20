//! A subtitle line as the game shows it: `~sl:` timed segments, `~n~` breaks, other codes gone,
//! and words wrapped to a width.

use crate::font::Font;

/// Advance of a space when the font has none (em).
const SPACE_EM: f32 = 0.6;

/// The line's timed segments `(start seconds, text)`, codes stripped and `~n~` as `\n`.
pub fn segments(raw: &str) -> Vec<(f32, String)> {
    let mut out = Vec::new();
    let (mut start, mut text) = (0.0f32, String::new());
    let mut rest = raw;
    while let Some(open) = rest.find('~') {
        text.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('~') else {
            text.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let code = &after[..close];
        if let Some(times) = code.strip_prefix("sl:") {
            if !text.is_empty() {
                out.push((start, std::mem::take(&mut text)));
            }
            start = times.split(':').next().and_then(|s| s.parse().ok()).unwrap_or(start);
        } else if code == "n" {
            text.push('\n');
        }
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    if !text.is_empty() || out.is_empty() {
        out.push((start, text));
    }
    out
}

/// Width in pixels of `text` at `px` pixels per em.
pub fn width(font: &Font, text: &str, px: f32) -> f32 {
    text.chars().map(|c| advance(font, c)).sum::<f32>() * px
}

pub fn advance(font: &Font, c: char) -> f32 {
    font.glyph(c).map_or(SPACE_EM, |g| g.advance)
}

/// Lines of `text` no wider than `max_w` pixels, broken at spaces; a longer word stays whole.
pub fn wrap(font: &Font, text: &str, px: f32, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if line.is_empty() || width(font, &candidate, px) <= max_w {
                line = candidate;
            } else {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::parse_fonts;
    use crate::font::tests_support::{movie, square_font};

    #[test]
    fn timed_segments_split_with_their_start_times() {
        assert_eq!(segments("~t~~sl:0:1.95~A~sl:0.15~B"), vec![(0.0, "A".to_owned()), (0.15, "B".to_owned())]);
    }

    #[test]
    fn a_line_break_code_becomes_a_new_line() {
        assert_eq!(segments("Bir~n~İki"), vec![(0.0, "Bir\nİki".to_owned())]);
    }

    #[test]
    fn colour_and_input_codes_are_dropped() {
        assert_eq!(segments("~o~Ayla~s~ dedi ~INPUT_JUMP~"), vec![(0.0, "Ayla dedi ".to_owned())]);
    }

    #[test]
    fn words_wrap_at_the_last_space_that_fits() {
        // Each 'A' is half an em; at 10 px that is 5 px, a space 6 px (0.6 em default).
        let f = &parse_fonts(&movie(&[(75, square_font("sq"))]))[0];
        assert_eq!(wrap(f, "AA AA AA", 10.0, 27.0), vec!["AA AA".to_owned(), "AA".to_owned()]);
    }

    #[test]
    fn a_word_wider_than_the_line_stays_whole() {
        let f = &parse_fonts(&movie(&[(75, square_font("sq"))]))[0];
        assert_eq!(wrap(f, "AAAAAAAA", 10.0, 12.0), vec!["AAAAAAAA".to_owned()]);
    }

    #[test]
    fn explicit_breaks_are_kept_when_wrapping() {
        let f = &parse_fonts(&movie(&[(75, square_font("sq"))]))[0];
        assert_eq!(wrap(f, "A\nA", 10.0, 100.0), vec!["A".to_owned(), "A".to_owned()]);
    }
}
