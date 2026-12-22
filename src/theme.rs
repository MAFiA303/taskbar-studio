use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::thread;

use crate::win32::{
    self, notify_theme_changed, utf16, DWORD, HKEY, HKEY_CURRENT_USER, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const BLACK: RgbColor = RgbColor { r: 0, g: 0, b: 0 };
    pub const WHITE: RgbColor = RgbColor { r: 255, g: 255, b: 255 };
    pub const DEFAULT_ACCENT: RgbColor = RgbColor { r: 139, g: 104, b: 230 };

    #[allow(dead_code)]
    pub const fn new(r: u8, g: u8, b: u8) -> Self { Self { r, g, b } }

    pub const fn from_rgb(rgb: i32) -> Self {
        Self { r: ((rgb >> 16) & 255) as u8, g: ((rgb >> 8) & 255) as u8, b: (rgb & 255) as u8 }
    }

    pub const fn to_rgb(self) -> i32 {
        ((self.r as i32) << 16) | ((self.g as i32) << 8) | (self.b as i32)
    }

    pub fn try_parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if hex.len() != 6 { return None; }
        let rgb = u32::from_str_radix(hex, 16).ok()?;
        Some(Self::from_rgb(rgb as i32))
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn mix(self, other: Self, amount: f64) -> Self {
        Self {
            r: (self.r as f64 + (other.r as f64 - self.r as f64) * amount).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f64 + (other.g as f64 - self.g as f64) * amount).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f64 + (other.b as f64 - self.b as f64) * amount).round().clamp(0.0, 255.0) as u8,
        }
    }

    pub fn start_tint(self) -> Self { self.mix(Self::BLACK, 0.23) }

    pub const fn to_abgr(self) -> i32 {
        (0xFF00_0000u32 | ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)) as i32
    }

    pub const fn from_abgr(value: i32) -> Self {
        let v = value as u32;
        Self { r: (v & 255) as u8, g: ((v >> 8) & 255) as u8, b: ((v >> 16) & 255) as u8 }
    }
}

pub fn hex_of(rgb: i32) -> String {
    format!("#{:06X}", rgb & 0xFFFFFF)
}

// Local application files & XML helpers (exact compatibility with studio-settings.xml and theme-backup.xml)
pub fn local_folder() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("TaskbarStudio")
}

static ATOMIC_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn save_text_atomic(content: &str, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = unsafe { crate::win32::GetCurrentProcessId() };
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = PathBuf::from(format!("{}.{}.{}.tmp", path.display(), pid, seq));
    let written = fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(content.as_bytes())?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    // The rename replaces the old file in one step. Deleting it first would leave a moment with
    // no saved file at all. Retry briefly on transient Windows sharing/access contention.
    let mut last_err = None;
    for attempt in 0..8u32 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let transient = e.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(5) | Some(32));
                last_err = Some(e);
                if !transient || attempt == 7 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(8 * (attempt + 1) as u64));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.unwrap())
}

pub fn try_read_attr<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    if xml.is_empty() { return None; }
    let space_tok = format!(" {}=\"", name);
    let idx = xml.find(&space_tok).or_else(|| {
        let tab_tok = format!("\t{}=\"", name);
        xml.find(&tab_tok)
    })?;
    let start = idx + name.len() + 3; // leading space/tab + name + ="
    let rest = &xml[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

pub fn read_bool_attr(xml: &str, name: &str, fallback: bool) -> bool {
    match try_read_attr(xml, name) {
        Some(v) if v.eq_ignore_ascii_case("true") => true,
        Some(v) if v.eq_ignore_ascii_case("false") => false,
        _ => fallback,
    }
}

pub fn read_int_attr(xml: &str, name: &str, fallback: i32) -> i32 {
    try_read_attr(xml, name)
        .and_then(|v| v.trim().parse::<i32>().ok())
        .unwrap_or(fallback)
}

pub fn try_read_value_element<'a>(xml: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let mut search = 0usize;
    while search < xml.len() {
        let rel = xml[search..].find("<Value")?;
        let tag_start = search + rel;
        let tag_end = tag_start + 6 + xml[tag_start + 6..].find('>')?;
        let header = &xml[tag_start..=tag_end];
        if try_read_attr(header, "name") == Some(name) {
            let kind = try_read_attr(header, "kind")?;
            if header.ends_with("/>") {
                return Some((kind, ""));
            }
            let close = tag_end + 1 + xml[tag_end + 1..].find("</Value>")?;
            return Some((kind, &xml[tag_end + 1..close]));
        }
        search = tag_end + 1;
    }
    None
}

// Registry helpers & ThemeStore
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const EXPLORER_ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const DWM_KEY: &str = r"Software\Microsoft\Windows\DWM";
const DESKTOP_KEY: &str = r"Control Panel\Desktop";

