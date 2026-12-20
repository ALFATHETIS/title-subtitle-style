//! The plugin run the way VISE runs it, against a stand-in host: hooks, the game's font handed
//! over through the loader, a subtitle through the text call, ticks and overlay frames.
//! Needs the game's font library: `SUBTITLE_STYLE_FONTLIB=<file>`; skipped without it.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use subtitle_style_core::font::{LOADER_HEAD, LOADER_RVA};
use subtitle_style_core::text::{APPLY_TEXT_HEAD, APPLY_TEXT_RVA};
use subtitle_style_vise::abi::*;
use subtitle_style_vise::{GAME_TIMESTAMP, vise_plugin_init};

static HOOKS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());
static TICK: AtomicUsize = AtomicUsize::new(0);
static HUD: AtomicUsize = AtomicUsize::new(0);
static FLAGS: AtomicU64 = AtomicU64::new(0);
static SPEAKING: AtomicU64 = AtomicU64::new(1);
static GIVEN_TEXT: Mutex<Option<Vec<u8>>> = Mutex::new(None);
static DRAWN: Mutex<Vec<[f32; 4]>> = Mutex::new(Vec::new());
static LIBRARY: Mutex<Option<(usize, usize)>> = Mutex::new(None);

unsafe extern "C" fn log(_: *mut c_void, level: i32, msg: StrView) {
    let s = unsafe { std::slice::from_raw_parts(msg.data, msg.len) };
    eprintln!("[vise {level}] {}", String::from_utf8_lossy(s));
}
unsafe extern "C" fn register_tick(_: *mut c_void, f: TickFn, _: *mut c_void, out: *mut Handle) -> Status {
    TICK.store(f as usize, Ordering::SeqCst);
    unsafe { *out = Handle { id: 1, generation: 1 } };
    OK
}
unsafe extern "C" fn register_hud(_: *mut c_void, f: HudFn, _: *mut c_void, out: *mut Handle) -> Status {
    HUD.store(f as usize, Ordering::SeqCst);
    unsafe { *out = Handle { id: 2, generation: 1 } };
    OK
}
unsafe extern "C" fn query_capability(_: *mut c_void, _: StrView, out: *mut i32) -> Status {
    unsafe { *out = 1 };
    OK
}
unsafe extern "C" fn invoke_native(_: *mut c_void, hash: u64, call: *mut NativeCtx) -> Status {
    let call = unsafe { &mut *call };
    call.return_count = 1;
    call.returns[0] = match hash {
        0x720E_1FEE_B8C2_F549 => FLAGS.load(Ordering::SeqCst),
        0x0FE6_A190_5D35_3621 => SPEAKING.load(Ordering::SeqCst),
        _ => return ERR_NOT_SUPPORTED,
    };
    OK
}
unsafe extern "C" fn target_image(_: *mut c_void, out: *mut TargetImage) -> Status {
    let out = unsafe { &mut *out };
    out.coff_timestamp = GAME_TIMESTAMP;
    out.base_address = 0x1_4000_0000;
    out.image_size = 0x0B00_0000;
    OK
}

/// The game's own functions behind the hooks.
unsafe extern "win64" fn game_apply_text(_: usize, _: usize, text: usize, _: u32) -> u64 {
    let bytes = unsafe { std::ffi::CStr::from_ptr(text as *const std::ffi::c_char) }.to_bytes().to_vec();
    *GIVEN_TEXT.lock().unwrap() = Some(bytes);
    7
}
/// Answers with a UI string block: 12 bytes of header, then `memory:$HEX,len,`.
unsafe extern "win64" fn game_build_address(_: usize, out: *mut usize, _: *const c_void) {
    let (addr, len) = LIBRARY.lock().unwrap().unwrap();
    let mut block = vec![0u8; 12];
    block.extend(format!("memory:${addr:X},{len},0:ui_fonts").as_bytes());
    block.push(0);
    // The game's blocks are aligned; the low bits of the answer are a tag.
    let mut words = vec![0u64; block.len().div_ceil(8)];
    unsafe { std::ptr::copy_nonoverlapping(block.as_ptr(), words.as_mut_ptr().cast::<u8>(), block.len()) };
    let leaked = Box::leak(words.into_boxed_slice());
    unsafe { *out = leaked.as_ptr() as usize | 1 };
}

