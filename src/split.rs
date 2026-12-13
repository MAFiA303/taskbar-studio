use std::ptr::null_mut;
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::background::SETTINGS_TITLE;
use crate::win32::{
    find_window, get_window_pid, is_resizable_window, monitor_bounds, visible_window_bounds,
    window_bounds, GetForegroundWindow, IsIconic, IsWindowVisible, IsZoomed, RegisterHotKey,
    SetWindowPos, ShowWindowAsync, UnregisterHotKey, HWND,
};

pub const HOTKEY_MESSAGE: u32 = 0x0312;
pub const LEFT_HOTKEY: i32 = 1;
pub const RIGHT_HOTKEY: i32 = 2;
pub const DEFAULT_LEFT_WIDTH: i32 = 33;
pub const MIN_LEFT_WIDTH: i32 = 20;
pub const MAX_LEFT_WIDTH: i32 = 80;

static PLACEMENT_GEN: AtomicI32 = AtomicI32::new(0);

pub struct WindowSplit {
    pub shortcuts_active: bool,
}

impl WindowSplit {
    pub fn new() -> Self {
        Self { shortcuts_active: false }
    }

    pub fn set_shortcuts(&mut self, host: HWND, enabled: bool) {
        if self.shortcuts_active == enabled { return; }
        if enabled {
            const MODIFIERS: u32 = 0x4007; // Alt | Ctrl | Shift | NoRepeat
            if unsafe { RegisterHotKey(host, LEFT_HOTKEY, MODIFIERS, 0x25) } == 0 { return; }
            if unsafe { RegisterHotKey(host, RIGHT_HOTKEY, MODIFIERS, 0x27) } != 0 {
                self.shortcuts_active = true;
                return;
            }
        }
        unsafe {
            UnregisterHotKey(host, LEFT_HOTKEY);
            UnregisterHotKey(host, RIGHT_HOTKEY);
        }
        self.shortcuts_active = false;
    }

    pub fn active_app_window(&self) -> HWND {
        let hwnd = unsafe { GetForegroundWindow() };
        if !self.shortcuts_active || hwnd.is_null() || hwnd == find_window(None, Some(SETTINGS_TITLE)) {
            return null_mut();
        }
        hwnd
    }

    pub fn place_async(hwnd: HWND, left_percent: i32, left: bool) {
        if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 } || !is_resizable_window(hwnd) {
            return;
        }
        let desktop = monitor_bounds(hwnd, true);
        if desktop.is_empty() { return; }
        let owner = get_window_pid(hwnd);
        if owner == 0 { return; }

        let gen = PLACEMENT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let raw_hwnd = hwnd as usize;
        thread::spawn(move || {
            let window = raw_hwnd as HWND;
            if unsafe { IsZoomed(window) } != 0 {
                if unsafe { ShowWindowAsync(window, 9) } == 0 { return; }
                let start = Instant::now();
                while unsafe { IsZoomed(window) } != 0 && start.elapsed() < Duration::from_millis(750) {
                    thread::sleep(Duration::from_millis(25));
                }
            }
            if PLACEMENT_GEN.load(Ordering::SeqCst) != gen
                || unsafe { IsZoomed(window) != 0 || IsIconic(window) != 0 }
                || get_window_pid(window) != owner
            {
                return;
            }

            let split = desktop.left as i32 + (desktop.width * left_percent as f64 / 100.0).round() as i32;
            let mut x = if left { desktop.left as i32 } else { split };
            let mut right = if left { split } else { desktop.right() as i32 };
            let mut y = desktop.top as i32;
            let mut bottom = desktop.bottom() as i32;

            let frame = window_bounds(window);
            let vis = visible_window_bounds(window);
            if !frame.is_empty() && !vis.is_empty() {
                x -= ((vis.left - frame.left) as i32).max(0);
                y -= ((vis.top - frame.top) as i32).max(0);
                right += ((frame.right() - vis.right()) as i32).max(0);
                bottom += ((frame.bottom() - vis.bottom()) as i32).max(0);
            }
            const FLAGS: u32 = 0x0004 | 0x0010 | 0x4000; // NOZORDER | NOACTIVATE | ASYNCWINDOWPOS
            unsafe { SetWindowPos(window, null_mut(), x, y, right - x, bottom - y, FLAGS); }
        });
    }
}
