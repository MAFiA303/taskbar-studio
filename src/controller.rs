use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::autohide::{self, RepairResult, TaskbarAutoHide, TaskbarPosition};
use crate::backdrop::{BackdropMode, BackdropStatus, ShellThemeConfig, TaskbarBackdrop};
use crate::compact::{CompactMeasurer, CompactTaskbar, TaskbarLayout};
use crate::overlay::{TaskbarOverlay, PREVIEW_TIMER_ID};
use crate::palette::{
    surface_from_slot, GlassLevels, StudioCommand, SurfaceColors, SwatchPalette,
    SURFACE_START_FOLDERS, SURFACE_START_PINNED, SURFACE_TASKBAR,
};
use crate::split::{DEFAULT_LEFT_WIDTH, MAX_LEFT_WIDTH, MIN_LEFT_WIDTH};
use crate::theme::{local_folder, read_bool_attr, read_int_attr, save_text_atomic, try_read_attr, ThemeStore};
use crate::win32::{
    find_window, get_prop, high_contrast_enabled, is_any_fullscreen_game_active,
    is_taskbar_auto_hidden, read_extended_style, remove_prop, set_taskbar_auto_hide,
    trim_process_memory, write_extended_style, KillTimer, PostMessageW,
    SetLayeredWindowAttributes, SetTimer, HWND,
};

pub const COMPACT_TIMER_ID: usize = 1;
pub const REVEAL_TIMER_ID: usize = 2;
pub const BACKDROP_TIMER_ID: usize = 3;
pub const SAVE_TIMER_ID: usize = 5;
pub const OVERLAY_TIMER_ID: usize = 6;
pub const THEME_CHANGE_TIMER_ID: usize = 8;
pub const WM_ASYNC_COMPACT_DONE: u32 = 0x8006;
pub const WM_ASYNC_REPAIR_DONE: u32 = 0x8007;

struct Win32Timer {
    id: usize,
    host: HWND,
    interval_ms: u32,
    enabled: bool,
}

impl Win32Timer {
    fn new(id: usize, default_ms: u32) -> Self {
        Self { id, host: null_mut(), interval_ms: default_ms, enabled: false }
    }

    fn bind(&mut self, hwnd: HWND) {
        self.host = hwnd;
        if self.enabled && !self.host.is_null() {
            unsafe { SetTimer(self.host, self.id, self.interval_ms, std::ptr::null()); }
        }
    }

    fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled { return; }
        self.enabled = enabled;
        if self.host.is_null() { return; }
        unsafe {
            if enabled { SetTimer(self.host, self.id, self.interval_ms, std::ptr::null()); }
            else { KillTimer(self.host, self.id); }
        }
    }

    fn set_interval(&mut self, ms: u32) {
        if self.interval_ms == ms { return; }
        self.interval_ms = ms;
        if self.enabled && !self.host.is_null() {
            unsafe { SetTimer(self.host, self.id, self.interval_ms, std::ptr::null()); }
        }
    }

    fn start(&mut self) {
        self.enabled = true;
        if !self.host.is_null() {
            unsafe { SetTimer(self.host, self.id, self.interval_ms, std::ptr::null()); }
        }
    }

    fn stop(&mut self) {
        if !self.enabled { return; }
        self.enabled = false;
        if !self.host.is_null() {
            unsafe { KillTimer(self.host, self.id); }
        }
    }
}

pub struct TaskbarController {
    settings_path: PathBuf,
    host_window: HWND,
    theme: ThemeStore,
    taskbar: CompactTaskbar,
    recovery: TaskbarAutoHide,
    backdrop: TaskbarBackdrop,
    overlay: TaskbarOverlay,
    compact_timer: Win32Timer,
    reveal_timer: Win32Timer,
    backdrop_timer: Win32Timer,
    save_timer: Win32Timer,
    overlay_timer: Win32Timer,
    theme_change_timer: Win32Timer,

    measured_layout: Option<TaskbarLayout>,
    measurer: CompactMeasurer,
    pending_repair: Arc<Mutex<Option<RepairResult>>>,
    measuring: bool,
    compact_steady_ticks: i32,
    overlay_idle_ticks: i32,
    trimmed_after_settle: bool,
    repair_generation: i32,
    resetting_auto_hide: Arc<AtomicBool>,
    restore_auto_hide_after_overlay: bool,
    was_visible: bool,

    pub accent_rgb: i32,
    pub compact: bool,
    pub overlay_taskbar: bool,
    pub auto_hide: bool,
    pub taskbar_available: bool,
    pub layout_unavailable: bool,
    pub settings_save_failed: bool,
    pub radius: i32,
    levels: GlassLevels,
    colors: SurfaceColors,
    pub swatches: SwatchPalette,
    pub color_version: i32,
    pub theme_start_menu: bool,
    pub theme_file_explorer: bool,
    pub explorer_light: bool,
    pub explorer_high_contrast: bool,
    pub theme_windows_settings: bool,
    pub split_enabled: bool,
    pub split_left_width: i32,
    pub repair: RepairResult,
}

