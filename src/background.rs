use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};

use crate::cleaner;
use crate::controller::{TaskbarController, WM_ASYNC_COMPACT_DONE, WM_ASYNC_REPAIR_DONE};
use crate::palette::{StudioCommand, MAFIUM_ICON_BYTES};
use crate::split::{WindowSplit, HOTKEY_MESSAGE, LEFT_HOTKEY, RIGHT_HOTKEY};
use crate::tray_menu::{self, TrayMenuItem};
use crate::win32::{
    create_icon_from_ico_bytes, current_exe_path, find_window, get_window_pid, trim_process_memory,
    try_get_pointer, utf16, CloseHandle, CreateMutexW, CreateWindowExW, DefWindowProcW,
    DeregisterShellHookWindow, DestroyIcon, DestroyWindow, DispatchMessageW, GetLastError,
    GetMessageW, GetModuleHandleW, KillTimer, LoadIconW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterShellHookWindow, RegisterWindowMessageW,
    ReleaseMutex, SendMessageTimeoutW, SetForegroundWindow, SetTimer, Shell_NotifyIconW,
    ShowWindowAsync, TranslateMessage, DWORD, HICON, HWND, LPARAM, LRESULT, MSG, NOTIFYICONDATAW,
    UINT, WNDCLASSEXW, WPARAM,
};

pub const WINDOW_CLASS: &str = "TaskbarStudio.Mafium";
pub const SETTINGS_TITLE: &str = "Taskbar Studio Settings";
pub const REQUEST_MSG: u32 = 0x8001;
pub const PREVIEW_COLOR_MSG: u32 = 0x8002;
pub const SHELL_REPAIRING: i64 = 0x20;
pub const EXPLORER_HIGH_CONTRAST: i64 = 1 << 22;
pub const SHELL_SAVE_FAILED: i64 = 1 << 23;

const TITLE: &str = "Taskbar Studio";
const TRAY_MESSAGE: u32 = 0x8003;
const QUIT_MESSAGE: u32 = 0x8005;
const STARTUP_TRIM_TIMER_ID: usize = 99;

pub fn post_command(cmd: StudioCommand, value: i32) -> bool {
    let host = find_window(Some(WINDOW_CLASS), None);
    !host.is_null() && unsafe { PostMessageW(host, REQUEST_MSG, cmd as usize, value as isize) != 0 }
}

pub fn read_state(cmd: StudioCommand, value: i32) -> i32 {
    read_state64(cmd, value) as i32
}

pub fn read_state64(cmd: StudioCommand, value: i32) -> i64 {
    let host = find_window(Some(WINDOW_CLASS), None);
    if host.is_null() { return -1; }
    let mut state: usize = 0;
    let ok = unsafe { SendMessageTimeoutW(host, REQUEST_MSG, cmd as usize, value as isize, 2, 180, &mut state) };
    if ok == 0 { -1 } else { state as i64 }
}

pub fn build_tray_menu_items(
    auto_hide: bool,
    overlay_taskbar: bool,
    can_toggle: bool,
    can_exit: bool,
    has_paused: bool,
) -> Vec<TrayMenuItem> {
    let mut items = Vec::with_capacity(7);
    items.push(TrayMenuItem::action(1, "Auto-hide taskbar", auto_hide, can_toggle));
    items.push(TrayMenuItem::action(2, "Extend under taskbar", overlay_taskbar, can_toggle));
    items.push(TrayMenuItem::separator());
    items.push(TrayMenuItem::action(4, "Pause background apps", false, true));
    if has_paused {
        items.push(TrayMenuItem::action(5, "Restore paused apps", false, true));
    }
    items.push(TrayMenuItem::separator());
    items.push(TrayMenuItem::action(3, "Exit", false, can_exit));
    items
}

thread_local! {
    static ACTIVE_HOST: Cell<*mut BackgroundStudio> = const { Cell::new(null_mut()) };
}

struct BackgroundStudio {
    controller: TaskbarController,
    window_split: WindowSplit,
    taskbar_created: u32,
    shell_message: u32,
    window: HWND,
    icon: HICON,
    owns_icon: bool,
    settings: Option<Child>,
    pending_color: Option<i32>,
    pending_tray_menu: bool,
    cleaned_up: bool,
}

