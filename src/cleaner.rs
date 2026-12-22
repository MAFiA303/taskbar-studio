use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::theme::{local_folder, save_text_atomic};
use crate::win32::{
    current_exe_path, find_window_ex, from_utf16_nul, get_window_class_name, get_window_pid,
    query_process_image_path, quote_windows_arg, try_read_extended_style, utf16,
    window_cloaked_reason, ChangeServiceConfigW, CloseHandle, CloseServiceHandle, ControlService,
    CreateMutexW, CreateToolhelp32Snapshot, EnumDependentServicesW, EnumServicesStatusExW,
    EnumWindows, GetCurrentProcessId, GetExitCodeProcess, GetLastError, GetProcessMemoryInfo,
    GetProcessTimes, GetWindowRect, IsIconic, IsWindowVisible, OpenProcess, OpenSCManagerW,
    OpenServiceW, PostMessageW, Process32FirstW, Process32NextW, QueryServiceConfigW,
    QueryServiceStatusEx, ReleaseMutex, ShellExecuteExW, StartServiceW, TerminateProcess,
    WaitForSingleObject, BOOL, DWORD, ENUM_SERVICE_STATUS_PROCESSW, HANDLE, HWND,
    INVALID_HANDLE_VALUE, LPARAM, PROCESSENTRY32W, PROCESS_MEMORY_COUNTERS_EX,
    QUERY_SERVICE_CONFIGW, RECT, SC_HANDLE, SERVICE_STATUS, SERVICE_STATUS_PROCESS,
    SHELLEXECUTEINFOW,
};

pub const SERVICE_OP_ARG: &str = "--service-op";

const SC_MANAGER_CONNECT: DWORD = 0x0001;
const SC_MANAGER_ENUMERATE_SERVICE: DWORD = 0x0004;
const SERVICE_QUERY_CONFIG: DWORD = 0x0001;
const SERVICE_CHANGE_CONFIG: DWORD = 0x0002;
const SERVICE_QUERY_STATUS: DWORD = 0x0004;
const SERVICE_ENUMERATE_DEPENDENTS: DWORD = 0x0008;
const SERVICE_START: DWORD = 0x0010;
const SERVICE_STOP: DWORD = 0x0020;
const SERVICE_WIN32: DWORD = 0x0000_0030;
const SERVICE_ACTIVE: DWORD = 0x0000_0001;
const SERVICE_CONTROL_STOP: DWORD = 0x0000_0001;
const SERVICE_STOPPED: DWORD = 0x0000_0001;
const SERVICE_STOP_PENDING: DWORD = 0x0000_0003;
const SERVICE_RUNNING: DWORD = 0x0000_0004;
const SERVICE_AUTO_START: DWORD = 0x0000_0002;
const SERVICE_DEMAND_START: DWORD = 0x0000_0003;
const SERVICE_NO_CHANGE: DWORD = 0xFFFF_FFFF;
const PROCESS_TERMINATE: DWORD = 0x0001;
const PROCESS_QUERY_LIMITED_INFO: DWORD = 0x1000;
const PROCESS_SYNCHRONIZE: DWORD = 0x0010_0000;
const WM_CLOSE: u32 = 0x0010;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SafetyTier {
    Safe,
    Caution,
}

#[derive(Clone, Debug)]
pub struct AppTarget {
    pub id: String,
    pub name: String,
    pub hint: String,
    pub safety: SafetyTier,
    pub selected: bool,
    pub running_services: Vec<String>,
    pub paused_services: Vec<String>,
    pub running_pids: Vec<u32>,
    pub memory_mb: u32,
    pub proc_count: u32,
}

impl AppTarget {
    pub fn is_running(&self) -> bool {
        !self.running_services.is_empty() || !self.running_pids.is_empty()
    }

    pub fn is_paused_only(&self) -> bool {
        !self.is_running() && !self.paused_services.is_empty()
    }