impl TaskbarController {
    pub fn new_default() -> Self {
        Self::new(local_folder().join("studio-settings.xml"))
    }

    pub fn new(settings_path: PathBuf) -> Self {
        let mut c = Self {
            settings_path,
            host_window: null_mut(),
            theme: ThemeStore::default_store(),
            taskbar: CompactTaskbar::new(),
            recovery: TaskbarAutoHide::new(),
            backdrop: TaskbarBackdrop::new(),
            overlay: TaskbarOverlay::new(),
            compact_timer: Win32Timer::new(COMPACT_TIMER_ID, 550),
            reveal_timer: Win32Timer::new(REVEAL_TIMER_ID, 80),
            backdrop_timer: Win32Timer::new(BACKDROP_TIMER_ID, 2000),
            save_timer: Win32Timer::new(SAVE_TIMER_ID, 300),
            overlay_timer: Win32Timer::new(OVERLAY_TIMER_ID, 250),
            theme_change_timer: Win32Timer::new(THEME_CHANGE_TIMER_ID, 180),
            measured_layout: None,
            measurer: CompactMeasurer::new(),
            pending_repair: Arc::new(Mutex::new(None)),
            measuring: false,
            compact_steady_ticks: 0,
            overlay_idle_ticks: 0,
            trimmed_after_settle: false,
            repair_generation: 0,
            resetting_auto_hide: Arc::new(AtomicBool::new(false)),
            restore_auto_hide_after_overlay: false,
            was_visible: false,
            accent_rgb: 0x8B68E6,
            compact: false,
            overlay_taskbar: false,
            auto_hide: false,
            taskbar_available: false,
            layout_unavailable: false,
            settings_save_failed: false,
            radius: 12,
            levels: GlassLevels::default(),
            colors: SurfaceColors::default(),
            swatches: SwatchPalette::new(),
            color_version: 1,
            theme_start_menu: false,
            theme_file_explorer: false,
            explorer_light: false,
            explorer_high_contrast: false,
            theme_windows_settings: false,
            split_enabled: true,
            split_left_width: DEFAULT_LEFT_WIDTH,
            repair: RepairResult::Idle,
        };
        if let Ok(xml) = fs::read_to_string(&c.settings_path) {
            c.compact = read_bool_attr(&xml, "compact", false);
            c.overlay_taskbar = read_bool_attr(&xml, "overlayTaskbar", false);
            c.radius = read_int_attr(&xml, "cornerRadius", 12).clamp(0, 22);
            c.levels.load(&xml);
            c.colors.load(&xml, c.accent_rgb);
            if let Some(pal) = try_read_attr(&xml, "palette") {
                c.swatches.load(pal);
            }
            c.theme_start_menu = read_bool_attr(&xml, "themeStartMenu", false);
            c.theme_file_explorer = read_bool_attr(&xml, "themeFileExplorer", false);
            c.theme_windows_settings = read_bool_attr(&xml, "themeWindowsSettings", false);
            c.split_enabled = read_bool_attr(&xml, "splitEnabled", true);
            c.split_left_width = read_int_attr(&xml, "splitLeftWidth", DEFAULT_LEFT_WIDTH)
                .clamp(MIN_LEFT_WIDTH, MAX_LEFT_WIDTH);
        }
        c
    }

    pub fn transparency(&self) -> i32 { self.levels.taskbar }
    pub fn general_transparency(&self) -> i32 { self.levels.general }
    pub fn start_transparency(&self) -> i32 { self.levels.start }
    pub fn explorer_transparency(&self) -> i32 { self.levels.explorer }
    pub fn start_pinned_transparency(&self) -> i32 { self.levels.start_pinned }
    pub fn start_folders_transparency(&self) -> i32 { self.levels.start_folders }
    pub fn settings_transparency(&self) -> i32 { self.levels.settings }
    pub fn linked_transparency(&self) -> i32 { self.levels.linked }
    pub fn linked_colors(&self) -> i32 { self.colors.linked }
    pub fn repair_in_progress(&self) -> bool {
        matches!(self.repair, RepairResult::Checking | RepairResult::Restarting)
    }
    fn has_custom_taskbar_color(&self) -> bool { (self.colors.linked & SURFACE_TASKBAR) == 0 }
    fn needs_backdrop(&self) -> bool { self.transparency() > 0 || self.has_custom_taskbar_color() }
    fn needs_any_shell_theme(&self) -> bool {
        self.theme_start_menu || self.theme_file_explorer || self.theme_windows_settings
    }
    pub fn backdrop_status(&self) -> BackdropStatus {
        if self.needs_backdrop() { self.backdrop.status() } else { BackdropStatus::Inactive }
    }
    pub fn backdrop_tracked_fills(&self) -> i32 { self.backdrop.tracked_fills() }
    pub fn transparency_unavailable(&self) -> bool {
        self.needs_backdrop() && self.backdrop.status() == BackdropStatus::Unavailable
    }
    pub fn explorer_window_count(&self) -> i32 {
        if self.theme_file_explorer { self.backdrop.explorer_window_count() } else { 0 }
    }

