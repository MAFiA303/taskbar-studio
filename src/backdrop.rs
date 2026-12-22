use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Read;
use std::mem::{size_of, zeroed};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{fence, AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::recovery::BackdropRecovery;
use crate::theme::local_folder;
use crate::win32::{
    self, clear_window_gdi_surface, current_exe_path, find_window, find_window_ex, get_prop,
    get_window_class_name, get_window_pid, is_process_alive, query_process_image_path,
    refresh_window_surface, remove_prop, set_prop, spawn_background_process, trim_process_memory,
    try_get_accent_policy, try_set_accent_policy, utf16, AccentPolicy, CloseHandle,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW, CreateEventW,
    CreateFileMappingW, CreateRectRgn, CreateToolhelp32Snapshot, DeleteObject, EnumChildWindows,
    GetNamedSecurityInfoW, GetProcAddress, GetWindowRgn, LoadLibraryW, LocalFree, MapViewOfFile,
    OpenEventW, Process32FirstW, Process32NextW, SetEntriesInAclW, SetEvent, SetNamedSecurityInfoW,
    SetWindowRgn, UnmapViewOfFile, BOOL, DWORD, EXPLICIT_ACCESS_W, GUID, HANDLE, HRESULT, HWND,
    INVALID_HANDLE_VALUE, LPARAM, PROCESSENTRY32W, SECURITY_ATTRIBUTES, TRUSTEE_W,
};

pub const EMBEDDED_TAP_DLL: &[u8] = include_bytes!("TaskbarBackdropTap.dll");

const SHARED_MEMORY_NAME: &str = r"Local\TaskbarStudio.Backdrop.v2";
const SHARED_EVENT_EXPLORER: &str = r"Local\TaskbarStudio.Backdrop.Event.v2";
const SHARED_EVENT_FOLDER: &str = r"Local\TaskbarStudio.Folders.Event.v2";
const SHARED_EVENT_START: &str = r"Local\TaskbarStudio.Start.Event.v2";
const SHARED_EVENT_SETTINGS: &str = r"Local\TaskbarStudio.Settings.Event.v2";
const APP_CONTAINER_SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)(A;;GA;;;AC)";
const SHARED_MAGIC: i32 = 0x5453_4232; // 'TSB2'
const SHARED_VERSION: i32 = 2;
const ERROR_NOT_FOUND_HR: i32 = 0x8007_0490u32 as i32;
const ACCENT_ENABLE_TRANSPARENT_GRADIENT: i32 = 2;
const ACCENT_OWNER: &str = "TaskbarStudio.BackdropRestore.AccentOwner";
const REGION_OWNER: &str = "TaskbarStudio.BackdropRestore.RegionOwner";
const SURFACE_OWNER: &str = "TaskbarStudio.BackdropRestore.SurfaceOwner";
const ACCENT_FIELDS: [&str; 4] = [
    "TaskbarStudio.BackdropRestore.State",
    "TaskbarStudio.BackdropRestore.Flags",
    "TaskbarStudio.BackdropRestore.Color",
    "TaskbarStudio.BackdropRestore.Animation",
];
const TAP_CLSID: GUID = GUID {
    data1: 0x7C4E_91A2,
    data2: 0x3B58,
    data3: 0x4D1F,
    data4: [0x9E, 0x62, 0x8A, 0x4C, 0x5D, 0x30, 0xF1, 0x27],
};

/// Exponential retry backoff for failed XAML tap attaches so an unavailable host
/// never triggers a continuous process-spawn / CPU storm.
pub fn attach_retry_delay_ms(failures: u32, base_ms: u32, max_ms: u32) -> u32 {
    if failures == 0 { return base_ms.min(max_ms); }
    let shift = (failures - 1).min(10);
    base_ms.saturating_mul(1u32 << shift).min(max_ms)
}

/// Wakes an already-resident Explorer tap in `explorer_pid` via its per-PID kernel event
/// (`Local\TS.TapWake.<pid>`), avoiding a second `InitializeXamlDiagnosticsEx` /
/// `AdviseVisualTreeChange` call that triggers Windows 11 24H2's `GiveRootsToCallback` crash.
pub fn try_wake_resident_explorer_tap(explorer_pid: u32) -> bool {
    if explorer_pid == 0 { return false; }
    let name = utf16(&format!(r"Local\TS.TapWake.{}", explorer_pid));
    let ev = unsafe { OpenEventW(0x0002 /* EVENT_MODIFY_STATE */, 0, name.as_ptr()) };
    if ev.is_null() { return false; }
    unsafe {
        SetEvent(ev);
        CloseHandle(ev);
    }
    true
}