impl BackgroundStudio {
    fn new() -> Self {
        let tc = utf16("TaskbarCreated");
        Self {
            controller: TaskbarController::new_default(),
            window_split: WindowSplit::new(),
            taskbar_created: unsafe { RegisterWindowMessageW(tc.as_ptr()) },
            shell_message: unsafe { RegisterWindowMessageW(utf16("SHELLHOOK").as_ptr()) },
            window: null_mut(),
            icon: null_mut(),
            owns_icon: false,
            settings: None,
            pending_color: None,
            pending_tray_menu: false,
            cleaned_up: false,
        }
    }

    unsafe fn cleanup_once(&mut self) {
        if self.cleaned_up { return; }
        self.cleaned_up = true;
        if !self.window.is_null() {
            KillTimer(self.window, STARTUP_TRIM_TIMER_ID);
            if self.shell_message != 0 {
                DeregisterShellHookWindow(self.window);
            }
            self.window_split.set_shortcuts(self.window, false);
            self.set_tray_icon(false);
        }
        self.controller.dispose();
        let editor = self.settings_window();
        if !editor.is_null() {
            PostMessageW(editor, 0x0010, 0, 0);
        }
    }

    fn set_tray_icon(&self, visible: bool) {
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as DWORD;
        data.hWnd = self.window;
        data.uID = 1;
        data.uFlags = 7; // NIF_MESSAGE | NIF_ICON | NIF_TIP
        data.uCallbackMessage = TRAY_MESSAGE;
        data.hIcon = self.icon;
        for (i, ch) in TITLE.encode_utf16().take(127).enumerate() {
            data.szTip[i] = ch;
        }
        unsafe { Shell_NotifyIconW(if visible { 0 } else { 2 }, &mut data); }
    }

    fn request_exit(&self) {
        if !self.window.is_null() {
            unsafe { PostMessageW(self.window, QUIT_MESSAGE, 0, 0); }
        } else {
            unsafe { PostQuitMessage(0); }
        }
    }

    fn settings_window(&mut self) -> HWND {
        let Some(ref mut child) = self.settings else { return null_mut(); };
        if !matches!(child.try_wait(), Ok(None)) {
            self.settings = None;
            return null_mut();
        }
        let target_pid = child.id();
        let hwnd = find_window(None, Some(SETTINGS_TITLE));
        if !hwnd.is_null() && get_window_pid(hwnd) == target_pid { hwnd } else { null_mut() }
    }

    fn present_settings(&mut self) -> bool {
        let editor = self.settings_window();
        if editor.is_null() { return false; }
        if let Some(rgb) = self.pending_color.take() {
            unsafe { PostMessageW(editor, PREVIEW_COLOR_MSG, rgb as usize, 0); }
        }
        unsafe {
            ShowWindowAsync(editor, 9);
            SetForegroundWindow(editor);
        }
        true
    }

    fn open_settings(&mut self, color: Option<i32>) {
        if color.is_some() { self.pending_color = color; }
        if self.present_settings() { return; }
        if let Some(ref mut child) = self.settings {
            if matches!(child.try_wait(), Ok(None)) { return; }
            self.settings = None;
        }
        if let Ok(child) = Command::new(current_exe_path()).arg("--settings").spawn() {
            self.settings = Some(child);
        }
        if !self.window.is_null() {
            unsafe { SetTimer(self.window, STARTUP_TRIM_TIMER_ID, 2000, null()); }
        }
    }

    fn prepare_tray_menu(&mut self) -> Option<(HWND, i32, i32, Vec<TrayMenuItem>)> {
        let pointer = try_get_pointer()?;
        self.controller.synchronize_auto_hide();
        let can_toggle = !self.controller.repair_in_progress() && self.controller.taskbar_available;
        let has_paused = cleaner::paused_service_count() > 0;
        let items = build_tray_menu_items(
            self.controller.auto_hide,
            self.controller.overlay_taskbar,
            can_toggle,
            !self.controller.repair_in_progress(),
            has_paused,
        );
        Some((self.window, pointer.x as i32, pointer.y as i32, items))
    }