const SETTINGS_SPEC: [(&str, &str); 7] = [
    (DESKTOP_KEY, "AutoColorization"),
    (EXPLORER_ACCENT, "AccentPalette"),
    (EXPLORER_ACCENT, "AccentColorMenu"),
    (EXPLORER_ACCENT, "StartColorMenu"),
    (DWM_KEY, "AccentColor"),
    (PERSONALIZE, "SystemUsesLightTheme"),
    (PERSONALIZE, "ColorPrevalence"),
];

const KEY_READ: DWORD = 0x20019;
const KEY_SET_VALUE: DWORD = 0x0002;
const REG_BINARY: DWORD = 3;
const REG_DWORD: DWORD = 4;

#[derive(Clone, Debug)]
enum RegVal {
    Missing,
    Dword(i32),
    Binary(Vec<u8>),
}

pub struct ThemeStore {
    backup_path: PathBuf,
}

impl ThemeStore {
    pub fn new(backup_path: PathBuf) -> Self {
        Self { backup_path }
    }

    pub fn default_store() -> Self {
        Self::new(local_folder().join("theme-backup.xml"))
    }

    pub fn has_backup(&self) -> bool {
        self.backup_path.exists()
    }

    pub fn read_accent(&self) -> RgbColor {
        match reg_read_value(SETTINGS_SPEC[2].0, SETTINGS_SPEC[2].1) {
            Ok(RegVal::Dword(v)) => RgbColor::from_abgr(v),
            _ => RgbColor::DEFAULT_ACCENT,
        }
    }

    pub fn read_apps_light_theme(&self) -> bool {
        match reg_read_value(PERSONALIZE, "AppsUseLightTheme") {
            Ok(RegVal::Dword(0)) => false,
            _ => true,
        }
    }

    pub fn apply(&self, accent: RgbColor) -> Result<(), String> {
        let previous = capture_theme()?;
        let dark = accent.start_tint();
        let shades = [
            accent.mix(RgbColor::WHITE, 0.68),
            accent.mix(RgbColor::WHITE, 0.48),
            accent.mix(RgbColor::WHITE, 0.26),
            accent,
            dark,
            accent.mix(RgbColor::BLACK, 0.42),
            accent.mix(RgbColor::BLACK, 0.58),
        ];
        let mut palette = match &previous[1] {
            RegVal::Binary(b) if b.len() >= 32 => b.clone(),
            _ => vec![0u8; 32],
        };
        for (i, s) in shades.iter().enumerate() {
            palette[i * 4] = s.r;
            palette[i * 4 + 1] = s.g;
            palette[i * 4 + 2] = s.b;
            palette[i * 4 + 3] = 0;
        }
        let abgr = accent.to_abgr();
        let values = [
            RegVal::Dword(0),
            RegVal::Binary(palette),
            RegVal::Dword(abgr),
            RegVal::Dword(dark.to_abgr()),
            RegVal::Dword(abgr),
            RegVal::Dword(0),
            RegVal::Dword(1),
        ];
        self.apply_values_with(&previous, &values, write_with_rollback)
    }