    pub fn status_badge(&self) -> String {
        if self.is_paused_only() {
            let n = self.paused_services.len();
            if n == 1 { "Paused (1 svc)".into() } else { format!("Paused ({} svcs)", n) }
        } else if !self.running_services.is_empty() {
            let n = self.running_services.len();
            if n == 1 { format!("Service · {}", self.hint) } else { format!("{} svcs · {}", n, self.hint) }
        } else {
            self.hint.clone()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CleanResult {
    pub closed_procs: u32,
    pub stopped_services: u32,
    pub started_services: u32,
    pub failed_services: u32,
    pub freed_mb: u32,
    pub uac_cancelled: bool,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct PausedServiceRecord {
    pub name: String,
    pub orig_start_type: DWORD,
    pub display_name: String,
}

pub struct SuiteRule {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub safety: SafetyTier,
    pub match_tokens: &'static [&'static str],
}

const SUITE_RULES: &[SuiteRule] = &[
    SuiteRule {
        id: "windows_search",
        name: "Windows Search Indexer",
        hint: "Pauses disk indexing",
        safety: SafetyTier::Safe,
        match_tokens: &["wsearch", "searchindexer", "searchprotocolhost", "searchfilterhost"],
    },
    SuiteRule {
        id: "wsl",
        name: "Linux Subsystem (WSL)",
        hint: "WSL VM service",
        safety: SafetyTier::Safe,
        match_tokens: &["wslservice", "wslhost", "vmmemwsl"],
    },
    SuiteRule {
        id: "widgets",
        name: "Windows Widgets",
        hint: "Widgets & WebViews",
        safety: SafetyTier::Safe,
        match_tokens: &["widgetservice", "widgets"],
    },
    SuiteRule {
        id: "webview_bg",
        name: "Background WebViews",
        hint: "Orphaned GPU / WebViews",
        safety: SafetyTier::Safe,
        match_tokens: &[],
    },
    SuiteRule {
        id: "google_play_games",
        name: "Google Play Games",
        hint: "Emulator service",
        safety: SafetyTier::Safe,
        match_tokens: &["googleplaygames"],
    },
    SuiteRule {
        id: "razer",
        name: "Razer",
        hint: "RGB & macros pause",
        safety: SafetyTier::Safe,
        match_tokens: &["razer", "gamemanagerservice"],
    },
    SuiteRule {
        id: "xbox",
        name: "Xbox & Gaming",
        hint: "Xbox / Game Pass",
        safety: SafetyTier::Safe,
        match_tokens: &[
            "xboxservice", "gamingservices", "gameinputredist", "xboxpcapp",
            "xboxgamebar", "gamebar", "gameinputrawinputproxy",
        ],
    },
    SuiteRule {
        id: "spotify",
        name: "Spotify",
        hint: "Tray & GameBar",
        safety: SafetyTier::Safe,
        match_tokens: &["spotify"],
    },
    SuiteRule {
        id: "claude",
        name: "Claude",
        hint: "Cowork VM / tray",
        safety: SafetyTier::Safe,
        match_tokens: &["coworkvmservice", "claude"],
    },
    SuiteRule {
        id: "chatgpt",
        name: "ChatGPT",
        hint: "Codex sandbox / tray",
        safety: SafetyTier::Safe,
        match_tokens: &["codexsandboxservice", "chatgpt"],
    },
    SuiteRule {
        id: "musehub",
        name: "MuseHub",
        hint: "Background hub",
        safety: SafetyTier::Safe,
        match_tokens: &["museauthservice", "musehub", "muse.service"],
    },
    SuiteRule {
        id: "cross_device",
        name: "Cross-Device / Phone Link",
        hint: "Phone Link bg",
        safety: SafetyTier::Safe,
        match_tokens: &["crossdeviceresume", "phoneexperiencehost", "yourphone"],
    },
    SuiteRule {
        id: "gemini_launcher",
        name: "Gemini Launcher",
        hint: "Background launcher",
        safety: SafetyTier::Safe,
        match_tokens: &["geminiapplauncher"],
    },
    SuiteRule {
        id: "adobe",
        name: "Adobe Background",
        hint: "Creative Cloud bg",
        safety: SafetyTier::Safe,
        match_tokens: &[
            "adobearm", "adobeupdateservice", "agsservice", "ccxprocess",
            "cclibrary", "adobenotificationclient", "adobeipc", "creative cloud",
        ],
    },
    SuiteRule {
        id: "discord",
        name: "Discord",
        hint: "Background tray",
        safety: SafetyTier::Safe,
        match_tokens: &["discord"],
    },
    SuiteRule {
        id: "steam",
        name: "Steam",
        hint: "Game client bg",
        safety: SafetyTier::Safe,
        match_tokens: &["steamwebhelper", "steamservice", "steam"],
    },
    SuiteRule {
        id: "epic",
        name: "Epic Games",
        hint: "Launcher bg",
        safety: SafetyTier::Safe,
        match_tokens: &["epicgameslauncher", "epicwebhelper"],
    },
    SuiteRule {
        id: "tailscale",
        name: "Tailscale",
        hint: "Disconnects VPN",
        safety: SafetyTier::Caution,
        match_tokens: &["tailscale"],
    },
    SuiteRule {
        id: "pace",
        name: "PACE / iLok",
        hint: "Audio licenses",
        safety: SafetyTier::Caution,
        match_tokens: &["pacelicensedservices", "=ldsvc", "ilok"],
    },
    SuiteRule {
        id: "google_drive",
        name: "Google Drive",
        hint: "Pauses Drive sync",
        safety: SafetyTier::Caution,
        match_tokens: &["googledrivefs"],
    },
    SuiteRule {
        id: "neuraldsp",
        name: "NeuralDSP Control Panel",
        hint: "Tray icon (driver stays)",
        safety: SafetyTier::Caution,
        match_tokens: &["neuraldsp"],
    },
];

/// Suites whose tray process also launches the user's games or emulators.
const GAME_LAUNCHERS: &[&str] = &["steam", "epic", "xbox", "google_play_games"];

fn exe_stem(name: &str) -> String {
    name.to_ascii_lowercase().trim_end_matches(".exe").to_string()
}

/// Hard safety denylist for OS core, security, shell, and hardware driver processes.
pub fn is_protected_process(exe_name: &str) -> bool {
    let lower = exe_stem(exe_name);
    if lower.is_empty() { return true; }
    matches!(
        lower.as_str(),
        "system" | "registry" | "memory compression" | "idle" | "secure system"
        | "smss" | "csrss" | "wininit" | "winlogon" | "services" | "lsass" | "lsaiso"
        | "svchost" | "fontdrvhost" | "dwm" | "explorer" | "sihost" | "ctfmon"
        | "conhost" | "runtimebroker" | "audiodg" | "spoolsv" | "dllhost" | "taskhostw"
        | "backgroundtaskhost" | "dashost" | "wlanext" | "wmiprvse"
        | "shellexperiencehost" | "startmenuexperiencehost" | "shellhost" | "searchhost"
        | "textinputhost" | "applicationframehost" | "systemsettings" | "lockapp"
        | "securityhealthsystray" | "securityhealthservice" | "msmpeng" | "nissrv"
        | "smartscreen" | "taskmgr" | "cmd" | "powershell" | "pwsh" | "windowsterminal"
        | "taskbar studio" | "taskbar-studio" | "taskbar.studio"
        | "antigravity" | "crashpad_handler" | "tabtip" | "tabtip32" | "ghelper"
        | "nvcontainer" | "nvdisplay.container" | "nvidia share" | "igfxem" | "igfxtray"
        | "asussmartdisplaycontrol"
    ) || lower.starts_with("language_server")
      || lower.starts_with("rtk")
      || lower.starts_with("realtek")
      || lower.starts_with("igfx")
}

/// Hard safety denylist for Windows OS, security, GPU/audio/hardware, and virtualization services.
pub fn is_protected_service(svc_name: &str, binary_path: &str) -> bool {
    let name_l = svc_name.to_ascii_lowercase();
    let path_l = binary_path.to_ascii_lowercase();
    if name_l.is_empty() { return true; }

    // Explicitly optional consumer Windows services that are safe to manage even if under Windows\.
    // Never widen this with generic SUITE_RULES substring tokens, or a short token could punch a
    // hole through OS/driver/security protection.
    let is_known_optional = matches!(
        name_l.as_str(),
        "xboxservice" | "gamingservices" | "gamingservicesnet" | "gameinputredistservice"
        | "wsearch" | "wslservice"
    );
    if is_known_optional { return false; }

    // Protected/PPL OS services (e.g. LSM, Defender) deny QueryServiceConfigW to non-admins,
    // returning an empty binary path; never expose unknown-binary services as stoppable.
    if path_l.is_empty()
        || path_l.contains(r"\windows\system32\")
        || path_l.contains(r"\windows\syswow64\")
        || path_l.contains(r"\windows defender\")
        || path_l.contains(r"\systemroot\")
        || path_l.contains("antimalware")
        || path_l.contains("svchost.exe")
        || path_l.starts_with(r"c:\windows\")
        || path_l.starts_with(r#""c:\windows\"#)
    {
        return true;
    }

    name_l == "mdcoresvc"
        || name_l == "lsm"
        || name_l.starts_with("nv")
        || name_l.starts_with("nvidia")
        || name_l.starts_with("intel")
        || name_l.starts_with("igfx")
        || name_l.starts_with("amd")
        || name_l.starts_with("realtek")
        || name_l.starts_with("rtk")
        || name_l.starts_with("nahimic")
        || name_l.starts_with("asus")
        || name_l.starts_with("windefend")
        || name_l.starts_with("wdnis")
        || name_l.starts_with("securityhealth")
        || name_l.starts_with("vm")
        || name_l.starts_with("hns")
        || name_l.contains("defender")
        || name_l.contains("antivirus")
        || name_l.contains("audio")
        || name_l.contains("touchpad")
        || name_l.contains("ptp")
}

/// Extracts just the executable filename from a Windows service command line so suite matching
/// never false-matches user directory names (e.g. `C:\Users\steam\...` or `C:\Users\claude\...`).
pub fn binary_exe_name(binary_path: &str) -> &str {
    let trimmed = binary_path.trim_start();
    if trimmed.is_empty() { return ""; }
    let exe_path = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let bytes = trimmed.as_bytes();
        let mut found_exe = None;
        let mut search = 0usize;
        while let Some(rel) = lower[search..].find(".exe") {
            let end = search + rel + 4;
            if end == bytes.len() || bytes[end].is_ascii_whitespace() {
                found_exe = Some(&trimmed[..end]);
                break;
            }
            search = end;
        }
        found_exe.unwrap_or_else(|| trimmed.split_whitespace().next().unwrap_or(""))
    };
    exe_path.rsplit(|c| c == '\\' || c == '/').next().unwrap_or("").trim()
}

pub fn match_suite_rule(name: &str) -> Option<&'static SuiteRule> {
    let lower = exe_stem(name);
    if lower.is_empty() { return None; }
    for rule in SUITE_RULES {
        for &tok in rule.match_tokens {
            let matched = if let Some(exact) = tok.strip_prefix('=') {
                lower == exact
            } else {
                lower == tok || lower.contains(tok)
            };
            if matched {
                return Some(rule);
            }
        }
    }
    None
}

// --- Persistence: user checkbox selections & paused services ---

fn prefs_path() -> PathBuf {
    local_folder().join("cleaner-prefs.txt")
}

const PAUSED_SERVICES_FILE: &str = "paused-services.txt";

fn paused_services_path() -> PathBuf {
    local_folder().join(PAUSED_SERVICES_FILE)
}

pub fn load_selection_prefs() -> HashMap<String, bool> {
    let mut map = HashMap::new();
    let Ok(txt) = fs::read_to_string(prefs_path()) else { return map; };
    for line in txt.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let id = k.trim();
            if !id.is_empty() {
                map.insert(id.to_string(), v.trim() == "1");
            }
        }
    }
    map
}

pub fn save_selection_prefs(prefs: &HashMap<String, bool>) {
    let mut pairs: Vec<(&String, &bool)> = prefs.iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = String::new();
    for (k, v) in pairs {
        out.push_str(k);
        out.push('=');
        out.push(if *v { '1' } else { '0' });
        out.push('\n');
    }
    let _ = save_text_atomic(&out, &prefs_path());
}

pub fn set_target_selected(id: &str, selected: bool) {
    let mut prefs = load_selection_prefs();
    prefs.insert(id.to_string(), selected);
    save_selection_prefs(&prefs);
}

pub fn load_paused_services() -> Vec<PausedServiceRecord> {
    let Ok(txt) = fs::read_to_string(paused_services_path()) else { return Vec::new(); };
    parse_paused_services(&txt)
}

pub fn parse_paused_services(txt: &str) -> Vec<PausedServiceRecord> {
    let mut out = Vec::new();
    for line in txt.lines() {
        let parts: Vec<&str> = line.splitn(3, '|').collect();
        if parts.len() >= 2 && !parts[0].trim().is_empty() {
            let start_type = parts[1].trim().parse::<DWORD>().unwrap_or(SERVICE_AUTO_START);
            let display = parts.get(2).copied().unwrap_or(parts[0]).trim().to_string();
            out.push(PausedServiceRecord {
                name: parts[0].trim().to_string(),
                orig_start_type: start_type,
                display_name: display,
            });
        }
    }
    out
}

pub fn serialize_paused_services(list: &[PausedServiceRecord]) -> String {
    let mut out = String::new();
    for r in list {
        out.push_str(&format!("{}|{}|{}\n", r.name, r.orig_start_type, r.display_name.replace('|', " ")));
    }
    out
}

/// Records how to restore a service and returns whether the list changed. An existing record is
/// kept, because the service may already be on Manual from an earlier pause.
pub fn record_pause(list: &mut Vec<PausedServiceRecord>, rec: PausedServiceRecord) -> bool {
    let Some(old) = list.iter_mut().find(|r| r.name.eq_ignore_ascii_case(&rec.name)) else {
        list.push(rec);
        return true;
    };
    if old.orig_start_type != 0 || rec.orig_start_type == 0 { return false; }
    old.orig_start_type = rec.orig_start_type;
    true
}

pub fn paused_service_count() -> usize {
    load_paused_services().len()
}

// --- Live Windows Process & Service Scanner (on-demand only, 0% idle cost!) ---

#[derive(Clone, Debug, Default)]
pub struct ProcInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
    pub path: String,
    pub mem_bytes: usize,
    /// Start time in FILETIME units, or 0 when Windows denies access.
    pub created: u64,
}

struct SvcInfo {
    name: String,
    display_name: String,
    pid: u32,
    binary_path: String,
}

unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() { return String::new(); }
    let mut len = 0usize;
    while len < 512 && *ptr.add(len) != 0 { len += 1; }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

const DWM_CLOAKED_APP: u32 = 1;
const DWM_CLOAKED_SHELL: u32 = 2;
const DWM_CLOAKED_INHERITED: u32 = 4;
const WS_EX_TOOLWINDOW_STYLE: isize = 0x0000_0080;

/// Returns whether a top-level window represents an open user app.
/// Uncloaked visible windows always count (including minimized ones).
/// Windows cloaked only by the shell (`DWM_CLOAKED_SHELL`, e.g. apps on another
/// Virtual Desktop or minimized/virtual-desktop Store app frames) also count
/// unless they are tool windows, zero-sized helpers, or bare suspended
/// `Windows.UI.Core.CoreWindow` shells left behind after a Store app closes.
pub fn window_counts_as_open(
    visible: bool,
    iconic: bool,
    cloaked: u32,
    ex_style: isize,
    class_name: &str,
    has_rect: bool,
) -> bool {
    if !visible { return false; }
    if cloaked == 0 { return true; }
    if (cloaked & (DWM_CLOAKED_APP | DWM_CLOAKED_INHERITED)) != 0 || cloaked != DWM_CLOAKED_SHELL {
        return false;
    }
    if (ex_style & WS_EX_TOOLWINDOW_STYLE) != 0 { return false; }
    if class_name == "Windows.UI.Core.CoreWindow" { return false; }
    iconic || has_rect
}

/// Processes that have a window open. Minimized windows and windows on other
/// Virtual Desktops both count: the app is still in use and may hold unsaved work.
pub fn collect_open_window_pids() -> HashSet<u32> {
    unsafe extern "system" fn cb(hwnd: HWND, param: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) != 0 {
            let cloaked = window_cloaked_reason(hwnd);
            let mut class_buf = [0u16; 64];
            let len = get_window_class_name(hwnd, &mut class_buf);
            let class_name = String::from_utf16_lossy(&class_buf[..len]);
            let is_open = if cloaked == 0 {
                true
            } else {
                let iconic = IsIconic(hwnd) != 0;
                let ex_style = try_read_extended_style(hwnd);
                let mut wr = RECT::default();
                let has_rect = GetWindowRect(hwnd, &mut wr) != 0
                    && wr.right > wr.left
                    && wr.bottom > wr.top;
                window_counts_as_open(true, iconic, cloaked, ex_style, &class_name, has_rect)
            };
            if is_open {
                let set = &mut *(param as *mut HashSet<u32>);
                let pid = get_window_pid(hwnd);
                if pid != 0 { set.insert(pid); }
                // Store apps are drawn inside a frame owned by ApplicationFrameHost, so the app's
                // own process has to be looked up from the window inside that frame.
                if class_name == "ApplicationFrameWindow" {
                    let core = find_window_ex(hwnd, null_mut(), Some("Windows.UI.Core.CoreWindow"), None);
                    let app_pid = get_window_pid(core);
                    if app_pid != 0 { set.insert(app_pid); }
                }
            }
        }
        1
    }
    let mut set = HashSet::with_capacity(32);
    unsafe { EnumWindows(cb, &mut set as *mut HashSet<u32> as LPARAM); }
    set
}

fn process_created(h: HANDLE) -> u64 {
    let (mut created, mut exited, mut kernel, mut user) = (0u64, 0u64, 0u64, 0u64);
    let ok = unsafe { GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user) } != 0;
    if ok { created } else { 0 }
}

/// Private bytes and start time.
fn query_process_stats(pid: u32) -> (usize, u64) {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFO, 0, pid) };
    if h.is_null() { return (0, 0); }
    let created = process_created(h);
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
    pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as DWORD;
    let ok = unsafe { GetProcessMemoryInfo(h, &mut pmc, pmc.cb) } != 0;
    unsafe { CloseHandle(h); }
    if !ok { return (0, created); }
    (if pmc.PrivateUsage > 0 { pmc.PrivateUsage } else { pmc.WorkingSetSize }, created)
}

