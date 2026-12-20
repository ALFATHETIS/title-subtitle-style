//! The VISE native plugin ABI 1.6 (`vise.h`), the parts this plugin uses. Unused host functions
//! are kept as plain addresses so the table keeps its layout.

use std::ffi::c_void;

pub type Status = i32;
pub const OK: Status = 0;
pub const ERR_ABI_MISMATCH: Status = 2;
pub const ERR_NOT_SUPPORTED: Status = 3;

pub const ABI_MAJOR: u16 = 1;
pub const ABI_MINOR: u16 = 6;

pub const LOG_INFO: i32 = 2;
pub const LOG_WARN: i32 = 3;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct StrView {
    pub data: *const u8,
    pub len: usize,
}

impl StrView {
    pub const fn of(s: &'static str) -> Self {
        Self { data: s.as_ptr(), len: s.len() }
    }
    pub fn borrow(s: &str) -> Self {
        Self { data: s.as_ptr(), len: s.len() }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Handle {
    pub id: u32,
    pub generation: u32,
}

pub type TickFn = unsafe extern "C" fn(user: *mut c_void, dt: f64);
pub type HudFn = unsafe extern "C" fn(user: *mut c_void, draw: *const DrawApi);

#[repr(C)]
pub struct DrawApi {
    pub size: u32,
    pub ctx: *mut c_void,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub draw_rect: unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32),
    pub draw_rect_outline: usize,
    pub draw_line: usize,
    pub draw_text: usize,
    pub measure_text: usize,
}

pub const NATIVE_MAX_ARGS: usize = 32;

#[repr(C)]
pub struct NativeCtx {
    pub size: u32,
    pub arg_count: u32,
    pub return_count: u32,
    pub flags: u32,
    pub args: [u64; NATIVE_MAX_ARGS],
    pub returns: [u64; 4],
}

impl Default for NativeCtx {
    fn default() -> Self {
        Self { size: size_of::<Self>() as u32, arg_count: 0, return_count: 0, flags: 0, args: [0; NATIVE_MAX_ARGS], returns: [0; 4] }
    }
}

#[repr(C)]
pub struct TargetImage {
    pub size: u32,
    pub coff_timestamp: u32,
    pub base_address: u64,
    pub image_size: u64,
    pub build: StrView,
}

#[repr(C)]
pub struct HookDesc {
    pub size: u32,
    pub flags: u32,
    pub target_rva: u64,
    pub detour: *const c_void,
    pub original: *mut *mut c_void,
    pub expected: *const u8,
    pub expected_len: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct HostApi {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub ctx: *mut c_void,
    pub log: unsafe extern "C" fn(*mut c_void, i32, StrView),
    pub register_tick: unsafe extern "C" fn(*mut c_void, TickFn, *mut c_void, *mut Handle) -> Status,
    pub unregister_tick: usize,
    pub query_capability: unsafe extern "C" fn(*mut c_void, StrView, *mut i32) -> Status,
    pub register_ui: usize,
    pub unregister_ui: usize,
    pub invoke_native: unsafe extern "C" fn(*mut c_void, u64, *mut NativeCtx) -> Status,
    pub invoke_interface: usize,
    pub resolve_native_name: usize,
    pub is_menu_open: usize,
    pub target_image: unsafe extern "C" fn(*mut c_void, *mut TargetImage) -> Status,
    pub subscribe_event: usize,
    pub unsubscribe_event: usize,
    pub emit_event: usize,
    pub register_script: usize,
    pub unregister_script: usize,
    pub script_wait: usize,
    pub register_hud: unsafe extern "C" fn(*mut c_void, HudFn, *mut c_void, *mut Handle) -> Status,
    pub unregister_hud: usize,
    pub register_key: usize,
    pub unregister_key: usize,
    pub register_pause_entry: usize,
    pub unregister_pause_entry: usize,
    pub set_pause_page_active: usize,
    pub return_to_pause_entry: usize,
    pub register_hook: unsafe extern "C" fn(*mut c_void, *const HookDesc, *mut Handle) -> Status,
    pub unregister_hook: usize,
}

#[repr(C)]
pub struct PluginInfo {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub name: StrView,
    pub version: StrView,
    pub author: StrView,
}

/// The host can run this plugin: same major ABI, at least our minor, a table at least as large.
pub fn compatible(size: u32, major: u16, minor: u16) -> bool {
    size as usize >= size_of::<HostApi>() && major == ABI_MAJOR && minor >= ABI_MINOR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_table_has_the_layout_of_abi_1_6() {
        // 8 bytes of header and context, then 27 function slots.
        assert_eq!(size_of::<HostApi>(), 16 + 27 * 8);
    }

    #[test]
    fn the_native_call_record_has_the_layout_of_vise_h() {
        assert_eq!(size_of::<NativeCtx>(), 16 + 32 * 8 + 4 * 8);
    }

    #[test]
    fn hook_and_image_records_have_the_layout_of_vise_h() {
        assert_eq!(size_of::<HookDesc>(), 48);
        assert_eq!(size_of::<TargetImage>(), 40);
        assert_eq!(std::mem::offset_of!(DrawApi, draw_rect), 24);
    }

    #[test]
    fn older_or_other_hosts_are_refused() {
        let full = size_of::<HostApi>() as u32;
        assert!(compatible(full, 1, 6));
        assert!(compatible(full + 64, 1, 7));
        assert!(!compatible(full, 1, 5));
        assert!(!compatible(full, 2, 6));
        assert!(!compatible(full - 8, 1, 6));
    }
}