    fn finish_tray_menu(&mut self, sel: i32) {
        if sel == 1 && !self.controller.repair_in_progress() {
            let next = !self.controller.auto_hide;
            self.controller.set_auto_hide(next);
        } else if sel == 2 && !self.controller.repair_in_progress() {
            let next = !self.controller.overlay_taskbar;
            self.controller.set_overlay_taskbar(next);
        } else if sel == 4 {
            let owner = self.window as usize;
            std::thread::spawn(move || {
                let _ = cleaner::pause_saved_selection(owner as HWND);
                trim_process_memory();
            });
        } else if sel == 5 {
            let owner = self.window as usize;
            std::thread::spawn(move || {
                let _ = cleaner::restore_paused(owner as HWND);
                trim_process_memory();
            });
        } else if sel == 3 && !self.controller.repair_in_progress() {
            self.request_exit();
        }
    }

    fn handle_command(&mut self, cmd: StudioCommand, value: i32) -> LRESULT {
        match cmd {
            StudioCommand::ReadSplitState => {
                let s = self.controller.split_left_width
                    | if self.controller.split_enabled { 0x100 } else { 0 }
                    | if self.window_split.shortcuts_active { 0x200 } else { 0 }
                    | if self.controller.settings_save_failed { 0x400 } else { 0 };
                return s as LRESULT;
            }
            StudioCommand::SetSplitWidth => { self.controller.set_split_width(value); return 0; }
            StudioCommand::SetSplitEnabled => {
                self.controller.set_split_enabled(value != 0);
                self.window_split.set_shortcuts(self.window, self.controller.split_enabled);
                return 0;
            }
            StudioCommand::ReadBackdropState => {
                let fills = self.controller.backdrop_tracked_fills().clamp(0, 63);
                let flags = ((self.controller.backdrop_status() as i32 & 0x7) << 6)
                    | (fills << 9)
                    | if self.controller.overlay_taskbar { 0x10000 } else { 0 };
                let packed = (flags as u32 as u64) | (((self.controller.accent_rgb as u64) & 0xFFFFFF) << 24);
                return packed as LRESULT;
            }
            StudioCommand::RefreshBackdropTint => { self.controller.on_theme_changed(); return 0; }
            StudioCommand::ReadShellThemeState => {
                let flags: u32 = (if self.controller.theme_start_menu { 1 } else { 0 })
                    | (if self.controller.theme_file_explorer { 2 } else { 0 })
                    | (if self.controller.theme_windows_settings { 4 } else { 0 })
                    | (if self.controller.repair_in_progress() { SHELL_REPAIRING as u32 } else { 0 })
                    | ((self.controller.start_transparency() as u32) << 8)
                    | (((self.controller.explorer_window_count() + 2) as u32 & 63) << 16)
                    | (if self.controller.explorer_high_contrast { EXPLORER_HIGH_CONTRAST as u32 } else { 0 })
                    | (if self.controller.settings_save_failed { SHELL_SAVE_FAILED as u32 } else { 0 });
                let packed: u64 = (flags as u64)
                    | ((self.controller.explorer_transparency() as u64) << 24)
                    | ((self.controller.general_transparency() as u64) << 32)
                    | (((self.controller.linked_transparency() as u64) & 0x3F) << 40)
                    | ((self.controller.transparency() as u64) << 48)
                    | (((self.controller.settings_transparency() as u64) & 0x7F) << 56);
                return packed as LRESULT;
            }
            StudioCommand::ReadColorState => {
                let low: u64 = (self.controller.start_pinned_transparency() as u64 & 0xFF)
                    | ((self.controller.start_folders_transparency() as u64 & 0xFF) << 8)
                    | ((self.controller.linked_colors() as u64 & 0x3F) << 16);
                let packed = low | ((self.controller.color_version as u32 as u64) << 24);
                return packed as LRESULT;
            }
            StudioCommand::ReadColorSlot => return self.controller.read_color_slot(value) as LRESULT,
            _ => {}
        }

        if self.controller.repair_in_progress()
            && !matches!(cmd, StudioCommand::ReadState | StudioCommand::Open | StudioCommand::SettingsReady)
        {
            return 0;
        }

        match cmd {
            StudioCommand::Open => self.open_settings(None),
            StudioCommand::SettingsReady => { self.present_settings(); }
            StudioCommand::Exit => self.request_exit(),
            StudioCommand::SetCompact => self.controller.set_compact(value != 0),
            StudioCommand::SetOverlayTaskbar => self.controller.set_overlay_taskbar(value != 0),
            StudioCommand::SetRadius => self.controller.set_radius(value),
            StudioCommand::SetThemeStartMenu => self.controller.set_theme_start_menu(value != 0),
            StudioCommand::SetThemeFileExplorer => self.controller.set_theme_file_explorer(value != 0),
            StudioCommand::SetThemeWindowsSettings => self.controller.set_theme_windows_settings(value != 0),
            StudioCommand::SetStartTransparency
            | StudioCommand::SetExplorerTransparency
            | StudioCommand::SetStartPinnedTransparency
            | StudioCommand::SetStartFoldersTransparency
            | StudioCommand::SetSettingsTransparency
            | StudioCommand::SetTransparency
            | StudioCommand::SetGeneralTransparency
            | StudioCommand::SetTransparencyLink => self.controller.set_shell_transparency(cmd, value),
            StudioCommand::SetColorLink => self.controller.set_color_link(value),
            StudioCommand::SetSurfaceColor => self.controller.set_surface_color(value),
            StudioCommand::SetAutoHide => self.controller.set_auto_hide(value != 0),
            StudioCommand::RepairAutoHide => self.controller.start_repair_auto_hide(value != 0),
            StudioCommand::ReadState => {
                self.controller.synchronize_auto_hide();
                let st = (if self.controller.compact { 1 } else { 0 })
                    | (if self.controller.auto_hide { 2 } else { 0 })
                    | (if self.controller.taskbar_available { 4 } else { 0 })
                    | (if self.controller.layout_unavailable { 8 } else { 0 })
                    | (if self.controller.transparency_unavailable() { 16 } else { 0 })
                    | (if self.controller.settings_save_failed { 32 } else { 0 });
                let packed = st
                    | (self.controller.radius << 8)
                    | (self.controller.transparency() << 16)
                    | ((self.controller.repair as i32) << 24);
                return packed as LRESULT;
            }
            _ => {}
        }
        0
    }