fn enumerate_processes() -> HashMap<u32, ProcInfo> {
    let mut out = HashMap::with_capacity(128);
    let snap = unsafe { CreateToolhelp32Snapshot(0x0000_0002, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE { return out; }
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as DWORD;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let pid = entry.th32ProcessID;
            if pid > 4 && pid != self_pid {
                let exe_name = from_utf16_nul(&entry.szExeFile);
                let path = query_process_image_path(pid).unwrap_or_default();
                let (mem_bytes, created) = query_process_stats(pid);
                out.insert(pid, ProcInfo { pid, parent_pid: entry.th32ParentProcessID, exe_name, path, mem_bytes, created });
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 { break; }
        }
    }
    unsafe { CloseHandle(snap); }
    out
}

fn query_service_binary_path(scm: SC_HANDLE, svc_name: &str) -> String {
    let w = utf16(svc_name);
    let h = unsafe { OpenServiceW(scm, w.as_ptr(), SERVICE_QUERY_CONFIG) };
    if h.is_null() { return String::new(); }
    let mut needed: DWORD = 0;
    unsafe { QueryServiceConfigW(h, null_mut(), 0, &mut needed); }
    let mut bin = String::new();
    if needed > 0 && needed <= 32_768 {
        let mut buf = vec![0u8; needed as usize];
        if unsafe { QueryServiceConfigW(h, buf.as_mut_ptr(), needed, &mut needed) } != 0 {
            let cfg = unsafe { &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW) };
            bin = unsafe { wide_ptr_to_string(cfg.lpBinaryPathName) };
        }
    }
    unsafe { CloseServiceHandle(h); }
    bin
}