fn has_resident_explorer_tap(explorer_pid: u32) -> bool {
    if explorer_pid == 0 { return false; }
    let name = utf16(&format!(r"Local\TS.TapWake.{}", explorer_pid));
    let ev = unsafe { OpenEventW(0x0002, 0, name.as_ptr()) };
    if ev.is_null() { return false; }
    unsafe { CloseHandle(ev); }
    true
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum BackdropMode {
    Fade = 0,
    Frosted = 1,
    Tinted = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum BackdropStatus {
    Inactive = 0,
    Connecting = 1,
    Active = 2,
    WaitingForTaskbar = 3,
    Unavailable = 4,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct ShellThemeConfig {
    pub start_menu: bool,
    pub file_explorer: bool,
    pub explorer_light: bool,
    pub windows_settings: bool,
    pub start_transparency: i32,
    pub explorer_transparency: i32,
    pub start_pinned_transparency: i32,
    pub start_folders_transparency: i32,
    pub settings_transparency: i32,
    pub start_color_rgb: i32,
    pub start_custom_color: bool,
    pub explorer_color_rgb: i32,
    pub explorer_custom_color: bool,
    pub start_pinned_color_rgb: i32,
    pub start_pinned_custom_color: bool,
    pub start_folders_color_rgb: i32,
    pub start_folders_custom_color: bool,
    pub settings_color_rgb: i32,
    pub settings_custom_color: bool,
}

struct SharedHandles {
    mapping: HANDLE,
    view: *mut u8,
    update_event: HANDLE,
    start_event: HANDLE,
    settings_event: HANDLE,
    folder_event: HANDLE,
    extracted_dll_path: Option<String>,
}
unsafe impl Send for SharedHandles {}

struct SecondaryHostState {
    pid_offset: usize,
    endpoint: AtomicI32,
    in_flight: AtomicI32,
    retry_at_ms: AtomicU32,
    failures: AtomicU32,
}

impl SecondaryHostState {
    fn new(pid_offset: usize) -> Self {
        Self {
            pid_offset,
            endpoint: AtomicI32::new(1),
            in_flight: AtomicI32::new(0),
            retry_at_ms: AtomicU32::new(0),
            failures: AtomicU32::new(0),
        }
    }

    fn reset_backoff(&self) {
        self.failures.store(0, Ordering::SeqCst);
        self.retry_at_ms.store(0, Ordering::SeqCst);
    }
}

struct AsyncStatus {
    disposed: AtomicBool,
    attach_in_flight: AtomicI32,
    last_endpoint: AtomicI32,
    attach_completed_ms: AtomicU32,
    next_attach_ms: AtomicU32,
    primary_failures: AtomicU32,
    status: AtomicI32,
    tracked_fills: AtomicI32,
    start_host: SecondaryHostState,
    settings_host: SecondaryHostState,
    folder_host: SecondaryHostState,
    clock_origin: Instant,
    handles: Mutex<SharedHandles>,
}

impl AsyncStatus {
    fn elapsed_ms(&self) -> u32 {
        self.clock_origin.elapsed().as_millis() as u32
    }

    fn read_int(&self, byte_offset: usize) -> i32 {
        let guard = self.handles.lock().unwrap();
        if guard.view.is_null() { return 0; }
        fence(Ordering::SeqCst);
        unsafe { *(guard.view.add(byte_offset) as *const i32) }
    }

    fn write_int(&self, byte_offset: usize, val: i32) {
        let guard = self.handles.lock().unwrap();
        if !guard.view.is_null() {
            unsafe { *(guard.view.add(byte_offset) as *mut i32) = val; }
        }
    }

    fn signal_event_handle(&self, which: usize) {
        let guard = self.handles.lock().unwrap();
        let h = match which {
            0 => guard.update_event,
            1 => guard.start_event,
            2 => guard.settings_event,
            3 => guard.folder_event,
            _ => null_mut(),
        };
        if !h.is_null() {
            unsafe { SetEvent(h); }
        }
    }

    fn signal_all(&self) {
        let guard = self.handles.lock().unwrap();
        for h in [guard.update_event, guard.start_event, guard.settings_event, guard.folder_event] {
            if !h.is_null() {
                unsafe { SetEvent(h); }
            }
        }
    }

    fn ensure_tap_dll_extracted(&self) -> Option<String> {
        let mut guard = self.handles.lock().unwrap();
        if self.disposed.load(Ordering::SeqCst) { return None; }
        let payload = EMBEDDED_TAP_DLL;
        if payload.is_empty() { return None; }
        let hash = compute_sha256_hex12(payload);
        let dir = local_folder();
        let _ = fs::create_dir_all(&dir);
        let target = dir.join(format!("TaskbarBackdropTap-{}.dll", hash));
        let target_str = target.to_string_lossy().to_string();

        let verified = open_verified_tap(&target, payload).is_some();
        if !verified {
            let tmp = dir.join(format!("TaskbarBackdropTap-{}.dll.tmp", hash));
            if fs::write(&tmp, payload).is_ok() {
                let _ = fs::remove_file(&target);
                if fs::rename(&tmp, &target).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            }
        }
        if !verified || guard.extracted_dll_path.as_deref() != Some(target_str.as_str()) {
            grant_app_package_read_access(&target_str);
            cleanup_old_tap_dlls(&dir, &target);
            guard.extracted_dll_path = Some(target_str.clone());
        }
        Some(target_str)
    }
}

pub struct TaskbarBackdrop {
    shared: Arc<AsyncStatus>,
    recovery: BackdropRecovery,
    current_explorer_pid: u32,
    probed_alternate_endpoints: bool,
    command_sequence: i32,
    settings_published: bool,
    heartbeat_counter: i32,
    previous_tap_quiet_at: Option<Instant>,
    taskbar_restore_pending: bool,
    settings_restore_pending: bool,
    pub native_taskbar_effects_active: bool,
    windows_explorer_path: String,
    steady_tick: u32,
    non_settings_appframe_pids: Vec<u32>,
}

impl TaskbarBackdrop {
    pub fn new() -> Self {
        let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
        Self {
            shared: Arc::new(AsyncStatus {
                disposed: AtomicBool::new(false),
                attach_in_flight: AtomicI32::new(0),
                last_endpoint: AtomicI32::new(1),
                attach_completed_ms: AtomicU32::new(0),
                next_attach_ms: AtomicU32::new(0),
                primary_failures: AtomicU32::new(0),
                status: AtomicI32::new(BackdropStatus::Inactive as i32),
                tracked_fills: AtomicI32::new(0),
                start_host: SecondaryHostState::new(132),
                settings_host: SecondaryHostState::new(144),
                folder_host: SecondaryHostState::new(184),
                clock_origin: Instant::now(),
                handles: Mutex::new(SharedHandles {
                    mapping: null_mut(),
                    view: null_mut(),
                    update_event: null_mut(),
                    start_event: null_mut(),
                    settings_event: null_mut(),
                    folder_event: null_mut(),
                    extracted_dll_path: None,
                }),
            }),
            recovery: BackdropRecovery::new(),
            current_explorer_pid: 0,
            probed_alternate_endpoints: false,
            command_sequence: 0,
            settings_published: false,
            heartbeat_counter: 1,
            previous_tap_quiet_at: None,
            taskbar_restore_pending: true,
            settings_restore_pending: true,
            native_taskbar_effects_active: false,
            windows_explorer_path: format!(r"{}\explorer.exe", win_dir),
            steady_tick: 0,
            non_settings_appframe_pids: Vec::with_capacity(8),
        }
    }

    pub fn status(&self) -> BackdropStatus {
        match self.shared.status.load(Ordering::SeqCst) {
            1 => BackdropStatus::Connecting,
            2 => BackdropStatus::Active,
            3 => BackdropStatus::WaitingForTaskbar,
            4 => BackdropStatus::Unavailable,
            _ => BackdropStatus::Inactive,
        }
    }

    pub fn set_status(&self, s: BackdropStatus) {
        self.shared.status.store(s as i32, Ordering::SeqCst);
    }

    pub fn tracked_fills(&self) -> i32 {
        self.shared.tracked_fills.load(Ordering::SeqCst)
    }

    pub fn count_folder_windows(primary: i32, separate: i32) -> i32 {
        let p = if (0..=32).contains(&primary) { primary } else { 0 };
        let s = if (0..=32).contains(&separate) { separate } else { 0 };
        (p + s).min(61)
    }

    pub fn explorer_window_count(&self) -> i32 {
        if self.shared.disposed.load(Ordering::SeqCst) { return -2; }
        if self.settings_published && self.owns_shared_ipc()
            && self.shared.read_int(124) != 0 && self.shared.read_int(60) == 0
        {
            let primary = self.explorer_worker_running(self.current_explorer_pid)
                && self.shared.read_int(16) == self.command_sequence
                && self.shared.read_int(20) == self.command_sequence;
            let separate = self.shared.read_int(188) == 3 && self.shared.read_int(184) > 0;
            let main_count = if primary { self.shared.read_int(156) } else { -1 };
            let folder_count = if separate { self.shared.read_int(192) } else { -1 };
            if (0..=32).contains(&main_count) || (0..=32).contains(&folder_count) {
                return Self::count_folder_windows(main_count, folder_count);
            }
        }
        if self.status() == BackdropStatus::Unavailable { -2 } else { -1 }
    }

    pub fn apply(
        &mut self,
        enabled: bool,
        mode: BackdropMode,
        transparency: i32,
        hide_border: bool,
        tint_rgb: i32,
        shell: ShellThemeConfig,
        force_refresh: bool,
    ) {
        if self.shared.disposed.load(Ordering::SeqCst) { return; }
        let transparency = transparency.clamp(0, 100);
        let needs_taskbar_mod = enabled;
        let needs_explorer_tap = needs_taskbar_mod || shell.file_explorer;
        let needs_any_tap = needs_explorer_tap || shell.start_menu || shell.windows_settings;

        let taskbar = find_window(Some("Shell_TrayWnd"), None);
        let explorer_pid = if !taskbar.is_null() { get_window_pid(taskbar) } else { 0 };

        if self.current_explorer_pid != explorer_pid {
            self.current_explorer_pid = explorer_pid;
            self.shared.last_endpoint.store(1, Ordering::SeqCst);
            self.shared.next_attach_ms.store(0, Ordering::SeqCst);
            self.shared.primary_failures.store(0, Ordering::SeqCst);
            self.shared.attach_completed_ms.store(0, Ordering::SeqCst);
            self.probed_alternate_endpoints = false;
            if explorer_pid != 0 && self.owns_shared_ipc() && self.shared.read_int(12) != explorer_pid as i32 {
                for off in [12, 20, 24, 28, 56, 64, 72, 76, 80, 84, 156] {
                    self.shared.write_int(off, 0);
                }
            }
        }
        if force_refresh {
            self.shared.primary_failures.store(0, Ordering::SeqCst);
            self.shared.next_attach_ms.store(0, Ordering::SeqCst);
            self.shared.start_host.reset_backoff();
            self.shared.settings_host.reset_backoff();
            self.shared.folder_host.reset_backoff();
            self.non_settings_appframe_pids.clear();
        }

        let view_is_null = self.shared.handles.lock().unwrap().view.is_null();
        if !needs_any_tap && view_is_null {
            self.restore_native_taskbar();
            self.restore_settings_if_needed();
            self.set_status(BackdropStatus::Inactive);
            self.shared.tracked_fills.store(0, Ordering::SeqCst);
            return;
        }

        if !self.ensure_shared_ipc() {
            self.restore_native_taskbar();
            self.restore_settings_if_needed();
            self.set_status(BackdropStatus::Unavailable);
            return;
        }

        if !self.try_take_over_ipc() {
            self.restore_native_taskbar();
            self.restore_settings_if_needed();
            self.set_status(BackdropStatus::Connecting);
            return;
        }

        if self.write_settings(enabled, mode, transparency, hide_border, tint_rgb, shell, false, force_refresh) {
            self.shared.signal_all();
        }

        self.steady_tick = self.steady_tick.wrapping_add(1);
        let now = self.shared.elapsed_ms();
        let taskbar_ready = self.taskbar_tap_is_ready(explorer_pid);
        if enabled && transparency > 0 && taskbar_ready && self.recovery.is_ready() {
            self.taskbar_restore_pending = true;
            // Re-verify native taskbar accent infrequently (every 30s) when already active
            // to avoid unnecessary cross-process DWM/WCA calls.
            if force_refresh || !self.native_taskbar_effects_active || (self.steady_tick % 15) == 0 {
                self.native_taskbar_effects_active = self.apply_native_taskbar(force_refresh);
            }
        } else {
            self.restore_native_taskbar();
        }

        let active_settings_pid = if shell.windows_settings {
            self.prepare_settings_application_frames(force_refresh)
        } else {
            0
        };
        if active_settings_pid == 0
            || self.shared.read_int(144) != active_settings_pid as i32
            || self.shared.read_int(148) != 3
        {
            self.restore_settings_if_needed();
        }

        if shell.start_menu {
            self.ensure_secondary_host_attached(1, 0, now, force_refresh);
        }
        if shell.windows_settings && active_settings_pid != 0 {
            self.ensure_secondary_host_attached(2, active_settings_pid, now, force_refresh);
        }
        if shell.file_explorer && explorer_pid != 0 {
            self.refresh_folder_host(explorer_pid, now);
        }

        if taskbar.is_null() || explorer_pid == 0 {
            self.set_status(if needs_taskbar_mod { BackdropStatus::WaitingForTaskbar } else { BackdropStatus::Inactive });
            self.shared.tracked_fills.store(0, Ordering::SeqCst);
            return;
        }

        let tap_pid = self.shared.read_int(12);
        let tap_state = self.shared.read_int(56);
        let fills = self.shared.read_int(24);
        self.shared.tracked_fills.store(fills.max(0), Ordering::SeqCst);

        let attached_to_current = tap_pid == explorer_pid as i32 && (1..=3).contains(&tap_state);
        if attached_to_current {
            let completed = self.shared.attach_completed_ms.load(Ordering::SeqCst);
            if needs_taskbar_mod && tap_state == 2 && fills == 0 && self.shared.read_int(76) == 0
                && !self.probed_alternate_endpoints
                && !has_resident_explorer_tap(explorer_pid)
                && completed != 0 && now.wrapping_sub(completed) > 3000
                && self.shared.attach_in_flight.load(Ordering::SeqCst) == 0
            {
                self.probed_alternate_endpoints = true;
                self.start_attach_async(explorer_pid, true);
                return;
            }
            self.set_status(if needs_taskbar_mod {
                if fills > 0 || tap_state == 3 { BackdropStatus::Active } else { BackdropStatus::Connecting }
            } else {
                BackdropStatus::Inactive
            });
            return;
        }

        if !needs_explorer_tap || (!needs_taskbar_mod && self.explorer_worker_running(explorer_pid)) {
            self.set_status(BackdropStatus::Inactive);
            return;
        }

        if self.shared.attach_in_flight.load(Ordering::SeqCst) != 0 {
            if needs_taskbar_mod { self.set_status(BackdropStatus::Connecting); }
            return;
        }

        let next_try = self.shared.next_attach_ms.load(Ordering::SeqCst);
        if !force_refresh && next_try != 0 && (now as i32).wrapping_sub(next_try as i32) < 0 {
            return;
        }

        self.start_attach_async(explorer_pid, false);
    }

    pub fn on_taskbar_created(&mut self) {
        self.restore_native_taskbar();
        self.shared.next_attach_ms.store(0, Ordering::SeqCst);
        self.shared.primary_failures.store(0, Ordering::SeqCst);
        self.shared.attach_completed_ms.store(0, Ordering::SeqCst);
        self.shared.start_host.reset_backoff();
        self.shared.settings_host.reset_backoff();
        self.shared.folder_host.reset_backoff();
        self.non_settings_appframe_pids.clear();
        self.probed_alternate_endpoints = false;
        self.shared.last_endpoint.store(1, Ordering::SeqCst);
    }

    pub fn try_update_shell_appearance(&mut self, shell: ShellThemeConfig) -> bool {
        if self.shared.disposed.load(Ordering::SeqCst) || !self.settings_published
            || !self.owns_shared_ipc() || self.shared.read_int(60) != 0
        {
            return false;
        }
        let enabled = self.shared.read_int(32) != 0;
        let mode = match self.shared.read_int(36) {
            1 => BackdropMode::Frosted,
            2 => BackdropMode::Tinted,
            _ => BackdropMode::Fade,
        };
        let trans = self.shared.read_int(40);
        let hide_border = self.shared.read_int(44) != 0;
        let tint_rgb = self.shared.read_int(48);
        if self.write_settings(enabled, mode, trans, hide_border, tint_rgb, shell, false, false) {
            self.shared.signal_all();
        }
        true
    }

    pub fn refresh_status(&self) {
        if self.shared.disposed.load(Ordering::SeqCst) || !self.owns_shared_ipc() { return; }
        let tap_pid = self.shared.read_int(12);
        let tap_state = self.shared.read_int(56);
        let fills = self.shared.read_int(24);
        self.shared.tracked_fills.store(fills.max(0), Ordering::SeqCst);
        if self.current_explorer_pid != 0 && tap_pid == self.current_explorer_pid as i32 && tap_state >= 2 && tap_state != 4 {
            if self.shared.read_int(32) != 0 {
                self.set_status(if fills > 0 || tap_state == 3 { BackdropStatus::Active } else { BackdropStatus::Connecting });
            } else {
                self.set_status(BackdropStatus::Inactive);
            }
        }
    }

    /// Bumps the shared-memory host heartbeat without touching Explorer or launching attaches,
    /// keeping Start Menu and Windows Settings AppContainer taps alive during auto-hide repair.
    pub fn pulse_heartbeat(&mut self) -> bool {
        if self.shared.disposed.load(Ordering::SeqCst) || !self.owns_shared_ipc() {
            return false;
        }
        let guard = self.shared.handles.lock().unwrap();
        if guard.view.is_null() { return false; }
        self.heartbeat_counter = self.heartbeat_counter.wrapping_add(1);
        if self.heartbeat_counter <= 0 { self.heartbeat_counter = 1; }
        unsafe { *(guard.view.add(96) as *mut i32) = self.heartbeat_counter; }
        true
    }

    fn taskbar_tap_is_ready(&self, explorer_pid: u32) -> bool {
        explorer_pid != 0 && self.shared.read_int(12) == explorer_pid as i32
            && self.shared.read_int(56) == 3 && self.shared.read_int(24) > 0
            && self.shared.read_int(20) != 0 && self.shared.read_int(88) >= 0
    }

    fn explorer_worker_running(&self, explorer_pid: u32) -> bool {
        let state = self.shared.read_int(56);
        explorer_pid != 0 && self.shared.read_int(12) == explorer_pid as i32
            && (1..=3).contains(&state) && self.shared.read_int(20) > 0
    }

    pub fn on_shell_window_shown(&mut self, hwnd: HWND) {
        if hwnd.is_null() || self.current_explorer_pid == 0 { return; }
        let mut class = [0u16; 48];
        let len = get_window_class_name(hwnd, &mut class);
        if len == 0 { return; }
        if !self.owns_shared_ipc() { return; }

        if class[..len].iter().copied().eq("CabinetWClass".encode_utf16()) {
            if self.shared.read_int(124) == 0 { return; }
            // Only wake the folder's worker. A shell notification isn't a settings
            // change and must not trigger a taskbar, Start, or Settings repaint.
            let pid = get_window_pid(hwnd);
            if pid == self.current_explorer_pid {
                self.shared.signal_event_handle(0);
            } else if pid != 0 {
                if pid == self.shared.read_int(184) as u32 {
                    self.shared.signal_event_handle(3);
                } else {
                    self.shared.folder_host.reset_backoff();
                    self.refresh_folder_host(self.current_explorer_pid, self.shared.elapsed_ms());
                }
            }
            return;
        }
        // Reset backoff immediately when a new Settings or Start window appears.
        if class[..len].iter().copied().eq("ApplicationFrameWindow".encode_utf16()) {
            if self.shared.read_int(128) != 0 {
                self.shared.settings_host.reset_backoff();
                self.non_settings_appframe_pids.clear();
            }
        } else if class[..len].iter().copied().eq("Windows.UI.Core.CoreWindow".encode_utf16()) {
            if self.shared.read_int(120) != 0 {
                self.shared.start_host.reset_backoff();
            }
        }
    }

    fn refresh_folder_host(&mut self, taskbar_pid: u32, now: u32) {
        let previous = self.shared.read_int(184) as u32;
        if previous != 0 {
            if is_process_alive(previous) && self.shared.read_int(188) > 0 { return; }
            self.shared.write_int(188, 0);
            self.shared.write_int(192, 0);
            self.shared.write_int(184, 0);
            self.shared.folder_host.endpoint.store(1, Ordering::SeqCst);
        }
        let retry_at = self.shared.folder_host.retry_at_ms.load(Ordering::SeqCst);
        if (now as i32).wrapping_sub(retry_at as i32) < 0
            || self.shared.folder_host.in_flight.load(Ordering::SeqCst) != 0
        {
            return;
        }
        let mut folder = null_mut();
        loop {
            folder = find_window_ex(null_mut(), folder, Some("CabinetWClass"), None);
            if folder.is_null() { break; }
            let owner = get_window_pid(folder);
            if owner == 0 || owner == taskbar_pid || unsafe { win32::IsWindowVisible(folder) } == 0 {
                continue;
            }
            if let Some(img) = query_process_image_path(owner) {
                if img.eq_ignore_ascii_case(&self.windows_explorer_path) {
                    self.ensure_secondary_host_attached(3, owner, now, false);
                    break;
                }
            }
        }
    }

    // host_kind: 1 = Start, 2 = Settings, 3 = Folder
    fn ensure_secondary_host_attached(&self, host_kind: usize, explicit_pid: u32, now: u32, force_refresh: bool) {
        let host = match host_kind {
            1 => &self.shared.start_host,
            2 => &self.shared.settings_host,
            _ => &self.shared.folder_host,
        };
        let attached_pid = self.shared.read_int(host.pid_offset);
        let state = self.shared.read_int(host.pid_offset + 4);
        if attached_pid > 0 && state >= 2 && state != 4 {
            let ok = if explicit_pid != 0 {
                attached_pid == explicit_pid as i32
            } else {
                is_process_alive(attached_pid as u32)
            };
            if ok { return; }
        }
        let retry_at = host.retry_at_ms.load(Ordering::SeqCst);
        if !force_refresh && (now as i32).wrapping_sub(retry_at as i32) < 0 { return; }
        if host.in_flight.swap(1, Ordering::SeqCst) != 0 { return; }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let host = match host_kind {
                1 => &shared.start_host,
                2 => &shared.settings_host,
                _ => &shared.folder_host,
            };
            let _reset = DeferFlag(&host.in_flight);
            let target_pid = if explicit_pid != 0 {
                explicit_pid
            } else {
                find_start_menu_pid()
            };
            if target_pid == 0 || shared.disposed.load(Ordering::SeqCst) {
                let fails = host.failures.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                let delay = attach_retry_delay_ms(fails, 4000, 60_000);
                host.retry_at_ms.store(shared.elapsed_ms().wrapping_add(delay), Ordering::SeqCst);
                return;
            }
            let Some(dll_path) = shared.ensure_tap_dll_extracted() else {
                let fails = host.failures.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                let delay = attach_retry_delay_ms(fails, 3000, 60_000);
                host.retry_at_ms.store(shared.elapsed_ms().wrapping_add(delay), Ordering::SeqCst);
                return;
            };
            if shared.disposed.load(Ordering::SeqCst) { return; }
            let start_ep = host.endpoint.load(Ordering::SeqCst).max(1);
            let deep_scan = host.failures.load(Ordering::SeqCst) == 0 || start_ep > 64;
            let (hr, ep) = run_out_of_process_attach(&shared, target_pid, &dll_path, start_ep, 0, deep_scan);
            if hr >= 0 && ep > 0 {
                host.endpoint.store(ep, Ordering::SeqCst);
                host.failures.store(0, Ordering::SeqCst);
                host.retry_at_ms.store(shared.elapsed_ms().wrapping_add(2000), Ordering::SeqCst);
                shared.signal_event_handle(host_kind);
            } else {
                let fails = host.failures.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                let base = if host_kind == 1 { 3000 } else { 2500 };
                let delay = attach_retry_delay_ms(fails, base, 60_000);
                host.retry_at_ms.store(shared.elapsed_ms().wrapping_add(delay), Ordering::SeqCst);
            }
        });
    }

    fn start_attach_async(&self, explorer_pid: u32, skip_current_endpoint: bool) {
        if self.shared.attach_in_flight.swap(1, Ordering::SeqCst) != 0 { return; }
        if self.shared.read_int(32) != 0 {
            self.set_status(BackdropStatus::Connecting);
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let _reset = DeferFlag(&shared.attach_in_flight);
            let (hr, attached_ep) = if try_wake_resident_explorer_tap(explorer_pid) {
                // Resident tap already advised in explorer.exe: wake it instead of calling
                // InitializeXamlDiagnosticsEx / AdviseVisualTreeChange a second time.
                (0, 0)
            } else {
                let Some(dll_path) = shared.ensure_tap_dll_extracted() else {
                    let fails = shared.primary_failures.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                    let delay = attach_retry_delay_ms(fails, 3000, 60_000);
                    shared.status.store(BackdropStatus::Unavailable as i32, Ordering::SeqCst);
                    shared.next_attach_ms.store(shared.elapsed_ms().wrapping_add(delay), Ordering::SeqCst);
                    return;
                };
                let last_ep = shared.last_endpoint.load(Ordering::SeqCst).max(1);
                let skip_idx = if skip_current_endpoint { last_ep } else { 0 };
                let deep_scan = shared.primary_failures.load(Ordering::SeqCst) == 0 || last_ep > 64;
                run_out_of_process_attach(&shared, explorer_pid, &dll_path, last_ep, skip_idx, deep_scan)
            };
            if attached_ep > 0 {
                shared.last_endpoint.store(attached_ep, Ordering::SeqCst);
            }
            if skip_current_endpoint && hr == ERROR_NOT_FOUND_HR {
                return;
            }
            if hr >= 0 {
                shared.primary_failures.store(0, Ordering::SeqCst);
                shared.attach_completed_ms.store(shared.elapsed_ms().max(1), Ordering::SeqCst);
                for _ in 0..35 {
                    if shared.disposed.load(Ordering::SeqCst) { break; }
                    let tap_pid = shared.read_int(12);
                    let tap_state = shared.read_int(56);
                    let fills = shared.read_int(24);
                    shared.tracked_fills.store(fills.max(0), Ordering::SeqCst);
                    if tap_pid == explorer_pid as i32 && tap_state >= 2 && (fills > 0 || shared.read_int(32) == 0) {
                        shared.signal_event_handle(0);
                        let st = if shared.read_int(32) != 0 { BackdropStatus::Active } else { BackdropStatus::Inactive };
                        shared.status.store(st as i32, Ordering::SeqCst);
                        shared.next_attach_ms.store(0, Ordering::SeqCst);
                        trim_process_memory();
                        return;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                shared.signal_event_handle(0);
                let final_state = shared.read_int(56);
                let final_fills = shared.read_int(24);
                shared.tracked_fills.store(final_fills.max(0), Ordering::SeqCst);
                let st = if shared.read_int(32) == 0 {
                    BackdropStatus::Inactive
                } else if (final_state >= 2 && final_fills > 0) || final_state == 3 {
                    BackdropStatus::Active
                } else {
                    BackdropStatus::Connecting
                };
                shared.status.store(st as i32, Ordering::SeqCst);
                let fails = shared.primary_failures.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                let delay = attach_retry_delay_ms(fails, 2500, 60_000);
                shared.next_attach_ms.store(shared.elapsed_ms().wrapping_add(delay), Ordering::SeqCst);
            } else {
                let fails = shared.primary_failures.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                let delay = attach_retry_delay_ms(fails, 3000, 60_000);
                shared.status.store(BackdropStatus::Unavailable as i32, Ordering::SeqCst);
                shared.next_attach_ms.store(shared.elapsed_ms().wrapping_add(delay), Ordering::SeqCst);
            }
            trim_process_memory();
        });
    }

    fn prepare_settings_application_frames(&mut self, force_surface_clear: bool) -> u32 {
        let mut found = 0u32;
        let mut window = null_mut();
        loop {
            window = find_window_ex(null_mut(), window, Some("ApplicationFrameWindow"), None);
            if window.is_null() { break; }
            if unsafe { win32::IsWindowVisible(window) } == 0 { continue; }
            let core_win = find_window_ex(window, null_mut(), Some("Windows.UI.Core.CoreWindow"), None);
            if core_win.is_null() { continue; }
            let core_pid = get_window_pid(core_win);
            if core_pid == 0 { continue; }
            if !force_surface_clear && self.non_settings_appframe_pids.contains(&core_pid) {
                continue;
            }
            let Some(img) = query_process_image_path(core_pid) else { continue; };
            if !img.to_ascii_lowercase().ends_with(r"\systemsettings.exe") {
                if self.non_settings_appframe_pids.len() >= 16 {
                    self.non_settings_appframe_pids.clear();
                }
                if !self.non_settings_appframe_pids.contains(&core_pid) {
                    self.non_settings_appframe_pids.push(core_pid);
                }
                continue;
            }
            found = core_pid;
            if self.shared.read_int(144) == core_pid as i32
                && self.shared.read_int(148) == 3
                && self.recovery.is_ready()
            {
                self.settings_restore_pending = true;
                apply_transparent_accent(window, self.recovery.owner_id);
                clear_recoverable_surface(window, self.recovery.owner_id, force_surface_clear);
            }
        }
        found
    }

    fn restore_settings_if_needed(&mut self) {
        if self.settings_restore_pending && restore_settings_application_frames(self.recovery.owner_id) {
            self.settings_restore_pending = false;
        }
    }

    fn apply_native_taskbar(&self, force_refresh: bool) -> bool {
        let mut applied = false;
        let owner = self.recovery.owner_id;
        for hwnd in enumerate_taskbar_windows() {
            let already_owned = get_prop(hwnd, SURFACE_OWNER) == owner as isize;
            apply_transparent_accent(hwnd, owner);
            if !already_owned || force_refresh {
                clip_legacy_taskbar_children(hwnd, owner);
            }
            if clear_recoverable_surface(hwnd, owner, force_refresh) {
                applied = true;
            }
        }
        applied
    }

    fn restore_native_taskbar(&mut self) {
        self.native_taskbar_effects_active = false;
        if self.taskbar_restore_pending && restore_taskbar_windows(self.recovery.owner_id) {
            self.taskbar_restore_pending = false;
        }
    }

    fn ensure_shared_ipc(&self) -> bool {
        let mut guard = self.shared.handles.lock().unwrap();
        if !guard.view.is_null() && !guard.update_event.is_null()
            && !guard.start_event.is_null() && !guard.settings_event.is_null()
            && !guard.folder_event.is_null()
        {
            return true;
        }
        let sddl_w = utf16(APP_CONTAINER_SDDL);
        let mut sd: *mut c_void = null_mut();
        let mut sd_size: DWORD = 0;
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl_w.as_ptr(), 1, &mut sd, &mut sd_size); }
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as DWORD,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let sa_ptr = if sd.is_null() { null() } else { &sa as *const SECURITY_ATTRIBUTES };

        let ok = (|| {
            if guard.mapping.is_null() {
                let name = utf16(SHARED_MEMORY_NAME);
                guard.mapping = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, sa_ptr, 0x04, 0, 256, name.as_ptr()) };
                if guard.mapping.is_null() { return false; }
            }
            if guard.view.is_null() {
                guard.view = unsafe { MapViewOfFile(guard.mapping, 0x000F_001F, 0, 0, 256) } as *mut u8;
                if guard.view.is_null() { return false; }
            }
            if guard.update_event.is_null() {
                let name = utf16(SHARED_EVENT_EXPLORER);
                guard.update_event = unsafe { CreateEventW(sa_ptr, 0, 0, name.as_ptr()) };
                if guard.update_event.is_null() { return false; }
            }
            if guard.folder_event.is_null() {
                let name = utf16(SHARED_EVENT_FOLDER);
                guard.folder_event = unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) };
                if guard.folder_event.is_null() { return false; }
            }
            if guard.start_event.is_null() {
                let name = utf16(SHARED_EVENT_START);
                guard.start_event = unsafe { CreateEventW(sa_ptr, 0, 0, name.as_ptr()) };
                if guard.start_event.is_null() { return false; }
            }
            if guard.settings_event.is_null() {
                let name = utf16(SHARED_EVENT_SETTINGS);
                guard.settings_event = unsafe { CreateEventW(sa_ptr, 0, 0, name.as_ptr()) };
                if guard.settings_event.is_null() { return false; }
            }
            true
        })();

        if !sd.is_null() {
            unsafe { LocalFree(sd); }
        }
        ok
    }

    fn owns_shared_ipc(&self) -> bool {
        self.shared.read_int(8) == self.recovery.owner_id
    }

    pub fn try_take_over_ipc(&mut self) -> bool {
        let prev_owner = self.shared.read_int(8);
        if prev_owner == self.recovery.owner_id { return true; }
        if prev_owner != 0 {
            if self.previous_tap_may_be_running(12, 56)
                || self.previous_tap_may_be_running(132, 136)
                || self.previous_tap_may_be_running(144, 148)
                || self.previous_tap_may_be_running(184, 188)
            {
                self.previous_tap_quiet_at = None;
                return false;
            }
            let now = Instant::now();
            let start = *self.previous_tap_quiet_at.get_or_insert(now);
            if now.duration_since(start) < Duration::from_millis(500) {
                return false;
            }
            self.shared.write_int(56, 0);
            self.shared.write_int(136, 0);
            self.shared.write_int(148, 0);
        }
        self.shared.write_int(0, SHARED_MAGIC);
        self.shared.write_int(4, SHARED_VERSION);
        self.shared.write_int(8, self.recovery.owner_id);
        self.shared.write_int(96, self.heartbeat_counter);
        self.command_sequence = 0.max(self.shared.read_int(16).max(self.shared.read_int(20)));
        self.settings_published = false;
        for off in [20, 156, 184, 188, 192] {
            self.shared.write_int(off, 0);
        }
        true
    }

    fn previous_tap_may_be_running(&self, pid_offset: usize, state_offset: usize) -> bool {
        if self.shared.read_int(state_offset) == 0 { return false; }
        let pid = self.shared.read_int(pid_offset);
        if pid <= 0 { return true; }
        is_process_alive(pid as u32)
    }

    fn any_tap_active(&self) -> bool {
        self.shared.read_int(56) != 0
            || self.shared.read_int(136) != 0
            || self.shared.read_int(148) != 0
            || self.shared.read_int(188) != 0
    }

    fn argb(rgb: i32) -> i32 {
        (0xFF00_0000u32 | ((rgb as u32) & 0xFFFFFF)) as i32
    }

    pub fn write_settings(
        &mut self,
        enabled: bool,
        mode: BackdropMode,
        transparency: i32,
        hide_border: bool,
        tint_rgb: i32,
        shell: ShellThemeConfig,
        shutdown: bool,
        force_refresh: bool,
    ) -> bool {
        let taskbar_tint = Self::argb(tint_rgb);
        let start_rgb = if shell.start_custom_color { shell.start_color_rgb } else { tint_rgb };
        let start_tint = Self::argb(start_rgb);
        let border = (0x7A00_0000u32 | ((start_rgb as u32) & 0xFFFFFF)) as i32;
        let explorer_tint = if shell.explorer_custom_color { Self::argb(shell.explorer_color_rgb) } else { taskbar_tint };
        let start_pinned_tint = if shell.start_pinned_custom_color { Self::argb(shell.start_pinned_color_rgb) } else { 0 };
        let start_folders_tint = if shell.start_folders_custom_color { Self::argb(shell.start_folders_color_rgb) } else { 0 };
        let settings_tint = if shell.settings_custom_color { Self::argb(shell.settings_color_rgb) } else { taskbar_tint };
        let start_pinned_trans = shell.start_pinned_transparency.clamp(0, 100);
        let start_folders_trans = shell.start_folders_transparency.clamp(0, 100);
        let settings_trans = shell.settings_transparency.clamp(0, 100);

        let guard = self.shared.handles.lock().unwrap();
        if guard.view.is_null() { return false; }
        let view = guard.view;

        self.heartbeat_counter = self.heartbeat_counter.wrapping_add(1);
        if self.heartbeat_counter <= 0 { self.heartbeat_counter = 1; }
        unsafe { *(view.add(96) as *mut i32) = self.heartbeat_counter; }

        let cur_seq = unsafe { *(view.add(16) as *const i32) };
        let mut changed = force_refresh || shutdown || !self.settings_published || cur_seq != self.command_sequence;

        let mut upd = |off: usize, val: i32| {
            let ptr = unsafe { view.add(off) as *mut i32 };
            if unsafe { *ptr } != val {
                unsafe { *ptr = val; }
                changed = true;
            }
        };

        upd(0, SHARED_MAGIC);
        upd(4, SHARED_VERSION);
        upd(8, self.recovery.owner_id);
        upd(180, self.current_explorer_pid as i32);
        upd(32, if enabled { 1 } else { 0 });
        upd(36, mode as i32);
        upd(40, transparency);
        upd(44, if hide_border { 1 } else { 0 });
        upd(48, taskbar_tint);
        upd(60, if shutdown { 1 } else { 0 });

        upd(100, 2);
        upd(104, shell.start_transparency);
        upd(108, start_tint);
        upd(112, border);
        upd(116, BackdropMode::Frosted as i32);
        upd(120, if shell.start_menu && !shutdown { 1 } else { 0 });
        upd(124, if shell.file_explorer && !shutdown { 1 } else { 0 });
        upd(128, if shell.windows_settings && !shutdown { 1 } else { 0 });
        upd(160, 0);
        upd(164, if shell.explorer_light { 1 } else { 0 });
        upd(168, shell.explorer_transparency + 1);
        upd(172, 0);
        upd(176, 0);
        upd(204, explorer_tint);
        upd(208, start_pinned_tint);
        upd(212, start_folders_tint);
        upd(216, start_pinned_trans + 1);
        upd(220, start_folders_trans + 1);
        upd(224, settings_tint);
        upd(228, settings_trans + 1);

        if !changed { return false; }

        fence(Ordering::SeqCst);
        self.command_sequence = self.command_sequence.wrapping_add(1);
        if self.command_sequence <= 0 { self.command_sequence = 1; }
        unsafe { *(view.add(16) as *mut i32) = self.command_sequence; }
        self.settings_published = true;
        true
    }

    pub fn dispose(&mut self) {
        if self.shared.disposed.swap(true, Ordering::SeqCst) { return; }
        restore_external_changes(self.recovery.owner_id);
        if self.owns_shared_ipc() {
            let any_active = self.any_tap_active();
            self.write_settings(false, BackdropMode::Fade, 0, false, 0x131216, ShellThemeConfig::default(), true, true);
            self.shared.signal_all();
            if any_active {
                let start = Instant::now();
                while start.elapsed() < Duration::from_millis(2000) {
                    if !self.any_tap_active() { break; }
                    thread::sleep(Duration::from_millis(15));
                }
            }
        }
        {
            let g = &mut *self.shared.handles.lock().unwrap();
            if !g.view.is_null() { unsafe { UnmapViewOfFile(g.view as *const c_void); } g.view = null_mut(); }
            for h in [&mut g.mapping, &mut g.update_event, &mut g.start_event, &mut g.folder_event, &mut g.settings_event] {
                if !h.is_null() { unsafe { CloseHandle(*h); } *h = null_mut(); }
            }
        }
        self.set_status(BackdropStatus::Inactive);
        self.shared.tracked_fills.store(0, Ordering::SeqCst);
        self.recovery.dispose();
    }

    #[cfg(test)]
    pub fn attach_test_view(&mut self, ptr: *mut u8, explorer_pid: u32) {
        self.shared.handles.lock().unwrap().view = ptr;
        self.current_explorer_pid = explorer_pid;
    }

    #[cfg(test)]
    pub fn detach_test_view(&mut self) {
        self.shared.handles.lock().unwrap().view = null_mut();
    }
}

