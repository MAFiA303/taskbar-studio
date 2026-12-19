//! Win11 Snap can reserve the original taskbar band even after rcWork expands.
//! Continue the native preview around its lower corners during a side drag.
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use super::{fill_taskbars, is_candidate_app_window, DockEdge, WorkAreaChange};
use crate::win32::{
    get_dpi_for_window, is_resizable_window, monitor_handle_for_window, utf16, CreateCompatibleDC,
    CreateDIBSection, CreateWindowExW, DeleteDC, DeleteObject, DestroyWindow, GetAsyncKeyState,
    GetCursorPos, GetGUIThreadInfo, GetMonitorInfoW, GetSystemMetrics, GetWindowRect, KillTimer,
    MonitorFromPoint, PostMessageW, SelectObject, SetTimer, SetWindowPos, SystemParametersInfoW,
    BITMAPINFOHEADER, GUITHREADINFO, HDC, HWND, MONITORINFO, POINT, RECT, SIZE,
};

pub const PREVIEW_TIMER_ID: usize = 7;
pub const WM_MOVE_SIZE: u32 = 0x8008;
const MOVE_START: u32 = 0x000A;
const MOVE_END: u32 = 0x000B;
const GUI_INMOVESIZE: u32 = 2;
const SPI_GETWINARRANGING: u32 = 0x0082;
const SPI_GETDOCKMOVING: u32 = 0x0090;
const SPI_GETMOUSEDOCKTHRESHOLD: u32 = 0x007E;
const SPI_GETMOUSEDRAGOUTTHRESHOLD: u32 = 0x0084;

type EventFn = unsafe extern "system" fn(HWND, u32, HWND, i32, i32, u32, u32);
#[link(name = "user32")]
extern "system" {
    fn SetWinEventHook(first: u32, last: u32, module: HWND, callback: EventFn,
        pid: u32, tid: u32, flags: u32) -> HWND;
    fn UnhookWinEvent(hook: HWND) -> i32;
    fn UpdateLayeredWindow(window: HWND, dst: HDC, pos: *const POINT, size: *const SIZE,
        src: HDC, origin: *const POINT, key: u32, blend: *const [u8; 4], flags: u32) -> i32;
}

// Out-of-context events arrive on the registering tray thread. Queue the
// notification so we never borrow the controller inside another window call.
thread_local! { static HOST: Cell<HWND> = const { Cell::new(null_mut()) }; }
unsafe extern "system" fn move_event(_: HWND, event: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let host = HOST.with(Cell::get);
    if !host.is_null() && !window.is_null() {
        PostMessageW(host, WM_MOVE_SIZE, (event == MOVE_START) as usize, window as isize);
    }
}

pub(super) fn primary_button_down() -> bool {
    const SM_SWAPBUTTON: i32 = 23;
    unsafe { GetAsyncKeyState(if GetSystemMetrics(SM_SWAPBUTTON) != 0 { 2 } else { 1 }) < 0 }
}

fn setting(action: u32) -> Option<u32> {
    let mut value = 0u32;
    let ok = unsafe { SystemParametersInfoW(action, 0, (&mut value as *mut u32).cast::<c_void>(), 0) };
    (ok != 0).then_some(value)
}

#[derive(Default)]
pub(super) struct SidePreview {
    host: HWND,
    hook: HWND,
    moving: HWND,
    popup: HWND,
    shown: Option<RECT>,
    threshold: i32,
    release: i32,
}

impl SidePreview {
    pub(super) fn listen(&mut self, host: HWND) {
        if host.is_null() || self.host == host { return; }
        self.stop();
        self.host = host;
        HOST.with(|h| h.set(host));
        // WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS. No idle polling.
        self.hook = unsafe { SetWinEventHook(MOVE_START, MOVE_END, null_mut(), move_event, 0, 0, 2) };
    }

    pub(super) fn stop(&mut self) {
        self.end_drag();
        if !self.hook.is_null() { unsafe { UnhookWinEvent(self.hook); } }
        if !self.host.is_null() { HOST.with(|h| h.set(null_mut())); }
        self.hook = null_mut();
        self.host = null_mut();
    }

    fn end_drag(&mut self) {
        if !self.moving.is_null() { unsafe { KillTimer(self.host, PREVIEW_TIMER_ID); } }
        self.moving = null_mut();
        self.hide();
    }

