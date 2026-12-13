use std::process::Command;
use std::time::{Duration, Instant};

use crate::compact::TaskbarLayout;
use crate::win32::{
    find_window, get_dpi_for_window, get_window_class_name, get_window_pid, is_taskbar_auto_hidden,
    is_taskbar_menu_open, monitor_bounds, query_process_image_path, set_taskbar_auto_hide,
    try_get_pointer, window_bounds, CloseHandle, EnumWindows, GetShellWindow, IsWindowVisible,
    OpenProcess, ScreenPoint, ScreenRect, TerminateProcess, WaitForSingleObject, BOOL, HWND, LPARAM,
};

#[derive(Copy, Clone, Debug)]
pub struct TaskbarPosition {
    pub window: HWND,
    pub bar: ScreenRect,
    pub screen: ScreenRect,
    pub scale: f64,
}

impl TaskbarPosition {
    pub fn is_horizontal(&self) -> bool {
        !self.bar.is_empty() && self.bar.width > self.bar.height * 2.0
    }

    pub fn is_at_bottom(&self) -> bool {
        self.bar.top + self.bar.height / 2.0 >= self.screen.top + self.screen.height / 2.0
    }

    pub fn is_fully_visible(&self) -> bool {
        ScreenRect::intersect(self.bar, self.screen).height >= self.bar.height - 3.0 * self.scale
    }

    pub fn read() -> Option<Self> {
        let window = find_window(Some("Shell_TrayWnd"), None);
        let bar = window_bounds(window);
        let screen = monitor_bounds(window, false);
        if bar.is_empty() || screen.is_empty() { return None; }
        Some(Self {
            window,
            bar,
            screen,
            scale: get_dpi_for_window(window).max(96) as f64 / 96.0,
        })
    }

    pub fn is_near_edge(&self, pointer: ScreenPoint, depth: f64) -> bool {
        if !self.screen.contains(pointer) { return false; }
        let inset = if self.is_at_bottom() {
            self.screen.bottom() - pointer.y
        } else {
            pointer.y - self.screen.top
        };
        inset <= depth
    }
}

pub struct TaskbarAutoHide {
    clock: Instant,
    edge_entered_ms: Option<u64>,
    visible_until_ms: u64,
    pub holding_visible: bool,
}

const REVEAL_DELAY_MS: u64 = 650;
const LEAVE_DELAY_MS: u64 = 900;

impl TaskbarAutoHide {
    pub fn new() -> Self {
        Self {
            clock: Instant::now(),
            edge_entered_ms: None,
            visible_until_ms: 0,
            holding_visible: false,
        }
    }

    pub fn update(&mut self, position: &TaskbarPosition, compact: bool, layout: Option<&TaskbarLayout>) {
        if !position.is_horizontal() { return; }
        let Some(pointer) = try_get_pointer() else { return; };
        let now = self.clock.elapsed().as_millis() as u64;
        let over_section = !compact || layout.map_or(false, |l| l.has_section_at(position, pointer.x));

        if self.holding_visible {
            if (over_section && position.is_near_edge(pointer, position.bar.height + 6.0 * position.scale))
                || is_taskbar_menu_open(position.window)
            {
                self.visible_until_ms = self.visible_until_ms.max(now + LEAVE_DELAY_MS);
            }
            if now >= self.visible_until_ms {
                self.end_recovery(true);
            }
            return;
        }

        if !over_section || !position.is_near_edge(pointer, 3.0 * position.scale) {
            self.edge_entered_ms = None;
            return;
        }
        let entered = *self.edge_entered_ms.get_or_insert(now);
        if !position.is_fully_visible()
            && now.saturating_sub(entered) >= REVEAL_DELAY_MS
            && is_taskbar_auto_hidden() == Some(true)
        {
            self.show(LEAVE_DELAY_MS);
        }
    }

    fn show(&mut self, hold_ms: u64) {
        if !self.holding_visible {
            set_taskbar_auto_hide(false);
            self.holding_visible = true;
        }
        self.visible_until_ms = self.clock.elapsed().as_millis() as u64 + hold_ms;
        self.edge_entered_ms = None;
    }