impl Drop for TaskbarBackdrop {
    fn drop(&mut self) {
        self.dispose();
    }
}

struct DeferFlag<'a>(&'a AtomicI32);
impl<'a> Drop for DeferFlag<'a> {
    fn drop(&mut self) { self.0.store(0, Ordering::SeqCst); }
}

// --- Out-of-process XAML Diagnostics attach CLI ---
pub fn run_attach_cli(args: &[String]) -> i32 {
    if args.len() < 5 { return 0x8007_0057u32 as i32; }
    let Ok(target_pid) = args[1].parse::<u32>() else { return 0x8007_0057u32 as i32; };
    if target_pid == 0 { return 0x8007_0057u32 as i32; }
    let dll_path = &args[2];
    if dll_path.is_empty() || !Path::new(dll_path).exists() { return 0x8007_0002u32 as i32; }
    let start_idx = args[3].parse::<i32>().unwrap_or(1);
    let skip_idx = args[4].parse::<i32>().unwrap_or(0);
    let deep_scan = args.get(5).map_or(true, |v| v != "0");

    let (hr, endpoint) = attach_verified_tap(target_pid, dll_path, start_idx, skip_idx, deep_scan);
    if hr >= 0 && endpoint > 0 { return endpoint; }
    if hr == ERROR_NOT_FOUND_HR { 0 } else { hr }
}

