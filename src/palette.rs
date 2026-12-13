use crate::theme::{read_int_attr, try_read_attr};

pub const MAFIUM_ICON_BYTES: &[u8] = include_bytes!("mafium.ico");

pub const BRAND_COLORS: [(&str, i32); 6] = [
    ("Vermilion", 0xDF2B68),
    ("Cobalt violet", 0x8D6BE6),
    ("Deep vermilion", 0xB3154D),
    ("Deep violet", 0x5C3AB8),
    ("Charcoal", 0x131216),
    ("Alabaster", 0xF7F5F6),
];

#[allow(dead_code)]
pub fn brand_name_for(rgb: i32) -> &'static str {
    let clean = rgb & 0xFFFFFF;
    for &(name, val) in &BRAND_COLORS {
        if val == clean { return name; }
    }
    "Saved color"
}

// GlassSurface bitflags (exact wire encoding shared across IPC and studio-settings.xml)
pub const SURFACE_TASKBAR: i32 = 1;
pub const SURFACE_EXPLORER: i32 = 2;
pub const SURFACE_START: i32 = 4;
pub const SURFACE_START_PINNED: i32 = 8;
pub const SURFACE_START_FOLDERS: i32 = 16;
pub const SURFACE_SETTINGS: i32 = 32;
pub const SURFACE_TOP_LEVEL: i32 = SURFACE_TASKBAR | SURFACE_EXPLORER | SURFACE_START | SURFACE_SETTINGS;
pub const SURFACE_ALL: i32 = SURFACE_TASKBAR | SURFACE_EXPLORER | SURFACE_START
    | SURFACE_START_PINNED | SURFACE_START_FOLDERS | SURFACE_SETTINGS;

#[cfg(test)]
pub const ALL_SURFACES: [i32; 6] = [
    SURFACE_TASKBAR,
    SURFACE_EXPLORER,
    SURFACE_START,
    SURFACE_START_PINNED,
    SURFACE_START_FOLDERS,
    SURFACE_SETTINGS,
];

pub fn is_single_surface(s: i32) -> bool {
    s > 0 && (s & SURFACE_ALL) == s && (s & (s - 1)) == 0
}

pub fn surface_from_slot(slot: i32) -> i32 {
    match slot {
        1 => SURFACE_TASKBAR,
        2 => SURFACE_EXPLORER,
        3 => SURFACE_START,
        4 => SURFACE_START_PINNED,
        5 => SURFACE_START_FOLDERS,
        6 => SURFACE_SETTINGS,
        _ => 0,
    }
}

pub fn slot_from_surface(s: i32) -> usize {
    match s {
        SURFACE_TASKBAR => 1,
        SURFACE_EXPLORER => 2,
        SURFACE_START => 3,
        SURFACE_START_PINNED => 4,
        SURFACE_START_FOLDERS => 5,
        SURFACE_SETTINGS => 6,
        _ => 0,
    }
}

pub fn follows_start(s: i32) -> bool {
    s == SURFACE_START_PINNED || s == SURFACE_START_FOLDERS
}

pub fn surface_title(s: i32) -> &'static str {
    match s {
        SURFACE_TASKBAR => "Taskbar",
        SURFACE_EXPLORER => "File Explorer",
        SURFACE_START => "Start background",
        SURFACE_START_PINNED => "Start: Pinned apps",
        SURFACE_START_FOLDERS => "Start: Open folders",
        SURFACE_SETTINGS => "Windows Settings",
        _ => "Windows accent",
    }
}

#[derive(Clone, Debug)]
pub struct SwatchPalette {
    colors: [i32; 6],
    // Slot indexes from least to most recently used. Swatches stay visually in place.
    order: [usize; 6],
}

impl Default for SwatchPalette {
    fn default() -> Self { Self::new() }
}

impl SwatchPalette {
    pub fn new() -> Self {
        let mut p = Self { colors: [0; 6], order: [0, 1, 2, 3, 4, 5] };
        p.reset();
        p
    }

    pub fn count(&self) -> usize { 6 }
    pub fn get(&self, idx: usize) -> i32 { self.colors[idx] }
    #[cfg(test)]
    pub fn colors(&self) -> &[i32; 6] { &self.colors }

    fn reset(&mut self) {
        for i in 0..6 {
            self.colors[i] = BRAND_COLORS[i].1;
            self.order[i] = i;
        }
    }

