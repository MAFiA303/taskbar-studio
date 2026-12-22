use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use crate::backdrop;
use crate::win32::{
    find_window, find_window_ex, get_window_class_name, get_window_pid,
    is_fullscreen_app_on_monitor, is_resizable_window, is_taskbar_auto_hidden,
    is_taskbar_menu_open, is_window_arranged, is_window_cloaked, monitor_handle_for_window,
    try_read_extended_style, visible_window_bounds, window_bounds, EnumWindows,
    GetForegroundWindow, GetMonitorInfoW, GetTickCount64, GetWindow, IsIconic, IsWindowVisible,
    IsZoomed, ScreenRect, SetWindowPos, SystemParametersInfoW, BOOL, DWORD, HMONITOR, HWND,
    LPARAM, MONITORINFO, RECT,
};

mod snap_preview;
pub use snap_preview::{PREVIEW_TIMER_ID, WM_MOVE_SIZE};

const SPI_SETWORKAREA: u32 = 0x002F;
const SPIF_SENDCHANGE: u32 = 0x0002;
const GW_HWNDPREV: u32 = 3;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_NOSENDCHANGING: u32 = 0x0400;
const SWP_ASYNCWINDOWPOS: u32 = 0x4000;
const HWND_TOPMOST: HWND = (-1isize) as HWND;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum DockEdge { Bottom, Top, Right, Left }

#[derive(Copy, Clone)]
struct WorkAreaChange {
    monitor: RECT,
    original: RECT,
    expanded: RECT,
    edge: DockEdge,
}

pub struct TaskbarOverlay {
    preview: snap_preview::SidePreview,
    managed_monitors: HashMap<usize, WorkAreaChange>,
    extended_windows: Vec<usize>,
    last_tried_frame: HashMap<usize, RECT>,
    cached_auto_hide: bool,
    last_auto_hide_check_tick: u64,
    was_dragging: bool,
    last_fg_window: usize,
    last_fg_rect: RECT,
    last_full_sweep_tick: u64,
}

impl TaskbarOverlay {
    pub fn new() -> Self {
        Self {
            preview: snap_preview::SidePreview::default(),
            managed_monitors: HashMap::with_capacity(4),
            extended_windows: Vec::with_capacity(16),
            last_tried_frame: HashMap::with_capacity(16),
            cached_auto_hide: false,
            last_auto_hide_check_tick: 0,
            was_dragging: false,
            last_fg_window: 0,
            last_fg_rect: RECT::default(),
            last_full_sweep_tick: 0,
        }
    }

    pub fn invalidate_auto_hide_cache(&mut self) {
        self.last_auto_hide_check_tick = 0;
    }

    pub fn move_size(&mut self, window: HWND, started: bool) {
        self.preview.move_size(window, started);
        if started { self.update_preview(); }
    }

    pub fn update_preview(&mut self) {
        self.preview.update(&self.managed_monitors);
    }