fn run_out_of_process_attach(
    shared: &AsyncStatus,
    target_pid: u32,
    dll_path: &str,
    start_idx: i32,
    skip_idx: i32,
    deep_scan: bool,
) -> (i32, i32) {
    if shared.disposed.load(Ordering::SeqCst) { return (ERROR_NOT_FOUND_HR, 0); }
    let exe = current_exe_path();
    let pid_s = target_pid.to_string();
    let start_s = start_idx.to_string();
    let skip_s = skip_idx.to_string();
    let deep_s = if deep_scan { "1" } else { "0" };
    if let Some(child) = spawn_background_process(&exe, &["--attach-tap", &pid_s, dll_path, &start_s, &skip_s, deep_s]) {
        if let Some(code) = child.wait_timeout(7000) {
            if code > 0 { return (0, code); }
            return (if code == 0 { ERROR_NOT_FOUND_HR } else { code }, 0);
        }
        child.kill();
        return (0x8007_05B4u32 as i32, 0);
    }
    if shared.disposed.load(Ordering::SeqCst) {
        (ERROR_NOT_FOUND_HR, 0)
    } else {
        attach_verified_tap(target_pid, dll_path, start_idx, skip_idx, deep_scan)
    }
}

type InitXamlDiagExFn = unsafe extern "system" fn(
    *const u16, DWORD, *const u16, *const u16, GUID, *const u16,
) -> HRESULT;