fn enumerate_running_services() -> Vec<SvcInfo> {
    let mut out = Vec::new();
    let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE) };
    if scm.is_null() { return out; }

    let mut needed: DWORD = 0;
    let mut returned: DWORD = 0;
    let mut resume: DWORD = 0;
    unsafe {
        EnumServicesStatusExW(
            scm, 0, SERVICE_WIN32, SERVICE_ACTIVE,
            null_mut(), 0, &mut needed, &mut returned, &mut resume, null(),
        );
    }
    if needed > 0 && needed <= 4 * 1024 * 1024 {
        let mut buf = vec![0u8; needed as usize];
        resume = 0;
        let ok = unsafe {
            EnumServicesStatusExW(
                scm, 0, SERVICE_WIN32, SERVICE_ACTIVE,
                buf.as_mut_ptr(), needed, &mut needed, &mut returned, &mut resume, null(),
            )
        };
        if ok != 0 && returned > 0 {
            let slice = unsafe {
                std::slice::from_raw_parts(
                    buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                    returned as usize,
                )
            };
            for item in slice {
                let name = unsafe { wide_ptr_to_string(item.lpServiceName) };
                let display = unsafe { wide_ptr_to_string(item.lpDisplayName) };
                let pid = item.ServiceStatusProcess.dwProcessId;
                let binary_path = query_service_binary_path(scm, &name);
                if !is_protected_service(&name, &binary_path) {
                    out.push(SvcInfo { name, display_name: display, pid, binary_path });
                }
            }
        }
    }
    unsafe { CloseServiceHandle(scm); }
    out
}

/// Windows reuses process IDs, so a "parent" that started after its child is a stranger.
fn is_real_parent(child: &ProcInfo, parent: &ProcInfo) -> bool {
    child.created == 0 || parent.created <= child.created
}

fn ancestor_pids(pid: u32, procs: &HashMap<u32, ProcInfo>) -> Vec<u32> {
    let mut out = Vec::new();
    let Some(mut child) = procs.get(&pid) else { return out; };
    while child.parent_pid > 4 && out.len() < 8 {
        let ppid = child.parent_pid;
        if ppid == pid || out.contains(&ppid) {
            break;
        }
        let Some(parent) = procs.get(&ppid) else { break; };
        if !is_real_parent(child, parent) {
            break;
        }
        out.push(ppid);
        child = parent;
    }
    out
}

/// The apps the user has open. The scan and the closing step both use this, so an app that is
/// left off the list can't be closed as somebody else's child process.
pub struct OpenApps {
    pids: HashSet<u32>,
    exes: HashSet<String>,
}

impl OpenApps {
    pub fn find(window_pids: &HashSet<u32>, procs: &HashMap<u32, ProcInfo>) -> Self {
        let mut pids = window_pids.clone();
        // Matching by exe name covers multi-process apps (browser tabs, GPU workers). Generic
        // hosts are left out because unrelated apps share them.
        let mut exes = HashSet::new();
        for &pid in window_pids {
            let Some(p) = procs.get(&pid) else { continue; };
            let stem = exe_stem(&p.exe_name);
            if !matches!(stem.as_str(), "" | "msedgewebview2" | "svchost" | "rundll32" | "dllhost" | "conhost") {
                exes.insert(stem);
            }
            // The window may belong to a helper (Steam draws its UI in steamwebhelper) or to a
            // game. Closing the client underneath would take either one down.
            let suite = match_suite_rule(&p.exe_name).map(|r| r.id);
            for ancestor in ancestor_pids(pid, procs) {
                let Some(rule) = procs.get(&ancestor).and_then(|a| match_suite_rule(&a.exe_name)) else { continue; };
                if suite == Some(rule.id) || GAME_LAUNCHERS.contains(&rule.id) { pids.insert(ancestor); }
            }
        }
        Self { pids, exes }
    }

    fn has_open_ancestor(&self, pid: u32, procs: &HashMap<u32, ProcInfo>) -> bool {
        ancestor_pids(pid, procs).iter().any(|a| self.pids.contains(a))
    }

    fn is_off_limits(&self, p: &ProcInfo) -> bool {
        self.pids.contains(&p.pid)
            || self.exes.contains(&exe_stem(&p.exe_name))
            || is_protected_process(&p.exe_name)
    }

    fn has_suite_open(&self, id: &str, procs: &HashMap<u32, ProcInfo>) -> bool {
        self.pids.iter()
            .filter_map(|pid| procs.get(pid))
            .any(|p| match_suite_rule(&p.exe_name).map_or(false, |r| r.id == id))
    }
}

pub fn should_skip_suite_service(id: &str, procs: &HashMap<u32, ProcInfo>, open: &OpenApps) -> bool {
    if open.has_suite_open(id, procs) {
        return true;
    }
    // Active WSL shells (e.g. Windows Terminal or VS Code Remote-WSL) spawn `wsl.exe` without
    // owning a top-level window of their own; stopping WSLService tears down the running Linux VM.
    if id == "wsl" && procs.values().any(|p| exe_stem(&p.exe_name) == "wsl") {
        return true;
    }
    false
}

pub fn scan_targets() -> Vec<AppTarget> {
    scan_targets_from(&enumerate_processes())
}