    fn apply_values_with<W>(&self, previous: &[RegVal; 7], values: &[RegVal; 7], write_fn: W) -> Result<(), String>
    where
        W: FnOnce(&[RegVal; 7], &[RegVal; 7]) -> Result<(), String>,
    {
        // Preserve the user's original Windows theme backup across repeated applies.
        let created_backup = !self.has_backup();
        if created_backup {
            self.save_backup(previous)?;
        }
        if let Err(err) = write_fn(values, previous) {
            if created_backup {
                let _ = fs::remove_file(&self.backup_path);
            }
            return Err(err);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn apply_simulated_for_test(&self, original_abgr: i32, new_abgr: i32, fail_write: bool) -> Result<(), String> {
        let make_theme = |abgr: i32| [
            RegVal::Dword(0),
            RegVal::Binary(vec![0u8; 32]),
            RegVal::Dword(abgr),
            RegVal::Dword(abgr),
            RegVal::Dword(abgr),
            RegVal::Dword(0),
            RegVal::Dword(1),
        ];
        let prev = make_theme(original_abgr);
        let vals = make_theme(new_abgr);
        self.apply_values_with(&prev, &vals, |_, _| {
            if fail_write { Err("simulated registry error".into()) } else { Ok(()) }
        })
    }

    #[cfg(test)]
    pub fn backup_accent_for_test(&self) -> Result<i32, String> {
        let loaded = self.load_backup()?;
        match loaded[2] {
            RegVal::Dword(v) => Ok(v),
            _ => Err("missing AccentColorMenu".into()),
        }
    }

    pub fn undo(&self) -> Result<(), String> {
        let previous = self.load_backup()?;
        let current = capture_theme()?;
        write_with_rollback(&previous, &current)?;
        let _ = fs::remove_file(&self.backup_path);
        Ok(())
    }

    pub fn refresh_desktop() {
        thread::spawn(|| {
            notify_theme_changed();
        });
    }

    fn save_backup(&self, values: &[RegVal; 7]) -> Result<(), String> {
        let mut s = String::with_capacity(512);
        s.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<ThemeBackup>\r\n");
        for i in 0..7 {
            let (kind, data) = match &values[i] {
                RegVal::Missing => ("missing", String::new()),
                RegVal::Dword(v) => ("dword", v.to_string()),
                RegVal::Binary(b) => ("binary", base64_encode(b)),
            };
            s.push_str("  <Value name=\"");
            s.push_str(SETTINGS_SPEC[i].1);
            s.push_str("\" kind=\"");
            s.push_str(kind);
            s.push_str("\">");
            s.push_str(&data);
            s.push_str("</Value>\r\n");
        }
        s.push_str("</ThemeBackup>");
        save_text_atomic(&s, &self.backup_path).map_err(|e| e.to_string())
    }

    fn load_backup(&self) -> Result<[RegVal; 7], String> {
        let xml = fs::read_to_string(&self.backup_path).map_err(|e| e.to_string())?;
        let mut out: [RegVal; 7] = std::array::from_fn(|_| RegVal::Missing);
        for i in 0..7 {
            let name = SETTINGS_SPEC[i].1;
            let (kind, inner) = try_read_value_element(&xml, name)
                .ok_or_else(|| format!("The saved theme is missing {}.", name))?;
            out[i] = match kind {
                "missing" => RegVal::Missing,
                "dword" => RegVal::Dword(inner.trim().parse::<i32>().map_err(|e| e.to_string())?),
                "binary" => RegVal::Binary(base64_decode(inner.trim())?),
                _ => return Err("The saved theme has an unrecognized value type.".into()),
            };
        }
        Ok(out)
    }
}

fn capture_theme() -> Result<[RegVal; 7], String> {
    let mut out: [RegVal; 7] = std::array::from_fn(|_| RegVal::Missing);
    for i in 0..7 {
        out[i] = reg_read_value(SETTINGS_SPEC[i].0, SETTINGS_SPEC[i].1)?;
    }
    Ok(out)
}

fn write_with_rollback(values: &[RegVal; 7], previous: &[RegVal; 7]) -> Result<(), String> {
    if let Err(err) = write_theme(values, false) {
        let _ = write_theme(previous, true);
        return Err(err);
    }
    Ok(())
}

fn write_theme(values: &[RegVal; 7], attempt_all: bool) -> Result<(), String> {
    let mut first_err: Option<String> = None;
    for i in 0..7 {
        let res = reg_write_value(SETTINGS_SPEC[i].0, SETTINGS_SPEC[i].1, &values[i]);
        if let Err(e) = res {
            if !attempt_all { return Err(e); }
            if first_err.is_none() { first_err = Some(e); }
        }
    }
    if first_err.is_some() {
        return Err("Some previous Windows colors could not be restored.".into());
    }
    Ok(())
}

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PATH_NOT_FOUND: i32 = 3;

pub fn reg_error_is_missing(code: i32) -> bool {
    code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND
}

fn reg_read_value(subkey: &str, name: &str) -> Result<RegVal, String> {
    let sub_w = utf16(subkey);
    let name_w = utf16(name);
    let mut hkey: HKEY = null_mut();
    let open_rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if open_rc != 0 {
        return if reg_error_is_missing(open_rc) {
            Ok(RegVal::Missing)
        } else {
            Err(format!("Registry open failed ({}) for {}", open_rc, name))
        };
    }
    let mut kind: DWORD = 0;
    let mut len: DWORD = 0;
    let rc = unsafe { RegQueryValueExW(hkey, name_w.as_ptr(), null_mut(), &mut kind, null_mut(), &mut len) };
    if rc != 0 {
        unsafe { RegCloseKey(hkey); }
        return if reg_error_is_missing(rc) {
            Ok(RegVal::Missing)
        } else {
            Err(format!("Registry read failed ({}) for {}", rc, name))
        };
    }
    let mut buf = vec![0u8; len as usize];
    let rc2 = unsafe { RegQueryValueExW(hkey, name_w.as_ptr(), null_mut(), &mut kind, buf.as_mut_ptr(), &mut len) };
    unsafe { RegCloseKey(hkey); }
    if rc2 != 0 {
        return if reg_error_is_missing(rc2) {
            Ok(RegVal::Missing)
        } else {
            Err(format!("Registry read failed ({}) for {}", rc2, name))
        };
    }
    buf.truncate(len as usize);
    match kind {
        REG_DWORD if buf.len() >= 4 => Ok(RegVal::Dword(i32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))),
        REG_BINARY => Ok(RegVal::Binary(buf)),
        _ => Err(format!("Windows returned an unexpected format for {}.", name)),
    }
}

fn reg_write_value(subkey: &str, name: &str, val: &RegVal) -> Result<(), String> {
    let sub_w = utf16(subkey);
    let name_w = utf16(name);
    match val {
        RegVal::Missing => {
            let mut hkey: HKEY = null_mut();
            let open_rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) };
            if open_rc != 0 {
                return if reg_error_is_missing(open_rc) {
                    Ok(())
                } else {
                    Err(format!("Registry open failed ({}) for {}", open_rc, name))
                };
            }
            let del_rc = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
            unsafe { RegCloseKey(hkey); }
            if del_rc != 0 && !reg_error_is_missing(del_rc) {
                return Err(format!("Registry delete failed ({}) for {}", del_rc, name));
            }
            Ok(())
        }
        RegVal::Dword(v) => {
            let mut hkey: HKEY = null_mut();
            let rc = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut hkey, null_mut()) };
            if rc != 0 { return Err(format!("Registry open failed ({}) for {}", rc, name)); }
            let bytes = v.to_le_bytes();
            let rc2 = unsafe { RegSetValueExW(hkey, name_w.as_ptr(), 0, REG_DWORD, bytes.as_ptr(), 4) };
            unsafe { RegCloseKey(hkey); }
            if rc2 != 0 { Err(format!("Registry write failed ({}) for {}", rc2, name)) } else { Ok(()) }
        }
        RegVal::Binary(b) => {
            let mut hkey: HKEY = null_mut();
            let rc = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut hkey, null_mut()) };
            if rc != 0 { return Err(format!("Registry open failed ({}) for {}", rc, name)); }
            let rc2 = unsafe { RegSetValueExW(hkey, name_w.as_ptr(), 0, REG_BINARY, b.as_ptr(), b.len() as DWORD) };
            unsafe { RegCloseKey(hkey); }
            if rc2 != 0 { Err(format!("Registry write failed ({}) for {}", rc2, name)) } else { Ok(()) }
        }
    }
}

