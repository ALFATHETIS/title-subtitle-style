//! The game's UI text call, `fwuiText::ApplyText(node, display, text, dirty)` (RVA
//! [`APPLY_TEXT_RVA`]): every piece of UI text passes it. Subtitles are known by their element and
//! handed to the presenter; the game is given an empty line (we draw it) or, without the game's
//! font, its own text markup for colour and bold.

use std::cell::RefCell;
use std::ffi::CString;

use crate::style::{Style, Weight, fill_rgba};

pub const APPLY_TEXT_RVA: u64 = 0x01F6_9AA0;
/// ApplyText's first instructions (game 1.0.2.1).
pub const APPLY_TEXT_HEAD: [u8; 8] = [0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28];
/// Its call in the text node's update method, and the bytes of that call.
pub const APPLY_TEXT_SITE_RVA: u64 = 0x07BE_F0D;
pub const APPLY_TEXT_SITE_BYTES: [u8; 5] = [0xE8, 0x8E, 0xAB, 0x7A, 0x01];

/// Low half of the subtitle element's name (the high half differs per element instance).
pub const SUBTITLE_NAME: u32 = 0x099D_99B5;
/// The subtitle element's style words at `+0x58..+0x68`.
pub const SUBTITLE_IDS: [u32; 4] = [1, 1, 1, 0];
/// The longest text read from the game's buffer (lines with colour markup run long).
const LONGEST: usize = 4096;

pub fn is_subtitle(name: u64, ids: [u32; 4]) -> bool {
    name as u32 == SUBTITLE_NAME && ids == SUBTITLE_IDS
}

/// The text up to its NUL; `None` when empty or without a NUL in `raw`.
pub fn parse_line(raw: &[u8]) -> Option<String> {
    let end = raw.iter().position(|&b| b == 0)?;
    (end > 0).then(|| String::from_utf8_lossy(&raw[..end]).into_owned())
}