fn scan_targets_from(procs: &HashMap<u32, ProcInfo>) -> Vec<AppTarget> {
    let prefs = load_selection_prefs();
    let services = enumerate_running_services();
    let open = OpenApps::find(&collect_open_window_pids(), procs);
    let paused = load_paused_services();
    let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string()).to_ascii_lowercase();

    let mut by_id: HashMap<String, AppTarget> = HashMap::new();
    let mut mem_bytes_by_id: HashMap<String, usize> = HashMap::new();
    let mut counted_pids: HashSet<(String, u32)> = HashSet::new();
    let mut service_pids: HashSet<u32> = HashSet::new();

    // 1. Add running optional / 3rd-party Windows Services
    for svc in &services {
        if svc.pid != 0 { service_pids.insert(svc.pid); }
        let bin_exe = binary_exe_name(&svc.binary_path);
        let (id, name, hint, safety) = if let Some(rule) = match_suite_rule(&svc.name)
            .or_else(|| match_suite_rule(&svc.display_name))
            .or_else(|| if bin_exe.is_empty() { None } else { match_suite_rule(bin_exe) })
        {
            (rule.id.to_string(), rule.name.to_string(), rule.hint.to_string(), rule.safety)
        } else {
            let id = format!("svc:{}", svc.name.to_ascii_lowercase());
            let disp = if svc.display_name.is_empty() { svc.name.clone() } else { svc.display_name.clone() };
            (id, disp, "3rd-party service".to_string(), SafetyTier::Caution)
        };
        // Never stop backing services for any suite the user actively has open (Claude CoworkVM,
        // ChatGPT Codex sandbox, Xbox/Steam/Epic/Google Play Games, Razer, active WSL, etc.).
        if should_skip_suite_service(&id, procs, &open) { continue; }

        let default_sel = safety == SafetyTier::Safe;
        let selected = prefs.get(&id).copied().unwrap_or(default_sel);
        let entry = by_id.entry(id.clone()).or_insert_with(|| AppTarget {
            id: id.clone(),
            name,
            hint,
            safety,
            selected,
            running_services: Vec::new(),
            paused_services: Vec::new(),
            running_pids: Vec::new(),
            memory_mb: 0,
            proc_count: 0,
        });
        if !entry.running_services.contains(&svc.name) {
            entry.running_services.push(svc.name.clone());
        }
        if svc.pid != 0 && counted_pids.insert((id.clone(), svc.pid)) {
            entry.proc_count += 1;
            if let Some(p) = procs.get(&svc.pid) {
                *mem_bytes_by_id.entry(id).or_insert(0) += p.mem_bytes;
            }
        }
    }

    // 2. Add non-service background / tray processes (never touching open apps or their children!)
    // Also attach background msedgewebview2 GPU/renderer trees to their parent suite (e.g. SearchHost,
    // Spotify, Widgets) or to "Background WebViews" if their parent app already exited (orphaned VRAM!).
    for p in procs.values() {
        if service_pids.contains(&p.pid) || open.pids.contains(&p.pid) || open.has_open_ancestor(p.pid, procs) {
            continue;
        }
        let exe_l = exe_stem(&p.exe_name);

        if exe_l == "msedgewebview2" {
            // Walk up ancestor chain (bounded, PID-reuse-safe, cycle-safe) to see who owns this WebView2 tree
            let mut cur_child = p;
            let mut visited: Vec<u32> = Vec::with_capacity(8);
            let mut owner_visible = false;
            let mut owner_rule: Option<&'static SuiteRule> = None;
            let mut alive_non_webview_parent = false;
            while cur_child.parent_pid > 4 && visited.len() < 8 {
                let ppid = cur_child.parent_pid;
                if ppid == p.pid || visited.contains(&ppid) {
                    break;
                }
                let Some(parent) = procs.get(&ppid) else { break; };
                if !is_real_parent(cur_child, parent) {
                    break;
                }
                visited.push(ppid);
                if open.pids.contains(&ppid) {
                    owner_visible = true;
                    break;
                }
                let p_exe_l = exe_stem(&parent.exe_name);
                if p_exe_l != "msedgewebview2" {
                    alive_non_webview_parent = true;
                    if open.exes.contains(&p_exe_l) {
                        owner_visible = true;
                    } else {
                        owner_rule = match_suite_rule(&parent.exe_name);
                    }
                    break;
                }
                cur_child = parent;
            }
            if owner_visible { continue; }
            let target_rule = if let Some(r) = owner_rule {
                r
            } else if !alive_non_webview_parent {
                // Orphaned WebView2 tree (parent exited, e.g. Spotify GameBar widget leftover)
                SUITE_RULES.iter().find(|r| r.id == "webview_bg").unwrap()
            } else {
                continue;
            };
            let id = target_rule.id.to_string();
            let default_sel = target_rule.safety == SafetyTier::Safe;
            let selected = prefs.get(&id).copied().unwrap_or(default_sel);
            let entry = by_id.entry(id.clone()).or_insert_with(|| AppTarget {
                id: id.clone(),
                name: target_rule.name.to_string(),
                hint: target_rule.hint.to_string(),
                safety: target_rule.safety,
                selected,
                running_services: Vec::new(),
                paused_services: Vec::new(),
                running_pids: Vec::new(),
                memory_mb: 0,
                proc_count: 0,
            });
            if counted_pids.insert((id.clone(), p.pid)) {
                entry.running_pids.push(p.pid);
                entry.proc_count += 1;
                *mem_bytes_by_id.entry(id).or_insert(0) += p.mem_bytes;
            }
            continue;
        }

        if open.is_off_limits(p) { continue; }

        let matched_rule = match_suite_rule(&p.exe_name);
        let path_l = p.path.to_ascii_lowercase();
        let is_windows_bin = path_l.is_empty() || path_l.starts_with(&win_dir);

        let (id, name, hint, safety) = if let Some(rule) = matched_rule {
            (rule.id.to_string(), rule.name.to_string(), rule.hint.to_string(), rule.safety)
        } else {
            // Auto-discover any other non-Windows background app using >= 8 MB
            if is_windows_bin || p.mem_bytes < 8 * 1024 * 1024 { continue; }
            let stem = p.exe_name.trim_end_matches(".exe");
            let id = format!("proc:{}", stem.to_ascii_lowercase());
            (id, stem.to_string(), "Background app".to_string(), SafetyTier::Caution)
        };

        let default_sel = safety == SafetyTier::Safe;
        let selected = prefs.get(&id).copied().unwrap_or(default_sel);
        let entry = by_id.entry(id.clone()).or_insert_with(|| AppTarget {
            id: id.clone(),
            name,
            hint,
            safety,
            selected,
            running_services: Vec::new(),
            paused_services: Vec::new(),
            running_pids: Vec::new(),
            memory_mb: 0,
            proc_count: 0,
        });
        if counted_pids.insert((id.clone(), p.pid)) {
            entry.running_pids.push(p.pid);
            entry.proc_count += 1;
            *mem_bytes_by_id.entry(id).or_insert(0) += p.mem_bytes;
        }
    }

    // 3. Attach any previously paused services so user can see and restore them
    for ps in &paused {
        let (id, name, hint, safety) = if let Some(rule) = match_suite_rule(&ps.name)
            .or_else(|| match_suite_rule(&ps.display_name))
        {
            (rule.id.to_string(), rule.name.to_string(), rule.hint.to_string(), rule.safety)
        } else {
            let id = format!("svc:{}", ps.name.to_ascii_lowercase());
            (id, ps.display_name.clone(), "3rd-party service".to_string(), SafetyTier::Caution)
        };
        let default_sel = safety == SafetyTier::Safe;
        let selected = prefs.get(&id).copied().unwrap_or(default_sel);
        let entry = by_id.entry(id.clone()).or_insert_with(|| AppTarget {
            id,
            name,
            hint,
            safety,
            selected,
            running_services: Vec::new(),
            paused_services: Vec::new(),
            running_pids: Vec::new(),
            memory_mb: 0,
            proc_count: 0,
        });
        if !entry.running_services.iter().any(|s| s.eq_ignore_ascii_case(&ps.name))
            && !entry.paused_services.contains(&ps.name)
        {
            entry.paused_services.push(ps.name.clone());
        }
    }

    let mut list: Vec<AppTarget> = by_id
        .into_values()
        .map(|mut t| {
            let bytes = mem_bytes_by_id.get(&t.id).copied().unwrap_or(0);
            t.memory_mb = ((bytes + 512 * 1024) / (1024 * 1024)) as u32;
            t
        })
        .collect();

    list.sort_by(|a, b| {
        b.is_running().cmp(&a.is_running())
            .then_with(|| b.selected.cmp(&a.selected))
            .then_with(|| b.memory_mb.cmp(&a.memory_mb))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    list
}

// --- Execution: Graceful User-Mode Stop + On-Demand Elevated Service Stop/Restore ---

/// Expands a set of root PIDs to include all descendant child processes (e.g. WebView2
/// browser/GPU/renderer/crashpad helpers) so closing a parent never leaves orphaned VRAM hogs.
pub fn expand_process_tree(roots: &[u32], pid_to_parent: &[(u32, u32)]) -> Vec<u32> {
    let mut set: HashSet<u32> = roots.iter().copied().collect();
    let mut out: Vec<u32> = roots.to_vec();
    loop {
        let mut added = false;
        for &(pid, ppid) in pid_to_parent {
            if pid > 4 && set.contains(&ppid) && set.insert(pid) {
                out.push(pid);
                added = true;
            }
        }
        if !added { break; }
    }
    out
}

/// Decides which processes to close for `roots`: each root plus its helpers. An open app or
/// protected process stops the walk, so everything beneath it is left alone too.
pub fn plan_closures(roots: &[u32], procs: &HashMap<u32, ProcInfo>, open: &OpenApps) -> Vec<u32> {
    let roots: Vec<u32> = roots
        .iter()
        .copied()
        .filter(|pid| procs.get(pid).map_or(false, |p| !open.is_off_limits(p)) && !open.has_open_ancestor(*pid, procs))
        .collect();
    // Windows reuses process IDs, so a "parent" that started after its child is a stranger.
    let is_real_child = |p: &ProcInfo| {
        procs.get(&p.parent_pid).map_or(false, |parent| is_real_parent(p, parent))
    };
    let links: Vec<(u32, u32)> = procs
        .values()
        .filter(|p| !open.is_off_limits(p) && is_real_child(p))
        .map(|p| (p.pid, p.parent_pid))
        .collect();
    expand_process_tree(&roots, &links)
}

/// Re-evaluates which planned PIDs are still idle after the `WM_CLOSE` grace period by merging
/// fresh process metadata so newly spawned dialogs, sibling windows, or launched games are
/// resolved and protected, while target handles remain pinned to selection-time identities.
pub fn plan_still_idle(
    plan: &[u32],
    selection_procs: &HashMap<u32, ProcInfo>,
    fresh_procs: &HashMap<u32, ProcInfo>,
    open_windows: &HashSet<u32>,
) -> HashSet<u32> {
    let mut merged = selection_procs.clone();
    for (&pid, proc_info) in fresh_procs {
        merged.insert(pid, proc_info.clone());
    }
    let open_now = OpenApps::find(open_windows, &merged);
    plan_closures(plan, &merged, &open_now).into_iter().collect()
}

fn recheck_still_idle(plan: &[u32], selection_procs: &HashMap<u32, ProcInfo>) -> HashSet<u32> {
    let fresh = enumerate_processes();
    let open_windows = collect_open_window_pids();
    plan_still_idle(plan, selection_procs, &fresh, &open_windows)
}

/// Opens a process for closing, unless its ID now belongs to a different program.
fn open_for_closing(pid: u32, created: u64) -> Option<HANDLE> {
    if created == 0 { return None; }
    let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFO;
    let h = unsafe { OpenProcess(access, 0, pid) };
    if h.is_null() { return None; }
    if process_created(h) == created { return Some(h); }
    unsafe { CloseHandle(h); }
    None
}

fn close_user_pids_gracefully(pids: &[u32], procs: &HashMap<u32, ProcInfo>) -> u32 {
    if pids.is_empty() { return 0; }
    let plan = plan_closures(pids, procs, &OpenApps::find(&collect_open_window_pids(), procs));
    // Holding a handle keeps Windows from reusing the process ID until we are done.
    let targets: Vec<(u32, HANDLE)> = plan
        .iter()
        .filter_map(|&pid| open_for_closing(pid, procs.get(&pid)?.created).map(|h| (pid, h)))
        .collect();
    let target_set: HashSet<u32> = targets.iter().map(|&(pid, _)| pid).collect();

    unsafe extern "system" fn post_close_cb(hwnd: HWND, param: LPARAM) -> BOOL {
        let set = &*(param as *const HashSet<u32>);
        let pid = get_window_pid(hwnd);
        // A window may have opened after planning. Only ask hidden tray windows to close.
        if set.contains(&pid) && IsWindowVisible(hwnd) == 0 {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        1
    }
    unsafe { EnumWindows(post_close_cb, &target_set as *const HashSet<u32> as LPARAM); }

    let has_exited = |h: HANDLE| unsafe { WaitForSingleObject(h, 0) } == 0;
    let deadline = Instant::now() + Duration::from_millis(550);
    while Instant::now() < deadline {
        if targets.iter().all(|&(_, h)| has_exited(h)) { break; }
        thread::sleep(Duration::from_millis(50));
    }

    // Anything that has a window by now is asking the user something (a save prompt, say) or was
    // just opened (including newly spawned dialogs/games), so it no longer qualifies.
    let still_idle = recheck_still_idle(&plan, procs);
    let mut closed = 0u32;
    for &(pid, h) in &targets {
        if has_exited(h) || (still_idle.contains(&pid) && unsafe { TerminateProcess(h, 0) } != 0) {
            closed += 1;
        }
        unsafe { CloseHandle(h); }
    }
    closed
}

const CLEANER_OP_MUTEX: &str = r"Local\TaskbarStudio.CleanerOp";
static SERVICE_OP_SEQ: AtomicU64 = AtomicU64::new(0);

struct CleanerOpLock(HANDLE);

impl CleanerOpLock {
    fn try_acquire() -> Option<Self> {
        let name = utf16(CLEANER_OP_MUTEX);
        let h = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if h.is_null() { return None; }
        let wait = unsafe { WaitForSingleObject(h, 0) };
        // WAIT_OBJECT_0 (0) or WAIT_ABANDONED (0x80) both grant ownership.
        if wait == 0 || wait == 0x0000_0080 {
            Some(Self(h))
        } else {
            unsafe { CloseHandle(h); }
            None
        }
    }
}

impl Drop for CleanerOpLock {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ReleaseMutex(self.0);
                CloseHandle(self.0);
            }
            self.0 = null_mut();
        }
    }
}