    pub fn start(&mut self, host_window: HWND) {
        self.host_window = host_window;
        self.compact_timer.bind(host_window);
        self.reveal_timer.bind(host_window);
        self.backdrop_timer.bind(host_window);
        self.save_timer.bind(host_window);
        self.overlay_timer.bind(host_window);
        self.theme_change_timer.bind(host_window);

        restore_legacy_taskbar_opacity();
        self.refresh_tint_color();
        self.synchronize_auto_hide();
        if self.overlay_taskbar { self.suspend_auto_hide_for_overlay(); }
        self.compact_timer.set_enabled(self.compact);
        if self.compact { self.refresh_compact(); }
        self.refresh_backdrop(true);
        self.overlay_timer.set_enabled(self.overlay_taskbar);
        if self.overlay_taskbar { self.refresh_overlay(); }
    }

    pub fn on_timer(&mut self, id: usize) {
        match id {
            COMPACT_TIMER_ID if self.compact_timer.enabled => self.refresh_compact(),
            REVEAL_TIMER_ID => self.watch_reveal(),
            BACKDROP_TIMER_ID => {
                if self.repair_in_progress() {
                    self.backdrop.pulse_heartbeat();
                } else {
                    self.refresh_backdrop(false);
                }
            }
            SAVE_TIMER_ID => self.save_pending_settings(),
            OVERLAY_TIMER_ID => self.refresh_overlay(),
            PREVIEW_TIMER_ID if self.overlay_taskbar => self.overlay.update_preview(),
            THEME_CHANGE_TIMER_ID => {
                self.theme_change_timer.stop();
                self.on_theme_changed();
            }
            _ => {}
        }
    }

    pub fn set_overlay_taskbar(&mut self, enabled: bool) {
        if enabled == self.overlay_taskbar { return; }
        if enabled { self.suspend_auto_hide_for_overlay(); }
        self.overlay_taskbar = enabled;
        self.overlay_timer.set_enabled(enabled);
        if enabled {
            self.refresh_overlay();
        } else {
            self.overlay.restore();
            self.restore_auto_hide_after_overlay();
        }
        self.kick_compact_refresh();
        self.schedule_save();
    }

    fn suspend_auto_hide_for_overlay(&mut self) {
        self.synchronize_auto_hide();
        if !self.taskbar_available || !self.auto_hide { return; }
        set_taskbar_auto_hide(false);
        self.restore_auto_hide_after_overlay = true;
        self.recovery.end_recovery(false);
        self.auto_hide = false;
        self.reveal_timer.stop();
        self.repair = RepairResult::Idle;
    }

    fn restore_auto_hide_after_overlay(&mut self) {
        if !self.restore_auto_hide_after_overlay { return; }
        if !set_taskbar_auto_hide(true) { return; }
        self.restore_auto_hide_after_overlay = false;
        self.synchronize_auto_hide();
    }

    pub fn on_move_size(&mut self, window: HWND, started: bool) {
        if self.overlay_taskbar {
            self.overlay_idle_ticks = 0;
            self.overlay_timer.set_interval(250);
            self.overlay.move_size(window, started);
        }
    }

    fn refresh_overlay(&mut self) {
        let active = self.overlay.apply(self.host_window, self.overlay_taskbar, self.backdrop.native_taskbar_effects_active);
        if active {
            self.overlay_idle_ticks = 0;
            self.overlay_timer.set_interval(250);
        } else {
            if self.overlay_idle_ticks < 4 { self.overlay_idle_ticks += 1; }
            if self.overlay_idle_ticks >= 4 {
                self.overlay_timer.set_interval(1000);
            }
        }
    }

    pub fn set_compact(&mut self, enabled: bool) {
        if self.compact == enabled { return; }
        self.compact = enabled;
        self.compact_timer.set_enabled(enabled);
        if enabled {
            self.refresh_compact();
        } else {
            self.taskbar.restore();
            self.stop_compact_measurement();
            self.layout_unavailable = false;
            trim_process_memory();
        }
        self.schedule_save();
    }

