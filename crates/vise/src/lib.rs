//! Subtitle Style as a VISE native plugin (ABI 1.6) for Windows runners: the game's subtitles
//! redrawn in its own font. VISE hooks the game's text call and font loader for us, ticks on the
//! script thread (pause and voice), and draws our picture as rectangles on its overlay.

pub mod abi;
pub mod settings;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use abi::*;
use subtitle_style_core::rects::{Rect, rects};
use subtitle_style_core::text::{APPLY_TEXT_HEAD, APPLY_TEXT_RVA, on_apply_text};
use subtitle_style_core::{font, present, style, timing};

/// Game 1.0.2.1, by its COFF time stamp.
pub const GAME_TIMESTAMP: u32 = 0x6AF7_83D4;
/// `MISC::_GET_PAUSE_STATE_FLAGS` and `AUDIO::_IS_ANY_SPEECH_OR_CONVERSATION_PLAYING`.
const PAUSE_FLAGS: u64 = 0x720E_1FEE_B8C2_F549;
const SPEECH_PLAYING: u64 = 0x0FE6_A190_5D35_3621;
pub const SETTINGS_FILE: &str = "subtitle-style.ini";

static HOST: AtomicPtr<HostApi> = AtomicPtr::new(std::ptr::null_mut());
static APPLY_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The picture on screen as rectangles, under its key.
static SHAPES: Mutex<Option<(present::Key, Vec<Rect>)>> = Mutex::new(None);
static SETTINGS_SEEN: Mutex<(Option<Instant>, Option<SystemTime>)> = Mutex::new((None, None));
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn host() -> Option<&'static HostApi> {
    // SAFETY: set once from init to the host table, which outlives the plugin.
    unsafe { HOST.load(Ordering::Acquire).as_ref() }
}

fn log(level: i32, msg: &str) {
    if let Some(h) = host() {
        // SAFETY: a borrowed view for the call.
        unsafe { (h.log)(h.ctx, level, StrView::borrow(msg)) };
    }
}

type ApplyText = unsafe extern "win64" fn(usize, usize, usize, u32) -> u64;

/// In place of `fwuiText::ApplyText(node, display, text, dirty)`.
unsafe extern "win64" fn apply_text(node: usize, display: usize, text: usize, dirty: u32) -> u64 {
    // SAFETY: the game's own arguments for this call.
    let given = catch_unwind(AssertUnwindSafe(|| unsafe { on_apply_text(node, text) })).ok().flatten();
    let text = given.map_or(text, |p| p as usize);
    // SAFETY: VISE wrote the way to the original before the hook went live.
    unsafe {
        let original: ApplyText = std::mem::transmute(APPLY_ORIGINAL.load(Ordering::Acquire));
        original(node, display, text, dirty)
    }
}

unsafe extern "C" fn tick(_user: *mut c_void, _dt: f64) {
    let _ = catch_unwind(|| {
        let Some(h) = host() else { return };
        let ask = |hash: u64| -> Option<u64> {
            let mut call = NativeCtx::default();
            // SAFETY: on the script tick thread; neither native takes arguments.
            let st = unsafe { (h.invoke_native)(h.ctx, hash, &mut call) };
            (st == OK && call.return_count >= 1).then_some(call.returns[0])
        };
        timing::note_tick(ask(PAUSE_FLAGS), ask(SPEECH_PLAYING).map(|v| v & 0xFF != 0));
        reload_settings();
    });
}

/// Reads the settings file again when it changed (checked once a second); writes it when missing.
fn reload_settings() {
    let mut seen = SETTINGS_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.0.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
        return;
    }
    seen.0 = Some(Instant::now());
    let Some(path) = DIR.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|d| d.join(SETTINGS_FILE)) else { return };
    let Ok(meta) = std::fs::metadata(&path) else {
        if std::fs::write(&path, settings::default_file()).is_ok() {
            log(LOG_INFO, &format!("wrote {}", path.display()));
        }
        return;
    };
    let modified = meta.modified().ok();
    if modified == seen.1 {
        return;
    }
    seen.1 = modified;
    if let Ok(text) = std::fs::read_to_string(&path) {
        let s = settings::parse(&text);
        style::update(|cur| *cur = s);
        log(LOG_INFO, &format!("settings: {s:?}"));
    }
}

unsafe extern "C" fn hud(_user: *mut c_void, draw: *const DrawApi) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: VISE lends the table for this call.
        let Some(d) = (unsafe { draw.as_ref() }) else { return };
        if (d.size as usize) < std::mem::offset_of!(DrawApi, draw_rect) + 8 {
            return;
        }
        let Some(shown) = present::frame(d.viewport_width, d.viewport_height) else { return };
        let mut shapes = SHAPES.lock().unwrap_or_else(|e| e.into_inner());
        if shapes.as_ref().map(|s| s.0) != Some(shown.key) {
            *shapes = Some((shown.key, rects(&shown.img)));
        }
        let Some((_, list)) = shapes.as_ref() else { return };
        for r in list {
            let c = r.rgba.map(|v| f32::from(v) / 255.0);
            // SAFETY: the host's own draw function with its own context, during its callback.
            unsafe {
                (d.draw_rect)(d.ctx, shown.x + r.x as f32, shown.y + r.y as f32, r.w as f32, r.h as f32, c[0], c[1], c[2], c[3], 0.0)
            };
        }
    }));
}