pub fn parse_service_op_result(text: &str) -> Option<(u32, u32)> {
    let mut ok_count = None;
    let mut fail_count = None;
    for part in text.split_whitespace() {
        if let Some(v) = part.strip_prefix("ok=") { ok_count = v.parse().ok(); }
        if let Some(v) = part.strip_prefix("fail=") { fail_count = v.parse().ok(); }
    }
    Some((ok_count?, fail_count?))
}

pub fn parse_restore_plan(plan_body: &str) -> Vec<PausedServiceRecord> {
    let mut list = parse_paused_services(plan_body);
    // Dependents were stopped & recorded before their parent, so restore in LIFO order.
    list.reverse();
    list
}

pub fn remove_paused_service_record(paused_path: &Path, svc_name: &str) -> bool {
    let Ok(txt) = fs::read_to_string(paused_path) else { return true; };
    let mut list = parse_paused_services(&txt);
    let before = list.len();
    list.retain(|r| !r.name.eq_ignore_ascii_case(svc_name));
    if list.len() == before {
        return true;
    }
    if list.is_empty() {
        fs::remove_file(paused_path).is_ok()
    } else {
        save_text_atomic(&serialize_paused_services(&list), paused_path).is_ok()
    }
}

enum ServiceOpError {
    Cancelled,
    Failed,
    StillRunning,
}

fn run_elevated_service_op(plan_content: &str, service_count: usize, hwnd_owner: HWND) -> Result<(u32, u32), ServiceOpError> {
    let dir = local_folder();
    let _ = fs::create_dir_all(&dir);
    let pid = unsafe { GetCurrentProcessId() };
    let seq = SERVICE_OP_SEQ.fetch_add(1, Ordering::Relaxed);
    let plan_path = dir.join(format!("service-op.{}.{}.plan", pid, seq));
    let res_path = dir.join(format!("service-op.{}.{}.result", pid, seq));
    let _ = fs::remove_file(&res_path);
    if save_text_atomic(plan_content, &plan_path).is_err() {
        return Err(ServiceOpError::Failed);
    }

    let exe = current_exe_path();
    let params = format!(
        "{} {} {}",
        SERVICE_OP_ARG,
        quote_windows_arg(&plan_path.to_string_lossy()),
        quote_windows_arg(&res_path.to_string_lossy()),
    );
    let verb_w = utf16("runas");
    let exe_w = utf16(&exe);
    let params_w = utf16(&params);

    let mut sei: SHELLEXECUTEINFOW = unsafe { zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as DWORD;
    sei.fMask = 0x0000_0040 | 0x0000_0400; // SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI
    sei.hwnd = hwnd_owner;
    sei.lpVerb = verb_w.as_ptr();
    sei.lpFile = exe_w.as_ptr();
    sei.lpParameters = params_w.as_ptr();
    sei.nShow = 0; // SW_HIDE

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        let _ = fs::remove_file(&plan_path);
        const ERROR_CANCELLED: DWORD = 1223;
        return Err(if err == ERROR_CANCELLED { ServiceOpError::Cancelled } else { ServiceOpError::Failed });
    }
    let mut finished = true;
    let mut exit_code: DWORD = 0;
    if !sei.hProcess.is_null() {
        // Each service can take several seconds, and so can the services that depend on it.
        let wait_ms = 30_000 + 12_000 * service_count.min(100) as DWORD;
        unsafe {
            finished = WaitForSingleObject(sei.hProcess, wait_ms) == 0;
            if finished && GetExitCodeProcess(sei.hProcess, &mut exit_code) == 0 {
                exit_code = 1;
            }
            CloseHandle(sei.hProcess);
        }
    }
    if !finished {
        // Keep plan_path/res_path alive while the elevated worker is still running.
        return Err(ServiceOpError::StillRunning);
    }
    let _ = fs::remove_file(&plan_path);
    let res_text = fs::read_to_string(&res_path).ok();
    let _ = fs::remove_file(&res_path);
    if exit_code != 0 {
        return Err(ServiceOpError::Failed);
    }
    let Some((ok_count, fail_count)) = res_text.as_deref().and_then(parse_service_op_result) else {
        return Err(ServiceOpError::Failed);
    };
    Ok((ok_count, fail_count))
}

/// Applies the rows the user ticked to a fresh scan. Rows they never saw stay unticked, even
/// ones that would be selected by default.
pub fn apply_shown_selection(shown: &[AppTarget], mut fresh: Vec<AppTarget>) -> Vec<AppTarget> {
    let ticked: HashSet<&str> = shown
        .iter()
        .filter(|t| t.selected && t.is_running())
        .map(|t| t.id.as_str())
        .collect();
    for t in &mut fresh { t.selected = ticked.contains(t.id.as_str()); }
    fresh
}