    pub fn set_radius(&mut self, radius: i32) {
        let next = radius.clamp(0, 22);
        if self.radius == next { return; }
        self.radius = next;
        if self.compact {
            if let Some(pos) = TaskbarPosition::read() {
                self.apply_layout(Some(&pos));
            }
        }
        self.schedule_save();
    }

    pub fn set_theme_start_menu(&mut self, enabled: bool) {
        if self.theme_start_menu == enabled { return; }
        self.theme_start_menu = enabled;
        self.refresh_backdrop(true);
        self.schedule_save();
    }

    pub fn set_theme_file_explorer(&mut self, enabled: bool) {
        if self.theme_file_explorer == enabled { return; }
        self.theme_file_explorer = enabled;
        self.refresh_backdrop(true);
        self.schedule_save();
    }

    pub fn set_theme_windows_settings(&mut self, enabled: bool) {
        if self.theme_windows_settings == enabled { return; }
        self.theme_windows_settings = enabled;
        self.refresh_backdrop(true);
        self.schedule_save();
    }

    pub fn set_shell_transparency(&mut self, command: StudioCommand, value: i32) {
        let bar = self.transparency();
        let prev = (
            self.start_transparency(),
            self.explorer_transparency(),
            self.start_pinned_transparency(),
            self.start_folders_transparency(),
            self.settings_transparency(),
            self.general_transparency(),
            self.linked_transparency(),
        );
        let had_backdrop = self.needs_backdrop();
        self.levels.set(command, value);
        if self.transparency() != bar {
            self.refresh_backdrop(!had_backdrop || bar == 0);
        } else if (
            self.start_transparency(),
            self.explorer_transparency(),
            self.start_pinned_transparency(),
            self.start_folders_transparency(),
            self.settings_transparency(),
        ) != (prev.0, prev.1, prev.2, prev.3, prev.4) {
            if self.needs_any_shell_theme() && !self.backdrop.try_update_shell_appearance(self.shell_config()) {
                self.refresh_backdrop(false);
            }
        } else if self.linked_transparency() == prev.6 && self.general_transparency() == prev.5 {
            return;
        }
        self.schedule_save();
    }

    pub fn set_color_link(&mut self, packed: i32) {
        let surface = packed & 255;
        let follow = (packed & 256) != 0;
        let had_backdrop = self.needs_backdrop();
        if !self.colors.set_link(surface, follow) { return; }
        self.bump_color_version();
        if surface == SURFACE_TASKBAR {
            self.refresh_backdrop(!had_backdrop);
        } else if self.needs_any_shell_theme() && !self.backdrop.try_update_shell_appearance(self.shell_config()) {
            self.refresh_backdrop(false);
        }
        self.schedule_save();
    }

    pub fn set_surface_color(&mut self, packed: i32) {
        let slot = (packed >> 24) & 0x7F;
        let rgb = packed & 0xFFFFFF;
        if slot == 0 {
            self.accent_rgb = rgb;
            self.colors.follow_links(rgb);
            let protected = self.colors.in_use_colors();
            self.swatches.remember(rgb, &protected);
            self.bump_color_version();
            if self.needs_backdrop() || self.needs_any_shell_theme() {
                self.refresh_backdrop(true);
            }
            self.schedule_save();
            return;
        }
        let surface = surface_from_slot(slot);
        if surface == 0 { return; }
        let had_backdrop = self.needs_backdrop();
        let changed = self.colors.set_custom(surface, rgb);
        let protected = self.colors.in_use_colors();
        let pal_changed = self.swatches.remember(rgb, &protected);
        if !changed && !pal_changed { return; }
        self.bump_color_version();
        if surface == SURFACE_TASKBAR {
            self.refresh_backdrop(!had_backdrop);
        } else if changed && self.needs_any_shell_theme() && !self.backdrop.try_update_shell_appearance(self.shell_config()) {
            self.refresh_backdrop(false);
        }
        self.schedule_save();
    }

    pub fn read_color_slot(&self, slot: i32) -> i32 {
        if (0..=6).contains(&slot) { return self.colors.get_by_slot(slot); }
        if slot >= 10 && (slot as usize - 10) < self.swatches.count() {
            return self.swatches.get(slot as usize - 10);
        }
        self.accent_rgb
    }

    fn bump_color_version(&mut self) {
        self.color_version = self.color_version.wrapping_add(1);
        if self.color_version <= 0 { self.color_version = 1; }
    }

    pub fn schedule_theme_changed(&mut self) {
        self.theme_change_timer.stop();
        self.theme_change_timer.start();
    }