    unsafe fn handle_message(&mut self, handle: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if self.shell_message != 0 && msg == self.shell_message {
            // HSHELL_WINDOWCREATED(1), HSHELL_WINDOWDESTROYED(2), HSHELL_WINDOWACTIVATED(4),
            // HSHELL_REDRAW(6), HSHELL_RUDEAPPACTIVATED(0x8004)
            if matches!(wp, 1 | 4 | 0x8004) {
                self.controller.on_shell_window_shown(lp as HWND);
            }
            if matches!(wp, 1 | 2 | 6) {
                self.controller.on_shell_taskbar_changed(wp == 6);
            }
            return 0;
        }
        if msg == self.taskbar_created && !self.window.is_null() {
            self.set_tray_icon(true);
            self.controller.on_taskbar_created();
        }
        match msg {
            0x0113 => {
                let id = wp;
                if id == STARTUP_TRIM_TIMER_ID {
                    KillTimer(handle, STARTUP_TRIM_TIMER_ID);
                    if let Some(ref mut ch) = self.settings {
                        if !matches!(ch.try_wait(), Ok(None)) { self.settings = None; }
                    }
                    trim_process_memory();
                } else {
                    self.controller.on_timer(id);
                }
                0
            }
            WM_ASYNC_COMPACT_DONE => { self.controller.on_async_compact_done(); 0 }
            WM_ASYNC_REPAIR_DONE => { self.controller.finish_repair_auto_hide(); 0 }
            crate::overlay::WM_MOVE_SIZE => { self.controller.on_move_size(lp as HWND, wp != 0); 0 }
            QUIT_MESSAGE => { PostQuitMessage(0); 0 }
            0x001A | 0x007E | 0x0320 => {
                // Never run synchronous cross-process Shell/DWM calls inside HWND_BROADCAST
                // (WM_SETTINGCHANGE / WM_DISPLAYCHANGE / WM_DWMCOLORIZATIONCOLORCHANGED),
                // or Explorer/games/display switches can deadlock waiting on us.
                self.controller.schedule_theme_changed();
                DefWindowProcW(handle, msg, wp, lp)
            }
            REQUEST_MSG => {
                if let Some(cmd) = StudioCommand::from_i32(wp as i32) {
                    self.handle_command(cmd, lp as i32)
                } else {
                    0
                }
            }
            HOTKEY_MESSAGE => {
                let hk = wp as i32;
                if hk == LEFT_HOTKEY || hk == RIGHT_HOTKEY {
                    let target = self.window_split.active_app_window();
                    if !target.is_null() {
                        WindowSplit::place_async(target, self.controller.split_left_width, hk == LEFT_HOTKEY);
                    }
                }
                0
            }
            TRAY_MESSAGE => {
                let ev = lp as i32;
                if ev == 0x0202 || ev == 0x0203 { self.open_settings(None); }
                else if ev == 0x0205 {
                    // Defer the modal tray menu until after DispatchMessageW returns so no
                    // &mut BackgroundStudio reference stays alive across re-entrant messages.
                    self.pending_tray_menu = true;
                    PostMessageW(handle, 0, 0, 0);
                }
                0
            }
            0x0010 => {
                // WM_CLOSE: shut down cleanly when requested by installers/taskkill/OS.
                self.request_exit();
                0
            }
            0x0016 => {
                // WM_ENDSESSION: Windows may terminate the process as soon as this returns,
                // so flush settings and restore taskbar/work-area state synchronously here.
                if wp != 0 {
                    self.cleanup_once();
                    self.request_exit();
                }
                0
            }
            _ => DefWindowProcW(handle, msg, wp, lp),
        }
    }
}