    pub fn apply(&mut self, host: HWND, enabled: bool, clear_gdi_when_raised: bool) -> bool {
        if !enabled {
            self.restore();
            return false;
        }
        let (taskbars, tb_count) = fill_taskbars_buf();
        if tb_count == 0 {
            self.preview.stop();
            return false;
        }

        let now = unsafe { GetTickCount64() };
        if self.last_auto_hide_check_tick == 0 || now.saturating_sub(self.last_auto_hide_check_tick) >= 4000 {
            let Some(ah) = is_taskbar_auto_hidden() else { return false; };
            self.cached_auto_hide = ah;
            self.last_auto_hide_check_tick = now.max(1);
        }
        if self.cached_auto_hide {
            self.preview.stop();
            return false;
        }
        self.preview.listen(host);

        let dragging = snap_preview::primary_button_down();
        let drag_just_ended = self.was_dragging && !dragging;
        self.was_dragging = dragging;

        let fg = unsafe { GetForegroundWindow() };
        let fg_rect = if !fg.is_null() {
            let b = window_bounds(fg);
            if b.is_empty() { RECT::default() } else { to_rect(b) }
        } else {
            RECT::default()
        };
        let fg_changed = (fg as usize) != self.last_fg_window || fg_rect != self.last_fg_rect;
        self.last_fg_window = fg as usize;
        self.last_fg_rect = fg_rect;
        // Relax periodic full-desktop EnumWindows sweeps when idle (still fires immediately on fg/work/drag changes).
        let periodic_sweep = self.last_full_sweep_tick == 0 || now.saturating_sub(self.last_full_sweep_tick) >= 10_000;
        let mut any_work_changed = false;

        for &bar in &taskbars[..tb_count] {
            let mon = monitor_handle_for_window(bar);
            if mon.is_null() { continue; }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as DWORD,
                rcMonitor: RECT::default(),
                rcWork: RECT::default(),
                dwFlags: 0,
            };
            if unsafe { GetMonitorInfoW(mon, &mut info) } == 0 { continue; }
            let bar_bounds = window_bounds(bar);
            if bar_bounds.is_empty() { continue; }

            let edge = detect_dock_edge(info.rcMonitor, bar_bounds);
            let mut old_work = info.rcWork;
            let mon_key = mon as usize;
            let mut change = self.managed_monitors.get(&mon_key).copied();
            let mut work_changed = false;

            if let Some(prev) = change {
                if prev.monitor != info.rcMonitor || prev.edge != edge {
                    self.restore_work_area(mon, prev, false);
                    self.managed_monitors.remove(&mon_key);
                    if unsafe { GetMonitorInfoW(mon, &mut info) } == 0 { continue; }
                    old_work = info.rcWork;
                    change = None;
                }
            }

            if is_fullscreen_app_on_monitor(fg, mon) {
                // Never disturb DWM DirectFlip / fullscreen games or fullscreen video.
                continue;
            }

            let mut wanted_work = compute_expanded_work_area(info.rcMonitor, old_work, edge);
            if old_work != wanted_work {
                if unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, &mut wanted_work as *mut RECT as *mut c_void, 0) } == 0 {
                    continue;
                }
                let next = WorkAreaChange { monitor: info.rcMonitor, original: old_work, expanded: wanted_work, edge };
                self.managed_monitors.insert(mon_key, next);
                change = Some(next);
                work_changed = true;
                any_work_changed = true;
            }

            if !dragging && (work_changed || drag_just_ended || fg_changed || periodic_sweep) {
                if let Some(ch) = change {
                    self.extend_snapped_and_maximized_windows(mon, ch.original, wanted_work, edge);
                    self.last_full_sweep_tick = now.max(1);
                }
            }
            ensure_taskbar_above_foreground(bar, mon, fg, clear_gdi_when_raised && fg_changed);
        }
        dragging || drag_just_ended || fg_changed || any_work_changed
    }

    pub fn restore(&mut self) {
        self.preview.stop();
        self.was_dragging = false;
        self.last_auto_hide_check_tick = 0;
        self.last_full_sweep_tick = 0;
        self.last_fg_window = 0;
        if self.managed_monitors.is_empty() && self.extended_windows.is_empty() { return; }

        let auto_hide = is_taskbar_auto_hidden().unwrap_or(false);
        if !auto_hide {
            let pairs: Vec<(usize, WorkAreaChange)> = self.managed_monitors.iter().map(|(&k, &v)| (k, v)).collect();
            for (k, ch) in pairs {
                self.restore_work_area(k as HMONITOR, ch, true);
            }
        }
        self.managed_monitors.clear();
        self.extended_windows.clear();
        self.last_tried_frame.clear();
    }

    fn restore_work_area(&mut self, monitor: HMONITOR, change: WorkAreaChange, notify: bool) {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as DWORD,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 { return; }
        let current_bar = if change.monitor != info.rcMonitor {
            find_taskbar_rect_on_monitor(monitor)
        } else {
            None
        };
        let mut restored = compute_restored_work_area(
            info.rcMonitor,
            info.rcWork,
            change.monitor,
            change.original,
            change.expanded,
            change.edge,
            current_bar,
        );
        if info.rcWork != restored
            && unsafe {
                SystemParametersInfoW(
                    SPI_SETWORKAREA,
                    0,
                    &mut restored as *mut RECT as *mut c_void,
                    if notify { SPIF_SENDCHANGE } else { 0 },
                )
            } != 0
        {
            self.shrink_windows_back(monitor, info.rcWork, restored, change.edge);
        }
    }

    fn extend_snapped_and_maximized_windows(&mut self, monitor: HMONITOR, standard_work: RECT, wanted_work: RECT, edge: DockEdge) {
        if wanted_work.right <= wanted_work.left || wanted_work.bottom <= wanted_work.top || standard_work == wanted_work {
            return;
        }
        struct Ctx<'a> {
            this: &'a mut TaskbarOverlay,
            monitor: HMONITOR,
            standard_work: RECT,
            wanted_work: RECT,
            edge: DockEdge,
        }
        unsafe extern "system" fn cb(hwnd: HWND, param: LPARAM) -> BOOL {
            let ctx = &mut *(param as *mut Ctx);
            ctx.this.visit_extend(hwnd, ctx.monitor, ctx.standard_work, ctx.wanted_work, ctx.edge);
            1
        }
        let mut ctx = Ctx { this: self, monitor, standard_work, wanted_work, edge };
        unsafe { EnumWindows(cb, &mut ctx as *mut Ctx as LPARAM); }
    }

    fn visit_extend(&mut self, hwnd: HWND, monitor: HMONITOR, standard_work: RECT, wanted_work: RECT, edge: DockEdge) {
        if !is_candidate_app_window(hwnd, monitor) { return; }
        let frame = window_bounds(hwnd);
        if frame.is_empty() { return; }
        let vis = {
            let v = visible_window_bounds(hwnd);
            if v.is_empty() { frame } else { v }
        };
        let cur_frame = to_rect(frame);
        let key = hwnd as usize;
        if let Some(&prev) = self.last_tried_frame.get(&key) {
            if prev != cur_frame { self.last_tried_frame.remove(&key); }
        }
        let pad_l = (vis.left - frame.left).round().max(0.0) as i32;
        let pad_t = (vis.top - frame.top).round().max(0.0) as i32;
        let pad_r = (frame.right() - vis.right()).round().max(0.0) as i32;
        let pad_b = (frame.bottom() - vis.bottom()).round().max(0.0) as i32;
        let wanted_w = wanted_work.right - wanted_work.left;
        let wanted_h = wanted_work.bottom - wanted_work.top;

        if unsafe { IsZoomed(hwnd) } != 0 {
            if !touches_taskbar_boundary(vis, standard_work, edge, 6) { return; }
            if self.last_tried_frame.get(&key) == Some(&cur_frame) { return; }
            let max_pad_l = pad_l.max((standard_work.left - cur_frame.left).max(0));
            let max_pad_t = pad_t.max((standard_work.top - cur_frame.top).max(0));
            let max_pad_r = pad_r.max((cur_frame.right - standard_work.right).max(0));
            let max_pad_b = pad_b.max((cur_frame.bottom - standard_work.bottom).max(0));
            self.last_tried_frame.insert(key, cur_frame);
            unsafe {
                SetWindowPos(
                    hwnd, null_mut(),
                    wanted_work.left - max_pad_l,
                    wanted_work.top - max_pad_t,
                    wanted_w + max_pad_l + max_pad_r,
                    wanted_h + max_pad_t + max_pad_b,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
                );
            }
            self.record_extended(key);
            return;
        }

        if !is_resizable_window(hwnd) { return; }
        let arranged = is_window_arranged(hwnd);
        let tol = if arranged { 14 } else { 5 };
        if !touches_taskbar_boundary(vis, standard_work, edge, tol) { return; }
        let spans_full = spans_full_perpendicular_axis(vis, wanted_work, standard_work, edge);
        let docked_side = touches_outer_screen_edge(vis, wanted_work, edge);
        if !arranged && !spans_full && !docked_side { return; }
        if self.last_tried_frame.get(&key) == Some(&cur_frame) { return; }

        let mut x = cur_frame.left;
        let mut y = cur_frame.top;
        let mut w = cur_frame.right - cur_frame.left;
        let mut h = cur_frame.bottom - cur_frame.top;

        match edge {
            DockEdge::Bottom => {
                let mut margin = if spans_full { (vis.top.round() as i32 - wanted_work.top).max(0) } else { 0 };
                if margin > 16 { margin = 0; }
                let target_b = wanted_work.bottom - margin;
                if target_b <= vis.bottom().round() as i32 + 1 { return; }
                h = (target_b + pad_b) - y;
            }
            DockEdge::Top => {
                let mut margin = if spans_full { (wanted_work.bottom - vis.bottom().round() as i32).max(0) } else { 0 };
                if margin > 16 { margin = 0; }
                let target_t = wanted_work.top + margin;
                if target_t >= vis.top.round() as i32 - 1 { return; }
                let old_b = cur_frame.bottom;
                y = target_t - pad_t;
                h = old_b - y;
            }
            DockEdge::Right => {
                let target_r = wanted_work.right;
                if target_r <= vis.right().round() as i32 + 1 { return; }
                w = (target_r + pad_r) - x;
            }
            DockEdge::Left => {
                let target_l = wanted_work.left;
                if target_l >= vis.left.round() as i32 - 1 { return; }
                let old_r = cur_frame.right;
                x = target_l - pad_l;
                w = old_r - x;
            }
        }

        self.last_tried_frame.insert(key, cur_frame);
        unsafe {
            SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        self.record_extended(key);
    }

    fn shrink_windows_back(&mut self, monitor: HMONITOR, expanded_work: RECT, standard_work: RECT, edge: DockEdge) {
        if standard_work.right <= standard_work.left || standard_work.bottom <= standard_work.top { return; }
        struct Ctx<'a> {
            this: &'a mut TaskbarOverlay,
            monitor: HMONITOR,
            expanded_work: RECT,
            standard_work: RECT,
            edge: DockEdge,
        }
        unsafe extern "system" fn cb(hwnd: HWND, param: LPARAM) -> BOOL {
            let ctx = &mut *(param as *mut Ctx);
            ctx.this.visit_shrink(hwnd, ctx.monitor, ctx.expanded_work, ctx.standard_work, ctx.edge);
            1
        }
        let mut ctx = Ctx { this: self, monitor, expanded_work, standard_work, edge };
        unsafe { EnumWindows(cb, &mut ctx as *mut Ctx as LPARAM); }
    }

    fn visit_shrink(&mut self, hwnd: HWND, monitor: HMONITOR, expanded_work: RECT, standard_work: RECT, edge: DockEdge) {
        if !is_candidate_app_window(hwnd, monitor) { return; }
        let frame = window_bounds(hwnd);
        if frame.is_empty() { return; }
        let vis = {
            let v = visible_window_bounds(hwnd);
            if v.is_empty() { frame } else { v }
        };
        let cur_frame = to_rect(frame);
        let key = hwnd as usize;
        let pad_l = (vis.left - frame.left).round().max(0.0) as i32;
        let pad_t = (vis.top - frame.top).round().max(0.0) as i32;
        let pad_r = (frame.right() - vis.right()).round().max(0.0) as i32;
        let pad_b = (frame.bottom() - vis.bottom()).round().max(0.0) as i32;
        let std_w = standard_work.right - standard_work.left;
        let std_h = standard_work.bottom - standard_work.top;

        if unsafe { IsZoomed(hwnd) } != 0 {
            let max_pad_l = pad_l.max((expanded_work.left - cur_frame.left).max(0));
            let max_pad_t = pad_t.max((expanded_work.top - cur_frame.top).max(0));
            let max_pad_r = pad_r.max((cur_frame.right - expanded_work.right).max(0));
            let max_pad_b = pad_b.max((cur_frame.bottom - expanded_work.bottom).max(0));
            unsafe {
                SetWindowPos(
                    hwnd, null_mut(),
                    standard_work.left - max_pad_l,
                    standard_work.top - max_pad_t,
                    std_w + max_pad_l + max_pad_r,
                    std_h + max_pad_t + max_pad_b,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
                );
            }
            return;
        }

        if !is_resizable_window(hwnd) || !touches_taskbar_boundary(vis, expanded_work, edge, 14) { return; }
        let was_ext = self.extended_windows.contains(&key);
        let spans_full = spans_full_perpendicular_axis(vis, expanded_work, standard_work, edge);
        if !was_ext && !spans_full && !is_window_arranged(hwnd) { return; }

        let mut x = cur_frame.left;
        let mut y = cur_frame.top;
        let mut w = cur_frame.right - cur_frame.left;
        let mut h = cur_frame.bottom - cur_frame.top;
        match edge {
            DockEdge::Bottom => h = (standard_work.bottom + pad_b) - y,
            DockEdge::Top => { y = standard_work.top - pad_t; h = cur_frame.bottom - y; }
            DockEdge::Right => w = (standard_work.right + pad_r) - x,
            DockEdge::Left => { x = standard_work.left - pad_l; w = cur_frame.right - x; }
        }
        if w > 60 && h > 60 {
            unsafe { SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); }
        }
    }

    fn record_extended(&mut self, key: usize) {
        if !self.extended_windows.contains(&key) {
            if self.extended_windows.len() >= 64 { self.extended_windows.remove(0); }
            self.extended_windows.push(key);
        }
        if self.last_tried_frame.len() > 64 { self.last_tried_frame.clear(); }
    }
}