unsafe extern "C" fn register_hook(_: *mut c_void, d: *const HookDesc, out: *mut Handle) -> Status {
    let d = unsafe { &*d };
    let expected = unsafe { std::slice::from_raw_parts(d.expected, d.expected_len as usize) };
    let original: usize = match d.target_rva {
        r if r == APPLY_TEXT_RVA => {
            assert_eq!(expected, APPLY_TEXT_HEAD);
            game_apply_text as *const () as usize
        }
        r if r == LOADER_RVA as u64 => {
            assert_eq!(expected, LOADER_HEAD);
            game_build_address as *const () as usize
        }
        r => panic!("unexpected hook at {r:#x}"),
    };
    unsafe { *d.original = original as *mut c_void };
    HOOKS.lock().unwrap().push((d.target_rva, d.detour as usize));
    unsafe { *out = Handle { id: 3, generation: 1 } };
    OK
}

unsafe extern "C" fn draw_rect(_: *mut c_void, x: f32, y: f32, w: f32, h: f32, _: f32, _: f32, _: f32, a: f32, _: f32) {
    assert!(w > 0.0 && h > 0.0 && a > 0.0);
    DRAWN.lock().unwrap().push([x, y, w, h]);
}

fn host() -> &'static HostApi {
    Box::leak(Box::new(HostApi {
        size: size_of::<HostApi>() as u32,
        abi_major: 1,
        abi_minor: 6,
        ctx: std::ptr::null_mut(),
        log,
        register_tick,
        unregister_tick: 0,
        query_capability,
        register_ui: 0,
        unregister_ui: 0,
        invoke_native,
        invoke_interface: 0,
        resolve_native_name: 0,
        is_menu_open: 0,
        target_image,
        subscribe_event: 0,
        unsubscribe_event: 0,
        emit_event: 0,
        register_script: 0,
        unregister_script: 0,
        script_wait: 0,
        register_hud,
        unregister_hud: 0,
        register_key: 0,
        unregister_key: 0,
        register_pause_entry: 0,
        unregister_pause_entry: 0,
        set_pause_page_active: 0,
        return_to_pause_entry: 0,
        register_hook,
        unregister_hook: 0,
    }))
}

fn tick() {
    let f: TickFn = unsafe { std::mem::transmute(TICK.load(Ordering::SeqCst)) };
    unsafe { f(std::ptr::null_mut(), 1.0 / 30.0) };
}

/// One overlay frame on a 1920×1080 screen; the rectangles drawn.
fn frame() -> Vec<[f32; 4]> {
    let f: HudFn = unsafe { std::mem::transmute(HUD.load(Ordering::SeqCst)) };
    let api = DrawApi {
        size: size_of::<DrawApi>() as u32,
        ctx: std::ptr::null_mut(),
        viewport_width: 1920.0,
        viewport_height: 1080.0,
        draw_rect,
        draw_rect_outline: 0,
        draw_line: 0,
        draw_text: 0,
        measure_text: 0,
    };
    DRAWN.lock().unwrap().clear();
    unsafe { f(std::ptr::null_mut(), &api) };
    DRAWN.lock().unwrap().clone()
}

/// Ticks and frames for `secs` seconds of game time; the rectangles of the last frame.
fn play(secs: f32) -> Vec<[f32; 4]> {
    let mut last = Vec::new();
    for _ in 0..(secs * 30.0).ceil() as usize {
        tick();
        last = frame();
        std::thread::sleep(std::time::Duration::from_millis(33));
    }
    last
}

