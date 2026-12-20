//! Subtitle Style for PengVIn: the game's subtitles redrawn in its own font with the player's
//! choices, from PengVIn's Mods settings page.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, OnceLock};

use pengvin_mod::config::ConfigId;
use pengvin_mod::hooks::Regs;
use pengvin_mod::overlay::Overlay;
use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};
use subtitle_style_core::style::{SETTINGS, set_choice, update};
use subtitle_style_core::text::{APPLY_TEXT_RVA, APPLY_TEXT_SITE_BYTES, APPLY_TEXT_SITE_RVA, on_apply_text};
use subtitle_style_core::{font, present, timing};

/// `MISC::_GET_PAUSE_STATE_FLAGS` and `AUDIO::_IS_ANY_SPEECH_OR_CONVERSATION_PLAYING`.
const PAUSE_FLAGS: u64 = 0x720E_1FEE_B8C2_F549;
const SPEECH_PLAYING: u64 = 0x0FE6_A190_5D35_3621;

static HOST: OnceLock<Host> = OnceLock::new();
/// The canvas on screen and the picture it holds.
static CANVAS: Mutex<Option<(u32, present::Key)>> = Mutex::new(None);

pub struct SubtitleStyle;

/// `user` is the setting's index in [`SETTINGS`].
unsafe extern "C" fn on_choice(user: usize, _: ConfigId, index: u32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some((key, ..)) = SETTINGS.get(user) {
            update(|s| {
                set_choice(s, key, index);
            });
        }
    }));
}

unsafe extern "C" fn before_apply_text(_user: usize, regs: *mut Regs) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the host passes the live register file for this call.
        let regs = unsafe { &mut *regs };
        // SAFETY: ApplyText's node and text, about to be used by the game itself.
        if let Some(text) = unsafe { on_apply_text(regs.rcx as usize, regs.r8 as usize) } {
            regs.r8 = text as u64;
        }
    }));
}

fn install_text_hook(host: Host) -> Result<(), String> {
    let base = host.title_base();
    let site = base + APPLY_TEXT_SITE_RVA as usize;
    let mut bytes = [0u8; 5];
    if (host.title_image_size() as usize) < APPLY_TEXT_SITE_RVA as usize + 5
        || !host.memory().read(site, &mut bytes)
        || bytes != APPLY_TEXT_SITE_BYTES
    {
        return Err("subtitle text call not found (not game 1.0.2.1?): subtitles left as they are".into());
    }
    // SAFETY: a direct Win64 call to ApplyText; the callback only swaps the text argument.
    if !unsafe { host.hooks().stage_call(site, base + APPLY_TEXT_RVA as usize, Some(before_apply_text), None, 0, None, false) } {
        return Err("could not hook the UI text call (another mod hooks it?)".into());
    }
    Ok(())
}

fn install_font_hook(host: Host) -> Result<(), String> {
    let target = host.title_base() + font::LOADER_RVA;
    // SAFETY: the loader's entry, checked by its first bytes; the detour has its signature.
    let ok = unsafe {
        host.hooks().install_detour_into(target, Some(&font::LOADER_HEAD), font::build_address as *const () as usize, &font::ORIGINAL)
    };
    if ok { Ok(()) } else { Err("the game's movie loader is not the one of 1.0.2.1".into()) }
}

impl NativeMod for SubtitleStyle {
    const HAS_OVERLAY: bool = true;

    fn init(host: Host) -> Result<Self, String> {
        let _ = HOST.set(host);
        if let Err(why) = install_text_hook(host) {
            host.log(LogLevel::Warn, &format!("not active: {why}"));
        }
        if let Err(why) = install_font_hook(host) {
            host.log(LogLevel::Warn, &format!("no game font, colour and bold only: {why}"));
        }
        Ok(Self)
    }

    fn register(&self, host: Host) -> Result<(), String> {
        let cfg = host.config();
        for (i, (key, label, names, default)) in SETTINGS.iter().enumerate() {
            let id = cfg
                .register_choice(key, label, &describe(key), names, *default, Some(on_choice), i)
                .ok_or_else(|| format!("failed to register '{key}'"))?;
            let saved = cfg.get_choice(id);
            update(|s| {
                set_choice(s, key, saved);
            });
        }
        host.log(LogLevel::Info, &format!("settings: {:?}", subtitle_style_core::style::style()));
        Ok(())
    }

    fn tick(&self, _frame: u32, _dt: f64, _player_ready: bool) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let Some(host) = HOST.get() else { return };
            let natives = host.natives();
            if !natives.on_script_thread() {
                return;
            }
            let ask = |hash: u64| -> Option<u64> {
                // SAFETY: on the script thread; both natives take no arguments and return one cell.
                natives.exists(hash).then(|| unsafe { natives.call::<1>(hash, &[]) }).flatten().map(|[v]| v)
            };
            timing::note_tick(ask(PAUSE_FLAGS), ask(SPEECH_PLAYING).map(|v| v & 0xFF != 0));
        }));
    }

    fn overlay(&self, surface: &Overlay) {
        let _ = catch_unwind(AssertUnwindSafe(|| draw(surface)));
    }
}

fn describe(key: &str) -> String {
    match key {
        "weight" => "Letter thickness of subtitles.",
        "outline" => "Outline around subtitle letters.",
        "color" => "Colour of subtitle letters.",
        "size" => "Size of subtitle letters.",
        "box" => "A see-through box behind subtitles.",
        "shadow" => "A soft shadow under subtitle letters.",
        "height" => "How high subtitles sit on the screen.",
        _ => "",
    }
    .to_owned()
}

/// Every frame: the current picture into a canvas (a new canvas for each new picture) and on
/// screen, or nothing.
fn draw(surface: &Overlay) {
    let shown = present::frame(surface.width, surface.height);
    let mut canvas = CANVAS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = shown else { return };
    if canvas.as_ref().map(|c| c.1) != Some(s.key) {
        if let Some((old, _)) = canvas.take() {
            surface.canvas_destroy(old);
        }
        let Some(id) = surface.canvas_create(s.img.w, s.img.h) else { return };
        if !surface.canvas_update(id, &s.img.rgba, s.img.w * 4) {
            surface.canvas_destroy(id);
            return;
        }
        *canvas = Some((id, s.key));
    }
    if let Some((id, _)) = *canvas {
        surface.canvas_draw(id, s.x, s.y, s.img.w as f32, s.img.h as f32, [1.0, 1.0, 1.0, 1.0]);
    }
}

declare_mod!(SubtitleStyle);