    pub(super) fn move_size(&mut self, window: HWND, started: bool) {
        if !started {
            if self.moving == window { self.end_drag(); }
            return;
        }
        self.end_drag();
        if self.host.is_null() || window.is_null() || !primary_button_down()
            || !is_resizable_window(window)
            || !is_candidate_app_window(window, monitor_handle_for_window(window))
            || setting(SPI_GETWINARRANGING) != Some(1) || setting(SPI_GETDOCKMOVING) != Some(1) { return; }
        self.threshold = setting(SPI_GETMOUSEDOCKTHRESHOLD).unwrap_or(1).clamp(1, 512) as i32;
        self.release = setting(SPI_GETMOUSEDRAGOUTTHRESHOLD).unwrap_or(20).clamp(self.threshold as u32, 512) as i32;
        if unsafe { SetTimer(self.host, PREVIEW_TIMER_ID, 20, null()) } != 0 {
            self.moving = window;
        }
    }

    pub(super) fn update(&mut self, monitors: &HashMap<usize, WorkAreaChange>) {
        if self.moving.is_null() { return; }
        let mut gui: GUITHREADINFO = unsafe { zeroed() };
        gui.cbSize = size_of::<GUITHREADINFO>() as u32;
        if !primary_button_down() || unsafe { GetGUIThreadInfo(0, &mut gui) } == 0
            || gui.flags & GUI_INMOVESIZE == 0 || gui.hwndMoveSize != self.moving {
            self.end_drag();
            return;
        }

        let mut pt = POINT::default();
        let mut frame = RECT::default();
        if unsafe { GetCursorPos(&mut pt) == 0 || GetWindowRect(self.moving, &mut frame) == 0 } {
            self.hide();
            return;
        }
        let mon = unsafe { MonitorFromPoint(pt, 0) };
        let Some(area) = monitors.get(&(mon as usize)) else { self.hide(); return; };
        let dpi = get_dpi_for_window(self.moving) as i32;
        let staying_on_side = self.shown.is_some_and(|r| r.left <= pt.x && pt.x < r.right
            && r.bottom == area.expanded.bottom);
        let distance = if staying_on_side { self.release } else { self.threshold };
        let Some(strip) = side_strip(*area, pt, frame, dpi, distance) else { self.hide(); return; };
        let mut info: MONITORINFO = unsafe { zeroed() };
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(mon, &mut info) } == 0 || info.rcMonitor != area.monitor
            || info.rcWork != area.expanded {
            self.hide();
            return;
        }
        if self.shown == Some(strip) { return; }
        let Some(bar) = fill_taskbars().into_iter().find(|&h| monitor_handle_for_window(h) == mon)
            else { self.hide(); return; };
        self.show(bar, strip, strip.left == area.original.left);
    }

    fn show(&mut self, bar: HWND, strip: RECT, left_half: bool) {
        let Some(shape) = Extension::new(strip, left_half, get_dpi_for_window(bar)) else {
            self.hide();
            return;
        };
        unsafe {
            if self.popup.is_null() {
                // Ignore input and stay out of Alt+Tab and the drag's focus chain.
                const WS_EX_NOACTIVATE: u32 = 0x08000000;
                const WS_EX_LAYERED: u32 = 0x00080000;
                const WS_EX_TOOLWINDOW: u32 = 0x80;
                const WS_EX_TRANSPARENT: u32 = 0x20;
                const WS_POPUP: u32 = 0x80000000;
                let style = WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT;
                self.popup = CreateWindowExW(style, utf16("STATIC").as_ptr(), null(),
                    WS_POPUP, 0, 0, 0, 0, self.host, null_mut(), null_mut(), null_mut());
                if self.popup.is_null() { return; }
            }
            // Immediately behind the taskbar so the notification icons stay sharp.
            const SWP_NOOWNERZORDER: u32 = 0x0200;
            const SWP_SHOWWINDOW: u32 = 0x0040;
            let flags = super::SWP_NOACTIVATE | super::SWP_NOMOVE | super::SWP_NOSIZE
                | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            if shape.paint(self.popup) && SetWindowPos(self.popup, bar, 0, 0, 0, 0, flags) != 0 {
                // Retain the whole snap target for drag-out detection, including its margins.
                self.shown = Some(strip);
            } else { self.hide(); }
        }
    }

    fn hide(&mut self) {
        if !self.popup.is_null() { unsafe { DestroyWindow(self.popup); } }
        self.popup = null_mut();
        self.shown = None;
    }
}