fn load_init_xaml_diag() -> Option<InitXamlDiagExFn> {
    unsafe {
        let m = LoadLibraryW(utf16("Windows.UI.Xaml.dll").as_ptr());
        if m.is_null() { return None; }
        let p = GetProcAddress(m, b"InitializeXamlDiagnosticsEx\0".as_ptr());
        if p.is_null() { None } else { Some(std::mem::transmute(p)) }
    }
}

fn attach_verified_tap(pid: u32, path: &str, start_idx: i32, skip_idx: i32, deep_scan: bool) -> (i32, i32) {
    if !is_process_alive(pid) {
        return (ERROR_NOT_FOUND_HR, 0);
    }
    let Some(_guard_file) = open_verified_tap(Path::new(path), EMBEDDED_TAP_DLL) else {
        return (0x8007_000Du32 as i32, 0);
    };
    let Some(init_fn) = load_init_xaml_diag() else {
        return (0x8007_007Eu32 as i32, 0);
    };
    let empty_w = utf16("");
    let dll_w = utf16(path);

    if skip_idx > 0 {
        let mut last_err = ERROR_NOT_FOUND_HR;
        for i in 1..=64 {
            if i == skip_idx { continue; }
            let ep = utf16(&format!("VisualDiagConnection{}", i));
            let hr = unsafe { init_fn(ep.as_ptr(), pid, empty_w.as_ptr(), dll_w.as_ptr(), TAP_CLSID, empty_w.as_ptr()) };
            if hr >= 0 { return (hr, i); }
            if hr != ERROR_NOT_FOUND_HR { last_err = hr; }
        }
        return (last_err, 0);
    }

    let start = start_idx.max(1);
    let mut last_err = ERROR_NOT_FOUND_HR;
    for i in start..=(start + 24).min(4000) {
        let ep = utf16(&format!("VisualDiagConnection{}", i));
        let hr = unsafe { init_fn(ep.as_ptr(), pid, empty_w.as_ptr(), dll_w.as_ptr(), TAP_CLSID, empty_w.as_ptr()) };
        if hr >= 0 { return (hr, i); }
        if hr != ERROR_NOT_FOUND_HR { last_err = hr; }
    }
    if last_err != ERROR_NOT_FOUND_HR { return (last_err, 0); }

    let max_scan = if deep_scan { 128 } else { 64 };
    for i in 1..=max_scan {
        if i >= start && i <= start + 24 { continue; }
        let ep = utf16(&format!("VisualDiagConnection{}", i));
        let hr = unsafe { init_fn(ep.as_ptr(), pid, empty_w.as_ptr(), dll_w.as_ptr(), TAP_CLSID, empty_w.as_ptr()) };
        if hr >= 0 { return (hr, i); }
        if hr != ERROR_NOT_FOUND_HR { return (hr, 0); }
    }
    (last_err, 0)
}