    pub fn on_theme_changed(&mut self) {
        self.theme_change_timer.stop();
        self.overlay.invalidate_auto_hide_cache();
        if self.refresh_tint_color() { self.bump_color_version(); }
        if self.needs_backdrop() || self.needs_any_shell_theme() { self.refresh_backdrop(true); }
        if self.overlay_taskbar { self.refresh_overlay(); }
        self.kick_compact_refresh();
    }

    pub fn on_shell_window_shown(&mut self, hwnd: HWND) {
        if self.theme_file_explorer && !self.explorer_high_contrast
            || self.theme_windows_settings
            || self.theme_start_menu
        {
            self.backdrop.on_shell_window_shown(hwnd);
        }
        if self.overlay_taskbar {
            self.overlay_idle_ticks = 0;
            self.overlay_timer.set_interval(250);
        }
    }

    pub fn on_shell_taskbar_changed(&mut self, redraw_only: bool) {
        if self.compact && self.compact_timer.enabled && self.compact_steady_ticks >= 3 {
            if redraw_only {
                // Titles and icons can change continuously. Coalesce these into a
                // single check and only start settling if the region actually moved.
                self.compact_timer.set_interval(1000);
                return;
            }
            // Wake compact measurement swiftly when taskbar buttons are added or removed.
            self.compact_steady_ticks = 0;
            self.compact_timer.set_interval(250);
        }
    }

    pub fn on_taskbar_created(&mut self) {
        if !self.overlay_taskbar { self.restore_auto_hide_after_overlay(); }
        restore_legacy_taskbar_opacity();
        self.stop_compact_measurement();
        self.backdrop.on_taskbar_created();
        if self.compact_timer.enabled { self.refresh_compact(); }
        self.refresh_backdrop(true);
        if self.overlay_taskbar { self.refresh_overlay(); }
    }

    pub fn set_split_width(&mut self, percent: i32) {
        self.split_left_width = percent.clamp(MIN_LEFT_WIDTH, MAX_LEFT_WIDTH);
        self.schedule_save();
    }

    pub fn set_split_enabled(&mut self, enabled: bool) {
        self.split_enabled = enabled;
        self.schedule_save();
    }

    pub fn set_auto_hide(&mut self, enabled: bool) {
        if enabled && self.overlay_taskbar {
            self.overlay_taskbar = false;
            self.overlay_timer.stop();
            self.overlay.restore();
            self.schedule_save();
        }
        self.recovery.end_recovery(false);
        set_taskbar_auto_hide(enabled);
        self.overlay.invalidate_auto_hide_cache();
        self.restore_auto_hide_after_overlay = false;
        self.auto_hide = enabled;
        self.reveal_timer.set_enabled(enabled);
        self.repair = RepairResult::Idle;
        self.kick_compact_refresh();
    }

    // Explorer resets Shell_TrayWnd's HRGN asynchronously on ABM_SETSTATE, SPI_SETWORKAREA, and theme changes.
    fn kick_compact_refresh(&mut self) {
        if !self.compact { return; }
        self.taskbar.invalidate_cache();
        self.compact_steady_ticks = 0;
        self.compact_timer.set_interval(250);
        self.compact_timer.set_enabled(true);
        self.refresh_compact();
    }

    pub fn start_repair_auto_hide(&mut self, restart_confirmed: bool) {
        if self.repair_in_progress() { return; }
        self.synchronize_auto_hide();
        if !self.taskbar_available || !self.auto_hide { return; }
        if restart_confirmed && self.repair != RepairResult::NeedsRestart { return; }

        self.repair = if restart_confirmed { RepairResult::Restarting } else { RepairResult::Checking };
        self.repair_generation = self.repair_generation.wrapping_add(1);
        self.compact_timer.stop();
        self.stop_compact_measurement();
        self.reveal_timer.stop();
        // Keep backdrop_timer running when shell themes are active so on_timer(BACKDROP_TIMER_ID)
        // keeps pulsing host_heartbeat for Start/Settings AppContainer taps during long repairs.
        self.backdrop_timer.set_enabled(self.needs_backdrop() || self.needs_any_shell_theme());
        self.recovery.end_recovery(true);

        let host_raw = self.host_window as usize;
        let slot = Arc::clone(&self.pending_repair);
        let resetting = Arc::clone(&self.resetting_auto_hide);
        thread::spawn(move || {
            let result = if autohide::wait_until_hidden(1200) {
                RepairResult::Hidden
            } else if autohide::taskbar_in_use() {
                RepairResult::TaskbarInUse
            } else if restart_confirmed {
                autohide::restart_explorer()
            } else {
                resetting.store(true, Ordering::Release);
                set_taskbar_auto_hide(false);
                thread::sleep(Duration::from_millis(250));
                set_taskbar_auto_hide(true);
                resetting.store(false, Ordering::Release);
                if autohide::wait_until_hidden(2500) {
                    RepairResult::Hidden
                } else if autohide::taskbar_in_use() {
                    RepairResult::TaskbarInUse
                } else {
                    RepairResult::NeedsRestart
                }
            };
            if let Ok(mut g) = slot.lock() { *g = Some(result); }
            if host_raw != 0 {
                unsafe { PostMessageW(host_raw as HWND, WM_ASYNC_REPAIR_DONE, 0, 0); }
            }
        });
    }