fn to_rect(r: ScreenRect) -> RECT {
    RECT {
        left: r.left.round() as i32,
        top: r.top.round() as i32,
        right: r.right().round() as i32,
        bottom: r.bottom().round() as i32,
    }
}

fn detect_dock_edge(mon: RECT, bar: ScreenRect) -> DockEdge {
    let mid_y = mon.top as f64 + (mon.bottom - mon.top) as f64 / 2.0;
    let mid_x = mon.left as f64 + (mon.right - mon.left) as f64 / 2.0;
    if bar.width >= bar.height {
        if bar.top >= mid_y { DockEdge::Bottom } else { DockEdge::Top }
    } else if bar.left >= mid_x {
        DockEdge::Right
    } else {
        DockEdge::Left
    }
}

fn compute_expanded_work_area(mon: RECT, mut work: RECT, edge: DockEdge) -> RECT {
    match edge {
        DockEdge::Bottom => work.bottom = mon.bottom,
        DockEdge::Top => work.top = mon.top,
        DockEdge::Right => work.right = mon.right,
        DockEdge::Left => work.left = mon.left,
    }
    work
}

fn restore_work_area_edge(mut work: RECT, orig: RECT, exp: RECT, edge: DockEdge) -> RECT {
    match edge {
        DockEdge::Bottom if work.bottom == exp.bottom && orig.bottom > work.top => work.bottom = orig.bottom,
        DockEdge::Top if work.top == exp.top && orig.top < work.bottom => work.top = orig.top,
        DockEdge::Right if work.right == exp.right && orig.right > work.left => work.right = orig.right,
        DockEdge::Left if work.left == exp.left && orig.left < work.right => work.left = orig.left,
        _ => {}
    }
    work
}

