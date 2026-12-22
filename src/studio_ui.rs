use std::cell::Cell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

use crate::autohide::RepairResult;
use crate::backdrop::BackdropStatus;
use crate::background::{
    post_command, read_state, read_state64, EXPLORER_HIGH_CONTRAST, PREVIEW_COLOR_MSG,
    SETTINGS_TITLE, SHELL_REPAIRING, SHELL_SAVE_FAILED,
};
use crate::cleaner::{self, AppTarget, CleanResult, SafetyTier};
use crate::d2d::{AlignH, ColorF, D2dContext, RectF};
use crate::palette::{
    follows_start, slot_from_surface, surface_title, StudioCommand, SurfaceColors, SwatchPalette,
    MAFIUM_ICON_BYTES, SURFACE_ALL, SURFACE_EXPLORER, SURFACE_SETTINGS, SURFACE_START,
    SURFACE_START_FOLDERS, SURFACE_START_PINNED, SURFACE_TASKBAR,
};
use crate::split::{DEFAULT_LEFT_WIDTH, MAX_LEFT_WIDTH, MIN_LEFT_WIDTH};
use crate::startup;
use crate::theme::{hex_of, RgbColor, ThemeStore};
use crate::win32::{
    create_icon_from_ico_bytes, enable_dark_caption, get_dpi_for_window, trim_process_memory,
    utf16, BeginPaint, CloseClipboard, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, DrawIconEx, EmptyClipboard, EndPaint, GetClientRect, GetClipboardData,
    GetKeyState, GetMessageW, GetModuleHandleW, GetSystemMetrics, GlobalAlloc, GlobalLock,
    GlobalUnlock, InvalidateRect, KillTimer, LoadCursorW, LoadIconW, MessageBoxW, OpenClipboard,
    PostMessageW, PostQuitMessage, RegisterClassExW, ReleaseCapture, SetCapture, SetClipboardData,
    SetCursor, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage,
    UpdateWindow, DWORD, HDC, HICON, HWND, LPARAM, LRESULT, MSG, PAINTSTRUCT, RECT, UINT,
    WNDCLASSEXW, WPARAM,
};

const SETTINGS_CLASS: &str = "TaskbarStudio.SettingsWnd";
const POLL_TIMER_ID: usize = 1;
const SLIDER_FLUSH_TIMER_ID: usize = 2;
const WM_CLEANER_DONE: u32 = 0x8009;

