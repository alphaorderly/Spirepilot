use eframe::egui::{self, Pos2, Vec2};
use serde_json::Value;

pub const OVERLAY_TITLE: &str = "Spiresmith · Game overlay";

#[derive(Clone, Copy, PartialEq)]
pub struct Bounds {
    pub origin: Pos2,
    pub size: Vec2,
    /// Source pixels per OS logical point (1 for bridges already reporting points).
    pub scale: f32,
}

impl Bounds {
    pub fn for_game(state: &Value, replay: bool) -> Option<Self> {
        let window = &state["window"];
        if !replay
            && (window["minimized"].as_bool() == Some(true)
                || window["focused"].as_bool() == Some(false))
        {
            return None;
        }
        #[cfg(windows)]
        if !replay {
            if let Some(pid) = state["pid"].as_u64() {
                return windows::foreground_client(pid as u32);
            }
        }
        let w = window["width"].as_f64()? as f32;
        let h = window["height"].as_f64()? as f32;
        if w < 100. || h < 100. {
            return None;
        }
        let scale = if window["units"].as_str() == Some("points") {
            1.
        } else {
            (window["scale"].as_f64().unwrap_or(1.) as f32).clamp(0.5, 6.)
        };
        Some(Self {
            origin: egui::pos2(window["x"].as_f64()? as f32, window["y"].as_f64()? as f32),
            size: egui::vec2(w, h),
            scale,
        })
    }
}

pub fn configure_overlay(bounds: Bounds) {
    #[cfg(windows)]
    windows::configure(bounds);
    #[cfg(target_os = "macos")]
    mac::configure();
    let _ = bounds;
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{ffi::c_void, ptr};
    type Hwnd = *mut c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn ClientToScreen(hwnd: Hwnd, point: *mut Point) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn GetDpiForWindow(hwnd: Hwnd) -> u32;
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
        fn SetWindowLongW(hwnd: Hwnd, index: i32, value: i32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: Hwnd, color_key: u32, alpha: u8, flags: u32) -> i32;
        fn SetWindowPos(
            hwnd: Hwnd,
            insert_after: Hwnd,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            flags: u32,
        ) -> i32;
    }
    pub fn foreground_client(game_pid: u32) -> Option<Bounds> {
        let mut owner = 0;
        let mut client = Rect::default();
        let mut origin = Point::default();
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() || IsIconic(hwnd) != 0 {
                return None;
            }
            GetWindowThreadProcessId(hwnd, &mut owner);
            if owner != game_pid
                || GetClientRect(hwnd, &mut client) == 0
                || ClientToScreen(hwnd, &mut origin) == 0
            {
                return None;
            }
            let width = client.right - client.left;
            let height = client.bottom - client.top;
            if width < 100 || height < 100 {
                return None;
            }
            Some(Bounds {
                origin: egui::pos2(origin.x as f32, origin.y as f32),
                size: egui::vec2(width as f32, height as f32),
                scale: (GetDpiForWindow(hwnd) as f32 / 96.).max(1.),
            })
        }
    }
    pub fn configure(bounds: Bounds) {
        // Egui positions viewports in points. Across monitors with different DPI the
        // virtual desktop origin is in physical pixels; position against the game HWND.
        let name: Vec<u16> = OVERLAY_TITLE.encode_utf16().chain(Some(0)).collect();
        let mut owner = 0;
        unsafe {
            let hwnd = FindWindowW(ptr::null(), name.as_ptr());
            if hwnd.is_null() {
                return;
            }
            GetWindowThreadProcessId(hwnd, &mut owner);
            if owner != std::process::id() {
                return;
            }
            const GWL_EXSTYLE: i32 = -20;
            const WS_EX_NOACTIVATE: i32 = 0x08000000;
            const WS_EX_TOOLWINDOW: i32 = 0x80;
            const WS_EX_LAYERED: i32 = 0x00080000;
            const WS_EX_TRANSPARENT: i32 = 0x20;
            const LWA_COLORKEY: u32 = 0x1;
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let next =
                style | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            if next != style {
                SetWindowLongW(hwnd, GWL_EXSTYLE, next);
            }
            // Glow clears immediate viewports to transparent black. Some Windows
            // drivers discard that alpha when presenting to a layered window.
            SetLayeredWindowAttributes(hwnd, 0, 0, LWA_COLORKEY);
            let mut current = Rect::default();
            let (x, y, w, h) = (
                bounds.origin.x.round() as i32,
                bounds.origin.y.round() as i32,
                bounds.size.x.round() as i32,
                bounds.size.y.round() as i32,
            );
            if GetWindowRect(hwnd, &mut current) != 0
                && (
                    current.left,
                    current.top,
                    current.right - current.left,
                    current.bottom - current.top,
                ) == (x, y, w, h)
            {
                return;
            }
            SetWindowPos(hwnd, -1isize as Hwnd, x, y, w, h, 0x0010 | 0x0200);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::OVERLAY_TITLE;
    use std::ffi::{c_char, c_void, CStr};
    type Obj = *mut c_void;
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Obj;
        fn sel_registerName(name: *const c_char) -> Obj;
        fn objc_msgSend();
    }
    // Executed on the AppKit main thread after egui creates its native viewport.
    // Join the game's fullscreen Space while keeping keyboard focus in the game.
    pub fn configure() {
        unsafe {
            let sel = |s: &'static [u8]| sel_registerName(s.as_ptr().cast());
            let get: unsafe extern "C" fn(Obj, Obj) -> Obj =
                std::mem::transmute(objc_msgSend as *const ());
            let number: unsafe extern "C" fn(Obj, Obj) -> usize =
                std::mem::transmute(objc_msgSend as *const ());
            let nth: unsafe extern "C" fn(Obj, Obj, usize) -> Obj =
                std::mem::transmute(objc_msgSend as *const ());
            let string: unsafe extern "C" fn(Obj, Obj) -> *const c_char =
                std::mem::transmute(objc_msgSend as *const ());
            let set: unsafe extern "C" fn(Obj, Obj, usize) =
                std::mem::transmute(objc_msgSend as *const ());
            let get_bool: unsafe extern "C" fn(Obj, Obj) -> u8 =
                std::mem::transmute(objc_msgSend as *const ());
            let set_bool: unsafe extern "C" fn(Obj, Obj, u8) =
                std::mem::transmute(objc_msgSend as *const ());
            let app = get(
                objc_getClass(b"NSApplication\0".as_ptr().cast()),
                sel(b"sharedApplication\0"),
            );
            let windows = get(app, sel(b"windows\0"));
            for i in 0..number(windows, sel(b"count\0")) {
                let window = nth(windows, sel(b"objectAtIndex:\0"), i);
                let title = string(get(window, sel(b"title\0")), sel(b"UTF8String\0"));
                if title.is_null() || CStr::from_ptr(title).to_bytes() != OVERLAY_TITLE.as_bytes() {
                    continue;
                }
                let old = number(window, sel(b"collectionBehavior\0"));
                let new = (old & !((1 << 1) | (1 << 7) | (1 << 9))) | 1 | (1 << 8);
                if old != new {
                    set(window, sel(b"setCollectionBehavior:\0"), new);
                }
                if get_bool(window, sel(b"ignoresMouseEvents\0")) == 0 {
                    set_bool(window, sel(b"setIgnoresMouseEvents:\0"), 1);
                }
                break;
            }
        }
    }
}