    pub fn finish_repair_auto_hide(&mut self) {
        let res = self.pending_repair.lock().ok().and_then(|mut g| g.take());
        if let Some(r) = res {
            self.repair = r;
        }
        self.was_visible = false;
        self.synchronize_auto_hide();
        self.compact_timer.set_enabled(self.compact);
        if self.compact { self.kick_compact_refresh(); }
        self.backdrop.on_taskbar_created();
        self.refresh_backdrop(true);
    }

    pub fn synchronize_auto_hide(&mut self) {
        if self.repair_in_progress() || self.recovery.holding_visible { return; }
        match is_taskbar_auto_hidden() {
            Some(ah) => {
                self.auto_hide = ah;
                self.taskbar_available = true;
                self.reveal_timer.set_enabled(ah);
            }
            None => {
                self.taskbar_available = false;
                self.reveal_timer.stop();
            }
        }
    }

    fn stop_compact_measurement(&mut self) {
        self.measurer.shutdown();
        self.measuring = false;
        self.measured_layout = None;
        self.compact_steady_ticks = 0;
        self.compact_timer.set_interval(550);
    }

    fn refresh_compact(&mut self) {
        if self.measuring { return; }
        if let Some(pos) = TaskbarPosition::read() {
            if self.auto_hide && !pos.is_fully_visible() {
                self.compact_steady_ticks = 0;
                self.compact_timer.set_interval(950);
                self.apply_layout(Some(&pos));
                return;
            }
            // Fast local HRGN check (<5µs): if Windows externally reset Shell_TrayWnd's HRGN,
            // snap compact mode right back immediately without waiting for UI Automation.
            let intact = self.measured_layout.is_some() && self.taskbar.is_intact(pos.window);
            if self.measured_layout.is_some() && !intact {
                self.apply_layout_detail(Some(&pos));
            }
            // While a fullscreen game/video is active and our compact HRGN is already intact,
            // skip cross-process UI Automation polling into explorer.exe's XAML thread.
            if intact && self.compact_steady_ticks >= 3 && is_any_fullscreen_game_active() {
                return;
            }
        }
        self.measuring = true;
        self.measurer.request(self.repair_generation, self.host_window, WM_ASYNC_COMPACT_DONE);
    }

    pub fn on_async_compact_done(&mut self) {
        let Some((gen, layout)) = self.measurer.take_result() else { return; };
        self.measuring = false;
        if !self.compact_timer.enabled || gen != self.repair_generation { return; }
        let pos = TaskbarPosition::read();
        if let Some(ref p) = pos {
            if self.auto_hide && !p.is_fully_visible() {
                self.apply_layout(Some(p));
                return;
            }
        }
        if layout.sections.is_some() {
            self.measured_layout = Some(layout);
        }
        let (applied, region_changed) = self.apply_layout_detail(pos.as_ref());
        self.layout_unavailable = !applied;
        if self.layout_unavailable {
            self.compact_steady_ticks = 0;
            self.compact_timer.set_interval(900);
            self.taskbar.restore();
            self.measured_layout = None;
        } else if region_changed {
            self.compact_steady_ticks = 0;
            self.compact_timer.set_interval(450);
        } else {
            if self.compact_steady_ticks < 3 { self.compact_steady_ticks += 1; }
            if self.compact_steady_ticks >= 3 {
                // Shell hook events wake compact updates within 250ms whenever apps open or close;
                // steady-state polling only needs a low-cadence safety sweep (5s).
                self.compact_timer.set_interval(5000);
                if !self.trimmed_after_settle {
                    self.trimmed_after_settle = true;
                    trim_process_memory();
                }
            }
        }
    }

    fn apply_layout(&mut self, pos: Option<&TaskbarPosition>) -> bool {
        self.apply_layout_detail(pos).0
    }

    fn apply_layout_detail(&mut self, pos: Option<&TaskbarPosition>) -> (bool, bool) {
        let (Some(layout), Some(p)) = (self.measured_layout.as_ref(), pos) else {
            return (false, false);
        };
        if !layout.fits(p) { return (false, false); }
        let changed = self.taskbar.apply(layout, p, self.radius);
        (true, changed)
    }