fn compute_restored_work_area(
    current_mon: RECT,
    current_work: RECT,
    orig_mon: RECT,
    orig_work: RECT,
    expanded_work: RECT,
    edge: DockEdge,
    current_bar: Option<RECT>,
) -> RECT {
    if current_mon == orig_mon {
        return restore_work_area_edge(current_work, orig_work, expanded_work, edge);
    }
    // Resolution or DPI changed while overlay was active: if the current work area still
    // stretches across the taskbar edge, reclaim space using the current taskbar bounds.
    let Some(bar) = current_bar else { return current_work; };
    let mut work = current_work;
    match edge {
        DockEdge::Bottom if work.bottom == current_mon.bottom && bar.top > work.top && bar.top < current_mon.bottom => {
            work.bottom = bar.top;
        }
        DockEdge::Top if work.top == current_mon.top && bar.bottom < work.bottom && bar.bottom > current_mon.top => {
            work.top = bar.bottom;
        }
        DockEdge::Right if work.right == current_mon.right && bar.left > work.left && bar.left < current_mon.right => {
            work.right = bar.left;
        }
        DockEdge::Left if work.left == current_mon.left && bar.right < work.right && bar.right > current_mon.left => {
            work.left = bar.right;
        }
        _ => {}
    }
    work
}

