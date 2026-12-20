//! Settings from `subtitle-style.ini` beside the plugin: `key = choice` lines, choices by name
//! (case and spaces ignored) or by number from 0. Written with every choice listed when missing.

use subtitle_style_core::style::{SETTINGS, Style, set_choice};

/// The style the file asks for; unknown keys and choices are ignored.
pub fn parse(text: &str) -> Style {
    let mut s = Style::default();
    for line in text.lines() {
        let line = line.split([';', '#']).next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim().to_ascii_lowercase(), squash(value));
        let Some((_, _, names, _)) = SETTINGS.iter().find(|(k, ..)| *k == key) else { continue };
        let index = names.iter().position(|n| squash(n) == value).or_else(|| value.parse::<usize>().ok().filter(|&i| i < names.len()));
        if let Some(i) = index {
            set_choice(&mut s, &key, i as u32);
        }
    }
    s
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// A settings file with the defaults and every choice listed.
pub fn default_file() -> String {
    let mut out = String::from(
        "; Subtitle Style settings. Change a value, save, and the game picks it up within a second.\n",
    );
    for (key, label, names, default) in SETTINGS {
        out += &format!("\n; {label}: {}\n{key} = {}\n", names.join(", "), names[default as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use subtitle_style_core::style::{Backdrop, Color, Height, Outline, Size, Weight};

    #[test]
    fn choices_are_read_by_name() {
        let s = parse("weight = Bold\noutline=thick\ncolor = White\nsize = extra large\nbox = Dark\nshadow = On\nheight = Higher\n");
        assert_eq!(
            (s.weight, s.outline, s.color, s.size, s.backdrop, s.shadow, s.height),
            (Weight::Bold, Outline::Thick, Color::White, Size::ExtraLarge, Backdrop::Dark, true, Height::Higher)
        );
    }

    #[test]
    fn choices_can_be_numbers_and_comments_are_skipped() {
        let s = parse("; a comment\ncolor = 0 ; red\n# another\nweight = 2");
        assert_eq!((s.color, s.weight), (Color::Red, Weight::Bold));
    }

    #[test]
    fn unknown_lines_leave_the_defaults() {
        assert_eq!(parse("colour = Red\nsize = Huge\nnonsense"), Style::default());
    }

    #[test]
    fn the_default_file_reads_back_as_the_defaults() {
        assert_eq!(parse(&default_file()), Style::default());
    }
}