    fn watch_reveal(&mut self) {
        let Some(pos) = TaskbarPosition::read() else { return; };
        if self.compact_timer.enabled && pos.is_fully_visible() && !self.was_visible {
            self.refresh_compact();
        }
        if self.needs_backdrop() && pos.is_fully_visible() && !self.was_visible {
            self.refresh_backdrop(false);
        }
        self.was_visible = pos.is_fully_visible();
        self.recovery.update(&pos, self.compact, self.measured_layout.as_ref());
    }

    fn refresh_tint_color(&mut self) -> bool {
        self.explorer_high_contrast = high_contrast_enabled();
        self.explorer_light = self.theme.read_apps_light_theme();
        let next = self.theme.read_accent().to_rgb();
        let mut changed = next != self.accent_rgb;
        self.accent_rgb = next;
        changed |= self.colors.follow_links(self.accent_rgb);
        changed
    }

    fn shell_config(&self) -> ShellThemeConfig {
        ShellThemeConfig {
            start_menu: self.theme_start_menu,
            file_explorer: self.theme_file_explorer && !self.explorer_high_contrast,
            explorer_light: self.explorer_light,
            windows_settings: self.theme_windows_settings,
            start_transparency: self.start_transparency(),
            explorer_transparency: self.explorer_transparency(),
            start_pinned_transparency: self.start_pinned_transparency(),
            start_folders_transparency: self.start_folders_transparency(),
            settings_transparency: self.settings_transparency(),
            start_custom_color: true,
            start_color_rgb: self.colors.start,
            explorer_custom_color: true,
            explorer_color_rgb: self.colors.explorer,
            start_pinned_custom_color: (self.colors.linked & SURFACE_START_PINNED) == 0,
            start_pinned_color_rgb: self.colors.start_pinned,
            start_folders_custom_color: (self.colors.linked & SURFACE_START_FOLDERS) == 0,
            start_folders_color_rgb: self.colors.start_folders,
            settings_custom_color: true,
            settings_color_rgb: self.colors.settings,
        }
    }

    fn refresh_backdrop(&mut self, force: bool) {
        let needs = self.needs_backdrop();
        let needs_shell = self.needs_any_shell_theme();
        let shell = self.shell_config();
        self.backdrop.apply(needs, BackdropMode::Frosted, self.transparency(), false, self.colors.taskbar, shell, force);
        self.backdrop.refresh_status();
        let st = self.backdrop.status();
        self.backdrop_timer.set_enabled(needs || needs_shell || st == BackdropStatus::Connecting || st == BackdropStatus::Unavailable);
    }

    fn schedule_save(&mut self) {
        self.save_timer.stop();
        self.save_timer.start();
    }

    fn save_pending_settings(&mut self) {
        self.save_timer.stop();
        if self.save().is_err() {
            self.settings_save_failed = true;
        }
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n\
             <StudioSettings compact=\"{}\" overlayTaskbar=\"{}\" cornerRadius=\"{}\" transparency=\"{}\" \
             themeStartMenu=\"{}\" themeFileExplorer=\"{}\" themeWindowsSettings=\"{}\" \
             startTransparency=\"{}\" explorerTransparency=\"{}\" startPinnedTransparency=\"{}\" \
             startFoldersTransparency=\"{}\" settingsTransparency=\"{}\" generalTransparency=\"{}\" \
             linkedTransparency=\"{}\" linkedColors=\"{}\" taskbarColor=\"{:06X}\" explorerColor=\"{:06X}\" \
             startColor=\"{:06X}\" startPinnedColor=\"{:06X}\" startFoldersColor=\"{:06X}\" \
             settingsColor=\"{:06X}\" palette=\"{}\" splitEnabled=\"{}\" splitLeftWidth=\"{}\" />",
            self.compact,
            self.overlay_taskbar,
            self.radius,
            self.transparency(),
            self.theme_start_menu,
            self.theme_file_explorer,
            self.theme_windows_settings,
            self.start_transparency(),
            self.explorer_transparency(),
            self.start_pinned_transparency(),
            self.start_folders_transparency(),
            self.settings_transparency(),
            self.general_transparency(),
            self.linked_transparency(),
            self.linked_colors(),
            self.colors.taskbar & 0xFFFFFF,
            self.colors.explorer & 0xFFFFFF,
            self.colors.start & 0xFFFFFF,
            self.colors.start_pinned & 0xFFFFFF,
            self.colors.start_folders & 0xFFFFFF,
            self.colors.settings & 0xFFFFFF,
            self.swatches.serialize(),
            self.split_enabled,
            self.split_left_width,
        );
        save_text_atomic(&xml, &self.settings_path)?;
        self.settings_save_failed = false;
        Ok(())
    }

    pub fn dispose(&mut self) {
        self.compact_timer.stop();
        self.stop_compact_measurement();
        self.reveal_timer.stop();
        self.backdrop_timer.stop();
        self.overlay_timer.stop();
        self.theme_change_timer.stop();
        if self.save_timer.enabled { self.save_pending_settings(); }
        self.overlay_taskbar = false;
        self.overlay.restore();
        self.restore_auto_hide_after_overlay();
        self.backdrop.dispose();
        restore_legacy_taskbar_opacity();
        self.taskbar.restore();
        if self.resetting_auto_hide.swap(false, Ordering::AcqRel) { set_taskbar_auto_hide(true); }
        self.recovery.end_recovery(true);
    }
}