#[test]
fn runs_as_a_vise_plugin() {
    let Some(path) = std::env::var_os("SUBTITLE_STYLE_FONTLIB") else {
        eprintln!("SUBTITLE_STYLE_FONTLIB not set: skipped");
        return;
    };
    let lib: &'static [u8] = Box::leak(std::fs::read(path).expect("font library").into_boxed_slice());
    *LIBRARY.lock().unwrap() = Some((lib.as_ptr() as usize, lib.len()));

    let mut info = unsafe { std::mem::zeroed::<PluginInfo>() };
    assert_eq!(unsafe { vise_plugin_init(host(), &mut info) }, OK);
    assert_eq!((info.abi_major, info.abi_minor), (1, 6));
    let hooks = HOOKS.lock().unwrap().clone();
    let detour = |rva: u64| hooks.iter().find(|h| h.0 == rva).expect("hooked").1;

    // The game loads its UI movies; the font library is among them.
    let builder: unsafe extern "win64" fn(usize, *mut usize, *const [usize; 2]) = unsafe { std::mem::transmute(detour(LOADER_RVA as u64)) };
    let mut out = 0usize;
    unsafe { builder(0, &mut out, &[0usize, 0]) };
    assert!(subtitle_style_core::present::draws_itself(), "the game's font was not kept");

    // A subtitle passes the text call: the game is given an empty line, ours is drawn.
    let mut node = vec![0u8; 0x200];
    node[0x80..0x88].copy_from_slice(&0xcce1_f246_099d_99b5u64.to_le_bytes());
    for (i, v) in [1u32, 1, 1, 0].iter().enumerate() {
        node[0x58 + i * 4..0x5c + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    let mut text = "Ne kadar çok bulursak, o kadar iyi değer biçtirir.".as_bytes().to_vec();
    text.resize(1100, 0);
    let apply: unsafe extern "win64" fn(usize, usize, usize, u32) -> u64 = unsafe { std::mem::transmute(detour(APPLY_TEXT_RVA)) };
    let ret = unsafe { apply(node.as_ptr() as usize, 0, text.as_ptr() as usize, 1) };
    assert_eq!(ret, 7, "the game's own result comes back");
    assert_eq!(GIVEN_TEXT.lock().unwrap().as_deref(), Some(&b""[..]));

    // Other text is passed through untouched.
    let mut other = node.clone();
    other[0x80..0x84].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    unsafe { apply(other.as_ptr() as usize, 0, text.as_ptr() as usize, 1) };
    assert!(GIVEN_TEXT.lock().unwrap().as_deref().unwrap().starts_with(b"Ne kadar"));

    let drawn = play(1.0);
    assert!(drawn.len() > 100, "only {} rectangles", drawn.len());
    let (top, bottom) = drawn.iter().fold((f32::MAX, 0f32), |(t, b), r| (t.min(r[1]), b.max(r[1] + r[3])));
    assert!(top > 900.0 && bottom <= 1080.0 * 0.92 + 1.0, "drawn between {top} and {bottom}");
    eprintln!("{} rectangles between y {top} and {bottom}", drawn.len());

    // Paused: nothing; resumed: back.
    FLAGS.store(1, Ordering::SeqCst);
    assert!(play(0.5).is_empty(), "drawn while paused");
    FLAGS.store(0, Ordering::SeqCst);
    assert!(!play(0.2).is_empty(), "not back after the pause");

    // The voice stops: the line goes shortly after.
    SPEAKING.store(0, Ordering::SeqCst);
    assert!(play(0.7).is_empty(), "still drawn after the voice stopped");

    // Two speakers in one line come in the game's colour markup: still ours, on two rows.
    let span = |drawn: &[[f32; 4]]| drawn.iter().fold((f32::MAX, 0f32), |(t, b), r| (t.min(r[1]), b.max(r[1] + r[3])));
    SPEAKING.store(2, Ordering::SeqCst);
    let font = |c: &str, s: &str| format!("<FONT FACE = '$Font2' SIZE = '20' COLOR = '#{c}' LETTERSPACING = '0.000000' KERNING = '0'>{s}</FONT>");
    let mut two = format!("{}<br>{}", font("B4B4B4", "Sevebilir miyim?"), font("FFFFFF", "Tabii ki, kızım.")).into_bytes();
    two.resize(1100, 0);
    unsafe { apply(node.as_ptr() as usize, 0, two.as_ptr() as usize, 1) };
    assert_eq!(GIVEN_TEXT.lock().unwrap().as_deref(), Some(&b""[..]), "a two-speaker line went back to the game");
    let (top2, bottom2) = span(&play(0.3));
    assert!(bottom2 - top2 > 1.6 * (bottom - top), "not two rows: {top2}..{bottom2}");

    // The other subtitle box shows its own line: both stay, the new one below.
    let mut second = node.clone();
    second[0x84..0x88].copy_from_slice(&0xa00b_6adeu32.to_le_bytes());
    let mut third = b"Siktir git.".to_vec();
    third.resize(1100, 0);
    unsafe { apply(second.as_ptr() as usize, 0, third.as_ptr() as usize, 1) };
    assert_eq!(GIVEN_TEXT.lock().unwrap().as_deref(), Some(&b""[..]));
    let (top3, bottom3) = span(&play(0.3));
    eprintln!("two rows {top2}..{bottom2}, three rows {top3}..{bottom3}");
    assert!(top3 < top2 - 0.6 * (bottom - top) && (bottom3 - bottom2).abs() < 6.0, "both lines not kept: {top3}..{bottom3}");
}