unsafe extern "system" fn host_wnd_proc(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = ACTIVE_HOST.with(|c| c.get());
    if !ptr.is_null() {
        return (*ptr).handle_message(hwnd, msg, wp, lp);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub fn run(minimized: bool) -> i32 {
    let mutex_name = utf16(r"Local\TaskbarStudio");
    let mutex = unsafe { CreateMutexW(null(), 1, mutex_name.as_ptr()) };
    if mutex.is_null() { return 1; }
    let already_exists = unsafe { GetLastError() } == 183; // ERROR_ALREADY_EXISTS
    if already_exists {
        unsafe { CloseHandle(mutex); }
        if !minimized { post_command(StudioCommand::Open, 0); }
        return 0;
    }

    let mut host = BackgroundStudio::new();
    let module = unsafe { GetModuleHandleW(null()) };
    let mut icon = unsafe { LoadIconW(module, 1usize as *const u16) };
    let mut owns_icon = false;
    if icon.is_null() {
        icon = create_icon_from_ico_bytes(MAFIUM_ICON_BYTES, 32);
        owns_icon = !icon.is_null();
    }
    host.icon = icon;
    host.owns_icon = owns_icon;

    let cls_w = utf16(WINDOW_CLASS);
    let title_w = utf16(TITLE);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(host_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: module,
        hIcon: icon,
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_w.as_ptr(),
        hIconSm: icon,
    };
    if unsafe { RegisterClassExW(&wc) } != 0 {
        let host_ptr: *mut BackgroundStudio = &mut host;
        ACTIVE_HOST.with(|c| c.set(host_ptr));
        let hwnd = unsafe {
            CreateWindowExW(0x0000_0080, cls_w.as_ptr(), title_w.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), module, null_mut())
        };
        unsafe { (*host_ptr).window = hwnd; }
        if !hwnd.is_null() {
            unsafe {
                let h = &mut *host_ptr;
                h.set_tray_icon(true);
                if h.shell_message != 0 && RegisterShellHookWindow(hwnd) == 0 {
                    h.shell_message = 0;
                }
                h.controller.start(hwnd);
                h.window_split.set_shortcuts(hwnd, h.controller.split_enabled);
                if !minimized { h.open_settings(None); }
                SetTimer(hwnd, STARTUP_TRIM_TIMER_ID, 1500, null());
            }

            let mut msg = MSG::default();
            while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let menu_req = unsafe {
                    let h = &mut *host_ptr;
                    if h.pending_tray_menu {
                        h.pending_tray_menu = false;
                        h.prepare_tray_menu()
                    } else {
                        None
                    }
                };
                if let Some((owner, px, py, items)) = menu_req {
                    // Zero &mut BackgroundStudio borrows are live while tray_menu::show pumps messages.
                    let sel = tray_menu::show(owner, px, py, &items);
                    unsafe { (*host_ptr).finish_tray_menu(sel); }
                }
            }

            unsafe {
                let h = &mut *host_ptr;
                h.cleanup_once();
                DestroyWindow(hwnd);
                h.window = null_mut();
            }
        }
        ACTIVE_HOST.with(|c| c.set(null_mut()));
    }

    if host.owns_icon && !host.icon.is_null() {
        unsafe { DestroyIcon(host.icon); }
    }
    unsafe {
        ReleaseMutex(mutex);
        CloseHandle(mutex);
    }
    0
}