impl Drop for TaskbarController {
    fn drop(&mut self) {
        self.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_redraws_do_not_restart_compact_settling_or_delay_window_events() {
        let mut c = TaskbarController::new(PathBuf::new());
        c.compact = true;
        c.compact_timer.set_enabled(true);
        c.compact_timer.set_interval(5000);
        c.compact_steady_ticks = 3;
        for _ in 0..100 { c.on_shell_taskbar_changed(true); }
        assert_eq!(c.compact_steady_ticks, 3, "redraws restarted three full UI Automation scans");
        assert_eq!(c.compact_timer.interval_ms, 1000);
        c.on_shell_taskbar_changed(false);
        c.on_shell_taskbar_changed(true);
        assert_eq!(c.compact_timer.interval_ms, 250);
        assert_eq!(c.compact_steady_ticks, 0);
    }

    #[test]
    fn stale_timer_after_disabling_compact_does_not_start_a_worker() {
        let mut c = TaskbarController::new(PathBuf::new());
        c.on_timer(COMPACT_TIMER_ID);
        assert!(!c.measuring);
    }

    #[test]
    fn broadcast_theme_changes_are_debounced_not_synchronous() {
        let mut c = TaskbarController::new(PathBuf::new());
        c.compact = true;
        c.compact_steady_ticks = 3;
        c.schedule_theme_changed();
        assert!(c.theme_change_timer.enabled, "broadcast must arm debounce timer");
        assert!(!c.measuring, "broadcast must not synchronously invoke compact/shell refresh");
        assert_eq!(c.compact_steady_ticks, 3);
    }

    #[test]
    fn backdrop_timer_pulses_heartbeat_during_repair_without_attaching() {
        let mut buf = [0u8; 256];
        let mut c = TaskbarController::new(PathBuf::new());
        c.theme_start_menu = true;
        c.backdrop.attach_test_view(buf.as_mut_ptr(), 4242);
        assert!(c.backdrop.try_take_over_ipc());
        let before_hb = i32::from_le_bytes([buf[96], buf[97], buf[98], buf[99]]);

        c.repair = RepairResult::Checking;
        c.backdrop.set_status(BackdropStatus::Active);
        c.on_timer(BACKDROP_TIMER_ID);

        let hb = i32::from_le_bytes([buf[96], buf[97], buf[98], buf[99]]);
        let status = c.backdrop.status();
        c.backdrop.detach_test_view();
        assert_ne!(hb, before_hb, "BACKDROP_TIMER_ID during repair must keep bumping host_heartbeat for AppContainer taps");
        assert_eq!(status, BackdropStatus::Active, "repair heartbeat tick must not disrupt backdrop status or re-attach Explorer");
    }
}

// Cleanup any legacy WS_EX_LAYERED alpha left by older Taskbar Studio builds.
fn restore_legacy_taskbar_opacity() {
    const ORIGINAL_LAYER: &str = "TaskbarStudio.Mafium.OriginalLayer.v1";
    const ORIGINAL_COLOR_KEY: &str = "TaskbarStudio.Mafium.OriginalColorKey.v1";
    const LAYERED: isize = 0x0008_0000;
    let hwnd = find_window(Some("Shell_TrayWnd"), None);
    if hwnd.is_null() { return; }
    let saved = get_prop(hwnd, ORIGINAL_LAYER) as i32;
    if saved == 0 { return; }
    if let Ok(style) = read_extended_style(hwnd) {
        if (saved & 2) != 0 {
            if (style & LAYERED) == 0 { let _ = write_extended_style(hwnd, style | LAYERED); }
            let alpha = ((saved >> 2) & 0xFF) as u8;
            let flags = ((saved as u32) >> 10) as u32;
            let ck = get_prop(hwnd, ORIGINAL_COLOR_KEY) as u32;
            unsafe { SetLayeredWindowAttributes(hwnd, ck, alpha, flags); }
        } else if (style & LAYERED) != 0 {
            let _ = write_extended_style(hwnd, style & !LAYERED);
        }
    }
    remove_prop(hwnd, ORIGINAL_LAYER);
    remove_prop(hwnd, ORIGINAL_COLOR_KEY);
}