    pub fn end_recovery(&mut self, restore_auto_hide: bool) {
        if self.holding_visible && restore_auto_hide {
            set_taskbar_auto_hide(true);
        }
        self.holding_visible = false;
        self.edge_entered_ms = None;
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum RepairResult {
    Idle = 0,
    Checking = 1,
    Hidden = 2,
    NeedsRestart = 3,
    Restarting = 4,
    Restarted = 5,
    ExplorerBusy = 6,
    Failed = 7,
    StillVisible = 8,
    TaskbarInUse = 9,
}

impl RepairResult {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Checking,
            2 => Self::Hidden,
            3 => Self::NeedsRestart,
            4 => Self::Restarting,
            5 => Self::Restarted,
            6 => Self::ExplorerBusy,
            7 => Self::Failed,
            8 => Self::StillVisible,
            9 => Self::TaskbarInUse,
            _ => Self::Idle,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Checking => "Checking whether Windows can hide the taskbar.",
            Self::Hidden => "Auto-hide is working. The taskbar hid successfully.",
            Self::NeedsRestart => "The taskbar stayed visible after resetting auto-hide. You can restart Explorer to clear the stuck state.",
            Self::Restarting => "Waiting for Windows Explorer to reload the taskbar.",
            Self::Restarted => "Windows Explorer restarted and the taskbar hid successfully.",
            Self::ExplorerBusy => "Finish any file transfers and close File Explorer windows, then try again.",
            Self::StillVisible => "Windows Explorer restarted. The taskbar is still visible.",
            Self::TaskbarInUse => "Move the pointer away from the taskbar and close any taskbar menus, then try again.",
            Self::Failed => "Windows couldn\u{2019}t complete the auto-hide repair.",
            Self::Idle => "",
        }
    }
}

pub fn wait_until_hidden(ms: u64) -> bool {
    let start = Instant::now();
    loop {
        if let Some(pos) = TaskbarPosition::read() {
            if is_taskbar_auto_hidden() == Some(true) {
                let vis = ScreenRect::intersect(pos.bar, pos.screen);
                if vis.is_empty() || vis.width.min(vis.height) <= 4.0 * pos.scale {
                    return true;
                }
            }
        }
        if start.elapsed() >= Duration::from_millis(ms) { return false; }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn taskbar_in_use() -> bool {
    let Some(pos) = TaskbarPosition::read() else { return false; };
    is_taskbar_menu_open(pos.window) || try_get_pointer().map_or(false, |p| pos.bar.contains(p))
}

pub fn restart_explorer() -> RepairResult {
    let shell_id = get_window_pid(find_window(Some("Shell_TrayWnd"), None));
    let desktop_id = get_window_pid(unsafe { GetShellWindow() });
    if shell_id == 0 || shell_id != desktop_id { return RepairResult::Failed; }

    let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let explorer_path = format!(r"{}\explorer.exe", win_dir);
    let Some(actual) = query_process_image_path(shell_id) else { return RepairResult::Failed; };
    if !actual.eq_ignore_ascii_case(&explorer_path) { return RepairResult::Failed; }
    if has_open_explorer_windows(shell_id) { return RepairResult::ExplorerBusy; }
    if shell_id != get_window_pid(find_window(Some("Shell_TrayWnd"), None)) { return RepairResult::Failed; }

    let proc = unsafe { OpenProcess(0x0001 | 0x0010_0000, 0, shell_id) }; // TERMINATE | SYNCHRONIZE
    if proc.is_null() { return RepairResult::Failed; }
    let killed = unsafe { TerminateProcess(proc, 1) != 0 && WaitForSingleObject(proc, 4000) == 0 };
    unsafe { CloseHandle(proc); }
    if !killed { return RepairResult::Failed; }

    if !wait_for_new_taskbar(shell_id, 2800) {
        let _ = Command::new(&explorer_path).spawn();
        if !wait_for_new_taskbar(shell_id, 6500) { return RepairResult::Failed; }
    }

    if is_taskbar_auto_hidden() != Some(true) {
        set_taskbar_auto_hide(true);
    }
    if wait_until_hidden(2500) { RepairResult::Restarted } else { RepairResult::StillVisible }
}

fn wait_for_new_taskbar(old_shell_id: u32, ms: u64) -> bool {
    let start = Instant::now();
    loop {
        let shell = get_window_pid(find_window(Some("Shell_TrayWnd"), None));
        let desktop = get_window_pid(unsafe { GetShellWindow() });
        if shell != 0 && shell != old_shell_id && shell == desktop { return true; }
        if start.elapsed() >= Duration::from_millis(ms) { return false; }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn has_open_explorer_windows(shell_id: u32) -> bool {
    struct Ctx { shell_id: u32, busy: bool }
    unsafe extern "system" fn cb(hwnd: HWND, param: LPARAM) -> BOOL {
        let ctx = &mut *(param as *mut Ctx);
        if IsWindowVisible(hwnd) == 0 || get_window_pid(hwnd) != ctx.shell_id { return 1; }
        let mut buf = [0u16; 64];
        let n = get_window_class_name(hwnd, &mut buf);
        if n == 0 { return 1; }
        let cls = String::from_utf16_lossy(&buf[..n]);
        if matches!(cls.as_str(), "CabinetWClass" | "ExploreWClass" | "OperationStatusWindow" | "#32770") {
            ctx.busy = true;
            return 0;
        }
        1
    }
    let mut ctx = Ctx { shell_id, busy: false };
    unsafe { EnumWindows(cb, &mut ctx as *mut Ctx as LPARAM); }
    ctx.busy
}
