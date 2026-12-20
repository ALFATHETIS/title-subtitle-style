//! The player's choices and the colours they stand for.

use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Weight {
    Thin,
    #[default]
    Normal,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    Red,
    Blue,
    #[default]
    Yellow,
    Green,
    Orange,
    Purple,
    Black,
    White,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Outline {
    Off,
    Thin,
    #[default]
    Medium,
    Thick,
}

pub const OUTLINES: [Outline; 4] = [Outline::Off, Outline::Thin, Outline::Medium, Outline::Thick];
pub const OUTLINE_NAMES: [&str; 4] = ["Off", "Thin", "Medium", "Thick"];

/// Outline width as a share of the letter size (em).
pub fn outline_em(o: Outline) -> f32 {
    match o {
        Outline::Off => 0.0,
        Outline::Thin => 0.06,
        Outline::Medium => 0.10,
        Outline::Thick => 0.15,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Size {
    Small,
    #[default]
    Normal,
    Large,
    ExtraLarge,
}

pub const SIZES: [Size; 4] = [Size::Small, Size::Normal, Size::Large, Size::ExtraLarge];
pub const SIZE_NAMES: [&str; 4] = ["Small", "Normal", "Large", "Extra Large"];

/// Letter size against the game's own subtitle size.
pub fn size_scale(s: Size) -> f32 {
    match s {
        Size::Small => 0.85,
        Size::Normal => 1.0,
        Size::Large => 1.2,
        Size::ExtraLarge => 1.4,
    }
}

/// A box behind the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backdrop {
    #[default]
    Off,
    Light,
    Dark,
}

pub const BACKDROPS: [Backdrop; 3] = [Backdrop::Off, Backdrop::Light, Backdrop::Dark];
pub const BACKDROP_NAMES: [&str; 3] = ["Off", "Light", "Dark"];

/// The box colour: see-through dark, or see-through white behind black letters.
pub fn backdrop_rgba(b: Backdrop, color: Color) -> [u8; 4] {
    let a = match b {
        Backdrop::Off => 0,
        Backdrop::Light => 90,
        Backdrop::Dark => 160,
    };
    if color == Color::Black { [0xFF, 0xFF, 0xFF, a] } else { [0, 0, 0, a] }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Height {
    Low,
    #[default]
    Normal,
    High,
    Higher,
}

pub const HEIGHTS: [Height; 4] = [Height::Low, Height::Normal, Height::High, Height::Higher];
pub const HEIGHT_NAMES: [&str; 4] = ["Low", "Normal", "High", "Higher"];

/// Where the bottom of the lines sits, as a share of the screen height.
pub fn bottom(h: Height) -> f32 {
    match h {
        Height::Low => 0.95,
        Height::Normal => 0.92,
        Height::High => 0.86,
        Height::Higher => 0.80,
    }
}

pub const SHADOW_NAMES: [&str; 2] = ["Off", "On"];

pub const WEIGHTS: [Weight; 3] = [Weight::Thin, Weight::Normal, Weight::Bold];
pub const WEIGHT_NAMES: [&str; 3] = ["Thin", "Normal", "Bold"];
pub const COLORS: [Color; 8] =
    [Color::Red, Color::Blue, Color::Yellow, Color::Green, Color::Orange, Color::Purple, Color::Black, Color::White];
pub const COLOR_NAMES: [&str; 8] = ["Red", "Blue", "Yellow", "Green", "Orange", "Purple", "Black", "White"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub weight: Weight,
    pub outline: Outline,
    pub color: Color,
    pub size: Size,
    pub backdrop: Backdrop,
    pub shadow: bool,
    pub height: Height,
}

impl Style {
    pub const DEFAULT: Style = Style {
        weight: Weight::Normal,
        outline: Outline::Medium,
        color: Color::Yellow,
        size: Size::Normal,
        backdrop: Backdrop::Off,
        shadow: false,
        height: Height::Normal,
    };
}

impl Default for Style {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The setting names every build uses, in the order players see them, with their choices and
/// the default choice.
pub const SETTINGS: [(&str, &str, &[&str], u32); 7] = [
    ("weight", "Weight", &WEIGHT_NAMES, 1),
    ("outline", "Outline", &OUTLINE_NAMES, 2),
    ("color", "Color", &COLOR_NAMES, 2),
    ("size", "Size", &SIZE_NAMES, 1),
    ("box", "Background box", &BACKDROP_NAMES, 0),
    ("shadow", "Shadow", &SHADOW_NAMES, 0),
    ("height", "Height", &HEIGHT_NAMES, 1),
];

fn pick<T: Copy>(all: &[T], index: u32) -> T {
    all[(index as usize).min(all.len() - 1)]
}

/// Sets setting `key` to choice `index` (clamped to the last choice); false for an unknown key.
pub fn set_choice(s: &mut Style, key: &str, index: u32) -> bool {
    match key {
        "weight" => s.weight = pick(&WEIGHTS, index),
        "outline" => s.outline = pick(&OUTLINES, index),
        "color" => s.color = pick(&COLORS, index),
        "size" => s.size = pick(&SIZES, index),
        "box" => s.backdrop = pick(&BACKDROPS, index),
        "shadow" => s.shadow = index >= 1,
        "height" => s.height = pick(&HEIGHTS, index),
        _ => return false,
    }
    true
}

const OUTLINE_ALPHA: u8 = 217; // 0.85

pub fn fill_rgba(color: Color) -> [u8; 4] {
    match color {
        Color::Red => [0xE5, 0x39, 0x35, 0xFF],
        Color::Blue => [0x1E, 0x88, 0xE5, 0xFF],
        Color::Yellow => [0xFF, 0xEB, 0x3B, 0xFF],
        Color::Green => [0x43, 0xA0, 0x47, 0xFF],
        Color::Orange => [0xFB, 0x8C, 0x00, 0xFF],
        Color::Purple => [0x8E, 0x24, 0xAA, 0xFF],
        Color::Black => [0x00, 0x00, 0x00, 0xFF],
        Color::White => [0xFF, 0xFF, 0xFF, 0xFF],
    }
}

/// Dark around every colour but black, which gets a light outline to stay readable.
pub fn outline_rgba(color: Color) -> [u8; 4] {
    if color == Color::Black { [0xFF, 0xFF, 0xFF, OUTLINE_ALPHA] } else { [0, 0, 0, OUTLINE_ALPHA] }
}

/// The current choices, packed (weight index, outline, colour index) so any thread reads them whole.
static STYLE: AtomicU32 = AtomicU32::new(pack(Style::DEFAULT));

pub const fn pack(s: Style) -> u32 {
    let w = match s.weight {
        Weight::Thin => 0,
        Weight::Normal => 1,
        Weight::Bold => 2,
    };
    let c = s.color as u32;
    w | ((s.outline as u32) << 4)
        | (c << 8)
        | ((s.size as u32) << 12)
        | ((s.backdrop as u32) << 14)
        | ((s.shadow as u32) << 16)
        | ((s.height as u32) << 18)
}

pub fn unpack(v: u32) -> Style {
    Style {
        weight: WEIGHTS[((v & 0xF) as usize).min(2)],
        outline: OUTLINES[((v >> 4) & 3) as usize],
        color: COLORS[(((v >> 8) & 0xF) as usize).min(7)],
        size: SIZES[((v >> 12) & 3) as usize],
        backdrop: BACKDROPS[(((v >> 14) & 3) as usize).min(2)],
        shadow: (v >> 16) & 1 == 1,
        height: HEIGHTS[((v >> 18) & 3) as usize],
    }
}

pub fn style() -> Style {
    unpack(STYLE.load(Ordering::Acquire))
}

pub fn set_style(s: Style) {
    STYLE.store(pack(s), Ordering::Release);
}

/// Changes since start; a new value tells the renderer to redraw.
static GENERATION: AtomicU32 = AtomicU32::new(0);

pub fn generation() -> u32 {
    GENERATION.load(Ordering::Acquire)
}

pub fn update(f: impl FnOnce(&mut Style)) {
    let mut s = style();
    f(&mut s);
    set_style(s);
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yellow_fills_with_the_design_yellow() {
        assert_eq!(fill_rgba(Color::Yellow), [0xFF, 0xEB, 0x3B, 0xFF]);
    }

    #[test]
    fn black_text_gets_a_light_outline() {
        assert_eq!(outline_rgba(Color::Black), [0xFF, 0xFF, 0xFF, 217]);
    }

    #[test]
    fn other_colours_get_a_dark_outline() {
        assert_eq!(outline_rgba(Color::Red), [0, 0, 0, 217]);
    }

    #[test]
    fn the_default_is_normal_outlined_yellow() {
        let s = Style::default();
        assert_eq!((s.weight, s.outline, s.color), (Weight::Normal, Outline::Medium, Color::Yellow));
    }

    #[test]
    fn outline_sizes_grow_from_off_to_thick() {
        assert_eq!(outline_em(Outline::Off), 0.0);
        assert!(outline_em(Outline::Thin) < outline_em(Outline::Medium));
        assert!(outline_em(Outline::Medium) < outline_em(Outline::Thick));
    }

    #[test]
    fn every_new_option_survives_packing() {
        let s = Style {
            weight: Weight::Thin,
            outline: Outline::Off,
            color: Color::White,
            size: Size::ExtraLarge,
            backdrop: Backdrop::Dark,
            shadow: true,
            height: Height::Higher,
        };
        assert_eq!(unpack(pack(s)), s);
    }

    #[test]
    fn the_default_adds_nothing_new() {
        let s = Style::default();
        assert_eq!((s.size, s.backdrop, s.shadow, s.height), (Size::Normal, Backdrop::Off, false, Height::Normal));
    }

    #[test]
    fn sizes_grow_from_small_to_extra_large() {
        assert_eq!(size_scale(Size::Normal), 1.0);
        assert!(size_scale(Size::Small) < 1.0);
        assert!(size_scale(Size::Large) < size_scale(Size::ExtraLarge));
    }

    #[test]
    fn higher_heights_sit_further_up_the_screen() {
        assert_eq!(bottom(Height::Normal), 0.92);
        assert!(bottom(Height::Low) > bottom(Height::Normal));
        assert!(bottom(Height::High) > bottom(Height::Higher));
        assert!(bottom(Height::Normal) > bottom(Height::High));
    }

    #[test]
    fn the_box_is_dark_except_behind_black_letters() {
        assert_eq!(backdrop_rgba(Backdrop::Off, Color::Yellow)[3], 0);
        assert_eq!(&backdrop_rgba(Backdrop::Dark, Color::Yellow)[..3], &[0, 0, 0]);
        assert!(backdrop_rgba(Backdrop::Dark, Color::Yellow)[3] > backdrop_rgba(Backdrop::Light, Color::Yellow)[3]);
        assert_eq!(&backdrop_rgba(Backdrop::Light, Color::Black)[..3], &[0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn choices_are_read_by_their_index() {
        let mut s = Style::default();
        assert!(set_choice(&mut s, "size", 2));
        assert!(set_choice(&mut s, "box", 1));
        assert!(set_choice(&mut s, "shadow", 1));
        assert!(set_choice(&mut s, "height", 3));
        assert!(set_choice(&mut s, "color", 99));
        assert!(!set_choice(&mut s, "nope", 0));
        assert_eq!((s.size, s.backdrop, s.shadow, s.height, s.color), (Size::Large, Backdrop::Light, true, Height::Higher, Color::White));
    }

    #[test]
    fn a_thick_outline_survives_packing() {
        let s = Style { weight: Weight::Bold, outline: Outline::Thick, color: Color::Purple, ..Style::default() };
        set_style(s);
        assert_eq!(style(), s);
    }
}