/// Pauses the rows ticked in Settings. That list can be hours old, so it only says what to
/// pause; which processes to close comes from a new scan.
pub fn pause_shown(shown: &[AppTarget], hwnd_owner: HWND) -> CleanResult {
    let Some(_lock) = CleanerOpLock::try_acquire() else {
        return CleanResult { message: "Another pause or restore is already running.".into(), ..Default::default() };
    };
    let procs = enumerate_processes();
    let targets = apply_shown_selection(shown, scan_targets_from(&procs));
    pause_selected(&targets, &procs, hwnd_owner)
}

pub fn pause_saved_selection(hwnd_owner: HWND) -> CleanResult {
    let Some(_lock) = CleanerOpLock::try_acquire() else {
        return CleanResult { message: "Another pause or restore is already running.".into(), ..Default::default() };
    };
    let procs = enumerate_processes();
    let targets = scan_targets_from(&procs);
    pause_selected(&targets, &procs, hwnd_owner)
}

fn pause_selected(targets: &[AppTarget], procs: &HashMap<u32, ProcInfo>, hwnd_owner: HWND) -> CleanResult {
    let mut still_working = false;
    let mut pids = Vec::new();
    let mut services = Vec::new();
    let mut est_mb = 0u32;
    for t in targets {
        if !t.selected || !t.is_running() { continue; }
        est_mb = est_mb.saturating_add(t.memory_mb);
        for &p in &t.running_pids {
            if !pids.contains(&p) { pids.push(p); }
        }
        for s in &t.running_services {
            if !services.contains(s) { services.push(s.clone()); }
        }
    }

    let mut out = CleanResult { freed_mb: est_mb, ..Default::default() };
    if pids.is_empty() && services.is_empty() {
        out.message = "No selected background apps are running.".into();
        return out;
    }

    out.closed_procs = close_user_pids_gracefully(&pids, procs);

    if !services.is_empty() {
        let mut plan = String::from("stop\n");
        for s in &services {
            plan.push_str(s);
            plan.push('\n');
        }
        match run_elevated_service_op(&plan, services.len(), hwnd_owner) {
            Ok((stopped, failed)) => {
                out.stopped_services = stopped;
                out.failed_services = failed;
            }
            Err(ServiceOpError::StillRunning) => still_working = true,
            Err(e) => {
                out.uac_cancelled = matches!(e, ServiceOpError::Cancelled);
                out.failed_services = services.len() as u32;
            }
        }
    }

    out.message = if still_working {
        "Windows is still stopping some services. Click Refresh in a minute.".into()
    } else if out.uac_cancelled {
        if out.closed_procs > 0 {
            format!("Closed {} app(s); admin prompt cancelled for services.", out.closed_procs)
        } else {
            "Admin prompt cancelled — Windows Services were not stopped.".into()
        }
    } else if out.stopped_services > 0 && out.closed_procs > 0 {
        format!(
            "Paused {} service(s) and {} background process(es) (~{} MB).",
            out.stopped_services, out.closed_procs, out.freed_mb
        )
    } else if out.stopped_services > 0 {
        format!("Paused {} service(s) (~{} MB). Click Restore paused anytime.", out.stopped_services, out.freed_mb)
    } else if out.closed_procs > 0 {
        format!("Closed {} background process(es) (~{} MB).", out.closed_procs, out.freed_mb)
    } else {
        "Selected items could not be stopped (some may be protected by Windows).".into()
    };
    out
}

pub fn restore_paused(hwnd_owner: HWND) -> CleanResult {
    let Some(_lock) = CleanerOpLock::try_acquire() else {
        return CleanResult { message: "Another pause or restore is already running.".into(), ..Default::default() };
    };
    let paused = load_paused_services();
    let mut out = CleanResult::default();
    if paused.is_empty() {
        out.message = "No paused services to restore.".into();
        return out;
    }
    let mut plan = String::from("restore\n");
    for r in &paused {
        plan.push_str(&format!("{}|{}|{}\n", r.name, r.orig_start_type, r.display_name));
    }
    match run_elevated_service_op(&plan, paused.len(), hwnd_owner) {
        Ok((started, failed)) => {
            out.started_services = started;
            out.failed_services = failed;
            out.message = if failed == 0 {
                if started == 0 {
                    "Cleared stale paused service record(s) (no longer installed).".into()
                } else {
                    format!("Restored {} paused service(s).", started)
                }
            } else {
                format!("Restored {} service(s) ({} could not start).", started, failed)
            };
        }
        Err(e) => {
            out.uac_cancelled = matches!(e, ServiceOpError::Cancelled);
            if matches!(e, ServiceOpError::Failed) {
                out.failed_services = paused.len() as u32;
            }
            out.message = match e {
                ServiceOpError::Cancelled => "Admin prompt cancelled — paused services were not restored.",
                ServiceOpError::StillRunning => "Windows is still starting some services. Click Refresh in a minute.",
                ServiceOpError::Failed => "Could not complete elevated service operation.",
            }.into();
        }
    }
    out
}

// --- Elevated CLI Handler (`Taskbar Studio.exe --service-op <plan> <result>`) ---

/// Access masks for opening a service to stop/restore: try with SERVICE_CHANGE_CONFIG
/// first (regular Win32 services), then fall back without it for MSIX packaged services
/// (TYPE 0x210 WIN32_PACKAGED_PROCESS like Claude CoworkVMService & Xbox GamingServices)
/// whose DACL grants SERVICE_STOP/SERVICE_START to admins but denies SERVICE_CHANGE_CONFIG.
pub const fn service_stop_access_masks() -> (DWORD, DWORD) {
    let base = SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG | SERVICE_ENUMERATE_DEPENDENTS;
    (base | SERVICE_CHANGE_CONFIG, base)
}

pub const fn service_restore_access_masks() -> (DWORD, DWORD) {
    let base = SERVICE_START | SERVICE_QUERY_STATUS;
    (base | SERVICE_CHANGE_CONFIG, base)
}