pub fn reg_read_string(subkey: &str, name: &str) -> Option<String> {
    let sub_w = utf16(subkey);
    let name_w = utf16(name);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return None;
    }
    let mut kind: DWORD = 0;
    let mut len: DWORD = 0;
    let rc = unsafe { RegQueryValueExW(hkey, name_w.as_ptr(), null_mut(), &mut kind, null_mut(), &mut len) };
    if rc != 0 || (kind != 1 && kind != 2) || len == 0 {
        unsafe { RegCloseKey(hkey); }
        return None;
    }
    let mut buf = vec![0u16; (len as usize + 1) / 2];
    let rc2 = unsafe { RegQueryValueExW(hkey, name_w.as_ptr(), null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len) };
    unsafe { RegCloseKey(hkey); }
    if rc2 != 0 { return None; }
    Some(win32::from_utf16_nul(&buf))
}

pub fn reg_write_string(subkey: &str, name: &str, value: &str) -> Result<(), i32> {
    let sub_w = utf16(subkey);
    let name_w = utf16(name);
    let val_w = utf16(value);
    let mut hkey: HKEY = null_mut();
    let rc = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut hkey, null_mut()) };
    if rc != 0 { return Err(rc); }
    let rc2 = unsafe { RegSetValueExW(hkey, name_w.as_ptr(), 0, 1, val_w.as_ptr() as *const u8, (val_w.len() * 2) as DWORD) };
    unsafe { RegCloseKey(hkey); }
    if rc2 != 0 { Err(rc2) } else { Ok(()) }
}

pub fn reg_delete_value(subkey: &str, name: &str) {
    let sub_w = utf16(subkey);
    let name_w = utf16(name);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) } == 0 {
        let _ = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
        unsafe { RegCloseKey(hkey); }
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 { return Err("Invalid base64 length".into()); }
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks(4) {
        let a = val(chunk[0]).ok_or("Invalid base64")?;
        let b = val(chunk[1]).ok_or("Invalid base64")?;
        out.push(((a << 2) | (b >> 4)) as u8);
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or("Invalid base64")?;
            out.push((((b & 15) << 4) | (c >> 2)) as u8);
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or("Invalid base64")?;
                out.push((((c & 3) << 6) | d) as u8);
            }
        }
    }
    Ok(out)
}