/// The words of a line the game has put in its text markup: speaker colours (`<FONT …>`) gone,
/// `<br>` as a new row, entities as their characters. Text without markup is returned as it is.
pub fn plain_text(text: &str) -> String {
    if !text.contains(['<', '&']) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('<') {
            let Some(close) = rest.find('>') else { break };
            let name = rest[1..close].trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
            if name.eq_ignore_ascii_case("br") {
                out.push('\n');
            }
            rest = &rest[close + 1..];
        } else {
            let entity = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&apos;", '\''), ("&#39;", '\''), ("&nbsp;", ' ')]
                .into_iter()
                .find(|(e, _)| rest.starts_with(e));
            match entity {
                Some((e, c)) => {
                    out.push(c);
                    rest = &rest[e.len()..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        }
    }
    out.push_str(rest);
    out
}

/// The line in the game's text markup for the chosen colour and weight, its markup escaped.
pub fn html_wrap(text: &str, style: Style) -> String {
    let [r, g, b, _] = fill_rgba(style.color);
    let escaped = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let body = if style.weight == Weight::Bold { format!("<b>{escaped}</b>") } else { escaped };
    format!("<FONT COLOR='#{r:02X}{g:02X}{b:02X}'>{body}</FONT>")
}

thread_local! {
    /// The text handed to the game for the current call; the game copies it.
    static GIVEN: RefCell<CString> = RefCell::new(CString::default());
}

static EMPTY: [u8; 1] = [0];

/// Called with ApplyText's `node` and `text` before the game runs it: the text to give the game
/// instead, or `None` to leave the call as it is.
///
/// # Safety
/// `node` and `text` are ApplyText's own arguments for a live call: a text node, and a
/// NUL-terminated buffer at least [`LONGEST`] bytes long or ending in a NUL before.
pub unsafe fn on_apply_text(node: usize, text: usize) -> Option<*const u8> {
    if node < 0x10000 || text < 0x10000 {
        return None;
    }
    // SAFETY: `node` is the game's live text node; the fields read are plain words inside it.
    let (name, ids) = unsafe {
        let n = node as *const u32;
        (((node + 0x80) as *const u64).read_unaligned(), [*n.add(0x58 / 4), *n.add(0x5c / 4), *n.add(0x60 / 4), *n.add(0x64 / 4)])
    };
    if !is_subtitle(name, ids) {
        return None;
    }
    // SAFETY: the game's text buffer for this call, read up to its NUL within LONGEST bytes.
    let raw = unsafe { std::slice::from_raw_parts(text as *const u8, nul_within(text, LONGEST)?) };
    let line = plain_text(&parse_line(raw)?);
    if line.trim().is_empty() {
        return None;
    }
    crate::present::new_line(node, &line);
    if crate::present::draws_itself() {
        return Some(EMPTY.as_ptr());
    }
    let wrapped = CString::new(html_wrap(&line, crate::style::style())).ok()?;
    Some(GIVEN.with(|g| {
        *g.borrow_mut() = wrapped;
        g.borrow().as_ptr().cast()
    }))
}

/// Length up to and including the first NUL within `most` bytes from `at`.
fn nul_within(at: usize, most: usize) -> Option<usize> {
    // SAFETY: (caller) bytes up to the NUL are readable; we stop at the first one.
    (0..most).find(|&i| unsafe { *((at + i) as *const u8) } == 0).map(|i| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Color, Outline};

    #[test]
    fn empty_text_is_no_line() {
        assert_eq!(parse_line(b"\0rest"), None);
    }

    #[test]
    fn text_stops_at_the_terminator() {
        assert_eq!(parse_line(b"Merhaba~n~Ayla\0junk").as_deref(), Some("Merhaba~n~Ayla"));
    }

    #[test]
    fn unterminated_text_is_no_line() {
        assert_eq!(parse_line(b"abc"), None);
    }

    #[test]
    fn a_normal_line_gets_the_colour() {
        let s = Style { color: Color::Yellow, ..Style::default() };
        assert_eq!(html_wrap("Merhaba", s), "<FONT COLOR='#FFEB3B'>Merhaba</FONT>");
    }

    #[test]
    fn a_bold_line_gets_bold_tags() {
        let s = Style { weight: Weight::Bold, color: Color::Red, ..Style::default() };
        assert_eq!(html_wrap("Merhaba", s), "<FONT COLOR='#E53935'><b>Merhaba</b></FONT>");
    }

    #[test]
    fn markup_characters_in_a_line_are_escaped() {
        let s = Style { outline: Outline::Off, color: Color::White, ..Style::default() };
        assert_eq!(html_wrap("A & <B>", s), "<FONT COLOR='#FFFFFF'>A &amp; &lt;B&gt;</FONT>");
    }

    #[test]
    fn the_subtitle_element_is_known_by_its_name_and_ids() {
        assert!(is_subtitle(0xcce1_f246_099d_99b5, [1, 1, 1, 0]));
        assert!(is_subtitle(0xa00b_6ade_099d_99b5, [1, 1, 1, 0]));
    }

    #[test]
    fn other_elements_are_not_subtitles() {
        assert!(!is_subtitle(0xdca9_a448_e8ea_183f, [1, 1, 1, 0]));
        assert!(!is_subtitle(0xcce1_f246_099d_99b5, [1, 1, 3, 0]));
    }

    const TWO_SPEAKERS: &str = "<FONT FACE = '$Font2' SIZE = '20' COLOR = '#B4B4B4' LETTERSPACING = '0.000000' KERNING = '0'>Sevebilir miyim?</FONT><br><FONT FACE = '$Font2' SIZE = '20' COLOR = '#FFFFFF' LETTERSPACING = '0.000000' KERNING = '0'>Tabii ki, kizim.</FONT>";

    #[test]
    fn game_markup_becomes_plain_rows() {
        assert_eq!(plain_text(TWO_SPEAKERS), "Sevebilir miyim?\nTabii ki, kizim.");
    }

    #[test]
    fn every_break_tag_spelling_is_a_new_row() {
        assert_eq!(plain_text("A<br/>B<BR>C<br />D"), "A\nB\nC\nD");
    }

    #[test]
    fn markup_entities_become_their_characters() {
        assert_eq!(plain_text("A &amp; B &lt;3&gt; &quot;x&quot; &apos;y&apos;&nbsp;z"), "A & B <3> \"x\" 'y' z");
    }

    #[test]
    fn plain_text_is_kept_as_it_is() {
        assert_eq!(plain_text("Selam.~n~Naber?"), "Selam.~n~Naber?");
    }

    #[test]
    fn a_marked_up_subtitle_is_taken_over() {
        let mut node = vec![0u8; 0x100];
        node[0x80..0x88].copy_from_slice(&0xa00b_6ade_099d_99b5u64.to_le_bytes());
        for (i, w) in SUBTITLE_IDS.iter().enumerate() {
            node[0x58 + 4 * i..0x5c + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        let text = format!("{TWO_SPEAKERS}\0").into_bytes();
        // SAFETY: a fake node and text buffer that outlive the call.
        let given = unsafe { on_apply_text(node.as_ptr() as usize, text.as_ptr() as usize) };
        assert!(given.is_some(), "a two-speaker line was handed back to the game");
    }

    #[test]
    fn other_nodes_are_left_alone() {
        let mut node = vec![0u8; 0x100];
        node[0x80..0x88].copy_from_slice(&0x1234_5678u64.to_le_bytes());
        let text = b"Merhaba\0".to_vec();
        // SAFETY: a fake node and text buffer that outlive the call.
        assert_eq!(unsafe { on_apply_text(node.as_ptr() as usize, text.as_ptr() as usize) }, None);
    }
}