fn stop_single_service(
    scm: SC_HANDLE,
    svc_name: &str,
    paused_out: &mut Vec<PausedServiceRecord>,
    save: &dyn Fn(&[PausedServiceRecord]) -> bool,
) -> bool {
    let w = utf16(svc_name);
    let (full_mask, fallback_mask) = service_stop_access_masks();
    let mut can_change_config = true;
    let mut h = unsafe { OpenServiceW(scm, w.as_ptr(), full_mask) };
    if h.is_null() {
        can_change_config = false;
        h = unsafe { OpenServiceW(scm, w.as_ptr(), fallback_mask) };
    }
    if h.is_null() { return false; }

    // 1. Read original start type + display name before modifying. Default to 0 so a failed
    // QueryServiceConfigW never fabricates SERVICE_AUTO_START.
    let mut orig_start: DWORD = 0;
    let mut disp_name = svc_name.to_string();
    let mut needed: DWORD = 0;
    unsafe { QueryServiceConfigW(h, null_mut(), 0, &mut needed); }
    if needed > 0 && needed <= 32_768 {
        let mut buf = vec![0u8; needed as usize];
        if unsafe { QueryServiceConfigW(h, buf.as_mut_ptr(), needed, &mut needed) } != 0 {
            let cfg = unsafe { &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW) };
            if can_change_config { orig_start = cfg.dwStartType; }
            let d = unsafe { wide_ptr_to_string(cfg.lpDisplayName) };
            if !d.is_empty() { disp_name = d; }
        }
    }

    // 2. Stop any active dependent services first
    let mut dep_needed: DWORD = 0;
    let mut dep_count: DWORD = 0;
    unsafe { EnumDependentServicesW(h, SERVICE_ACTIVE, null_mut(), 0, &mut dep_needed, &mut dep_count); }
    if dep_needed > 0 && dep_needed <= 256 * 1024 {
        let mut dep_buf = vec![0u8; dep_needed as usize];
        if unsafe { EnumDependentServicesW(h, SERVICE_ACTIVE, dep_buf.as_mut_ptr(), dep_needed, &mut dep_needed, &mut dep_count) } != 0 {
            // ENUM_SERVICE_STATUSW has { lpServiceName, lpDisplayName, SERVICE_STATUS } (7*4 + 2*ptr = 48 bytes on x64)
            #[repr(C)]
            struct EnumSvcStatusW {
                name: *mut u16,
                disp: *mut u16,
                status: SERVICE_STATUS,
            }
            let deps = unsafe {
                std::slice::from_raw_parts(dep_buf.as_ptr() as *const EnumSvcStatusW, dep_count as usize)
            };
            for dep in deps {
                let dname = unsafe { wide_ptr_to_string(dep.name) };
                if !dname.is_empty() {
                    let dbin = query_service_binary_path(scm, &dname);
                    if !is_protected_service(&dname, &dbin) {
                        stop_single_service(scm, &dname, paused_out, save);
                    }
                }
            }
        }
    }

    // 3. Save how to restore this service before changing it, so an interruption at any later
    // point still leaves it restorable. Without a saved record, don't touch the service.
    let switch_to_manual = can_change_config && orig_start == SERVICE_AUTO_START;
    let before = paused_out.clone();
    let recorded = record_pause(paused_out, PausedServiceRecord {
        name: svc_name.to_string(),
        orig_start_type: if switch_to_manual { orig_start } else { 0 },
        display_name: disp_name,
    });
    if recorded && !save(paused_out) {
        *paused_out = before;
        unsafe { CloseServiceHandle(h); }
        return false;
    }

    // 4. Switch Auto-start -> Demand/Manual temporarily when permitted so SCM won't auto-respawn it
    let mut changed_config = false;
    if switch_to_manual {
        changed_config = unsafe {
            ChangeServiceConfigW(
                h, SERVICE_NO_CHANGE, SERVICE_DEMAND_START, SERVICE_NO_CHANGE,
                null(), null(), null_mut(), null(), null(), null(), null(),
            )
        } != 0;
    }

    // 5. Send SERVICE_CONTROL_STOP and wait up to 6s for SERVICE_STOPPED
    let mut st = SERVICE_STATUS::default();
    let _ = unsafe { ControlService(h, SERVICE_CONTROL_STOP, &mut st) };
    let mut last_state = st.dwCurrentState;
    let mut stopped = last_state == SERVICE_STOPPED;
    let deadline = Instant::now() + Duration::from_secs(6);
    while !stopped && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(120));
        let mut ssp = SERVICE_STATUS_PROCESS::default();
        let mut bn: DWORD = 0;
        if unsafe {
            QueryServiceStatusEx(h, 0, &mut ssp as *mut _ as *mut u8, size_of::<SERVICE_STATUS_PROCESS>() as DWORD, &mut bn)
        } != 0 {
            last_state = ssp.dwCurrentState;
            if last_state == SERVICE_STOPPED {
                stopped = true;
                break;
            }
        }
    }

    if !stopped && last_state != SERVICE_STOP_PENDING {
        // Only roll back when the stop did not take effect. If the service is still
        // SERVICE_STOP_PENDING at the 6s deadline, keep the record so Restore remains available.
        let rolled_back = !changed_config || unsafe {
            ChangeServiceConfigW(
                h, SERVICE_NO_CHANGE, orig_start, SERVICE_NO_CHANGE,
                null(), null(), null_mut(), null(), null(), null(), null(),
            )
        } != 0;
        if rolled_back && recorded {
            *paused_out = before;
            save(paused_out);
        }
    }

    unsafe { CloseServiceHandle(h); }
    stopped
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum RestoreOutcome {
    Restored,
    Missing,
    Failed,
}

fn restore_single_service(scm: SC_HANDLE, rec: &PausedServiceRecord) -> RestoreOutcome {
    const ERROR_SERVICE_DOES_NOT_EXIST: DWORD = 1060;
    let w = utf16(&rec.name);
    let (full_mask, fallback_mask) = service_restore_access_masks();
    let wants_config = rec.orig_start_type == SERVICE_AUTO_START || rec.orig_start_type == SERVICE_DEMAND_START;
    let mut can_change_config = wants_config;
    let mut h = unsafe { OpenServiceW(scm, w.as_ptr(), if wants_config { full_mask } else { fallback_mask }) };
    if h.is_null() {
        if unsafe { GetLastError() } == ERROR_SERVICE_DOES_NOT_EXIST {
            return RestoreOutcome::Missing;
        }
        if wants_config {
            can_change_config = false;
            h = unsafe { OpenServiceW(scm, w.as_ptr(), fallback_mask) };
            if h.is_null() && unsafe { GetLastError() } == ERROR_SERVICE_DOES_NOT_EXIST {
                return RestoreOutcome::Missing;
            }
        }
    }
    if h.is_null() { return RestoreOutcome::Failed; }

    let config_ok = if wants_config {
        can_change_config && unsafe {
            ChangeServiceConfigW(
                h, SERVICE_NO_CHANGE, rec.orig_start_type, SERVICE_NO_CHANGE,
                null(), null(), null_mut(), null(), null(), null(), null(),
            )
        } != 0
    } else {
        true
    };

    let ok_start = unsafe { StartServiceW(h, 0, null()) } != 0;
    let err = unsafe { GetLastError() };
    let mut running = ok_start || err == 1056; // ERROR_SERVICE_ALREADY_RUNNING
    if !running {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(120));
            let mut ssp = SERVICE_STATUS_PROCESS::default();
            let mut bn: DWORD = 0;
            if unsafe {
                QueryServiceStatusEx(h, 0, &mut ssp as *mut _ as *mut u8, size_of::<SERVICE_STATUS_PROCESS>() as DWORD, &mut bn)
            } != 0 && ssp.dwCurrentState == SERVICE_RUNNING {
                running = true;
                break;
            }
        }
    }

    unsafe { CloseServiceHandle(h); }
    if running && config_ok { RestoreOutcome::Restored } else { RestoreOutcome::Failed }
}

pub fn run_service_op_cli(args: &[String]) -> i32 {
    if args.len() < 3 { return 1; }
    let plan_path = &args[1];
    let res_path = &args[2];
    let Ok(plan) = fs::read_to_string(plan_path) else { return 2; };
    let mut lines = plan.lines();
    let Some(mode) = lines.next() else { return 2; };
    // The admin who approves the prompt may be a different Windows account with its own local
    // folder. The plan file sits in the folder of the user who asked, so keep the records there.
    let paused_path = Path::new(plan_path).with_file_name(PAUSED_SERVICES_FILE);

    let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        let _ = fs::write(res_path, "ok=0 fail=1\n");
        return 5;
    }

    let mut ok_count = 0u32;
    let mut fail_count = 0u32;

    if mode == "stop" {
        let mut paused = match fs::read_to_string(&paused_path) {
            Ok(txt) => parse_paused_services(&txt),
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            // Carrying on would overwrite records we couldn't read.
            Err(_) => {
                unsafe { CloseServiceHandle(scm); }
                let _ = fs::write(res_path, "ok=0 fail=1\n");
                return 5;
            }
        };
        let save = |list: &[PausedServiceRecord]| save_text_atomic(&serialize_paused_services(list), &paused_path).is_ok();
        for svc_name in lines.map(str::trim).filter(|s| !s.is_empty()) {
            let bin = query_service_binary_path(scm, svc_name);
            if is_protected_service(svc_name, &bin) {
                fail_count += 1;
                continue;
            }
            if stop_single_service(scm, svc_name, &mut paused, &save) {
                ok_count += 1;
            } else {
                fail_count += 1;
            }
        }
    } else if mode == "restore" {
        let rest = plan.split_once('\n').map_or("", |(_, tail)| tail);
        for rec in parse_restore_plan(rest) {
            match restore_single_service(scm, &rec) {
                RestoreOutcome::Restored => {
                    ok_count += 1;
                    remove_paused_service_record(&paused_path, &rec.name);
                }
                RestoreOutcome::Missing => {
                    // Service was uninstalled while paused; prune the stale ghost record.
                    remove_paused_service_record(&paused_path, &rec.name);
                }
                RestoreOutcome::Failed => {
                    fail_count += 1;
                }
            }
        }
    }

    unsafe { CloseServiceHandle(scm); }
    let _ = fs::write(res_path, format!("ok={} fail={}\n", ok_count, fail_count));
    0
}