fn find_taskbar_rect_on_monitor(monitor: HMONITOR) -> Option<RECT> {
    let (bars, count) = fill_taskbars_buf();
    for &bar in &bars[..count] {
        if monitor_handle_for_window(bar) == monitor {
            let b = window_bounds(bar);
            if !b.is_empty() {
                return Some(to_rect(b));
            }
        }
    }
    None
}

fn touches_taskbar_boundary(vis: ScreenRect, b: RECT, edge: DockEdge, tol: i32) -> bool {
    let t = tol as f64;
    match edge {
        DockEdge::Bottom => (vis.bottom() - b.bottom as f64).abs() <= t,
        DockEdge::Top => (vis.top - b.top as f64).abs() <= t,
        DockEdge::Right => (vis.right() - b.right as f64).abs() <= t,
        DockEdge::Left => (vis.left - b.left as f64).abs() <= t,
    }
}

fn spans_full_perpendicular_axis(vis: ScreenRect, wanted: RECT, std_w: RECT, edge: DockEdge) -> bool {
    match edge {
        DockEdge::Bottom => (vis.top - wanted.top as f64).abs() <= 14.0,
        DockEdge::Top => (vis.bottom() - wanted.bottom as f64).abs() <= 14.0,
        _ => (vis.top - std_w.top as f64).abs() <= 14.0 && (vis.bottom() - std_w.bottom as f64).abs() <= 14.0,
    }
}

fn touches_outer_screen_edge(vis: ScreenRect, wanted: RECT, edge: DockEdge) -> bool {
    if matches!(edge, DockEdge::Bottom | DockEdge::Top) {
        let touches = (vis.left - wanted.left as f64).abs() <= 14.0 || (vis.right() - wanted.right as f64).abs() <= 14.0;
        let tall = vis.height >= (wanted.bottom - wanted.top) as f64 * 0.32;
        touches && tall
    } else {
        false
    }
}