fn open_verified_tap(path: &Path, expected: &[u8]) -> Option<File> {
    if expected.is_empty() { return None; }
    let mut f = fs::OpenOptions::new().read(true).share_mode(1).open(path).ok()?; // FILE_SHARE_READ
    let meta = f.metadata().ok()?;
    if meta.len() as usize != expected.len() { return None; }
    let mut buf = [0u8; 4096];
    let mut offset = 0usize;
    while offset < expected.len() {
        let want = buf.len().min(expected.len() - offset);
        let n = f.read(&mut buf[..want]).ok()?;
        if n == 0 || buf[..n] != expected[offset..offset + n] { return None; }
        offset += n;
    }
    let mut extra = [0u8; 1];
    if f.read(&mut extra).ok()? != 0 { return None; }
    Some(f)
}

// Pure FIPS 180-4 SHA-256 (first 12 hex chars)
pub fn compute_sha256_hex12(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let padded_len = ((data.len() + 9 + 63) / 64) * 64;
    let bit_len = (data.len() as u64) * 8;
    let mut block = [0u8; 64];
    let mut w = [0u32; 64];

    for off in (0..padded_len).step_by(64) {
        block.fill(0);
        if off < data.len() {
            let copy = (data.len() - off).min(64);
            block[..copy].copy_from_slice(&data[off..off + copy]);
        }
        if off <= data.len() && data.len() < off + 64 {
            block[data.len() - off] = 0x80;
        }
        if off + 64 == padded_len {
            block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        }
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    format!("{:08x}{:04x}", h[0], h[1] >> 16)
}

fn grant_app_package_read_access(path: &str) {
    unsafe {
        let mut path_w = utf16(path);
        let sid_str = utf16("S-1-15-2-1"); // ALL APPLICATION PACKAGES
        let mut sid: *mut c_void = null_mut();
        if ConvertStringSidToSidW(sid_str.as_ptr(), &mut sid) == 0 || sid.is_null() { return; }
        let mut old_dacl: *mut c_void = null_mut();
        let mut sd: *mut c_void = null_mut();
        // SE_FILE_OBJECT = 1, DACL_SECURITY_INFORMATION = 4
        if GetNamedSecurityInfoW(path_w.as_mut_ptr(), 1, 4, null_mut(), null_mut(), &mut old_dacl, null_mut(), &mut sd) == 0 {
            let mut ea = EXPLICIT_ACCESS_W {
                grfAccessPermissions: 0x0012_00A9, // FILE_GENERIC_READ | FILE_GENERIC_EXECUTE
                grfAccessMode: 1,                  // GRANT_ACCESS
                grfInheritance: 0,
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: null_mut(),
                    MultipleTrusteeOperation: 0,
                    TrusteeForm: 0, // TRUSTEE_IS_SID
                    TrusteeType: 5, // TRUSTEE_IS_WELL_KNOWN_GROUP
                    ptstrName: sid,
                },
            };
            let mut new_dacl: *mut c_void = null_mut();
            if SetEntriesInAclW(1, &mut ea, old_dacl, &mut new_dacl) == 0 && !new_dacl.is_null() {
                SetNamedSecurityInfoW(path_w.as_mut_ptr(), 1, 4, null_mut(), null_mut(), new_dacl, null_mut());
                LocalFree(new_dacl);
            }
            if !sd.is_null() { LocalFree(sd); }
        }
        LocalFree(sid);
    }
}