// Palette matching Studio.xaml exactly
const C_BG: ColorF = ColorF::rgb(0x0B0A0D);
const C_CARD: ColorF = ColorF::rgb(0x131216);
const C_CARD_LINE: ColorF = ColorF::rgb(0x242129);
const C_DIVIDER: ColorF = ColorF::rgb(0x2B2831);
const C_INK: ColorF = ColorF::rgb(0xF2EEF2);
const C_MUTED: ColorF = ColorF::rgb(0x9C96A4);
const C_LINE: ColorF = ColorF::rgb(0x383440);
const C_FOCUS: ColorF = ColorF::rgb(0x8D6BE6);
const C_FOCUS_HOVER: ColorF = ColorF::rgb(0xAF98F2);
const C_CUSTOM: ColorF = ColorF::rgb(0xBBA4FF);
const C_ERROR: ColorF = ColorF::rgb(0xFF81AB);
const C_FIELD: ColorF = ColorF::rgb(0x0E0D11);
const C_CONTROL: ColorF = ColorF::rgb(0x242129);
const C_TAB_ACTIVE: ColorF = ColorF::rgb(0x211B30);
const C_TAB_HOVER: ColorF = ColorF::rgb(0x17151D);
const C_LINK_DETACHED_BG: ColorF = ColorF::rgb(0x302442);
const C_LINK_DETACHED_LINE: ColorF = ColorF::rgb(0x625188);
const C_POPUP_BG: ColorF = ColorF::rgb(0x18161E);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SliderId {
    GeneralTrans,
    TaskbarTrans,
    ExplorerTrans,
    StartTrans,
    StartPinnedTrans,
    StartFoldersTrans,
    SettingsTrans,
    Radius,
    SplitWidth,
    PopupRed,
    PopupGreen,
    PopupBlue,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CheckId {
    SplitShortcuts,
    Compact,
    Overlay,
    AutoHide,
    ThemeExplorer,
    ThemeStart,
    ThemeSettings,
    LaunchAtSignIn,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HitId {
    Tab(usize),
    GeneralSwatch(usize),
    GeneralHexBox,
    PickColorBtn,
    ApplyBtn,
    UndoBtn,
    Slider(SliderId),
    TransLink(i32),
    ColorLink(i32),
    SurfaceSwatch(i32, usize),
    SurfaceColorPill(i32),
    Check(CheckId),
    RepairBtn,
    ExitAppBtn,
    PopupBox,
    PopupHexBox,
    PopupApplyBtn,
    PopupCloseBtn,
    CleanerToggle(usize),
    CleanerPauseBtn,
    CleanerRestoreBtn,
    CleanerRefreshBtn,
    CleanerSelectSafeBtn,
    CleanerClearBtn,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PopupMode {
    None,
    General(RectF),
    Surface(i32, RectF),
}

#[derive(Copy, Clone, Debug)]
struct HitRegion {
    id: HitId,
    rect: RectF,
    enabled: bool,
    min: i32,
    max: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum TextFocus {
    None,
    GeneralHex,
    SurfaceHex,
}

pub struct StudioState {
    pub tab: usize,
    pub scroll_y: f32,
    pub max_scroll_y: f32,
    pub client_w: f32,
    pub client_h: f32,
    pub dpi: f32,

    pub connected: bool,
    pub taskbar_available: bool,
    pub repairing: bool,
    pub repair_result: RepairResult,
    pub compact: bool,
    pub compact_unavailable: bool,
    pub overlay_taskbar: bool,
    pub auto_hide: bool,
    pub radius: i32,
    pub backdrop_status: BackdropStatus,
    pub taskbar_save_failed: bool,
    pub transparency_unavailable: bool,

    pub split_enabled: bool,
    pub split_active: bool,
    pub split_save_failed: bool,
    pub split_width: i32,

    pub theme_start: bool,
    pub theme_explorer: bool,
    pub theme_settings: bool,
    pub explorer_high_contrast: bool,
    pub shell_save_failed: bool,
    pub explorer_count: i32,

    pub general_trans: i32,
    pub taskbar_trans: i32,
    pub explorer_trans: i32,
    pub start_trans: i32,
    pub start_pinned_trans: i32,
    pub start_folders_trans: i32,
    pub settings_trans: i32,
    pub linked_trans: i32,
    pub linked_colors: i32,

    pub surface_colors: [i32; 7],
    pub palette_colors: [i32; 6],
    pub hex_text: String,
    pub surface_hex_text: String,
    pub has_backup: bool,
    pub launch_at_sign_in: bool,

    pub status_text: String,
    pub status_error: bool,
    pub popup: PopupMode,
    focus: TextFocus,
    hovered: Option<HitId>,
    dragging_slider: Option<(SliderId, RectF, i32, i32)>,
    pending_slider_cmd: Option<(StudioCommand, i32)>,

    last_polled_state: i32,
    last_polled_backdrop: i64,
    last_polled_split: i32,
    last_polled_shell: i64,
    last_polled_color: i64,
    last_color_version: i32,

    hits: Vec<HitRegion>,
    body_clip: Option<RectF>,
    pub icon_rect: RectF,
    theme_store: ThemeStore,
    live_ipc: bool,

    pub cleaner_targets: Vec<AppTarget>,
    pub cleaner_loaded: bool,
    pub cleaner_busy: bool,
    pub cleaner_status: String,
    pub cleaner_status_error: bool,
    pending_cleaner_result: Arc<Mutex<Option<(Vec<AppTarget>, Option<CleanResult>)>>>,
    cleaner_worker: Option<std::thread::JoinHandle<()>>,
    pending_restart_confirm: bool,
}

impl StudioState {
    pub fn new(live_ipc: bool) -> Self {
        let init_pal = SwatchPalette::new();
        let mut pal = [0i32; 6];
        for i in 0..6 { pal[i] = init_pal.get(i); }
        let def = RgbColor::DEFAULT_ACCENT.to_rgb();
        let panel = SurfaceColors::default_start_panel_rgb(def);
        let mut st = Self {
            tab: 0,
            scroll_y: 0.0,
            max_scroll_y: 0.0,
            client_w: 810.0,
            client_h: 760.0,
            dpi: 96.0,
            connected: false,
            taskbar_available: false,
            repairing: false,
            repair_result: RepairResult::Idle,
            compact: false,
            compact_unavailable: false,
            overlay_taskbar: false,
            auto_hide: false,
            radius: 12,
            backdrop_status: BackdropStatus::Inactive,
            taskbar_save_failed: false,
            transparency_unavailable: false,
            split_enabled: true,
            split_active: true,
            split_save_failed: false,
            split_width: DEFAULT_LEFT_WIDTH,
            theme_start: false,
            theme_explorer: false,
            theme_settings: false,
            explorer_high_contrast: false,
            shell_save_failed: false,
            explorer_count: 0,
            general_trans: 45,
            taskbar_trans: 45,
            explorer_trans: 45,
            start_trans: 45,
            start_pinned_trans: 0,
            start_folders_trans: 0,
            settings_trans: 45,
            linked_trans: 0,
            linked_colors: SURFACE_ALL,
            surface_colors: [def, def, def, def, panel, panel, def],
            palette_colors: pal,
            hex_text: hex_of(def),
            surface_hex_text: hex_of(def),
            has_backup: false,
            launch_at_sign_in: false,
            status_text: String::new(),
            status_error: false,
            popup: PopupMode::None,
            focus: TextFocus::None,
            hovered: None,
            dragging_slider: None,
            pending_slider_cmd: None,
            last_polled_state: i32::MIN,
            last_polled_backdrop: i64::MIN,
            last_polled_split: i32::MIN,
            last_polled_shell: i64::MIN,
            last_polled_color: i64::MIN,
            last_color_version: -1,
            hits: Vec::with_capacity(96),
            body_clip: None,
            icon_rect: RectF::default(),
            theme_store: ThemeStore::default_store(),
            live_ipc,
            cleaner_targets: Vec::new(),
            cleaner_loaded: false,
            cleaner_busy: false,
            cleaner_status: String::new(),
            cleaner_status_error: false,
            pending_cleaner_result: Arc::new(Mutex::new(None)),
            cleaner_worker: None,
            pending_restart_confirm: false,
        };
        if live_ipc {
            st.read_theme();
            st.launch_at_sign_in = startup::is_enabled();
            st.poll_host();
        }
        st
    }

    fn send(&mut self, cmd: StudioCommand, value: i32) -> bool {
        if !self.live_ipc { return true; }
        let ok = post_command(cmd, value);
        if !ok {
            self.set_status("The background app is unavailable.", true);
        }
        ok
    }

    fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        self.status_text = msg.into();
        self.status_error = error;
    }

    fn read_theme(&mut self) {
        let accent = self.theme_store.read_accent();
        self.surface_colors[0] = accent.to_rgb();
        self.recalculate_linked_colors();
        self.hex_text = accent.to_hex();
        self.has_backup = self.theme_store.has_backup();
    }

    pub fn recalculate_linked_colors(&mut self) {
        let g = self.surface_colors[0];
        if (self.linked_colors & SURFACE_TASKBAR) != 0 { self.surface_colors[1] = g; }
        if (self.linked_colors & SURFACE_EXPLORER) != 0 { self.surface_colors[2] = g; }
        if (self.linked_colors & SURFACE_START) != 0 { self.surface_colors[3] = g; }
        if (self.linked_colors & SURFACE_SETTINGS) != 0 { self.surface_colors[6] = g; }
        let panel = SurfaceColors::default_start_panel_rgb(self.surface_colors[3]);
        if (self.linked_colors & SURFACE_START_PINNED) != 0 { self.surface_colors[4] = panel; }
        if (self.linked_colors & SURFACE_START_FOLDERS) != 0 { self.surface_colors[5] = panel; }
    }

    fn sync_linked_trans(&mut self) {
        if (self.linked_trans & SURFACE_TASKBAR) != 0 { self.taskbar_trans = self.general_trans; }
        if (self.linked_trans & SURFACE_EXPLORER) != 0 { self.explorer_trans = self.general_trans; }
        if (self.linked_trans & SURFACE_START) != 0 { self.start_trans = self.general_trans; }
        if (self.linked_trans & SURFACE_SETTINGS) != 0 { self.settings_trans = self.general_trans; }
        if (self.linked_trans & SURFACE_START_PINNED) != 0 { self.start_pinned_trans = self.start_trans; }
        if (self.linked_trans & SURFACE_START_FOLDERS) != 0 { self.start_folders_trans = self.start_trans; }
    }

    pub fn poll_host(&mut self) -> bool {
        if !self.live_ipc { return false; }
        let state = read_state(StudioCommand::ReadState, 0);
        let backdrop = if state < 0 { -1 } else { read_state64(StudioCommand::ReadBackdropState, 0) };
        let split = if backdrop < 0 { -1 } else { read_state(StudioCommand::ReadSplitState, 0) };
        let shell = if split < 0 { -1 } else { read_state64(StudioCommand::ReadShellThemeState, 0) };
        let color_state = if shell < 0 { -1 } else { read_state64(StudioCommand::ReadColorState, 0) };

        let mut dirty = false;
        if state != self.last_polled_state || backdrop != self.last_polled_backdrop {
            self.last_polled_state = state;
            self.last_polled_backdrop = backdrop;
            self.apply_taskbar_snapshot(state, backdrop);
            dirty = true;
        }
        if split != self.last_polled_split {
            self.last_polled_split = split;
            self.apply_split_snapshot(split);
            dirty = true;
        }
        if shell != self.last_polled_shell || color_state != self.last_polled_color {
            self.last_polled_shell = shell;
            self.last_polled_color = color_state;
            self.apply_shell_snapshot(shell, color_state);
            dirty = true;
        }
        dirty
    }

    pub fn apply_taskbar_snapshot(&mut self, state: i32, backdrop: i64) {
        self.connected = state >= 0;
        if !self.connected { return; }
        self.repair_result = RepairResult::from_i32((state >> 24) & 0xFF);
        self.repairing = matches!(self.repair_result, RepairResult::Checking | RepairResult::Restarting);
        self.taskbar_available = (state & 4) != 0 && !self.repairing;
        self.compact = (state & 1) != 0;
        self.auto_hide = (state & 2) != 0;
        self.compact_unavailable = (state & 8) != 0;
        self.transparency_unavailable = (state & 16) != 0;
        self.taskbar_save_failed = (state & 32) != 0;
        if !matches!(self.dragging_slider, Some((SliderId::Radius, ..))) {
            self.radius = ((state >> 8) & 0xFF).clamp(0, 22);
        }
        if backdrop >= 0 {
            self.surface_colors[0] = ((backdrop >> 24) & 0xFFFFFF) as i32;
            self.recalculate_linked_colors();
            self.backdrop_status = match ((backdrop >> 6) & 7) as i32 {
                1 => BackdropStatus::Connecting,
                2 => BackdropStatus::Active,
                3 => BackdropStatus::WaitingForTaskbar,
                4 => BackdropStatus::Unavailable,
                _ => BackdropStatus::Inactive,
            };
            self.overlay_taskbar = (backdrop & 0x10000) != 0;
        }
    }

    pub fn apply_split_snapshot(&mut self, state: i32) {
        if state < 0 { return; }
        self.split_enabled = (state & 0x100) != 0;
        self.split_active = (state & 0x200) != 0;
        self.split_save_failed = (state & 0x400) != 0;
        if !matches!(self.dragging_slider, Some((SliderId::SplitWidth, ..))) {
            self.split_width = (state & 0xFF).clamp(MIN_LEFT_WIDTH, MAX_LEFT_WIDTH);
        }
    }

    pub fn apply_shell_snapshot(&mut self, state: i64, color_state: i64) {
        if state < 0 {
            self.connected = false;
            return;
        }
        self.connected = true;
        let editing = (state & SHELL_REPAIRING) == 0;
        self.repairing = !editing;
        self.theme_start = (state & 1) != 0;
        self.theme_explorer = (state & 2) != 0;
        self.theme_settings = (state & 4) != 0;
        self.explorer_high_contrast = (state & EXPLORER_HIGH_CONTRAST) != 0;
        self.shell_save_failed = (state & SHELL_SAVE_FAILED) != 0;
        self.explorer_count = (((state >> 16) & 63) as i32) - 2;
        self.linked_trans = ((state >> 40) & 0x3F) as i32;

        let drag_id = self.dragging_slider.map(|d| d.0);
        if drag_id != Some(SliderId::GeneralTrans) {
            self.general_trans = ((state >> 32) & 0xFF) as i32;
            if drag_id != Some(SliderId::TaskbarTrans) { self.taskbar_trans = ((state >> 48) & 0xFF) as i32; }
            if drag_id != Some(SliderId::StartTrans) { self.start_trans = ((state >> 8) & 0xFF) as i32; }
            if drag_id != Some(SliderId::ExplorerTrans) { self.explorer_trans = ((state >> 24) & 0xFF) as i32; }
            if drag_id != Some(SliderId::SettingsTrans) { self.settings_trans = ((state >> 56) & 0x7F) as i32; }
        }

        if color_state >= 0 {
            self.linked_colors = ((color_state >> 16) & 0x3F) as i32;
            if drag_id != Some(SliderId::StartTrans) && drag_id != Some(SliderId::GeneralTrans) {
                if drag_id != Some(SliderId::StartPinnedTrans) { self.start_pinned_trans = (color_state & 0xFF) as i32; }
                if drag_id != Some(SliderId::StartFoldersTrans) { self.start_folders_trans = ((color_state >> 8) & 0xFF) as i32; }
            }
            let ver = ((color_state >> 24) & 0x7FFF_FFFF) as i32;
            if ver != self.last_color_version && self.live_ipc {
                self.sync_color_slots_with(ver, |slot| read_state(StudioCommand::ReadColorSlot, slot));
            }
        }
    }

    /// Reads all 7 surface color slots and 6 palette swatches atomically. If any IPC call times out
    /// (`< 0`), `last_color_version` does not advance and `last_polled_color` resets so the next poll retries.
    pub fn sync_color_slots_with<F>(&mut self, ver: i32, mut read_slot: F) -> bool
    where
        F: FnMut(i32) -> i32,
    {
        let mut new_surfaces = self.surface_colors;
        let mut new_palette = self.palette_colors;
        for i in 0..7 {
            let v = read_slot(i as i32);
            if v < 0 {
                self.last_polled_color = i64::MIN;
                return false;
            }
            new_surfaces[i] = v & 0xFFFFFF;
        }
        for i in 0..6 {
            let v = read_slot(10 + i as i32);
            if v < 0 {
                self.last_polled_color = i64::MIN;
                return false;
            }
            new_palette[i] = v & 0xFFFFFF;
        }
        self.surface_colors = new_surfaces;
        self.palette_colors = new_palette;
        self.last_color_version = ver;
        true
    }

    pub fn flush_pending_slider(&mut self) {
        if let Some((cmd, val)) = self.pending_slider_cmd.take() {
            self.send(cmd, val);
        }
    }

    pub fn cancel_slider_drag(&mut self, hwnd: HWND) -> bool {
        if self.dragging_slider.take().is_some() {
            if !hwnd.is_null() {
                unsafe { KillTimer(hwnd, SLIDER_FLUSH_TIMER_ID); }
            }
            self.flush_pending_slider();
            return true;
        }
        false
    }

    pub fn should_destroy_on_minimize(&self) -> bool {
        !self.cleaner_busy
    }

    pub fn join_cleaner_worker(&mut self) {
        if let Some(handle) = self.cleaner_worker.take() {
            let _ = handle.join();
        }
    }

    fn push_hit(&mut self, id: HitId, rect: RectF, enabled: bool, min: i32, max: i32) {
        let clipped = if let Some(clip) = self.body_clip {
            let left = rect.left.max(clip.left);
            let top = rect.top.max(clip.top);
            let right = rect.right.min(clip.right);
            let bottom = rect.bottom.min(clip.bottom);
            if right <= left || bottom <= top {
                return;
            }
            RectF { left, top, right, bottom }
        } else {
            rect
        };
        self.hits.push(HitRegion { id, rect: clipped, enabled, min, max });
    }

    fn preview_color_for(&self, surface: i32, general_preview: i32, surface_draft: Option<(i32, i32)>) -> i32 {
        if let Some((editing, rgb)) = surface_draft {
            if editing == surface { return rgb; }
        }
        let slot = slot_from_surface(surface);
        if (self.linked_colors & surface) == 0 { return self.surface_colors[slot]; }
        if follows_start(surface) {
            return SurfaceColors::default_start_panel_rgb(
                self.preview_color_for(SURFACE_START, general_preview, surface_draft),
            );
        }
        general_preview
    }

    fn editing_surface(&self) -> Option<i32> {
        match self.popup {
            PopupMode::Surface(s, _) => Some(s),
            _ => None,
        }
    }

    fn slider_value(&self, id: SliderId) -> i32 {
        match id {
            SliderId::GeneralTrans => self.general_trans,
            SliderId::TaskbarTrans => self.taskbar_trans,
            SliderId::ExplorerTrans => self.explorer_trans,
            SliderId::StartTrans => self.start_trans,
            SliderId::StartPinnedTrans => self.start_pinned_trans,
            SliderId::StartFoldersTrans => self.start_folders_trans,
            SliderId::SettingsTrans => self.settings_trans,
            SliderId::Radius => self.radius,
            SliderId::SplitWidth => self.split_width,
            SliderId::PopupRed => self.popup_rgb().r as i32,
            SliderId::PopupGreen => self.popup_rgb().g as i32,
            SliderId::PopupBlue => self.popup_rgb().b as i32,
        }
    }

    fn popup_rgb(&self) -> RgbColor {
        match self.popup {
            PopupMode::General(_) => RgbColor::try_parse(&self.hex_text)
                .unwrap_or_else(|| RgbColor::from_rgb(self.surface_colors[0])),
            PopupMode::Surface(s, _) => RgbColor::try_parse(&self.surface_hex_text)
                .unwrap_or_else(|| RgbColor::from_rgb(self.surface_colors[slot_from_surface(s)])),
            PopupMode::None => RgbColor::from_rgb(self.surface_colors[0]),
        }
    }

    fn set_slider_value(&mut self, id: SliderId, val: i32, hwnd: HWND, live_drag: bool) {
        let mut cmd: Option<(StudioCommand, i32)> = None;
        match id {
            SliderId::GeneralTrans => {
                self.general_trans = val.clamp(0, 100);
                self.sync_linked_trans();
                cmd = Some((StudioCommand::SetGeneralTransparency, self.general_trans));
            }
            SliderId::TaskbarTrans => {
                self.taskbar_trans = val.clamp(0, 100);
                cmd = Some((StudioCommand::SetTransparency, self.taskbar_trans));
            }
            SliderId::ExplorerTrans => {
                self.explorer_trans = val.clamp(0, 100);
                cmd = Some((StudioCommand::SetExplorerTransparency, self.explorer_trans));
            }
            SliderId::StartTrans => {
                self.start_trans = val.clamp(0, 100);
                self.sync_linked_trans();
                cmd = Some((StudioCommand::SetStartTransparency, self.start_trans));
            }
            SliderId::StartPinnedTrans => {
                self.start_pinned_trans = val.clamp(0, 100);
                cmd = Some((StudioCommand::SetStartPinnedTransparency, self.start_pinned_trans));
            }
            SliderId::StartFoldersTrans => {
                self.start_folders_trans = val.clamp(0, 100);
                cmd = Some((StudioCommand::SetStartFoldersTransparency, self.start_folders_trans));
            }
            SliderId::SettingsTrans => {
                self.settings_trans = val.clamp(0, 100);
                cmd = Some((StudioCommand::SetSettingsTransparency, self.settings_trans));
            }
            SliderId::Radius => {
                self.radius = val.clamp(0, 22);
                cmd = Some((StudioCommand::SetRadius, self.radius));
            }
            SliderId::SplitWidth => {
                self.split_width = val.clamp(MIN_LEFT_WIDTH, MAX_LEFT_WIDTH);
                cmd = Some((StudioCommand::SetSplitWidth, self.split_width));
            }
            SliderId::PopupRed | SliderId::PopupGreen | SliderId::PopupBlue => {
                let mut c = self.popup_rgb();
                let b = val.clamp(0, 255) as u8;
                match id {
                    SliderId::PopupRed => c.r = b,
                    SliderId::PopupGreen => c.g = b,
                    _ => c.b = b,
                }
                match self.popup {
                    PopupMode::General(_) => self.hex_text = c.to_hex(),
                    PopupMode::Surface(_, _) => self.surface_hex_text = c.to_hex(),
                    PopupMode::None => {}
                }
            }
        }
        if let Some((c, v)) = cmd {
            if live_drag && !hwnd.is_null() {
                let arm = self.pending_slider_cmd.is_none();
                self.pending_slider_cmd = Some((c, v));
                if arm { unsafe { SetTimer(hwnd, SLIDER_FLUSH_TIMER_ID, 33, null()); } }
            } else {
                self.pending_slider_cmd = None;
                self.send(c, v);
            }
        }
    }

    fn commit_surface_color(&mut self, surface: i32, rgb: i32, close_popup: bool) {
        if surface == 0 { return; }
        let slot = slot_from_surface(surface) as i32;
        if !self.send(StudioCommand::SetSurfaceColor, (slot << 24) | (rgb & 0xFFFFFF)) { return; }
        self.linked_colors &= !surface;
        self.surface_colors[slot as usize] = rgb & 0xFFFFFF;
        self.recalculate_linked_colors();
        self.last_polled_color = i64::MIN;
        self.last_color_version = -1;
        if close_popup { self.popup = PopupMode::None; self.focus = TextFocus::None; }
        self.set_status(format!("{} color set to {}.", surface_title(surface), hex_of(rgb)), false);
    }

    fn apply_general_theme(&mut self) {
        let Some(accent) = RgbColor::try_parse(&self.hex_text) else { return; };
        if self.live_ipc {
            if let Err(e) = self.theme_store.apply(accent) {
                self.set_status(e, true);
                return;
            }
            ThemeStore::refresh_desktop();
        }
        let rgb = accent.to_rgb();
        self.send(StudioCommand::SetSurfaceColor, rgb);
        self.surface_colors[0] = rgb;
        self.recalculate_linked_colors();
        self.last_color_version = -1;
        self.last_polled_color = i64::MIN;
        self.popup = PopupMode::None;
        if self.live_ipc { self.read_theme(); }
        self.set_status("Color saved. New colors are added to your palette automatically.", false);
    }

    fn undo_general_theme(&mut self) {
        if self.live_ipc {
            if let Err(e) = self.theme_store.undo() {
                self.set_status(e, true);
                return;
            }
            ThemeStore::refresh_desktop();
        }
        self.send(StudioCommand::RefreshBackdropTint, 0);
        self.last_color_version = -1;
        self.last_polled_color = i64::MIN;
        if self.live_ipc { self.read_theme(); }
        self.set_status("Previous Windows colors restored. Sign out and back in if the old tint is still visible.", false);
    }

    pub fn paint(&mut self, d2d: &mut D2dContext) {
        let prev_scroll = self.scroll_y;
        self.paint_pass(d2d);
        if (self.scroll_y - prev_scroll).abs() > 0.5 {
            // Content shrank while scrolled down; repaint immediately at the clamped offset
            // so the user never sees a blank frame or stale off-screen hit regions.
            self.paint_pass(d2d);
        }
    }

    fn paint_pass(&mut self, d2d: &mut D2dContext) {
        self.hits.clear();
        self.body_clip = None;
        let w = self.client_w;
        let h = self.client_h;
        let editing = self.connected && !self.repairing;

        d2d.clear(C_BG);

        // --- Header (pinned top) ---
        let pad = 22.0f32;
        self.icon_rect = RectF::new(pad, 14.0, 36.0, 36.0);
        d2d.draw_text("Taskbar Studio", RectF::new(pad + 48.0, 14.0, 320.0, 36.0), 24.0, true, false, AlignH::Left, true, false, C_INK);

        // --- Footer (pinned bottom) ---
        let footer_h = 46.0f32;
        let footer_y = h - footer_h;
        let exit_btn = RectF::new(w - pad - 96.0, footer_y + 6.0, 96.0, 32.0);
        self.draw_button(d2d, exit_btn, "Exit app", false, !self.repairing, HitId::ExitAppBtn);

        let startup_rc = RectF::new(exit_btn.left - 174.0, footer_y + 10.0, 160.0, 24.0);
        self.draw_checkbox(d2d, startup_rc, "Launch at sign-in", self.launch_at_sign_in, true, false, HitId::Check(CheckId::LaunchAtSignIn));

        if !self.status_text.is_empty() {
            d2d.draw_text(
                &self.status_text,
                RectF::new(pad, footer_y + 6.0, (startup_rc.left - pad - 12.0).max(40.0), 34.0),
                12.5, false, false, AlignH::Left, true, true,
                if self.status_error { C_ERROR } else { C_MUTED },
            );
        }

        // --- Scrollable body clip ---
        let body_top = 60.0f32;
        let body_bottom = footer_y - 4.0;
        let body_h = (body_bottom - body_top).max(100.0);
        let cw = w - pad * 2.0;

        let clip_rect = RectF::new(0.0, body_top, w, body_h);
        d2d.push_clip(clip_rect);
        self.body_clip = Some(clip_rect);
        let mut y = body_top - self.scroll_y;

        // --- Preview Card (hidden on Processes tab so the process list gets full room) ---
        if self.tab != 5 {
            y = self.paint_preview_card(d2d, pad, y, cw);
            y += 12.0;
        }

        // --- 6-Tab Bar ---
        y = self.paint_tabs(d2d, pad, y, cw);
        y += 12.0;

        // --- Active Tab Card ---
        y = match self.tab {
            0 => self.paint_general_tab(d2d, pad, y, cw, editing),
            1 => self.paint_taskbar_tab(d2d, pad, y, cw, editing),
            2 => self.paint_explorer_tab(d2d, pad, y, cw, editing),
            3 => self.paint_start_tab(d2d, pad, y, cw, editing),
            4 => self.paint_settings_tab(d2d, pad, y, cw, editing),
            _ => self.paint_processes_tab(d2d, pad, y, cw),
        };

        let content_total = (y + self.scroll_y) - body_top + 8.0;
        self.max_scroll_y = (content_total - body_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y);
        self.body_clip = None;
        d2d.pop_clip();

        // --- Floating Color Popup (always on top, never expands layout below viewport!) ---
        match self.popup {
            PopupMode::General(anchor) => self.paint_color_popup(d2d, anchor, None),
            PopupMode::Surface(surface, anchor) => self.paint_color_popup(d2d, anchor, Some(surface)),
            PopupMode::None => {}
        }
    }

    fn paint_preview_card(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32) -> f32 {
        let general_parsed = RgbColor::try_parse(&self.hex_text);
        let general_preview = general_parsed.map_or(self.surface_colors[0], |c| c.to_rgb());
        let surface_draft = self.editing_surface().and_then(|s| {
            RgbColor::try_parse(&self.surface_hex_text).map(|c| (s, c.to_rgb()))
        });

        let bar_rgb = self.preview_color_for(SURFACE_TASKBAR, general_preview, surface_draft);
        let exp_rgb = self.preview_color_for(SURFACE_EXPLORER, general_preview, surface_draft);
        let start_rgb = self.preview_color_for(SURFACE_START, general_preview, surface_draft);
        let pinned_rgb = self.preview_color_for(SURFACE_START_PINNED, general_preview, surface_draft);
        let folders_rgb = self.preview_color_for(SURFACE_START_FOLDERS, general_preview, surface_draft);
        let settings_rgb = self.preview_color_for(SURFACE_SETTINGS, general_preview, surface_draft);

        let general_dirty = general_parsed.is_some() && general_preview != self.surface_colors[0];
        let surface_dirty = surface_draft.map_or(false, |(s, rgb)| rgb != self.surface_colors[slot_from_surface(s)]);
        let show_caption = general_dirty || surface_dirty;

        let card_h = if show_caption { 234.0 } else { 212.0 };
        let card = RectF::new(x, y, cw, card_h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 16.0;
        let iw = cw - 32.0;
        let iy = y + 12.0;
        d2d.draw_text("Preview", RectF::new(ix, iy, 120.0, 24.0), 18.0, true, false, AlignH::Left, true, false, C_INK);

        let (badge_title, badge_rgb) = match self.tab {
            1 => ("Taskbar", self.surface_colors[1]),
            2 => ("File Explorer", self.surface_colors[2]),
            3 => ("Start menu", self.surface_colors[3]),
            4 => ("Windows Settings", self.surface_colors[6]),
            _ => ("Windows accent", self.surface_colors[0]),
        };
        let badge_hex = hex_of(badge_rgb);
        d2d.draw_text(&badge_hex, RectF::new(ix + iw - 66.0, iy, 66.0, 24.0), 13.0, false, true, AlignH::Right, true, false, C_INK);
        let dot = RectF::new(ix + iw - 85.0, iy + 5.5, 13.0, 13.0);
        d2d.fill_rounded_rect(dot, 3.5, ColorF::rgb(badge_rgb as u32));
        d2d.stroke_rounded_rect(dot, 3.5, 1.0, ColorF::argb(0x77FFFFFF));
        d2d.draw_text(badge_title, RectF::new(ix + iw - 245.0, iy, 152.0, 24.0), 13.0, false, false, AlignH::Right, true, false, C_MUTED);

        // Wallpaper canvas
        let stage = RectF::new(ix, iy + 32.0, iw, 156.0);
        d2d.fill_rounded_gradient_3(stage, 12.0, ColorF::rgb(0x371224), ColorF::rgb(0x1B1029), 0.52, ColorF::rgb(0x453078));
        d2d.push_clip(stage);

        let neutral = ColorF::rgb(0x201F24);
        if self.tab == 2 {
            // File Explorer preview
            let er = RectF::new(stage.left + 56.0, stage.top + 12.0, stage.width() - 112.0, stage.height() - 46.0);
            let ef_bg = if self.theme_explorer { ColorF::glass(exp_rgb, self.explorer_trans) } else { neutral };
            d2d.fill_rounded_rect(er, 8.0, ef_bg);
            d2d.stroke_rounded_rect(er, 8.0, 1.0, ColorF::argb(0x28FFFFFF));
            // Caption glyphs
            let gx = er.right - 44.0;
            let gy = er.top + 8.0;
            d2d.draw_line(gx, gy + 3.0, gx + 6.0, gy + 3.0, 1.0, ColorF::argb(0xC9FFFFFF));
            d2d.stroke_rounded_rect(RectF::new(gx + 14.0, gy, 6.0, 6.0), 0.5, 1.0, ColorF::argb(0xC9FFFFFF));
            d2d.draw_line(gx + 27.0, gy, gx + 33.0, gy + 6.0, 1.0, ColorF::argb(0xC9FFFFFF));
            d2d.draw_line(gx + 27.0, gy + 6.0, gx + 33.0, gy, 1.0, ColorF::argb(0xC9FFFFFF));

            let panes = RectF::new(er.left, er.top + 21.0, er.width(), er.height() - 21.0);
            let shade = (((100 - self.explorer_trans) * 255 + 50) / 100).min(128) as u8;
            let p_bg = if self.theme_explorer { ColorF::rgba(0, 0, 0, shade) } else { neutral };
            d2d.fill_rounded_rect(panes, 6.0, p_bg);
            let nav_w = panes.width() * 0.32;
            d2d.draw_line(panes.left + nav_w, panes.top, panes.left + nav_w, panes.bottom, 1.0, ColorF::argb(0x30FFFFFF));
            for (idx, trim) in [(0, 0.0f32), (1, 10.0), (2, 4.0), (3, 14.0)] {
                let ly = panes.top + 12.0 + idx as f32 * 14.0;
                let a = if idx == 0 { 0xBFFFFFFF } else { 0x70FFFFFF };
                d2d.fill_rounded_rect(RectF::new(panes.left + 10.0, ly, nav_w - 20.0 - trim, 4.0), 2.0, ColorF::argb(a));
            }
            for (idx, name) in ["Desktop", "Documents", "Pictures"].iter().enumerate() {
                let fy = panes.top + 9.0 + idx as f32 * 19.0;
                let fx = panes.left + nav_w + 12.0;
                d2d.fill_rounded_rect(RectF::new(fx, fy + 2.0, 14.0, 10.0), 2.0, ColorF::rgb(0xFFCB61));
                d2d.draw_text(name, RectF::new(fx + 21.0, fy - 1.0, 120.0, 16.0), 11.0, false, false, AlignH::Left, true, false, ColorF::rgb(0xFFFFFF));
            }
        } else if self.tab == 4 {
            // Windows Settings preview
            let sr = RectF::new(stage.left + 56.0, stage.top + 12.0, stage.width() - 112.0, stage.height() - 46.0);
            let s_bg = if self.theme_settings { ColorF::glass(settings_rgb, self.settings_trans) } else { neutral };
            d2d.fill_rounded_rect(sr, 8.0, s_bg);
            d2d.stroke_rounded_rect(sr, 8.0, 1.0, ColorF::argb(0x30FFFFFF));
            let nav_w = sr.width() * 0.30;
            d2d.draw_text("Settings", RectF::new(sr.left + 12.0, sr.top + 8.0, nav_w, 16.0), 11.0, true, false, AlignH::Left, true, false, ColorF::rgb(0xFFFFFF));
            d2d.fill_rounded_rect(RectF::new(sr.left + 12.0, sr.top + 28.0, nav_w - 18.0, 10.0), 3.0, ColorF::argb(0x36FFFFFF));
            for (i, trim) in [(0, 14.0f32), (1, 8.0), (2, 18.0)] {
                d2d.fill_rounded_rect(RectF::new(sr.left + 14.0, sr.top + 46.0 + i as f32 * 13.0, nav_w - 22.0 - trim, 4.0), 2.0, ColorF::argb(0x65FFFFFF));
            }
            let cx = sr.left + nav_w + 12.0;
            let col_w = sr.right - cx - 12.0;
            for (i, (lw, toggle_col)) in [(88.0f32, Some(C_FOCUS)), (68.0, Some(ColorF::argb(0x55FFFFFF))), (104.0, None)].iter().enumerate() {
                let ry = sr.top + 12.0 + i as f32 * 28.0;
                d2d.fill_rounded_rect(RectF::new(cx, ry, col_w, 22.0), 5.0, ColorF::argb(0x22FFFFFF));
                d2d.fill_rounded_rect(RectF::new(cx + 8.0, ry + 9.0, *lw, 4.0), 2.0, ColorF::argb(0xC0FFFFFF));
                if let Some(tc) = toggle_col {
                    d2d.fill_rounded_rect(RectF::new(cx + col_w - 28.0, ry + 6.0, 20.0, 10.0), 5.0, *tc);
                }
            }
        } else {
            // Start menu preview
            let mw = 188.0f32;
            let mh = 114.0f32;
            let mx = stage.left + (stage.width() - mw) * 0.5;
            let my = stage.bottom - 30.0 - mh;
            let menu = RectF::new(mx, my, mw, mh);
            let m_bg = if self.theme_start { ColorF::glass(start_rgb, self.start_trans) } else { neutral };
            d2d.fill_rounded_rect(menu, 10.0, m_bg);
            d2d.stroke_rounded_rect(menu, 10.0, 1.0, ColorF::argb(0x38FFFFFF));
            d2d.fill_rounded_rect(RectF::new(mx + 12.0, my + 8.0, mw - 24.0, 8.0), 4.0, ColorF::argb(0x40000000));

            let pin = RectF::new(mx + 10.0, my + 23.0, mw - 20.0, 44.0);
            let p_bg = if self.theme_start { ColorF::glass(pinned_rgb, self.start_pinned_trans) } else { neutral };
            d2d.fill_rounded_rect(pin, 6.0, p_bg);
            d2d.draw_text("Pinned", RectF::new(pin.left + 10.0, pin.top + 3.0, 80.0, 16.0), 11.0, true, false, AlignH::Left, true, false, ColorF::rgb(0xFFFFFF));
            let icons = [0x90B9FFu32, 0xF8CE68, 0xE4DBFF, 0xE07198, 0x94D8BD];
            for (i, &col) in icons.iter().enumerate() {
                d2d.fill_rounded_rect(RectF::new(pin.left + 14.0 + i as f32 * 30.0, pin.top + 24.0, 12.0, 12.0), 3.0, ColorF::rgb(col));
            }
            d2d.fill_rounded_rect(RectF::new(mx + 15.0, my + 78.0, 77.0, 4.0), 2.0, ColorF::argb(0x96FFFFFF));
            d2d.fill_rounded_rect(RectF::new(mx + 15.0, my + 88.0, 50.0, 4.0), 2.0, ColorF::argb(0x66FFFFFF));

            if self.tab == 3 {
                let fld = RectF::new(menu.right - 28.0, menu.bottom - 72.0, 74.0, 64.0);
                let f_bg = if self.theme_start { ColorF::glass(folders_rgb, self.start_folders_trans) } else { ColorF::rgb(0x28262D) };
                d2d.fill_rounded_rect(fld, 8.0, f_bg);
                d2d.stroke_rounded_rect(fld, 8.0, 1.0, ColorF::argb(0x48FFFFFF));
                d2d.draw_text("Folder", RectF::new(fld.left + 8.0, fld.top + 4.0, 58.0, 14.0), 10.0, true, false, AlignH::Left, true, false, ColorF::rgb(0xFFFFFF));
                let f_icons = [(0, 0, 0x90B9FFu32), (1, 0, 0xF8CE68), (0, 1, 0xE07198), (1, 1, 0x94D8BD)];
                for (cx, cy, col) in f_icons {
                    d2d.fill_rounded_rect(RectF::new(fld.left + 21.0 + cx as f32 * 18.0, fld.top + 23.0 + cy as f32 * 17.0, 12.0, 12.0), 3.0, ColorF::rgb(col));
                }
            }
        }

        // Bottom Taskbar strip inside preview (shrinks to a rounded pill when Compact is active)
        let custom_bar = (self.linked_colors & SURFACE_TASKBAR) == 0 || surface_draft.map_or(false, |(s, _)| s == SURFACE_TASKBAR);
        let bar_col = if self.taskbar_trans == 0 && !custom_bar { neutral } else { ColorF::glass(bar_rgb, self.taskbar_trans) };
        let bar_rc = if self.compact {
            let pw = 132.0f32;
            let r = (self.radius as f32 * 0.5).clamp(0.0, 11.0);
            let rc = RectF::new(stage.left + (stage.width() - pw) * 0.5, stage.bottom - 24.0, pw, 22.0);
            d2d.fill_rounded_rect(rc, r, bar_col);
            d2d.stroke_rounded_rect(rc, r, 1.0, ColorF::rgba(255, 255, 255, (74.0 * bar_col.a) as u8));
            rc
        } else {
            let rc = RectF::new(stage.left, stage.bottom - 26.0, stage.width(), 26.0);
            d2d.fill_rect(rc, bar_col);
            d2d.fill_rect(RectF::new(rc.left, rc.top, rc.width(), 1.0), ColorF::rgba(255, 255, 255, (74.0 * bar_col.a) as u8));
            rc
        };

        let lum = 0.2126 * bar_col.r + 0.7152 * bar_col.g + 0.0722 * bar_col.b;
        let logo_col = if lum * bar_col.a > 0.35 { ColorF::rgb(0x000000) } else { ColorF::rgb(0xFFFFFF) };
        let mid_x = stage.left + stage.width() * 0.5 - 32.0;
        let mid_y = bar_rc.top + (bar_rc.height() - 10.0) * 0.5;
        for (dx, dy) in [(0.0, 0.0), (5.0, 0.0), (0.0, 5.0), (5.0, 5.0)] {
            d2d.fill_rect(RectF::new(mid_x + dx, mid_y + dy, 4.0, 4.0), logo_col);
        }
        for (i, col) in [0xDF2B68u32, 0x8D6BE6, 0xF2EEF2].iter().enumerate() {
            d2d.fill_rounded_rect(RectF::new(mid_x + 18.0 + i as f32 * 18.0, mid_y, 10.0, 10.0), 2.5, ColorF::rgb(*col));
        }

        d2d.pop_clip();

        if show_caption {
            d2d.draw_text("Apply color to save the preview.", RectF::new(ix, stage.bottom + 8.0, iw, 18.0), 13.0, false, false, AlignH::Left, true, false, C_MUTED);
        }
        card.bottom
    }

    fn paint_tabs(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32) -> f32 {
        let th = 48.0f32;
        let tw = cw / 6.0;
        d2d.fill_rect(RectF::new(x, y + th - 1.0, cw, 1.0), C_LINE);

        let start_pinned_custom = (self.linked_trans & SURFACE_START_PINNED) == 0 && self.start_pinned_trans != 0;
        let start_folders_custom = (self.linked_trans & SURFACE_START_FOLDERS) == 0 && self.start_folders_trans != 0;
        let start_all_linked = (self.linked_trans & SURFACE_START) != 0
            && !start_pinned_custom && !start_folders_custom
            && (self.linked_colors & (SURFACE_START | SURFACE_START_PINNED | SURFACE_START_FOLDERS))
                == (SURFACE_START | SURFACE_START_PINNED | SURFACE_START_FOLDERS);

        let proc_sub = if self.cleaner_loaded {
            let sel_mb: u32 = self.cleaner_targets.iter().filter(|t| t.selected && t.is_running()).map(|t| t.memory_mb).sum();
            let paused_n: usize = self.cleaner_targets.iter().map(|t| t.paused_services.len()).sum();
            if sel_mb > 0 { format!("{} MB", sel_mb) }
            else if paused_n > 0 { format!("{} paused", paused_n) }
            else { "Clean".into() }
        } else {
            "Cleaner".into()
        };

        let tabs: [(&str, Option<i32>, Option<bool>, String); 6] = [
            ("General", Some(self.surface_colors[0]), None, format!("{}%", self.general_trans)),
            (
                "Taskbar",
                Some(self.surface_colors[1]),
                Some((self.linked_trans & SURFACE_TASKBAR) != 0 && (self.linked_colors & SURFACE_TASKBAR) != 0),
                format!("{}%", self.taskbar_trans),
            ),
            (
                "File Explorer",
                Some(self.surface_colors[2]),
                Some((self.linked_trans & SURFACE_EXPLORER) != 0 && (self.linked_colors & SURFACE_EXPLORER) != 0),
                if self.theme_explorer { format!("{}%", self.explorer_trans) } else { "Off".into() },
            ),
            (
                "Start menu",
                Some(self.surface_colors[3]),
                Some(start_all_linked),
                if self.theme_start { format!("{}%", self.start_trans) } else { "Off".into() },
            ),
            (
                "Settings",
                Some(self.surface_colors[6]),
                Some((self.linked_trans & SURFACE_SETTINGS) != 0 && (self.linked_colors & SURFACE_SETTINGS) != 0),
                if self.theme_settings { format!("{}%", self.settings_trans) } else { "Off".into() },
            ),
            ("Processes", None, None, proc_sub),
        ];

        for (i, (label, rgb_opt, link_state, sub)) in tabs.iter().enumerate() {
            let tr = RectF::new(x + i as f32 * tw, y, tw, th);
            let selected = self.tab == i;
            let hovered = self.hovered == Some(HitId::Tab(i));
            if selected {
                d2d.fill_rounded_rect(RectF::new(tr.left, tr.top, tr.width(), tr.height() - 1.0), 8.0, C_TAB_ACTIVE);
                d2d.fill_rect(RectF::new(tr.left, tr.bottom - 2.0, tr.width(), 2.0), C_FOCUS);
            } else if hovered {
                d2d.fill_rounded_rect(RectF::new(tr.left, tr.top, tr.width(), tr.height() - 1.0), 8.0, C_TAB_HOVER);
            }
            let title_col = if selected || hovered { C_INK } else { ColorF::rgb(0xB1ABB9) };
            d2d.draw_text(label, RectF::new(tr.left, tr.top + 4.0, tr.width(), 20.0), 13.5, selected, false, AlignH::Center, true, false, title_col);

            let sub_col = match link_state {
                Some(false) => C_CUSTOM,
                _ => C_MUTED,
            };
            let cx = tr.left + tr.width() * 0.5;
            let sub_y = tr.top + 26.0;
            if let Some(rgb) = rgb_opt {
                let has_chain = link_state.is_some();
                let group_w = 13.0 + if has_chain { 18.0 } else { 0.0 } + (sub.len() as f32 * 7.2);
                let mut gx = cx - group_w * 0.5;
                let dot = RectF::new(gx, sub_y + 4.0, 9.0, 9.0);
                d2d.fill_rounded_rect(dot, 2.5, ColorF::rgb(*rgb as u32));
                d2d.stroke_rounded_rect(dot, 2.5, 1.0, ColorF::argb(0x55FFFFFF));
                gx += 13.0;
                if let Some(linked) = link_state {
                    d2d.draw_chain_icon(gx + 6.5, sub_y + 8.5, 13.0, *linked, 1.4, sub_col);
                    gx += 18.0;
                }
                d2d.draw_text(sub, RectF::new(gx, sub_y, 50.0, 17.0), 12.0, false, false, AlignH::Left, true, false, sub_col);
            } else {
                d2d.draw_text(sub, RectF::new(tr.left, sub_y, tr.width(), 17.0), 12.0, false, false, AlignH::Center, true, false, sub_col);
            }
            self.push_hit(HitId::Tab(i), tr, true, 0, 0);
        }
        y + th
    }

    fn paint_general_tab(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32, editing: bool) -> f32 {
        let mut h = 296.0 + if self.split_enabled { 58.0 } else { 0.0 };
        let split_msg = self.split_status_message();
        if !split_msg.is_empty() { h += 24.0; }
        let card = RectF::new(x, y, cw, h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 18.0;
        let iw = cw - 36.0;
        let mut cy = y + 16.0;

        d2d.draw_text("Color", RectF::new(ix, cy, 200.0, 24.0), 18.0, true, false, AlignH::Left, true, false, C_INK);
        cy += 26.0;
        d2d.draw_text(
            "Sets the Windows dark accent and every linked surface. Applied custom colors enter the palette by replacing the least recently used free swatch.",
            RectF::new(ix, cy, iw, 34.0), 13.0, false, false, AlignH::Left, false, true, C_MUTED,
        );
        cy += 40.0;

        // 6 General swatches
        for i in 0..6 {
            let sr = RectF::new(ix + i as f32 * 37.0, cy, 31.0, 28.0);
            let col = self.palette_colors[i];
            d2d.fill_rounded_rect(sr, 7.0, ColorF::rgb(col as u32));
            let is_hov = self.hovered == Some(HitId::GeneralSwatch(i));
            let border = if is_hov { C_FOCUS } else { ColorF::argb(0x45FFFFFF) };
            d2d.stroke_rounded_rect(sr, 7.0, if is_hov { 1.8 } else { 1.0 }, border);
            self.push_hit(HitId::GeneralSwatch(i), sr, true, 0, 0);
        }
        cy += 38.0;

        // Hex row + buttons
        d2d.draw_text("Hex", RectF::new(ix, cy, 32.0, 32.0), 14.0, false, false, AlignH::Left, true, false, C_INK);
        let hex_rc = RectF::new(ix + 36.0, cy, 94.0, 32.0);
        let hex_text = self.hex_text.clone();
        let valid_hex = RgbColor::try_parse(&hex_text).is_some();
        self.draw_textbox(d2d, hex_rc, &hex_text, valid_hex, self.focus == TextFocus::GeneralHex, HitId::GeneralHexBox);

        let pick_rc = RectF::new(hex_rc.right + 10.0, cy, 118.0, 32.0);
        self.draw_button(d2d, pick_rc, "Choose color", false, true, HitId::PickColorBtn);

        let apply_rc = RectF::new(pick_rc.right + 10.0, cy, 110.0, 32.0);
        self.draw_button(d2d, apply_rc, "Apply color", true, valid_hex, HitId::ApplyBtn);

        let undo_rc = RectF::new(apply_rc.right + 10.0, cy, 66.0, 32.0);
        self.draw_button(d2d, undo_rc, "Undo", false, self.has_backup, HitId::UndoBtn);
        cy += 44.0;

        d2d.fill_rect(RectF::new(ix, cy, iw, 1.0), C_DIVIDER);
        cy += 12.0;

        // Master Transparency slider
        d2d.draw_text("Transparency", RectF::new(ix, cy, 104.0, 28.0), 14.0, false, false, AlignH::Left, true, false, C_INK);
        let s_rc = RectF::new(ix + 108.0, cy + 3.0, iw - 158.0, 22.0);
        self.draw_slider(d2d, s_rc, self.general_trans, 0, 100, editing, C_FOCUS, SliderId::GeneralTrans);
        d2d.draw_text(&format!("{}%", self.general_trans), RectF::new(ix + iw - 46.0, cy, 46.0, 28.0), 14.0, false, false, AlignH::Right, true, false, C_INK);
        cy += 38.0;

        d2d.fill_rect(RectF::new(ix, cy, iw, 1.0), C_DIVIDER);
        cy += 12.0;

        // Window split
        d2d.draw_text("Window split", RectF::new(ix, cy, 200.0, 24.0), 18.0, true, false, AlignH::Left, true, false, C_INK);
        cy += 30.0;
        self.draw_checkbox(d2d, RectF::new(ix, cy, 280.0, 24.0), "Enable window split shortcuts", self.split_enabled, self.connected, false, HitId::Check(CheckId::SplitShortcuts));
        cy += 28.0;

        if self.split_enabled {
            d2d.draw_text("Press Ctrl+Alt+Shift+Left or Right to place the active window in a column.", RectF::new(ix, cy, iw, 20.0), 13.0, false, false, AlignH::Left, true, false, C_MUTED);
            cy += 24.0;
            d2d.draw_text("Left width", RectF::new(ix, cy, 80.0, 26.0), 14.0, false, false, AlignH::Left, true, false, C_INK);
            let sw_rc = RectF::new(ix + 84.0, cy + 2.0, iw - 172.0, 22.0);
            self.draw_slider(d2d, sw_rc, self.split_width, MIN_LEFT_WIDTH, MAX_LEFT_WIDTH, self.connected, C_FOCUS, SliderId::SplitWidth);
            d2d.draw_text(&format!("{}% / {}%", self.split_width, 100 - self.split_width), RectF::new(ix + iw - 82.0, cy, 82.0, 26.0), 13.5, false, false, AlignH::Right, true, false, C_MUTED);
            cy += 30.0;
        }

        if !split_msg.is_empty() {
            d2d.draw_text(split_msg, RectF::new(ix, cy, iw, 20.0), 13.0, false, false, AlignH::Left, true, false, C_MUTED);
        }

        card.bottom
    }

    fn paint_taskbar_tab(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32, editing: bool) -> f32 {
        let tb_avail = editing && self.taskbar_available;
        let tb_status = self.taskbar_status_message();
        let show_repair = self.repairing || self.auto_hide;
        let rep_msg = self.repair_result.message();
        let iw = cw - 36.0;
        let wrap_checks = iw < 596.0;

        let mut h = 194.0;
        if wrap_checks { h += 30.0; }
        if !tb_status.0.is_empty() { h += 24.0; }
        if show_repair { h += 40.0; }
        if !rep_msg.is_empty() { h += 24.0; }
        if self.compact { h += 36.0; }
        if self.compact_unavailable { h += 24.0; }

        let card = RectF::new(x, y, cw, h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 18.0;
        let mut cy = y + 16.0;

        d2d.draw_text("Windows taskbar", RectF::new(ix, cy, 220.0, 24.0), 18.0, true, false, AlignH::Left, true, false, C_INK);
        cy += 32.0;
        cy = self.paint_surface_controls(d2d, ix, cy, iw, SURFACE_TASKBAR, SliderId::TaskbarTrans, self.taskbar_trans, tb_avail);

        if !tb_status.0.is_empty() {
            d2d.draw_text(tb_status.0, RectF::new(ix, cy + 2.0, iw, 22.0), 13.0, false, false, AlignH::Left, true, true, if tb_status.1 { C_ERROR } else { C_MUTED });
            cy += 24.0;
        }
        cy += 8.0;
        d2d.fill_rect(RectF::new(ix, cy, iw, 1.0), C_DIVIDER);
        cy += 14.0;

        // Taskbar checkboxes row (wrap Auto-hide onto a second line at narrow MinWidth)
        let c1 = RectF::new(ix, cy, 166.0, 24.0);
        let c2 = RectF::new(c1.right + 16.0, cy, 278.0, 24.0);
        self.draw_checkbox(d2d, c1, "Compact taskbar", self.compact, editing, true, HitId::Check(CheckId::Compact));
        self.draw_checkbox(d2d, c2, "Extend windows under taskbar", self.overlay_taskbar, tb_avail, true, HitId::Check(CheckId::Overlay));
        let c3 = if wrap_checks {
            cy += 30.0;
            RectF::new(ix, cy, 120.0, 24.0)
        } else {
            RectF::new(c2.right + 16.0, cy, 120.0, 24.0)
        };
        self.draw_checkbox(d2d, c3, "Auto-hide", self.auto_hide, tb_avail, false, HitId::Check(CheckId::AutoHide));
        cy += 34.0;

        if show_repair {
            let label = if self.repair_result == RepairResult::NeedsRestart { "Restart Explorer\u{2026}" } else { "Repair auto-hide" };
            let rbtn = RectF::new(ix, cy, 176.0, 32.0);
            self.draw_button(d2d, rbtn, label, false, tb_avail && self.auto_hide, HitId::RepairBtn);
            cy += 40.0;
        }
        if !rep_msg.is_empty() {
            d2d.draw_text(rep_msg, RectF::new(ix, cy, iw, 22.0), 13.0, false, false, AlignH::Left, true, true, C_MUTED);
            cy += 24.0;
        }
        if self.compact {
            d2d.draw_text("Corner radius", RectF::new(ix, cy, 102.0, 26.0), 14.0, false, false, AlignH::Left, true, false, C_INK);
            let r_rc = RectF::new(ix + 106.0, cy + 2.0, iw - 154.0, 22.0);
            self.draw_slider(d2d, r_rc, self.radius, 0, 22, editing, C_FOCUS, SliderId::Radius);
            d2d.draw_text(&self.radius.to_string(), RectF::new(ix + iw - 42.0, cy, 42.0, 26.0), 14.0, false, false, AlignH::Right, true, false, C_MUTED);
            cy += 34.0;
        }
        if self.compact_unavailable {
            d2d.draw_text("Waiting for the taskbar layout. The full bar is visible.", RectF::new(ix, cy, iw, 20.0), 13.0, false, false, AlignH::Left, true, false, C_MUTED);
        }

        card.bottom
    }

    fn paint_explorer_tab(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32, editing: bool) -> f32 {
        let show_controls = self.theme_explorer && !self.explorer_high_contrast;
        let (msg, is_err) = self.shell_status_message(editing);
        let mut h = 62.0;
        if show_controls { h += 84.0; }
        if !msg.is_empty() { h += 28.0; }

        let card = RectF::new(x, y, cw, h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 18.0;
        let iw = cw - 36.0;
        let mut cy = y + 18.0;

        self.draw_checkbox(d2d, RectF::new(ix, cy, 210.0, 24.0), "File Explorer glass", self.theme_explorer, editing, true, HitId::Check(CheckId::ThemeExplorer));
        cy += 34.0;

        if show_controls {
            cy = self.paint_surface_controls(d2d, ix, cy, iw, SURFACE_EXPLORER, SliderId::ExplorerTrans, self.explorer_trans, editing);
            cy += 6.0;
        }
        if !msg.is_empty() {
            d2d.draw_text(&msg, RectF::new(ix, cy, iw, 22.0), 13.0, false, false, AlignH::Left, true, true, if is_err { C_ERROR } else { C_MUTED });
        }
        card.bottom
    }

    fn paint_start_tab(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32, editing: bool) -> f32 {
        let h = if self.theme_start { 378.0 } else { 58.0 };
        let card = RectF::new(x, y, cw, h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 18.0;
        let iw = cw - 36.0;
        let mut cy = y + 12.0;

        self.draw_checkbox(d2d, RectF::new(ix, cy, 150.0, 24.0), "Start menu", self.theme_start, editing, true, HitId::Check(CheckId::ThemeStart));
        cy += 30.0;

        if self.theme_start {
            d2d.draw_text("Background", RectF::new(ix, cy, 160.0, 20.0), 13.5, true, false, AlignH::Left, true, false, C_INK);
            cy += 22.0;
            cy = self.paint_surface_controls(d2d, ix, cy, iw, SURFACE_START, SliderId::StartTrans, self.start_trans, editing);

            cy += 4.0;
            d2d.fill_rect(RectF::new(ix, cy, iw, 1.0), C_DIVIDER);
            cy += 8.0;
            d2d.draw_text("Pinned apps", RectF::new(ix, cy, 160.0, 20.0), 13.5, true, false, AlignH::Left, true, false, C_INK);
            cy += 22.0;
            cy = self.paint_surface_controls(d2d, ix, cy, iw, SURFACE_START_PINNED, SliderId::StartPinnedTrans, self.start_pinned_trans, editing);

            cy += 4.0;
            d2d.fill_rect(RectF::new(ix, cy, iw, 1.0), C_DIVIDER);
            cy += 8.0;
            d2d.draw_text("Open folders", RectF::new(ix, cy, 160.0, 20.0), 13.5, true, false, AlignH::Left, true, false, C_INK);
            cy += 22.0;
            self.paint_surface_controls(d2d, ix, cy, iw, SURFACE_START_FOLDERS, SliderId::StartFoldersTrans, self.start_folders_trans, editing);
        }
        card.bottom
    }

    fn paint_settings_tab(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32, editing: bool) -> f32 {
        let h = if self.theme_settings { 176.0 } else { 90.0 };
        let card = RectF::new(x, y, cw, h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 18.0;
        let iw = cw - 36.0;
        let mut cy = y + 18.0;

        self.draw_checkbox(d2d, RectF::new(ix, cy, 200.0, 24.0), "Windows Settings", self.theme_settings, editing, true, HitId::Check(CheckId::ThemeSettings));
        cy += 34.0;

        if self.theme_settings {
            cy = self.paint_surface_controls(d2d, ix, cy, iw, SURFACE_SETTINGS, SliderId::SettingsTrans, self.settings_trans, editing);
            cy += 8.0;
        }
        d2d.draw_text(
            "Applies while Windows Settings is open. Turning it off restores the original window right away.",
            RectF::new(ix, cy, iw, 22.0), 13.0, false, false, AlignH::Left, true, true, C_MUTED,
        );
        card.bottom
    }

    fn paint_processes_tab(&mut self, d2d: &mut D2dContext, x: f32, y: f32, cw: f32) -> f32 {
        let row_h = 42.0f32;
        let list_count = self.cleaner_targets.len();
        let has_status = !self.cleaner_status.is_empty();
        let list_h = if list_count == 0 { 52.0 } else { list_count as f32 * row_h };
        let iw = cw - 36.0;
        let wrap_actions = iw < 530.0;
        let h = 132.0 + if wrap_actions { 40.0 } else { 0.0 } + if has_status { 26.0 } else { 0.0 } + list_h + 14.0;

        let card = RectF::new(x, y, cw, h);
        d2d.fill_rounded_rect(card, 14.0, C_CARD);
        d2d.stroke_rounded_rect(card, 14.0, 1.0, C_CARD_LINE);

        let ix = x + 18.0;
        let mut cy = y + 16.0;

        d2d.draw_text("Background apps & services", RectF::new(ix, cy, 340.0, 24.0), 18.0, true, false, AlignH::Left, true, false, C_INK);
        cy += 26.0;
        d2d.draw_text(
            "Pause unused tray apps and auto-restarting Windows Services without touching open windows. Services prompt admin once and can be restored anytime.",
            RectF::new(ix, cy, iw, 34.0), 13.0, false, false, AlignH::Left, false, true, C_MUTED,
        );
        cy += 42.0;

        // Action bar
        let sel_running_count = self.cleaner_targets.iter().filter(|t| t.selected && t.is_running()).count();
        let sel_running_mb: u32 = self.cleaner_targets.iter().filter(|t| t.selected && t.is_running()).map(|t| t.memory_mb).sum();
        let paused_count: usize = self.cleaner_targets.iter().map(|t| t.paused_services.len()).sum();

        let pause_label = if self.cleaner_busy {
            "Working\u{2026}".to_string()
        } else if sel_running_mb > 0 {
            format!("Pause selected (~{} MB)", sel_running_mb)
        } else {
            "Pause selected".to_string()
        };
        let gap = if iw < 640.0 { 6.0 } else { 10.0 };
        let pause_w = if iw < 640.0 { 176.0 } else { 202.0 };
        let restore_w = if iw < 640.0 { 138.0 } else { 154.0 };
        let refresh_w = if iw < 640.0 { 68.0 } else { 84.0 };
        let safe_w = if iw < 640.0 { 74.0 } else { 86.0 };
        let clear_w = if iw < 640.0 { 52.0 } else { 64.0 };

        let pause_rc = RectF::new(ix, cy, pause_w, 32.0);
        self.draw_button(d2d, pause_rc, &pause_label, true, !self.cleaner_busy && sel_running_count > 0, HitId::CleanerPauseBtn);

        let restore_label = if paused_count > 0 {
            format!("Restore paused ({})", paused_count)
        } else {
            "Restore paused".to_string()
        };
        let restore_rc = RectF::new(pause_rc.right + gap, cy, restore_w, 32.0);
        self.draw_button(d2d, restore_rc, &restore_label, false, !self.cleaner_busy && paused_count > 0, HitId::CleanerRestoreBtn);

        let refresh_rc = RectF::new(restore_rc.right + gap, cy, refresh_w, 32.0);
        self.draw_button(d2d, refresh_rc, "Refresh", false, !self.cleaner_busy, HitId::CleanerRefreshBtn);

        let (safe_rc, clear_rc) = if wrap_actions {
            cy += 40.0;
            let sr = RectF::new(ix, cy, safe_w, 32.0);
            let cr = RectF::new(sr.right + gap, cy, clear_w, 32.0);
            (sr, cr)
        } else {
            let cr = RectF::new(ix + iw - clear_w, cy, clear_w, 32.0);
            let sr = RectF::new(cr.left - gap - safe_w, cy, safe_w, 32.0);
            (sr, cr)
        };
        self.draw_button(d2d, safe_rc, "Safe only", false, !self.cleaner_busy && list_count > 0, HitId::CleanerSelectSafeBtn);
        self.draw_button(d2d, clear_rc, "Clear", false, !self.cleaner_busy && list_count > 0, HitId::CleanerClearBtn);
        cy += 42.0;

        if has_status {
            let status_txt = self.cleaner_status.clone();
            d2d.draw_text(
                &status_txt,
                RectF::new(ix, cy, iw, 20.0),
                13.0, false, false, AlignH::Left, true, false,
                if self.cleaner_status_error { C_ERROR } else { ColorF::rgb(0x83D6AB) },
            );
            cy += 26.0;
        }

        d2d.fill_rect(RectF::new(ix, cy, iw, 1.0), C_DIVIDER);
        cy += 8.0;

        if list_count == 0 {
            let msg = if self.cleaner_busy {
                "Scanning background apps and services\u{2026}"
            } else {
                "No unused background apps or optional Windows Services detected."
            };
            d2d.draw_text(msg, RectF::new(ix, cy + 8.0, iw, 28.0), 13.5, false, false, AlignH::Center, true, false, C_MUTED);
        } else {
            // Snapshot immutable view so we can push hit regions cleanly
            let rows: Vec<(String, String, SafetyTier, bool, bool, bool, u32)> = self
                .cleaner_targets
                .iter()
                .map(|t| (t.name.clone(), t.status_badge(), t.safety, t.selected, t.is_paused_only(), !t.running_services.is_empty(), t.memory_mb))
                .collect();

            for (idx, (name, badge, safety, selected, paused_only, has_running_svc, mem_mb)) in rows.into_iter().enumerate() {
                let rr = RectF::new(ix - 4.0, cy, iw + 8.0, row_h - 4.0);
                let hit_id = HitId::CleanerToggle(idx);
                let hov = !self.cleaner_busy && self.hovered == Some(hit_id);
                if hov {
                    d2d.fill_rounded_rect(rr, 7.0, C_TAB_HOVER);
                }

                // Checkbox
                let box_rc = RectF::new(ix + 4.0, cy + 9.0, 20.0, 20.0);
                let cb_enabled = !self.cleaner_busy && !paused_only;
                let alpha = if cb_enabled { 1.0 } else { 0.4 };
                if selected && !paused_only {
                    let mut bg = C_FOCUS; bg.a *= alpha;
                    d2d.fill_rounded_rect(box_rc, 5.0, bg);
                    d2d.draw_checkmark(box_rc.left + 3.5, box_rc.top + 3.5, 13.0, 13.0, 2.0, ColorF::rgb(0xFFFFFF));
                } else {
                    let mut bg = C_FIELD; bg.a *= alpha;
                    let mut bd = if hov { C_FOCUS } else { C_LINE }; bd.a *= alpha;
                    d2d.fill_rounded_rect(box_rc, 5.0, bg);
                    d2d.stroke_rounded_rect(box_rc, 5.0, 1.0, bd);
                }

                let ram_w = 82.0f32;
                let pill_w = (iw * 0.36).clamp(176.0, 270.0);
                let pill_x = ix + iw - ram_w - pill_w - 12.0;
                let name_x = box_rc.right + 12.0;
                let name_w = (pill_x - name_x - 10.0).max(110.0);

                // Name
                let name_col = if paused_only { C_MUTED } else { C_INK };
                d2d.draw_text(&name, RectF::new(name_x, cy + 4.0, name_w, 30.0), 14.0, !paused_only, false, AlignH::Left, true, false, name_col);

                // Status / Safety badge pill
                let (pill_bg, pill_bd, pill_fg) = if paused_only {
                    (ColorF::rgb(0x16261F), ColorF::rgb(0x2F5E48), ColorF::rgb(0x83D6AB))
                } else if safety == SafetyTier::Safe {
                    (ColorF::rgb(0x211B30), ColorF::rgb(0x47386B), ColorF::rgb(0xBBA4FF))
                } else {
                    (ColorF::rgb(0x2A1822), ColorF::rgb(0x69344E), ColorF::rgb(0xFF9BB8))
                };
                let pill_rc = RectF::new(pill_x, cy + 7.0, pill_w, 24.0);
                d2d.fill_rounded_rect(pill_rc, 6.0, pill_bg);
                d2d.stroke_rounded_rect(pill_rc, 6.0, 1.0, pill_bd);
                d2d.draw_text(&badge, RectF::new(pill_rc.left + 8.0, pill_rc.top, pill_rc.width() - 16.0, pill_rc.height()), 12.0, false, false, AlignH::Left, true, false, pill_fg);

                // Right-aligned RAM / Paused label
                let mem_str = if paused_only {
                    "Paused".to_string()
                } else if mem_mb > 0 {
                    format!("{} MB", mem_mb)
                } else if has_running_svc {
                    "Service".to_string()
                } else {
                    "<1 MB".to_string()
                };
                let mem_col = if paused_only { ColorF::rgb(0x83D6AB) } else if mem_mb >= 40 { C_INK } else { C_MUTED };
                d2d.draw_text(&mem_str, RectF::new(ix + iw - ram_w, cy + 4.0, ram_w - 4.0, 30.0), 13.0, mem_mb >= 40 && !paused_only, true, AlignH::Right, true, false, mem_col);

                self.push_hit(hit_id, rr, cb_enabled, 0, 0);
                cy += row_h;
                if idx + 1 < list_count {
                    d2d.fill_rect(RectF::new(ix + 4.0, cy - 2.0, iw - 8.0, 1.0), ColorF::argb(0x18FFFFFF));
                }
            }
        }

        card.bottom
    }

    fn start_cleaner_scan(&mut self, hwnd: HWND) {
        if self.cleaner_busy { return; }
        self.join_cleaner_worker();
        self.cleaner_busy = true;
        self.cleaner_status = "Scanning background apps and services\u{2026}".into();
        self.cleaner_status_error = false;
        let slot = Arc::clone(&self.pending_cleaner_result);
        let h_raw = hwnd as usize;
        self.cleaner_worker = Some(std::thread::spawn(move || {
            let targets = cleaner::scan_targets();
            if let Ok(mut g) = slot.lock() { *g = Some((targets, None)); }
            if h_raw != 0 {
                unsafe { PostMessageW(h_raw as HWND, WM_CLEANER_DONE, 0, 0); }
            }
        }));
    }

    fn start_cleaner_pause(&mut self, hwnd: HWND) {
        if self.cleaner_busy { return; }
        self.join_cleaner_worker();
        let targets = self.cleaner_targets.clone();
        self.cleaner_busy = true;
        self.cleaner_status = "Pausing selected apps and services\u{2026}".into();
        self.cleaner_status_error = false;
        let slot = Arc::clone(&self.pending_cleaner_result);
        let h_raw = hwnd as usize;
        self.cleaner_worker = Some(std::thread::spawn(move || {
            let res = cleaner::pause_shown(&targets, h_raw as HWND);
            let refreshed = cleaner::scan_targets();
            if let Ok(mut g) = slot.lock() { *g = Some((refreshed, Some(res))); }
            if h_raw != 0 {
                unsafe { PostMessageW(h_raw as HWND, WM_CLEANER_DONE, 0, 0); }
            }
        }));
    }

    fn start_cleaner_restore(&mut self, hwnd: HWND) {
        if self.cleaner_busy { return; }
        self.join_cleaner_worker();
        self.cleaner_busy = true;
        self.cleaner_status = "Restoring paused Windows Services\u{2026}".into();
        self.cleaner_status_error = false;
        let slot = Arc::clone(&self.pending_cleaner_result);
        let h_raw = hwnd as usize;
        self.cleaner_worker = Some(std::thread::spawn(move || {
            let res = cleaner::restore_paused(h_raw as HWND);
            let refreshed = cleaner::scan_targets();
            if let Ok(mut g) = slot.lock() { *g = Some((refreshed, Some(res))); }
            if h_raw != 0 {
                unsafe { PostMessageW(h_raw as HWND, WM_CLEANER_DONE, 0, 0); }
            }
        }));
    }

    fn on_cleaner_done(&mut self) {
        self.join_cleaner_worker();
        self.cleaner_busy = false;
        self.cleaner_loaded = true;
        let Some((targets, res)) = self.pending_cleaner_result.lock().ok().and_then(|mut g| g.take()) else {
            return;
        };
        self.cleaner_targets = targets;
        if let Some(r) = res {
            self.cleaner_status = r.message;
            self.cleaner_status_error = r.uac_cancelled || (r.failed_services > 0 && r.stopped_services == 0 && r.started_services == 0 && r.closed_procs == 0);
        } else {
            self.cleaner_status.clear();
            self.cleaner_status_error = false;
        }
    }

    fn paint_surface_controls(
        &mut self,
        d2d: &mut D2dContext,
        ix: f32,
        y: f32,
        iw: f32,
        surface: i32,
        slider_id: SliderId,
        trans_val: i32,
        available: bool,
    ) -> f32 {
        let follow_t = (self.linked_trans & surface) != 0;
        let follow_c = (self.linked_colors & surface) != 0;

        // Transparency row
        let link_w = 36.0f32;
        let pct_w = 48.0f32;
        d2d.draw_text("Transparency", RectF::new(ix, y, 102.0, 32.0), 14.0, false, false, AlignH::Left, true, false, C_INK);
        let s_rc = RectF::new(ix + 106.0, y + 5.0, iw - 106.0 - pct_w - link_w - 16.0, 22.0);
        self.draw_slider(d2d, s_rc, trans_val, 0, 100, available && !follow_t, if follow_t { C_MUTED } else { C_FOCUS }, slider_id);
        d2d.draw_text(
            &format!("{}%", trans_val),
            RectF::new(s_rc.right + 4.0, y, pct_w, 32.0),
            14.0, !follow_t, false, AlignH::Right, true, false,
            if follow_t { C_MUTED } else { C_CUSTOM },
        );
        let t_link_rc = RectF::new(ix + iw - link_w, y, link_w, 32.0);
        self.draw_link_toggle(d2d, t_link_rc, follow_t, available, HitId::TransLink(surface));

        // Color row (6 inline 1-click swatches + clickable hex pill + color link toggle)
        let cy = y + 40.0;
        d2d.draw_text("Color", RectF::new(ix, cy, 102.0, 32.0), 14.0, false, false, AlignH::Left, true, false, C_INK);
        let active_rgb = self.surface_colors[slot_from_surface(surface)];
        for i in 0..6 {
            let sr = RectF::new(ix + 106.0 + i as f32 * 30.0, cy + 4.0, 24.0, 24.0);
            let rgb = self.palette_colors[i];
            let is_match = !follow_c && rgb == active_rgb;
            let is_hov = self.hovered == Some(HitId::SurfaceSwatch(surface, i));
            d2d.fill_rounded_rect(sr, 6.0, ColorF::rgb(rgb as u32));
            let bcol = if is_match { C_INK } else if is_hov { C_FOCUS } else { ColorF::argb(0x45FFFFFF) };
            d2d.stroke_rounded_rect(sr, 6.0, if is_match || is_hov { 2.0 } else { 1.0 }, bcol);
            self.push_hit(HitId::SurfaceSwatch(surface, i), sr, available, 0, 0);
        }

        let c_link_rc = RectF::new(ix + iw - link_w, cy, link_w, 32.0);
        let pill_w = 96.0f32;
        let pill_rc = RectF::new(c_link_rc.left - pill_w - 10.0, cy, pill_w, 32.0);
        let pill_hov = self.hovered == Some(HitId::SurfaceColorPill(surface));
        d2d.fill_rounded_rect(pill_rc, 8.0, C_FIELD);
        d2d.stroke_rounded_rect(pill_rc, 8.0, 1.0, if pill_hov { C_FOCUS } else { C_LINE });
        let dot = RectF::new(pill_rc.left + 8.0, pill_rc.top + 8.5, 15.0, 15.0);
        d2d.fill_rounded_rect(dot, 4.0, ColorF::rgb(active_rgb as u32));
        d2d.stroke_rounded_rect(dot, 4.0, 1.0, ColorF::argb(0x66FFFFFF));
        d2d.draw_text(
            &hex_of(active_rgb),
            RectF::new(dot.right + 6.0, pill_rc.top, pill_w - 34.0, 32.0),
            13.0, !follow_c, true, AlignH::Left, true, false,
            if follow_c { C_MUTED } else { C_CUSTOM },
        );
        self.push_hit(HitId::SurfaceColorPill(surface), pill_rc, available, 0, 0);
        self.draw_link_toggle(d2d, c_link_rc, follow_c, available, HitId::ColorLink(surface));

        cy + 38.0
    }

    fn paint_color_popup(&mut self, d2d: &mut D2dContext, anchor: RectF, surface: Option<i32>) {
        let pw = if surface.is_some() { 366.0 } else { 334.0 };
        let ph = if surface.is_some() { 184.0 } else { 136.0 };
        let mut px = anchor.left;
        if px + pw > self.client_w - 16.0 { px = self.client_w - 16.0 - pw; }
        if px < 16.0 { px = 16.0; }
        // Always float ABOVE the clicked button so it never expands below the viewport!
        let mut py = anchor.top - ph - 8.0;
        if py < 16.0 { py = (anchor.bottom + 8.0).min(self.client_h - ph - 16.0); }

        let pr = RectF::new(px, py, pw, ph);
        // Subtle outer backdrop shadow rings
        d2d.fill_rounded_rect(RectF::new(px - 3.0, py - 2.0, pw + 6.0, ph + 7.0), 13.0, ColorF::rgba(0, 0, 0, 120));
        d2d.fill_rounded_rect(pr, 10.0, C_POPUP_BG);
        d2d.stroke_rounded_rect(pr, 10.0, 1.5, C_LINK_DETACHED_LINE);

        // Register popup box first so clicks inside don't dismiss; inner widgets come after and win hit-test!
        self.push_hit(HitId::PopupBox, pr, true, 0, 0);

        let ix = px + 14.0;
        let iw = pw - 28.0;
        let mut cy = py + 10.0;

        let title = match surface {
            Some(s) => format!("Custom color \u{2014} {}", surface_title(s)),
            None => "Pick Windows accent".to_string(),
        };
        let close_label = if surface.is_some() { "Close" } else { "Done" };
        let close_rc = RectF::new(ix + iw - 64.0, cy, 64.0, 26.0);
        d2d.draw_text(&title, RectF::new(ix, cy, iw - 74.0, 26.0), 13.5, true, false, AlignH::Left, true, false, C_INK);
        self.draw_button(d2d, close_rc, close_label, false, true, HitId::PopupCloseBtn);
        cy += 34.0;

        if surface.is_some() {
            d2d.draw_text("Hex", RectF::new(ix, cy, 32.0, 30.0), 13.5, false, false, AlignH::Left, true, false, C_INK);
            let hrc = RectF::new(ix + 36.0, cy, 96.0, 30.0);
            let surf_hex = self.surface_hex_text.clone();
            let valid = RgbColor::try_parse(&surf_hex).is_some();
            self.draw_textbox(d2d, hrc, &surf_hex, valid, self.focus == TextFocus::SurfaceHex, HitId::PopupHexBox);
            let apply_rc = RectF::new(hrc.right + 10.0, cy, 84.0, 30.0);
            self.draw_button(d2d, apply_rc, "Apply", true, valid, HitId::PopupApplyBtn);
            cy += 40.0;
        }

        let rgb = self.popup_rgb();
        for (lbl, val, col, sid) in [
            ("Red", rgb.r as i32, ColorF::rgb(0xFD9EAA), SliderId::PopupRed),
            ("Green", rgb.g as i32, ColorF::rgb(0x83D6AB), SliderId::PopupGreen),
            ("Blue", rgb.b as i32, ColorF::rgb(0xA5B8FF), SliderId::PopupBlue),
        ] {
            d2d.draw_text(lbl, RectF::new(ix, cy, 48.0, 24.0), 13.5, false, false, AlignH::Left, true, false, C_INK);
            let s_rc = RectF::new(ix + 52.0, cy + 1.0, iw - 86.0, 22.0);
            self.draw_slider(d2d, s_rc, val, 0, 255, true, col, sid);
            d2d.draw_text(&val.to_string(), RectF::new(ix + iw - 30.0, cy, 30.0, 24.0), 13.0, false, false, AlignH::Right, true, false, C_INK);
            cy += 28.0;
        }
    }

    fn draw_button(&mut self, d2d: &mut D2dContext, r: RectF, text: &str, primary: bool, enabled: bool, id: HitId) {
        let hov = enabled && self.hovered == Some(id);
        let bg = if primary { C_FOCUS } else { C_CONTROL };
        let fg = if primary { C_BG } else { C_INK };
        let border = if hov { C_FOCUS } else if primary { C_FOCUS } else { C_LINE };
        let alpha = if enabled { 1.0 } else { 0.45 };
        let mut bg_a = bg; bg_a.a *= alpha;
        let mut fg_a = fg; fg_a.a *= alpha;
        let mut bd_a = border; bd_a.a *= alpha;
        d2d.fill_rounded_rect(r, 8.0, bg_a);
        d2d.stroke_rounded_rect(r, 8.0, 1.0, bd_a);
        d2d.draw_text(text, r, 13.5, true, false, AlignH::Center, true, false, fg_a);
        self.push_hit(id, r, enabled, 0, 0);
    }

    fn draw_textbox(&mut self, d2d: &mut D2dContext, r: RectF, text: &str, valid: bool, focused: bool, id: HitId) {
        d2d.fill_rounded_rect(r, 4.0, C_FIELD);
        let bd = if !valid { C_ERROR } else if focused { C_FOCUS } else { C_LINE };
        d2d.stroke_rounded_rect(r, 4.0, if focused { 1.5 } else { 1.0 }, bd);
        let shown = if focused { format!("{}|", text) } else { text.to_string() };
        d2d.draw_text(&shown, RectF::new(r.left + 8.0, r.top, r.width() - 12.0, r.height()), 14.0, false, true, AlignH::Left, true, false, C_INK);
        self.push_hit(id, r, true, 0, 0);
    }

    fn draw_checkbox(&mut self, d2d: &mut D2dContext, r: RectF, label: &str, checked: bool, enabled: bool, semibold: bool, id: HitId) {
        let hov = enabled && self.hovered == Some(id);
        let alpha = if enabled { 1.0 } else { 0.48 };
        let box_rc = RectF::new(r.left, r.top + (r.height() - 16.0) * 0.5, 16.0, 16.0);
        let mut bg = if checked { C_FOCUS } else { C_FIELD };
        bg.a *= alpha;
        let mut bd = if hov { C_FOCUS } else if checked { C_FOCUS } else { C_LINE };
        bd.a *= alpha;
        d2d.fill_rounded_rect(box_rc, 4.0, bg);
        d2d.stroke_rounded_rect(box_rc, 4.0, 1.0, bd);
        if checked {
            let mut ck = C_BG; ck.a *= alpha;
            d2d.draw_checkmark(box_rc.left + 2.0, box_rc.top + 2.0, 12.0, 12.0, 1.8, ck);
        }
        let mut ink = C_INK; ink.a *= alpha;
        d2d.draw_text(label, RectF::new(box_rc.right + 8.0, r.top, r.width() - 24.0, r.height()), 14.0, semibold, false, AlignH::Left, true, false, ink);
        self.push_hit(id, r, enabled, 0, 0);
    }

    fn draw_slider(&mut self, d2d: &mut D2dContext, r: RectF, val: i32, min: i32, max: i32, enabled: bool, accent: ColorF, id: SliderId) {
        let hov = enabled && (self.hovered == Some(HitId::Slider(id)) || matches!(self.dragging_slider, Some((s, ..)) if s == id));
        let alpha = if enabled { 1.0 } else { 0.47 };
        let track_l = r.left + 7.0;
        let track_r = r.right - 7.0;
        let track_w = (track_r - track_l).max(1.0);
        let cy = r.top + r.height() * 0.5;
        let frac = ((val - min) as f32 / (max - min).max(1) as f32).clamp(0.0, 1.0);
        let tx = track_l + frac * track_w;

        let mut line = C_LINE; line.a *= alpha;
        let mut fill = accent; fill.a *= alpha;
        let mut thumb = if hov { C_FOCUS_HOVER } else { accent }; thumb.a *= alpha;

        d2d.fill_rounded_rect(RectF::new(track_l, cy - 2.0, track_w, 4.0), 2.0, line);
        if tx > track_l {
            d2d.fill_rounded_rect(RectF::new(track_l, cy - 2.0, tx - track_l, 4.0), 2.0, fill);
        }
        d2d.fill_rounded_rect(RectF::new(tx - 7.0, cy - 9.0, 14.0, 18.0), 6.0, thumb);
        self.push_hit(HitId::Slider(id), r, enabled, min, max);
    }

    fn draw_link_toggle(&mut self, d2d: &mut D2dContext, r: RectF, linked: bool, enabled: bool, id: HitId) {
        let hov = enabled && self.hovered == Some(id);
        let alpha = if enabled { 1.0 } else { 0.45 };
        let mut bg = if linked { C_CONTROL } else { C_LINK_DETACHED_BG }; bg.a *= alpha;
        let mut bd = if hov { C_CUSTOM } else if linked { C_LINE } else { C_LINK_DETACHED_LINE }; bd.a *= alpha;
        let mut glyph = if linked { C_INK } else { C_CUSTOM }; glyph.a *= alpha;
        d2d.fill_rounded_rect(r, 8.0, bg);
        d2d.stroke_rounded_rect(r, 8.0, 1.0, bd);
        d2d.draw_chain_icon(r.left + r.width() * 0.5, r.top + r.height() * 0.5, 18.0, linked, 1.7, glyph);
        self.push_hit(id, r, enabled, 0, 0);
    }

    fn split_status_message(&self) -> &'static str {
        if self.split_save_failed { "The split settings couldn\u{2019}t be saved." }
        else if self.split_enabled && !self.split_active { "Another app has reserved a split shortcut." }
        else { "" }
    }

    fn taskbar_status_message(&self) -> (&'static str, bool) {
        if self.taskbar_save_failed {
            ("Taskbar Studio settings couldn\u{2019}t be saved.", true)
        } else if self.backdrop_status == BackdropStatus::Unavailable || self.transparency_unavailable {
            ("Couldn\u{2019}t attach to the Windows taskbar backdrop. Close other taskbar transparency apps or try Restart Explorer.", true)
        } else if matches!(self.backdrop_status, BackdropStatus::Connecting | BackdropStatus::WaitingForTaskbar) {
            ("Connecting to the Windows taskbar\u{2026}", false)
        } else {
            ("", false)
        }
    }

    fn shell_status_message(&self, editing: bool) -> (String, bool) {
        if !self.connected { return ("Waiting for the Taskbar Studio background app.".into(), true); }
        if !editing { return ("Shell settings are paused while Taskbar Studio repairs auto-hide.".into(), false); }
        if self.shell_save_failed { return ("Taskbar Studio couldn\u{2019}t save your settings.".into(), true); }
        if !self.theme_explorer { return (String::new(), false); }
        if self.explorer_high_contrast { return ("File Explorer glass is paused while a Windows contrast theme is active.".into(), false); }
        match self.explorer_count {
            -2 => ("Couldn\u{2019}t apply glass to File Explorer. Taskbar Studio will retry.".into(), true),
            -1 => ("Applying glass to File Explorer\u{2026}".into(), false),
            0 => ("Waiting for a supported File Explorer window.".into(), false),
            1 => ("Glass is active in 1 File Explorer window.".into(), false),
            n => (format!("Glass is active in {} File Explorer windows.", n), false),
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<HitRegion> {
        // Reverse order so floating popup widgets (drawn last) always intercept before controls underneath!
        for reg in self.hits.iter().rev() {
            if reg.rect.contains(x, y) {
                return Some(*reg);
            }
        }
        None
    }

    fn slider_val_from_x(r: RectF, min: i32, max: i32, mx: f32) -> i32 {
        let track_l = r.left + 7.0;
        let track_w = (r.width() - 14.0).max(1.0);
        let frac = ((mx - track_l) / track_w).clamp(0.0, 1.0);
        (min as f32 + frac * (max - min) as f32).round() as i32
    }

    fn handle_mouse_down(&mut self, hwnd: HWND, x: f32, y: f32) -> bool {
        let hit = self.hit_test(x, y);
        if !matches!(self.popup, PopupMode::None) {
            let inside_popup = matches!(
                hit.map(|h| h.id),
                Some(HitId::PopupBox | HitId::PopupHexBox | HitId::PopupApplyBtn | HitId::PopupCloseBtn
                    | HitId::Slider(SliderId::PopupRed | SliderId::PopupGreen | SliderId::PopupBlue))
            );
            if !inside_popup {
                self.popup = PopupMode::None;
                self.focus = TextFocus::None;
                return true;
            }
        }

        let Some(reg) = hit else {
            self.focus = TextFocus::None;
            return true;
        };
        if !reg.enabled { return false; }

        if let HitId::Slider(sid) = reg.id {
            self.focus = TextFocus::None;
            self.dragging_slider = Some((sid, reg.rect, reg.min, reg.max));
            let val = Self::slider_val_from_x(reg.rect, reg.min, reg.max, x);
            self.set_slider_value(sid, val, hwnd, true);
            if !hwnd.is_null() { unsafe { SetCapture(hwnd); } }
            return true;
        }

        match reg.id {
            HitId::Tab(idx) => {
                self.tab = idx;
                self.scroll_y = 0.0;
                self.popup = PopupMode::None;
                self.focus = TextFocus::None;
                if idx == 5 && !self.cleaner_loaded && self.live_ipc {
                    self.start_cleaner_scan(hwnd);
                }
            }
            HitId::GeneralSwatch(i) => {
                self.hex_text = hex_of(self.palette_colors[i]);
                self.focus = TextFocus::None;
            }
            HitId::GeneralHexBox => self.focus = TextFocus::GeneralHex,
            HitId::PopupHexBox => self.focus = TextFocus::SurfaceHex,
            HitId::PickColorBtn => {
                if matches!(self.popup, PopupMode::General(_)) {
                    self.popup = PopupMode::None;
                } else {
                    if RgbColor::try_parse(&self.hex_text).is_none() {
                        self.hex_text = hex_of(self.surface_colors[0]);
                    }
                    self.popup = PopupMode::General(reg.rect);
                }
                self.focus = TextFocus::None;
            }
            HitId::ApplyBtn => { self.focus = TextFocus::None; self.apply_general_theme(); }
            HitId::UndoBtn => { self.focus = TextFocus::None; self.undo_general_theme(); }
            HitId::SurfaceSwatch(surface, i) => {
                self.focus = TextFocus::None;
                self.commit_surface_color(surface, self.palette_colors[i], false);
            }
            HitId::SurfaceColorPill(surface) => {
                if matches!(self.popup, PopupMode::Surface(s, _) if s == surface) {
                    self.popup = PopupMode::None;
                } else {
                    self.surface_hex_text = hex_of(self.surface_colors[slot_from_surface(surface)]);
                    self.popup = PopupMode::Surface(surface, reg.rect);
                }
                self.focus = TextFocus::None;
            }
            HitId::TransLink(surface) => {
                self.flush_pending_slider();
                let follow = (self.linked_trans & surface) == 0;
                let req = surface | if follow { 256 } else { 0 };
                if self.send(StudioCommand::SetTransparencyLink, req) {
                    if follow { self.linked_trans |= surface; } else { self.linked_trans &= !surface; }
                    self.sync_linked_trans();
                    self.last_polled_shell = i64::MIN;
                    self.last_polled_color = i64::MIN;
                }
            }
            HitId::ColorLink(surface) => {
                let follow = (self.linked_colors & surface) == 0;
                let req = surface | if follow { 256 } else { 0 };
                if self.send(StudioCommand::SetColorLink, req) {
                    if follow {
                        self.linked_colors |= surface;
                        if matches!(self.popup, PopupMode::Surface(s, _) if s == surface) {
                            self.popup = PopupMode::None;
                        }
                        self.recalculate_linked_colors();
                    } else {
                        self.linked_colors &= !surface;
                        // Anchor floating popup above that surface's pill
                        if let Some(pill) = self.hits.iter().find(|h| h.id == HitId::SurfaceColorPill(surface)) {
                            self.surface_hex_text = hex_of(self.surface_colors[slot_from_surface(surface)]);
                            self.popup = PopupMode::Surface(surface, pill.rect);
                        }
                    }
                    self.last_polled_color = i64::MIN;
                }
            }
            HitId::PopupApplyBtn => {
                if let PopupMode::Surface(s, _) = self.popup {
                    if let Some(c) = RgbColor::try_parse(&self.surface_hex_text) {
                        self.commit_surface_color(s, c.to_rgb(), true);
                    }
                }
            }
            HitId::PopupCloseBtn => {
                self.popup = PopupMode::None;
                self.focus = TextFocus::None;
            }
            HitId::Check(cid) => {
                self.focus = TextFocus::None;
                self.toggle_checkbox(cid);
            }
            HitId::RepairBtn => {
                let restart = self.repair_result == RepairResult::NeedsRestart;
                if restart && !hwnd.is_null() {
                    // Defer MessageBoxW until after DispatchMessageW returns so no &mut SettingsWindow
                    // reference stays alive across the nested modal dialog loop.
                    self.pending_restart_confirm = true;
                    unsafe { PostMessageW(hwnd, 0, 0, 0); }
                    return true;
                }
                self.send(StudioCommand::RepairAutoHide, if restart { 1 } else { 0 });
            }
            HitId::ExitAppBtn => {
                if self.send(StudioCommand::Exit, 0) && !hwnd.is_null() {
                    unsafe { DestroyWindow(hwnd); }
                }
            }
            HitId::CleanerToggle(idx) => {
                if let Some(t) = self.cleaner_targets.get_mut(idx) {
                    t.selected = !t.selected;
                    if self.live_ipc {
                        cleaner::set_target_selected(&t.id, t.selected);
                    }
                }
            }
            HitId::CleanerPauseBtn => {
                if self.live_ipc { self.start_cleaner_pause(hwnd); }
            }
            HitId::CleanerRestoreBtn => {
                if self.live_ipc { self.start_cleaner_restore(hwnd); }
            }
            HitId::CleanerRefreshBtn => {
                if self.live_ipc { self.start_cleaner_scan(hwnd); }
            }
            HitId::CleanerSelectSafeBtn => {
                let mut prefs = if self.live_ipc { cleaner::load_selection_prefs() } else { Default::default() };
                for t in &mut self.cleaner_targets {
                    t.selected = t.safety == SafetyTier::Safe;
                    prefs.insert(t.id.clone(), t.selected);
                }
                if self.live_ipc { cleaner::save_selection_prefs(&prefs); }
            }
            HitId::CleanerClearBtn => {
                let mut prefs = if self.live_ipc { cleaner::load_selection_prefs() } else { Default::default() };
                for t in &mut self.cleaner_targets {
                    t.selected = false;
                    prefs.insert(t.id.clone(), false);
                }
                if self.live_ipc { cleaner::save_selection_prefs(&prefs); }
            }
            _ => {}
        }
        true
    }

    fn toggle_checkbox(&mut self, cid: CheckId) {
        match cid {
            CheckId::SplitShortcuts => {
                let next = !self.split_enabled;
                self.split_enabled = next;
                self.send(StudioCommand::SetSplitEnabled, if next { 1 } else { 0 });
                self.last_polled_split = i32::MIN;
            }
            CheckId::Compact => {
                let next = !self.compact;
                self.compact = next;
                self.send(StudioCommand::SetCompact, if next { 1 } else { 0 });
                self.last_polled_state = i32::MIN;
            }
            CheckId::Overlay => {
                let next = !self.overlay_taskbar;
                self.overlay_taskbar = next;
                self.send(StudioCommand::SetOverlayTaskbar, if next { 1 } else { 0 });
                self.last_polled_backdrop = i64::MIN;
            }
            CheckId::AutoHide => {
                let next = !self.auto_hide;
                self.auto_hide = next;
                self.send(StudioCommand::SetAutoHide, if next { 1 } else { 0 });
                self.last_polled_state = i32::MIN;
            }
            CheckId::ThemeExplorer => {
                self.flush_pending_slider();
                let next = !self.theme_explorer;
                self.theme_explorer = next;
                self.send(StudioCommand::SetThemeFileExplorer, if next { 1 } else { 0 });
                self.last_polled_shell = i64::MIN;
            }
            CheckId::ThemeStart => {
                self.flush_pending_slider();
                let next = !self.theme_start;
                self.theme_start = next;
                self.send(StudioCommand::SetThemeStartMenu, if next { 1 } else { 0 });
                self.last_polled_shell = i64::MIN;
            }
            CheckId::ThemeSettings => {
                self.flush_pending_slider();
                let next = !self.theme_settings;
                self.theme_settings = next;
                self.send(StudioCommand::SetThemeWindowsSettings, if next { 1 } else { 0 });
                self.last_polled_shell = i64::MIN;
            }
            CheckId::LaunchAtSignIn => {
                let next = !self.launch_at_sign_in;
                if self.live_ipc {
                    match startup::set_enabled(next) {
                        Ok(()) => {
                            self.launch_at_sign_in = startup::is_enabled();
                            self.set_status(
                                if self.launch_at_sign_in {
                                    "Taskbar Studio will launch in the notification area when you sign in."
                                } else {
                                    "Launch at sign-in is off."
                                },
                                false,
                            );
                        }
                        Err(e) => self.set_status(e, true),
                    }
                } else {
                    self.launch_at_sign_in = next;
                }
            }
        }
    }

    fn handle_char(&mut self, ch: char) -> bool {
        if self.focus == TextFocus::None { return false; }
        let target = match self.focus {
            TextFocus::GeneralHex => &mut self.hex_text,
            TextFocus::SurfaceHex => &mut self.surface_hex_text,
            TextFocus::None => return false,
        };
        if ch == '\x08' {
            target.pop();
            return true;
        }
        if ch == '\r' {
            match self.focus {
                TextFocus::GeneralHex => self.apply_general_theme(),
                TextFocus::SurfaceHex => {
                    if let PopupMode::Surface(s, _) = self.popup {
                        if let Some(c) = RgbColor::try_parse(&self.surface_hex_text) {
                            self.commit_surface_color(s, c.to_rgb(), true);
                        }
                    }
                }
                TextFocus::None => {}
            }
            return true;
        }
        if ch == '#' || ch.is_ascii_hexdigit() {
            if target.len() < 7 {
                target.push(ch.to_ascii_uppercase());
                return true;
            }
        }
        false
    }

    fn handle_paste(&mut self, hwnd: HWND) -> bool {
        if self.focus == TextFocus::None { return false; }
        let Some(pasted) = read_clipboard_text(hwnd) else { return false; };
        let clean: String = pasted.trim().chars().filter(|&c| c == '#' || c.is_ascii_hexdigit()).take(7).map(|c| c.to_ascii_uppercase()).collect();
        if clean.is_empty() { return false; }
        match self.focus {
            TextFocus::GeneralHex => self.hex_text = clean,
            TextFocus::SurfaceHex => self.surface_hex_text = clean,
            TextFocus::None => return false,
        }
        true
    }

    fn handle_copy(&self, hwnd: HWND) {
        let text = match self.focus {
            TextFocus::GeneralHex => &self.hex_text,
            TextFocus::SurfaceHex => &self.surface_hex_text,
            TextFocus::None => return,
        };
        write_clipboard_text(hwnd, text);
    }

    #[cfg(test)]
    pub fn find_hit(&self, id: HitId) -> Option<RectF> {
        self.hits.iter().find(|h| h.id == id).map(|h| h.rect)
    }

    #[cfg(test)]
    pub fn is_hit_enabled(&self, id: HitId) -> bool {
        self.hits.iter().find(|h| h.id == id).map_or(false, |h| h.enabled)
    }

    #[cfg(test)]
    pub fn hit_test_id(&self, x: f32, y: f32) -> Option<HitId> {
        self.hit_test(x, y).map(|h| h.id)
    }
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd) == 0 { return None; }
        let h = GetClipboardData(13); // CF_UNICODETEXT
        let out = if !h.is_null() {
            let ptr = GlobalLock(h) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 64 && *ptr.add(len) != 0 { len += 1; }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                GlobalUnlock(h);
                Some(s)
            } else { None }
        } else { None };
        CloseClipboard();
        out
    }
}

fn write_clipboard_text(hwnd: HWND, text: &str) {
    let w = utf16(text);
    unsafe {
        if OpenClipboard(hwnd) == 0 { return; }
        EmptyClipboard();
        let mem = GlobalAlloc(0x0002, w.len() * 2); // GMEM_MOVEABLE
        if !mem.is_null() {
            let dst = GlobalLock(mem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), dst, w.len());
                GlobalUnlock(mem);
                SetClipboardData(13, mem);
            }
        }
        CloseClipboard();
    }
}

// --- Live Win32 Settings Window Host ---
struct SettingsWindow {
    state: StudioState,
    d2d: D2dContext,
    hwnd: HWND,
    icon: HICON,
    owns_icon: bool,
}

impl StudioState {
    fn draw_frame(&mut self, d2d: &mut D2dContext, dc: HDC, icon: HICON, w: i32, h: i32) -> bool {
        // The Direct2D DC target buffers the frame until EndDraw. Bind the
        // destination directly to avoid a second 32-bit bitmap and copy.
        if !d2d.begin_draw(dc, w, h, self.dpi) { return false; }
        self.paint(d2d);
        if !d2d.end_draw() { return false; }
        if !icon.is_null() {
            let scale = self.dpi / 96.0;
            let ir = self.icon_rect;
            let ix = (ir.left * scale).round() as i32;
            let iy = (ir.top * scale).round() as i32;
            let isz = (ir.width() * scale).round() as i32;
            unsafe { DrawIconEx(dc, ix, iy, icon, isz, isz, 0, null_mut(), 0x0003); }
        }
        true
    }
}

impl SettingsWindow {
    fn render(&mut self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rc); }
        let pw = (rc.right - rc.left).max(1);
        let ph = (rc.bottom - rc.top).max(1);
        let dpi = get_dpi_for_window(self.hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        self.state.dpi = dpi;
        self.state.client_w = pw as f32 / scale;
        self.state.client_h = ph as f32 / scale;

        self.state.draw_frame(&mut self.d2d, hdc, self.icon, pw, ph);
    }

    unsafe fn wnd_proc(&mut self, hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let scale = (self.state.dpi / 96.0).max(1.0);
        match msg {
            0x0014 => 1, // WM_ERASEBKGND
            0x000F => {
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                if !dc.is_null() {
                    self.render(dc);
                    EndPaint(hwnd, &ps);
                }
                0
            }
            0x0005 => {
                // WM_SIZE: SIZE_MINIMIZED (1) closes settings window to free 100% UI memory,
                // unless an async cleaner pause/restore/scan worker is currently running.
                if wp == 1 {
                    if self.state.should_destroy_on_minimize() {
                        DestroyWindow(hwnd);
                    }
                    return 0;
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            0x0024 => {
                // WM_GETMINMAXINFO: enforce MinWidth 640 DIP, MinHeight 500 DIP
                let mmi = lp as *mut [i32; 10];
                if !mmi.is_null() {
                    (*mmi)[6] = (640.0 * scale) as i32;
                    (*mmi)[7] = (500.0 * scale) as i32;
                }
                0
            }
            0x02E0 => {
                // WM_DPICHANGED: adopt new DPI and move/resize to Windows' suggested rect.
                let new_dpi = (wp & 0xFFFF) as f32;
                if new_dpi >= 96.0 { self.state.dpi = new_dpi; }
                let suggested = lp as *const RECT;
                if !suggested.is_null() {
                    let r = *suggested;
                    SetWindowPos(
                        hwnd, null_mut(),
                        r.left, r.top, r.right - r.left, r.bottom - r.top,
                        0x0004 | 0x0010, // SWP_NOZORDER | SWP_NOACTIVATE
                    );
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            0x0113 => {
                if wp == POLL_TIMER_ID {
                    if self.state.poll_host() { InvalidateRect(hwnd, null(), 0); }
                } else if wp == SLIDER_FLUSH_TIMER_ID {
                    KillTimer(hwnd, SLIDER_FLUSH_TIMER_ID);
                    self.state.flush_pending_slider();
                }
                0
            }
            PREVIEW_COLOR_MSG => {
                let rgb = (wp as i32) & 0xFFFFFF;
                self.state.tab = 0;
                self.state.hex_text = hex_of(rgb);
                self.state.popup = PopupMode::None;
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_CLEANER_DONE => {
                self.state.on_cleaner_done();
                InvalidateRect(hwnd, null(), 0);
                0
            }
            0x0200 => {
                let mx = (lp & 0xFFFF) as i16 as f32 / scale;
                let my = ((lp >> 16) & 0xFFFF) as i16 as f32 / scale;
                if let Some((sid, rc, min, max)) = self.state.dragging_slider {
                    let val = StudioState::slider_val_from_x(rc, min, max, mx);
                    if val != self.state.slider_value(sid) {
                        self.state.set_slider_value(sid, val, hwnd, true);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    return 0;
                }
                let next = self.state.hit_test(mx, my).filter(|h| h.enabled).map(|h| h.id);
                if next != self.state.hovered {
                    self.state.hovered = next;
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            0x0020 => {
                // WM_SETCURSOR: pointer hand on buttons/tabs/swatches/checkboxes, I-beam on hex box
                if (lp & 0xFFFF) == 1 {
                    let cursor_id = match self.state.hovered {
                        Some(HitId::GeneralHexBox | HitId::PopupHexBox) => 32513usize, // IDC_IBEAM
                        Some(HitId::PopupBox) | None => 32512usize,                    // IDC_ARROW
                        Some(_) => 32649usize,                                         // IDC_HAND
                    };
                    SetCursor(LoadCursorW(null_mut(), cursor_id as *const u16));
                    return 1;
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            0x0201 => {
                let mx = (lp & 0xFFFF) as i16 as f32 / scale;
                let my = ((lp >> 16) & 0xFFFF) as i16 as f32 / scale;
                if self.state.handle_mouse_down(hwnd, mx, my) {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            0x0202 => {
                if self.state.cancel_slider_drag(hwnd) {
                    ReleaseCapture();
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            0x0215 | 0x001F => {
                // WM_CAPTURECHANGED / WM_CANCELMODE: release stuck slider drag if Alt+Tab/UAC steals capture.
                if msg == 0x001F && self.state.dragging_slider.is_some() {
                    ReleaseCapture();
                }
                if self.state.cancel_slider_drag(hwnd) {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            0x020A => {
                // WM_MOUSEWHEEL
                if self.state.max_scroll_y > 0.0 && matches!(self.state.popup, PopupMode::None) {
                    let delta = ((wp >> 16) & 0xFFFF) as i16 as f32;
                    self.state.scroll_y = (self.state.scroll_y - delta * 0.4).clamp(0.0, self.state.max_scroll_y);
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            0x0100 => {
                // WM_KEYDOWN
                let vk = wp as i32;
                let ctrl = (GetKeyState(0x11) & (0x8000u16 as i16)) != 0;
                if vk == 0x1B && !matches!(self.state.popup, PopupMode::None) {
                    self.state.popup = PopupMode::None;
                    self.state.focus = TextFocus::None;
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
                if ctrl && vk == 0x56 && self.state.handle_paste(hwnd) {
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
                if ctrl && vk == 0x43 {
                    self.state.handle_copy(hwnd);
                    return 0;
                }
                if ctrl && vk == 0x41 && self.state.focus != TextFocus::None {
                    match self.state.focus {
                        TextFocus::GeneralHex => self.state.hex_text.clear(),
                        TextFocus::SurfaceHex => self.state.surface_hex_text.clear(),
                        TextFocus::None => {}
                    }
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
                0
            }
            0x0102 => {
                // WM_CHAR
                if let Some(ch) = char::from_u32(wp as u32) {
                    if self.state.handle_char(ch) {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0
            }
            0x0002 => {
                // WM_DESTROY
                KillTimer(hwnd, POLL_TIMER_ID);
                KillTimer(hwnd, SLIDER_FLUSH_TIMER_ID);
                self.state.flush_pending_slider();
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

thread_local! {
    static ACTIVE_SETTINGS: Cell<*mut SettingsWindow> = const { Cell::new(null_mut()) };
}

unsafe extern "system" fn settings_wnd_proc(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = ACTIVE_SETTINGS.with(|c| c.get());
    if !ptr.is_null() {
        return (*ptr).wnd_proc(hwnd, msg, wp, lp);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub fn run_settings() -> i32 {
    let Some(d2d) = D2dContext::new() else { return 1; };
    let module = unsafe { GetModuleHandleW(null()) };
    let mut icon = unsafe { LoadIconW(module, 1usize as *const u16) };
    let mut owns_icon = false;
    if icon.is_null() {
        icon = create_icon_from_ico_bytes(MAFIUM_ICON_BYTES, 48);
        owns_icon = !icon.is_null();
    }
    let cls_w = utf16(SETTINGS_CLASS);
    let title_w = utf16(SETTINGS_TITLE);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as UINT,
        style: 0x0003, // CS_HREDRAW | CS_VREDRAW
        lpfnWndProc: Some(settings_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: module,
        hIcon: icon,
        hCursor: unsafe { LoadCursorW(null_mut(), 32512usize as *const u16) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_w.as_ptr(),
        hIconSm: icon,
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        if owns_icon && !icon.is_null() { unsafe { DestroyIcon(icon); } }
        return 1;
    }

    // Center window in monitor work area, scaled to system DPI
    let mut work = RECT::default();
    unsafe { SystemParametersInfoW(0x0030, 0, &mut work as *mut RECT as *mut c_void, 0); } // SPI_GETWORKAREA
    let (ww, wh) = if work.right > work.left && work.bottom > work.top {
        (work.right - work.left, work.bottom - work.top)
    } else {
        unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) }
    };
    let tb = crate::win32::find_window(Some("Shell_TrayWnd"), None);
    let dpi = if !tb.is_null() { get_dpi_for_window(tb).max(96) as f32 } else { 96.0 };
    let scale = dpi / 96.0;
    let win_w = ((816.0 * scale) as i32).min(ww - 24);
    let win_h = ((854.0 * scale) as i32).min(wh - 24);
    let x = work.left + (ww - win_w) / 2;
    let y = work.top + (wh - win_h) / 2;

    let mut sw = SettingsWindow {
        state: StudioState::new(true),
        d2d,
        hwnd: null_mut(),
        icon,
        owns_icon,
    };
    sw.state.dpi = dpi;
    let sw_ptr: *mut SettingsWindow = &mut sw;
    ACTIVE_SETTINGS.with(|c| c.set(sw_ptr));

    const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF_0000;
    let hwnd = unsafe {
        CreateWindowExW(
            0, cls_w.as_ptr(), title_w.as_ptr(), WS_OVERLAPPEDWINDOW,
            x, y, win_w, win_h, null_mut(), null_mut(), module, null_mut(),
        )
    };
    unsafe { (*sw_ptr).hwnd = hwnd; }
    if !hwnd.is_null() {
        enable_dark_caption(hwnd);
        unsafe {
            ShowWindow(hwnd, 5);
            UpdateWindow(hwnd);
            SetTimer(hwnd, POLL_TIMER_ID, 500, null());
        }
        post_command(StudioCommand::SettingsReady, 0);
        trim_process_memory();

        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let ask_restart = unsafe {
                let s = &mut *sw_ptr;
                if s.state.pending_restart_confirm {
                    s.state.pending_restart_confirm = false;
                    Some(s.hwnd)
                } else {
                    None
                }
            };
            if let Some(owner) = ask_restart {
                // Zero &mut SettingsWindow borrows are live while MessageBoxW pumps messages.
                let text = utf16("Restarting Windows Explorer briefly reloads the desktop and taskbar. Finish any file transfers and close File Explorer windows first.");
                let cap = utf16("Restart Windows Explorer?");
                let ans = unsafe { MessageBoxW(owner, text.as_ptr(), cap.as_ptr(), 0x0000_0001 | 0x0000_0030 | 0x0000_0100) };
                if ans == 1 {
                    unsafe {
                        (*sw_ptr).state.send(StudioCommand::RepairAutoHide, 1);
                        InvalidateRect(owner, null(), 0);
                    }
                }
            }
        }
    }

    ACTIVE_SETTINGS.with(|c| c.set(null_mut()));
    sw.state.join_cleaner_worker();
    if sw.owns_icon && !sw.icon.is_null() { unsafe { DestroyIcon(sw.icon); } }
    0
}

#[cfg(test)]
pub fn render_offscreen_bgra(state: &mut StudioState, width: i32, height: i32) -> Option<Vec<u8>> {
    use crate::win32::{CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFOHEADER};
    let mut d2d = D2dContext::new()?;
    state.dpi = 96.0;
    state.client_w = width as f32;
    state.client_h = height as f32;
    let icon = create_icon_from_ico_bytes(MAFIUM_ICON_BYTES, 48);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    unsafe {
        let sdc = crate::win32::GetDC(null_mut());
        let mdc = CreateCompatibleDC(sdc);
        let bmi = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as DWORD,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(mdc, &bmi, 0, &mut bits, null_mut(), 0);
        let old = SelectObject(mdc, dib);
        let rendered = !bits.is_null() && state.draw_frame(&mut d2d, mdc, icon, width, height);
        if !icon.is_null() { DestroyIcon(icon); }
        if rendered {
            std::ptr::copy_nonoverlapping(bits as *const u8, pixels.as_mut_ptr(), pixels.len());
            for px in pixels.chunks_exact_mut(4) { px[3] = 255; }
        }
        SelectObject(mdc, old);
        DeleteObject(dib);
        DeleteDC(mdc);
        crate::win32::ReleaseDC(null_mut(), sdc);
        if !rendered { return None; }
    }
    Some(pixels)
}