fn is_candidate_app_window(hwnd: HWND, monitor: HMONITOR) -> bool {
    if unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 } || is_window_cloaked(hwnd) {
        return false;
    }
    if monitor_handle_for_window(hwnd) != monitor { return false; }
    if (try_read_extended_style(hwnd) & 0x0000_0080) != 0 { return false; } // WS_EX_TOOLWINDOW
    !is_shell_or_system_class(hwnd)
}

fn is_shell_or_system_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 96];
    let n = get_window_class_name(hwnd, &mut buf);
    if n == 0 { return false; }
    let s = String::from_utf16_lossy(&buf[..n]);
    matches!(
        s.as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
        | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow"
        | "XamlExplorerHostIslandWindow_WASDK" | "Xaml_WindowedPopupClass"
    )
}

fn is_shell_flyout_or_menu(fg: HWND, taskbar: HWND) -> bool {
    let mut buf = [0u16; 96];
    let n = get_window_class_name(fg, &mut buf);
    if n == 0 { return false; }
    let s = String::from_utf16_lossy(&buf[..n]);
    if matches!(
        s.as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
        | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow"
        | "XamlExplorerHostIslandWindow_WASDK" | "Xaml_WindowedPopupClass"
        | "TopLevelWindowForOverflowXamlIsland" | "Shell_InputSwitchTopLevelWindow"
        | "TaskListThumbnailWnd" | "MultitaskingViewFrame" | "#32768" | "tooltips_class32"
        | "TaskbarStudio.TrayMenu"
    ) {
        return true;
    }
    let exp_pid = get_window_pid(taskbar);
    let fg_pid = get_window_pid(fg);
    exp_pid != 0 && fg_pid == exp_pid && s != "CabinetWClass" && s != "ExploreWClass"
}

fn ensure_taskbar_above_foreground(taskbar: HWND, mon: HMONITOR, fg: HWND, clear_gdi: bool) {
    if fg.is_null() || fg == taskbar || unsafe { IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 } { return; }
    if monitor_handle_for_window(fg) != mon { return; }

    // Fast path: 99%+ of ticks the taskbar is already above fg in z-order.
    // Checking z-order first avoids GetGUIThreadInfo and class-name String allocations.
    let mut cur = fg;
    for _ in 0..96 {
        cur = unsafe { GetWindow(cur, GW_HWNDPREV) };
        if cur.is_null() { break; }
        if cur == taskbar { return; }
    }
    if is_taskbar_menu_open(taskbar) || is_shell_flyout_or_menu(fg, taskbar) || is_fullscreen_app_on_monitor(fg, mon) {
        return;
    }
    unsafe {
        SetWindowPos(
            taskbar,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS,
        );
    }
    if clear_gdi {
        backdrop::refresh_owned_taskbar_surface(taskbar);
    }
}

fn fill_taskbars_buf() -> ([HWND; 8], usize) {
    let mut list = [null_mut(); 8];
    let mut count = 0usize;
    let primary = find_window(Some("Shell_TrayWnd"), None);
    if !primary.is_null() {
        list[count] = primary;
        count += 1;
    }
    let mut sec = null_mut();
    while count < list.len() {
        sec = find_window_ex(null_mut(), sec, Some("Shell_SecondaryTrayWnd"), None);
        if sec.is_null() { break; }
        list[count] = sec;
        count += 1;
    }
    (list, count)
}

fn fill_taskbars() -> Vec<HWND> {
    let (buf, n) = fill_taskbars_buf();
    buf[..n].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_work_area_recovers_after_resolution_or_dpi_change() {
        let orig_mon = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
        let orig_work = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
        let expanded = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };

        // Resolution changed to 1920x1080 while overlay left rcWork == rcMonitor.
        let new_mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let new_bar = RECT { left: 0, top: 1032, right: 1920, bottom: 1080 };
        let restored = compute_restored_work_area(
            new_mon, new_mon, orig_mon, orig_work, expanded, DockEdge::Bottom, Some(new_bar),
        );
        assert_eq!(restored, RECT { left: 0, top: 0, right: 1920, bottom: 1032 });

        // If Windows already reserved the new taskbar band, leave it untouched.
        let already_ok = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        assert_eq!(
            compute_restored_work_area(new_mon, already_ok, orig_mon, orig_work, expanded, DockEdge::Bottom, Some(new_bar)),
            already_ok
        );
    }
}