    pub fn remember(&mut self, rgb: i32, protected: &[i32]) -> bool {
        if rgb < 0 || rgb > 0xFFFFFF { return false; }
        let slot: usize;
        let pos: usize;
        if let Some(found) = self.colors.iter().position(|&c| c == rgb) {
            slot = found;
            pos = self.order.iter().position(|&s| s == slot).unwrap();
            if pos == 5 { return false; }
        } else {
            let mut p = 0;
            while p < 6 && protected.contains(&self.colors[self.order[p]]) {
                p += 1;
            }
            if p == 6 { return false; }
            pos = p;
            slot = self.order[pos];
            self.colors[slot] = rgb;
        }
        for i in pos..5 {
            self.order[i] = self.order[i + 1];
        }
        self.order[5] = slot;
        true
    }

    pub fn serialize(&self) -> String {
        let mut out = String::with_capacity(48);
        for &c in &self.colors {
            out.push_str(&format!("{:06X},", c & 0xFFFFFF));
        }
        for &s in &self.order {
            out.push((b'0' + s as u8) as char);
        }
        out
    }

    pub fn load(&mut self, serialized: &str) {
        self.reset();
        if serialized.len() != 48 || serialized.bytes().any(|b| b == 0) { return; }
        let parts: Vec<&str> = serialized.split(',').collect();
        if parts.len() != 7 || parts[6].len() != 6 { return; }
        let mut vals = [0i32; 6];
        let mut slots = [0usize; 6];
        let order_bytes = parts[6].as_bytes();
        for i in 0..6 {
            if parts[i].len() != 6 { return; }
            let Ok(v) = u32::from_str_radix(parts[i], 16) else { return; };
            let vi = (v & 0xFFFFFF) as i32;
            if vals[..i].contains(&vi) { return; }
            vals[i] = vi;
            if order_bytes[i] < b'0' || order_bytes[i] > b'5' { return; }
            let si = (order_bytes[i] - b'0') as usize;
            if slots[..i].contains(&si) { return; }
            slots[i] = si;
        }
        self.colors = vals;
        self.order = slots;
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StudioCommand {
    Open = 1,
    SettingsReady = 2,
    Exit = 3,
    SetCompact = 4,
    SetRadius = 5,
    SetAutoHide = 6,
    ReadState = 9,
    SetTransparency = 10,
    RepairAutoHide = 11,
    ReadSplitState = 12,
    SetSplitWidth = 13,
    SetSplitEnabled = 14,
    ReadBackdropState = 15,
    RefreshBackdropTint = 20,
    SetOverlayTaskbar = 21,
    ReadShellThemeState = 22,
    SetThemeStartMenu = 23,
    SetThemeFileExplorer = 24,
    SetThemeWindowsSettings = 25,
    SetStartTransparency = 28,
    SetExplorerTransparency = 29,
    SetGeneralTransparency = 32,
    SetTransparencyLink = 33,
    SetStartPinnedTransparency = 34,
    SetStartFoldersTransparency = 35,
    SetSettingsTransparency = 36,
    SetColorLink = 37,
    SetSurfaceColor = 38,
    ReadColorState = 39,
    ReadColorSlot = 40,
}

impl StudioCommand {
    pub fn from_i32(v: i32) -> Option<Self> {
        Some(match v {
            1 => Self::Open,
            2 => Self::SettingsReady,
            3 => Self::Exit,
            4 => Self::SetCompact,
            5 => Self::SetRadius,
            6 => Self::SetAutoHide,
            9 => Self::ReadState,
            10 => Self::SetTransparency,
            11 => Self::RepairAutoHide,
            12 => Self::ReadSplitState,
            13 => Self::SetSplitWidth,
            14 => Self::SetSplitEnabled,
            15 => Self::ReadBackdropState,
            20 => Self::RefreshBackdropTint,
            21 => Self::SetOverlayTaskbar,
            22 => Self::ReadShellThemeState,
            23 => Self::SetThemeStartMenu,
            24 => Self::SetThemeFileExplorer,
            25 => Self::SetThemeWindowsSettings,
            28 => Self::SetStartTransparency,
            29 => Self::SetExplorerTransparency,
            32 => Self::SetGeneralTransparency,
            33 => Self::SetTransparencyLink,
            34 => Self::SetStartPinnedTransparency,
            35 => Self::SetStartFoldersTransparency,
            36 => Self::SetSettingsTransparency,
            37 => Self::SetColorLink,
            38 => Self::SetSurfaceColor,
            39 => Self::ReadColorState,
            40 => Self::ReadColorSlot,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct GlassLevels {
    pub general: i32,
    pub taskbar: i32,
    pub explorer: i32,
    pub start: i32,
    pub start_pinned: i32,
    pub start_folders: i32,
    pub settings: i32,
    pub linked: i32,
}

impl Default for GlassLevels {
    fn default() -> Self {
        Self {
            general: 45,
            taskbar: 45,
            explorer: 45,
            start: 45,
            start_pinned: 0,
            start_folders: 0,
            settings: 45,
            linked: SURFACE_TOP_LEVEL,
        }
    }
}

impl GlassLevels {
    fn pct(v: i32) -> i32 { v.clamp(0, 100) }

    pub fn load(&mut self, xml: &str) {
        let legacy = Self::pct(read_int_attr(xml, "shellTransparency", 45));
        self.start = Self::pct(read_int_attr(xml, "startTransparency", legacy));
        self.explorer = Self::pct(read_int_attr(xml, "explorerTransparency", legacy));
        self.taskbar = Self::pct(read_int_attr(xml, "transparency", 0));
        let has_settings = try_read_attr(xml, "settingsTransparency").is_some();
        self.settings = if has_settings {
            Self::pct(read_int_attr(xml, "settingsTransparency", self.start))
        } else {
            self.start
        };
        self.start_pinned = Self::pct(read_int_attr(xml, "startPinnedTransparency", 0));
        self.start_folders = Self::pct(read_int_attr(xml, "startFoldersTransparency", 0));
        self.general = Self::pct(read_int_attr(
            xml,
            "generalTransparency",
            if self.taskbar == self.explorer { self.explorer } else { self.start },
        ));
        let inherited = (if self.taskbar == self.general { SURFACE_TASKBAR } else { 0 })
            | (if self.explorer == self.general { SURFACE_EXPLORER } else { 0 })
            | (if self.start == self.general { SURFACE_START } else { 0 })
            | (if self.settings == self.general { SURFACE_SETTINGS } else { 0 });
        let has_linked = try_read_attr(xml, "linkedTransparency").is_some();
        self.linked = read_int_attr(xml, "linkedTransparency", inherited) & SURFACE_ALL;
        if has_linked && !has_settings && (self.linked & SURFACE_START) != 0 {
            self.linked |= SURFACE_SETTINGS;
        }
        self.follow_general();
    }

    fn follow_general(&mut self) {
        if (self.linked & SURFACE_TASKBAR) != 0 { self.taskbar = self.general; }
        if (self.linked & SURFACE_EXPLORER) != 0 { self.explorer = self.general; }
        if (self.linked & SURFACE_START) != 0 { self.start = self.general; }
        if (self.linked & SURFACE_SETTINGS) != 0 { self.settings = self.general; }
        if (self.linked & SURFACE_START_PINNED) != 0 { self.start_pinned = self.start; }
        if (self.linked & SURFACE_START_FOLDERS) != 0 { self.start_folders = self.start; }
    }

    pub fn set(&mut self, cmd: StudioCommand, value: i32) {
        match cmd {
            StudioCommand::SetGeneralTransparency => {
                self.general = Self::pct(value);
                self.follow_general();
            }
            StudioCommand::SetTransparencyLink => {
                let surface = value & 255;
                if !is_single_surface(surface) { return; }
                if (value & 256) != 0 { self.linked |= surface; } else { self.linked &= !surface; }
                self.follow_general();
            }
            StudioCommand::SetTransparency => {
                if (self.linked & SURFACE_TASKBAR) == 0 { self.taskbar = Self::pct(value); }
            }
            StudioCommand::SetExplorerTransparency => {
                if (self.linked & SURFACE_EXPLORER) == 0 { self.explorer = Self::pct(value); }
            }
            StudioCommand::SetStartTransparency => {
                if (self.linked & SURFACE_START) == 0 {
                    self.start = Self::pct(value);
                    self.follow_general();
                }
            }
            StudioCommand::SetStartPinnedTransparency => {
                if (self.linked & SURFACE_START_PINNED) == 0 { self.start_pinned = Self::pct(value); }
            }
            StudioCommand::SetStartFoldersTransparency => {
                if (self.linked & SURFACE_START_FOLDERS) == 0 { self.start_folders = Self::pct(value); }
            }
            StudioCommand::SetSettingsTransparency => {
                if (self.linked & SURFACE_SETTINGS) == 0 { self.settings = Self::pct(value); }
            }
            _ => {}
        }
    }
}

#[derive(Clone, Debug)]
pub struct SurfaceColors {
    pub general: i32,
    pub taskbar: i32,
    pub explorer: i32,
    pub start: i32,
    pub start_pinned: i32,
    pub start_folders: i32,
    pub settings: i32,
    pub linked: i32,
}

impl Default for SurfaceColors {
    fn default() -> Self {
        let mut s = Self {
            general: 0x8B68E6,
            taskbar: 0x8B68E6,
            explorer: 0x8B68E6,
            start: 0x8B68E6,
            start_pinned: 0,
            start_folders: 0,
            settings: 0x8B68E6,
            linked: SURFACE_ALL,
        };
        s.follow_links(0x8B68E6);
        s
    }
}

impl SurfaceColors {
    pub fn default_start_panel_rgb(start_rgb: i32) -> i32 {
        let r = (((start_rgb >> 16) & 255) + 3 * 0x17 + 2) / 4;
        let g = (((start_rgb >> 8) & 255) + 3 * 0x16 + 2) / 4;
        let b = ((start_rgb & 255) + 3 * 0x1B + 2) / 4;
        (r << 16) | (g << 8) | b
    }

    pub fn get_by_slot(&self, slot: i32) -> i32 {
        match slot {
            0 => self.general,
            1 => self.taskbar,
            2 => self.explorer,
            3 => self.start,
            4 => self.start_pinned,
            5 => self.start_folders,
            6 => self.settings,
            _ => self.general,
        }
    }

    pub fn follow_links(&mut self, general_rgb: i32) -> bool {
        let g = general_rgb & 0xFFFFFF;
        let old = (self.general, self.taskbar, self.explorer, self.start, self.start_pinned, self.start_folders, self.settings);
        self.general = g;
        if (self.linked & SURFACE_TASKBAR) != 0 { self.taskbar = g; }
        if (self.linked & SURFACE_EXPLORER) != 0 { self.explorer = g; }
        if (self.linked & SURFACE_START) != 0 { self.start = g; }
        if (self.linked & SURFACE_SETTINGS) != 0 { self.settings = g; }
        let panel = Self::default_start_panel_rgb(self.start);
        if (self.linked & SURFACE_START_PINNED) != 0 { self.start_pinned = panel; }
        if (self.linked & SURFACE_START_FOLDERS) != 0 { self.start_folders = panel; }
        old != (self.general, self.taskbar, self.explorer, self.start, self.start_pinned, self.start_folders, self.settings)
    }

    pub fn set_link(&mut self, surface: i32, follow: bool) -> bool {
        if !is_single_surface(surface) { return false; }
        let next = if follow { self.linked | surface } else { self.linked & !surface };
        if next == self.linked { return false; }
        self.linked = next;
        self.follow_links(self.general);
        true
    }

    pub fn set_custom(&mut self, surface: i32, rgb: i32) -> bool {
        if !is_single_surface(surface) { return false; }
        let val = rgb & 0xFFFFFF;
        let prev_linked = self.linked;
        let prev_val = self.get_by_slot(slot_from_surface(surface) as i32);
        self.linked &= !surface;
        match surface {
            SURFACE_TASKBAR => self.taskbar = val,
            SURFACE_EXPLORER => self.explorer = val,
            SURFACE_START => self.start = val,
            SURFACE_START_PINNED => self.start_pinned = val,
            SURFACE_START_FOLDERS => self.start_folders = val,
            SURFACE_SETTINGS => self.settings = val,
            _ => {}
        }
        let cascaded = self.follow_links(self.general);
        prev_linked != self.linked || prev_val != val || cascaded
    }

    pub fn in_use_colors(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(7);
        out.push(self.general);
        if (self.linked & SURFACE_TASKBAR) == 0 { out.push(self.taskbar); }
        if (self.linked & SURFACE_EXPLORER) == 0 { out.push(self.explorer); }
        if (self.linked & SURFACE_START) == 0 { out.push(self.start); }
        if (self.linked & SURFACE_START_PINNED) == 0 { out.push(self.start_pinned); }
        if (self.linked & SURFACE_START_FOLDERS) == 0 { out.push(self.start_folders); }
        if (self.linked & SURFACE_SETTINGS) == 0 { out.push(self.settings); }
        out
    }

    pub fn load(&mut self, xml: &str, general_rgb: i32) {
        self.general = general_rgb & 0xFFFFFF;
        self.linked = read_int_attr(xml, "linkedColors", SURFACE_ALL) & SURFACE_ALL;
        self.taskbar = read_hex_attr(xml, "taskbarColor", self.general);
        self.explorer = read_hex_attr(xml, "explorerColor", self.general);
        self.start = read_hex_attr(xml, "startColor", self.general);
        let panel = Self::default_start_panel_rgb(self.start);
        self.start_pinned = read_hex_attr(xml, "startPinnedColor", panel);
        self.start_folders = read_hex_attr(xml, "startFoldersColor", panel);
        self.settings = read_hex_attr(xml, "settingsColor", self.general);
        self.follow_links(self.general);
    }
}

fn read_hex_attr(xml: &str, name: &str, fallback: i32) -> i32 {
    if let Some(raw) = try_read_attr(xml, name) {
        if raw.len() == 6 {
            if let Ok(v) = u32::from_str_radix(raw, 16) {
                return (v & 0xFFFFFF) as i32;
            }
        }
    }
    fallback & 0xFFFFFF
}