fn cleanup_old_tap_dlls(dir: &Path, current: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return; };
    for entry in entries.flatten() {
        let p = entry.path();
        if p == current { continue; }
        if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
            if name.starts_with("TaskbarBackdropTap-") && name.ends_with(".dll") {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn find_start_menu_pid() -> u32 {
    // O(1) Win32 window check first — avoids enumerating all system processes on every probe.
    let wnd = find_window(Some("Windows.UI.Core.CoreWindow"), Some("Start"));
    if !wnd.is_null() {
        let pid = get_window_pid(wnd);
        if pid != 0 { return pid; }
    }
    find_process_pid_by_exe_name("StartMenuExperienceHost.exe")
}

fn find_process_pid_by_exe_name(exe_name: &str) -> u32 {
    let snap = unsafe { CreateToolhelp32Snapshot(0x0000_0002, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE { return 0; }
    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as DWORD;
    let mut found = 0u32;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let name = win32::from_utf16_nul(&entry.szExeFile);
            if name.eq_ignore_ascii_case(exe_name) {
                found = entry.th32ProcessID;
                break;
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 { break; }
        }
    }
    unsafe { CloseHandle(snap); }
    found
}

// --- Native taskbar & Settings window attribute management + crash recovery ---
fn apply_transparent_accent(hwnd: HWND, owner: i32) {
    let marker = get_prop(hwnd, ACCENT_OWNER);
    if marker != 0 && marker != owner as isize { return; }
    let Some(current) = try_get_accent_policy(hwnd) else { return; };
    if current.accent_state != ACCENT_ENABLE_TRANSPARENT_GRADIENT
        || current.gradient_color != 0 || current.accent_flags != 2
    {
        if marker == 0 && !save_accent(hwnd, owner, current) { return; }
        let clear = AccentPolicy {
            accent_state: ACCENT_ENABLE_TRANSPARENT_GRADIENT,
            accent_flags: 2,
            gradient_color: 0,
            animation_id: 0,
        };
        try_set_accent_policy(hwnd, clear);
    }
}

fn clear_recoverable_surface(hwnd: HWND, owner: i32, force_clear: bool) -> bool {
    let marker = get_prop(hwnd, SURFACE_OWNER);
    if marker == owner as isize {
        if force_clear { clear_window_gdi_surface(hwnd); }
        return true;
    }
    if marker != 0 || !set_prop(hwnd, SURFACE_OWNER, owner as isize) { return false; }
    clear_window_gdi_surface(hwnd);
    true
}

fn restore_surface(hwnd: HWND, owner: i32) {
    if get_prop(hwnd, SURFACE_OWNER) != owner as isize { return; }
    refresh_window_surface(hwnd);
    remove_prop(hwnd, SURFACE_OWNER);
}

pub fn refresh_owned_taskbar_surface(hwnd: HWND) {
    if get_prop(hwnd, SURFACE_OWNER) != 0 {
        clear_window_gdi_surface(hwnd);
    }
}

fn save_accent(hwnd: HWND, owner: i32, original: AccentPolicy) -> bool {
    let vals = [original.accent_state, original.accent_flags, original.gradient_color, original.animation_id];
    for i in 0..4 {
        let encoded = (1i64 + (vals[i] as u32) as i64) as isize;
        if !set_prop(hwnd, ACCENT_FIELDS[i], encoded) {
            forget_accent(hwnd);
            return false;
        }
    }
    if set_prop(hwnd, ACCENT_OWNER, owner as isize) { return true; }
    forget_accent(hwnd);
    false
}

fn forget_accent(hwnd: HWND) {
    for f in ACCENT_FIELDS { remove_prop(hwnd, f); }
    remove_prop(hwnd, ACCENT_OWNER);
}

fn restore_accent(hwnd: HWND, owner: i32) -> bool {
    if get_prop(hwnd, ACCENT_OWNER) != owner as isize { return true; }
    let mut fields = [0i32; 4];
    for i in 0..4 {
        let encoded = get_prop(hwnd, ACCENT_FIELDS[i]) as i64;
        if encoded < 1 || encoded > (u32::MAX as i64) + 1 { return false; }
        fields[i] = ((encoded - 1) as u32) as i32;
    }
    let orig = AccentPolicy {
        accent_state: fields[0],
        accent_flags: fields[1],
        gradient_color: fields[2],
        animation_id: fields[3],
    };
    if !try_set_accent_policy(hwnd, orig) { return false; }
    refresh_window_surface(hwnd);
    forget_accent(hwnd);
    true
}

fn clip_legacy_taskbar_children(bar: HWND, owner: i32) {
    unsafe extern "system" fn cb(child: HWND, param: LPARAM) -> BOOL {
        let owner = param as i32;
        if get_prop(child, REGION_OWNER) != 0 { return 1; }
        let mut buf = [0u16; 128];
        let n = get_window_class_name(child, &mut buf);
        if n == 0 { return 1; }
        let name = String::from_utf16_lossy(&buf[..n]);
        if !matches!(name.as_str(),
            "ReBarWindow32" | "MSTaskSwWClass" | "MSTaskListWClass" | "Start" | "TrayButton" | "ToolbarWindow32")
        {
            return 1;
        }
        let rgn = CreateRectRgn(0, 0, 0, 0);
        if rgn.is_null() { return 1; }
        if GetWindowRgn(child, rgn) == 0 && set_prop(child, REGION_OWNER, owner as isize) {
            if SetWindowRgn(child, rgn, 1) != 0 { return 1; }
            remove_prop(child, REGION_OWNER);
        }
        DeleteObject(rgn);
        1
    }
    unsafe { EnumChildWindows(bar, cb, owner as LPARAM); }
}

fn restore_taskbar_windows(owner: i32) -> bool {
    struct Ctx { owner: i32, restored: bool }
    unsafe extern "system" fn cb(child: HWND, param: LPARAM) -> BOOL {
        let ctx = &mut *(param as *mut Ctx);
        if get_prop(child, REGION_OWNER) == ctx.owner as isize {
            if SetWindowRgn(child, null_mut(), 1) != 0 {
                remove_prop(child, REGION_OWNER);
            } else {
                ctx.restored = false;
            }
        }
        1
    }
    let mut ctx = Ctx { owner, restored: true };
    for hwnd in enumerate_taskbar_windows() {
        unsafe { EnumChildWindows(hwnd, cb, &mut ctx as *mut Ctx as LPARAM); }
        if !restore_accent(hwnd, owner) { ctx.restored = false; }
        restore_surface(hwnd, owner);
    }
    ctx.restored
}

fn restore_settings_application_frames(owner: i32) -> bool {
    let mut restored = true;
    let mut window = null_mut();
    loop {
        window = find_window_ex(null_mut(), window, Some("ApplicationFrameWindow"), None);
        if window.is_null() { break; }
        if !restore_accent(window, owner) { restored = false; }
        restore_surface(window, owner);
    }
    restored
}

pub fn restore_external_changes(owner: i32) -> bool {
    let tb = restore_taskbar_windows(owner);
    restore_settings_application_frames(owner) && tb
}

fn enumerate_taskbar_windows() -> Vec<HWND> {
    let mut list = Vec::with_capacity(4);
    let primary = find_window(Some("Shell_TrayWnd"), None);
    if !primary.is_null() { list.push(primary); }
    let mut sec = null_mut();
    loop {
        sec = find_window_ex(null_mut(), sec, Some("Shell_SecondaryTrayWnd"), None);
        if sec.is_null() { break; }
        list.push(sec);
    }
    list
}