struct Extension {
    bounds: RECT,
    radius: i32,
}

impl Extension {
    fn new(strip: RECT, left_half: bool, dpi: u32) -> Option<Self> {
        // Win11 insets the screen edges by 8 logical pixels. The two halves
        // meet at the divider. Start one radius up to fill around the old arc.
        let radius = ((8 * dpi + 48) / 96) as i32;
        let bounds = RECT {
            left: strip.left + if left_half { radius } else { 0 },
            right: strip.right - if left_half { 0 } else { radius },
            top: strip.top - radius,
            bottom: strip.bottom - radius,
        };
        (radius > 0 && bounds.bottom > strip.top && bounds.right - bounds.left >= 2 * radius)
            .then_some(Self { bounds, radius })
    }

    // Signed distance into a rounded lower corner at a pixel center.
    fn depth(&self, side: i32, bottom: i32) -> f32 {
        let r = self.radius as f32;
        let dx = (r - side as f32 - 0.5).max(0.0);
        let dy = (r - bottom as f32 - 0.5).max(0.0);
        r - (dx * dx + dy * dy).sqrt()
    }

    fn draw(&self, pixels: &mut [u32]) {
        let width = (self.bounds.right - self.bounds.left) as usize;
        let height = self.bounds.bottom - self.bounds.top;
        let radius = self.radius;
        for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
            let y = y as i32;
            // Subtract the native rounded shape. Only the two small wedges
            // above the join have any coverage, so the center isn't tinted twice.
            let pixel = |side| {
                let d = self.depth(side, height - y - 1);
                let old = self.depth(side, radius - y - 1);
                let coverage = (d + 0.5).clamp(0.0, 1.0) - (old + 0.5).clamp(0.0, 1.0);
                // Premultiplied BGRA, with a one-pixel dark rim on the new perimeter.
                let rim = (1.5 - d).clamp(0.0, 1.0);
                let gray = ((57.0 - 9.0 * rim) * coverage).round() as u32;
                let alpha = (169.0 * coverage).round() as u32;
                (alpha << 24) | (gray * 0x010101)
            };
            row.fill(pixel(radius));
            for x in 0..radius as usize {
                row[x] = pixel(x as i32);
                row[width - 1 - x] = row[x];
            }
        }
    }

    // The compositor keeps a copy. Allocate the bitmap only on a new target.
    unsafe fn paint(&self, popup: HWND) -> bool {
        let b = self.bounds;
        let pos = POINT { x: b.left, y: b.top };
        let size = SIZE { cx: b.right - b.left, cy: b.bottom - b.top };
        let mut header: BITMAPINFOHEADER = zeroed();
        header.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        header.biWidth = size.cx;
        header.biHeight = -size.cy;
        header.biPlanes = 1;
        header.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() { return false; }
        let mut bits = null_mut();
        let dib = CreateDIBSection(dc, &header, 0, &mut bits, null_mut(), 0);
        let mut updated = false;
        if !dib.is_null() {
            let old = SelectObject(dc, dib);
            if !old.is_null() {
                if !bits.is_null() {
                    let count = size.cx as usize * size.cy as usize;
                    self.draw(std::slice::from_raw_parts_mut(bits.cast::<u32>(), count));
                    const BLEND: [u8; 4] = [0, 0, 255, 1]; // AC_SRC_OVER, AC_SRC_ALPHA
                    const ULW_ALPHA: u32 = 2;
                    updated = UpdateLayeredWindow(popup, null_mut(), &pos, &size, dc,
                        &POINT::default(), 0, &BLEND, ULW_ALPHA) != 0;
                }
                SelectObject(dc, old);
            }
            DeleteObject(dib);
        }
        DeleteDC(dc);
        updated
    }
}