/// Registers a hook on game function `rva` checked by its first bytes; `original` gets the way back.
fn hook(h: &HostApi, rva: u64, expected: &'static [u8], detour: *const c_void, original: &AtomicUsize) -> Result<(), Status> {
    let desc = HookDesc {
        size: size_of::<HookDesc>() as u32,
        flags: 0,
        target_rva: rva,
        detour,
        original: original.as_ptr().cast(),
        expected: expected.as_ptr(),
        expected_len: expected.len() as u32,
        reserved: 0,
    };
    let mut handle = Handle::default();
    // SAFETY: a filled descriptor; the detour has the hooked function's signature.
    match unsafe { (h.register_hook)(h.ctx, &desc, &mut handle) } {
        OK => Ok(()),
        e => Err(e),
    }
}

fn capable(h: &HostApi, name: &'static str) -> bool {
    let mut present = 0;
    // SAFETY: a borrowed name and an out value.
    unsafe { (h.query_capability)(h.ctx, StrView::of(name), &mut present) == OK && present != 0 }
}

/// The folder this plugin was loaded from.
#[cfg(windows)]
fn own_dir() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    unsafe extern "system" {
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    }
    const FROM_ADDRESS: u32 = 4;
    const UNCHANGED_REFCOUNT: u32 = 2;
    let mut module = std::ptr::null_mut();
    let mut buf = vec![0u16; 4096];
    // SAFETY: an address inside this module, and a buffer of the size given.
    unsafe {
        if GetModuleHandleExW(FROM_ADDRESS | UNCHANGED_REFCOUNT, own_dir as *const () as *const u16, &mut module) == 0 {
            return None;
        }
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])).parent().map(PathBuf::from)
    }
}

#[cfg(not(windows))]
fn own_dir() -> Option<PathBuf> {
    std::env::var_os("SUBTITLE_STYLE_DIR").map(PathBuf::from)
}

fn start(h: &HostApi) -> Status {
    let mut image = TargetImage { size: size_of::<TargetImage>() as u32, coff_timestamp: 0, base_address: 0, image_size: 0, build: StrView::of("") };
    // SAFETY: an out record of its declared size.
    if unsafe { (h.target_image)(h.ctx, &mut image) } != OK || image.coff_timestamp != GAME_TIMESTAMP {
        log(LOG_WARN, "Subtitle Style needs game 1.0.2.1: not active");
        return ERR_NOT_SUPPORTED;
    }
    if !capable(h, "hooks") || !capable(h, "overlay_draw") {
        log(LOG_WARN, "Subtitle Style needs a VISE with hooks and overlay drawing (ABI 1.6): not active");
        return ERR_NOT_SUPPORTED;
    }
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = own_dir();
    reload_settings();
    if let Err(e) = hook(h, APPLY_TEXT_RVA, &APPLY_TEXT_HEAD, apply_text as *const c_void, &APPLY_ORIGINAL) {
        log(LOG_WARN, &format!("Subtitle Style could not hook the game's text call (status {e}): not active"));
        return ERR_NOT_SUPPORTED;
    }
    if let Err(e) = hook(h, font::LOADER_RVA as u64, &font::LOADER_HEAD, font::build_address as *const c_void, &font::ORIGINAL) {
        log(LOG_WARN, &format!("Subtitle Style could not reach the game's font (status {e}): colour and bold only"));
    }
    let mut handle = Handle::default();
    // SAFETY: plain callbacks with no user data.
    unsafe {
        if (h.register_tick)(h.ctx, tick, std::ptr::null_mut(), &mut handle) != OK {
            log(LOG_WARN, "Subtitle Style: no tick, so no pause or voice timing");
        }
        if (h.register_hud)(h.ctx, hud, std::ptr::null_mut(), &mut handle) != OK {
            log(LOG_WARN, "Subtitle Style: no overlay, colour and bold only");
        }
    }
    log(LOG_INFO, "Subtitle Style ready");
    OK
}

/// # Safety
/// Called by VISE with its host table and an info record to fill.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vise_plugin_init(host: *const HostApi, info: *mut PluginInfo) -> Status {
    catch_unwind(|| {
        // SAFETY: VISE passes valid pointers for the call; the host table lives on.
        let (Some(h), Some(info)) = (unsafe { host.as_ref() }, unsafe { info.as_mut() }) else { return abi::ERR_ABI_MISMATCH };
        *info = PluginInfo {
            size: size_of::<PluginInfo>() as u32,
            abi_major: ABI_MAJOR,
            abi_minor: ABI_MINOR,
            name: StrView::of("Subtitle Style"),
            version: StrView::of(env!("CARGO_PKG_VERSION")),
            author: StrView::of("Subtitle Style contributors"),
        };
        if !compatible(h.size, h.abi_major, h.abi_minor) {
            return ERR_ABI_MISMATCH;
        }
        HOST.store(host as *mut HostApi, Ordering::Release);
        start(h)
    })
    .unwrap_or(abi::ERR_ABI_MISMATCH)
}