fn side_strip(area: WorkAreaChange, pt: POINT, frame: RECT, dpi: i32, threshold: i32) -> Option<RECT> {
    let work = area.original;
    let expanded = area.expanded;
    if area.edge != DockEdge::Bottom || expanded.bottom <= work.bottom || work.right - work.left < 2
        || pt.x < work.left || pt.x >= work.right { return None; }
    // Skip corners and frame sizing grips. Dragging a title bar puts the
    // pointer inside the horizontal bounds of the window, not on a side grip.
    let corner = 64 * dpi / 96;
    let grip = 8 * dpi / 96;
    if pt.y < work.top + corner || pt.y >= work.bottom - corner
        || pt.x <= frame.left + grip || pt.x >= frame.right - grip
        || pt.y < frame.top + grip || pt.y >= frame.bottom - grip { return None; }
    let mid = work.left + (work.right - work.left) / 2;
    let (left, right) = if pt.x - work.left < threshold {
        (work.left, mid)
    } else if work.right - 1 - pt.x < threshold {
        (mid, work.right)
    } else { return None; };
    Some(RECT { left, top: work.bottom, right, bottom: expanded.bottom })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, width: i32, bottom: i32, bar_height: i32) -> WorkAreaChange {
        let monitor = RECT { left, top: bottom - 1440, right: left + width, bottom };
        WorkAreaChange {
            monitor,
            original: RECT { bottom: bottom - bar_height, ..monitor },
            expanded: monitor,
            edge: DockEdge::Bottom,
        }
    }

    fn drag_at(x: i32, y: i32) -> RECT {
        RECT { left: x - 275, right: x + 325, top: y - 19, bottom: y + 480 }
    }

    #[test]
    fn left_and_right_previews_fill_only_the_reserved_band() {
        let screen = area(0, 3440, 1440, 48);
        for (x, left, right) in [(0, 0, 1720), (3439, 1720, 3440)] {
            let pt = POINT { x, y: 680 };
            assert_eq!(side_strip(screen, pt, drag_at(x, 680), 96, 1),
                Some(RECT { left, right, top: 1392, bottom: 1440 }));
        }
    }

    #[test]
    fn second_display_uses_its_own_origin_height_and_reserved_edges() {
        let mut screen = area(-2561, 2561, 1160, 72);
        screen.original.left += 20;
        screen.expanded.left += 20;
        let left = side_strip(screen, POINT {x: -2541, y: 200}, drag_at(-2541, 200), 144, 1).unwrap();
        let right = side_strip(screen, POINT {x: -1, y: 200}, drag_at(-1, 200), 144, 1).unwrap();
        assert_eq!(left, RECT { left: -2541, right: -1271, top: 1088, bottom: 1160 });
        assert_eq!(right, RECT { left: -1271, right: 0, top: 1088, bottom: 1160 });
    }

    #[test]
    fn ignores_corner_snaps_resize_grips_and_unextended_monitors() {
        let screen = area(0, 3440, 1440, 48);
        for (x, y) in [(0, 0), (3439, 1370), (0, 1410), (-1, 650), (3440, 650), (1720, 300)] {
            assert_eq!(side_strip(screen, POINT { x, y }, drag_at(x, y), 96, 1), None);
        }
        let pt = POINT {x: 0, y: 700};
        let frame = drag_at(0, 700);
        for sized in [RECT { left: -7, ..frame }, RECT { top: 699, ..frame },
            RECT { bottom: 707, ..frame }, RECT { right: 6, ..frame }] {
            assert_eq!(side_strip(screen, pt, sized, 96, 1), None);
        }
        assert_eq!(side_strip(area(0, 3440, 1440, 0), pt, frame, 96, 1), None);
        assert_eq!(side_strip(WorkAreaChange { edge: DockEdge::Left, ..screen }, pt, frame, 96, 1), None);
    }

    #[test]
    fn only_a_snapped_preview_uses_the_larger_release_distance() {
        let screen = area(0, 3440, 1440, 48);
        let pt = POINT { x: 10, y: 720 };
        assert!(side_strip(screen, pt, drag_at(10, 720), 96, 1).is_none());
        assert!(side_strip(screen, pt, drag_at(10, 720), 96, 20).is_some());
        assert!(side_strip(screen, POINT {x: 20, y: 720}, drag_at(20, 720), 96, 20).is_none());
        assert!(side_strip(screen, POINT {x: 58, y: 720}, drag_at(58, 720), 96, 64).is_some());
        assert!(side_strip(screen, POINT {x: 64, y: 720}, drag_at(64, 720), 96, 64).is_none());
    }
}

