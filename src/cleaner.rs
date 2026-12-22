use std::collections::{HashMap, HashSet};
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, Instant};

use crate::theme::{local_folder, save_text_atomic};
use crate::win32::{
    current_exe_path, from_utf16_nul, get_window_pid, is_process_alive, is_window_cloaked,
    query_process_image_path, quote_windows_arg, utf16, ChangeServiceConfigW, CloseHandle,
    CloseServiceHandle, ControlService, CreateToolhelp32Snapshot, EnumDependentServicesW,
    EnumServicesStatusExW, EnumWindows, GetCurrentProcessId, GetLastError, GetProcessMemoryInfo,
    IsIconic, IsWindowVisible, OpenProcess, OpenSCManagerW, OpenServiceW, PostMessageW,
    Process32FirstW, Process32NextW, QueryServiceConfigW, QueryServiceStatusEx, ShellExecuteExW,
    StartServiceW, TerminateProcess, WaitForSingleObject, BOOL, DWORD,
    ENUM_SERVICE_STATUS_PROCESSW, HWND, INVALID_HANDLE_VALUE, LPARAM, PROCESSENTRY32W,
    PROCESS_MEMORY_COUNTERS_EX, QUERY_SERVICE_CONFIGW, SC_HANDLE, SERVICE_STATUS,
    SERVICE_STATUS_PROCESS, SHELLEXECUTEINFOW,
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
const SERVICE_RUNNING: DWORD = 0x0000_0004;
const SERVICE_AUTO_START: DWORD = 0x0000_0002;
const SERVICE_DEMAND_START: DWORD = 0x0000_0003;
const SERVICE_NO_CHANGE: DWORD = 0xFFFF_FFFF;
const PROCESS_TERMINATE: DWORD = 0x0001;
const PROCESS_QUERY_LIMITED_INFO: DWORD = 0x1000;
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
        match_tokens: &["pacelicensedservices", "ldsvc", "ilok"],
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

/// Hard safety denylist for OS core, security, shell, and hardware driver processes.
pub fn is_protected_process(exe_name: &str) -> bool {
    let lower = exe_name.trim_end_matches(".exe").to_ascii_lowercase();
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

    // Explicitly optional consumer Windows services that are safe to manage even if under Windows\
    let is_known_optional = matches!(
        name_l.as_str(),
        "xboxservice" | "gamingservices" | "gamingservicesnet" | "gameinputredistservice"
        | "wsearch" | "wslservice"
    ) || SUITE_RULES.iter().any(|r| r.match_tokens.iter().any(|t| name_l.contains(t)));
    if is_known_optional { return false; }

    // Protected/PPL OS services (e.g. LSM, Defender) deny QueryServiceConfigW to non-admins,
    // returning an empty binary path; never expose unknown-binary services as stoppable.
    if path_l.is_empty()
        || path_l.contains(r"\windows\system32\")
        || path_l.contains(r"\windows\syswow64\")
        || path_l.contains(r"\windows defender\")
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

pub fn match_suite_rule(name: &str) -> Option<&'static SuiteRule> {
    let lower = name.trim_end_matches(".exe").to_ascii_lowercase();
    for rule in SUITE_RULES {
        for &tok in rule.match_tokens {
            if lower == tok || lower.contains(tok) {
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

fn paused_services_path() -> PathBuf {
    local_folder().join("paused-services.txt")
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

pub fn paused_service_count() -> usize {
    load_paused_services().len()
}

// --- Live Windows Process & Service Scanner (on-demand only, 0% idle cost!) ---

struct ProcInfo {
    pid: u32,
    parent_pid: u32,
    exe_name: String,
    path: String,
    mem_bytes: usize,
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

fn collect_visible_window_pids() -> HashSet<u32> {
    unsafe extern "system" fn cb(hwnd: HWND, param: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && !is_window_cloaked(hwnd) {
            let pid = get_window_pid(hwnd);
            if pid != 0 {
                let set = &mut *(param as *mut HashSet<u32>);
                set.insert(pid);
            }
        }
        1
    }
    let mut set = HashSet::with_capacity(32);
    unsafe { EnumWindows(cb, &mut set as *mut HashSet<u32> as LPARAM); }
    set
}

fn query_process_private_bytes(pid: u32) -> usize {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFO, 0, pid) };
    if h.is_null() { return 0; }
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
    pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as DWORD;
    let ok = unsafe { GetProcessMemoryInfo(h, &mut pmc, pmc.cb) } != 0;
    unsafe { CloseHandle(h); }
    if !ok { return 0; }
    if pmc.PrivateUsage > 0 { pmc.PrivateUsage } else { pmc.WorkingSetSize }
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
                let mem_bytes = query_process_private_bytes(pid);
                out.insert(pid, ProcInfo { pid, parent_pid: entry.th32ParentProcessID, exe_name, path, mem_bytes });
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

pub fn scan_targets() -> Vec<AppTarget> {
    let prefs = load_selection_prefs();
    let procs = enumerate_processes();
    let services = enumerate_running_services();
    let visible_pids = collect_visible_window_pids();
    let paused = load_paused_services();
    let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string()).to_ascii_lowercase();

    let mut by_id: HashMap<String, AppTarget> = HashMap::new();
    let mut mem_bytes_by_id: HashMap<String, usize> = HashMap::new();
    let mut counted_pids: HashSet<(String, u32)> = HashSet::new();
    let mut service_pids: HashSet<u32> = HashSet::new();

    // 1. Add running optional / 3rd-party Windows Services
    for svc in &services {
        if svc.pid != 0 { service_pids.insert(svc.pid); }
        let (id, name, hint, safety) = if let Some(rule) = match_suite_rule(&svc.name)
            .or_else(|| match_suite_rule(&svc.display_name))
            .or_else(|| match_suite_rule(&svc.binary_path))
        {
            (rule.id.to_string(), rule.name.to_string(), rule.hint.to_string(), rule.safety)
        } else {
            let id = format!("svc:{}", svc.name.to_ascii_lowercase());
            let disp = if svc.display_name.is_empty() { svc.name.clone() } else { svc.display_name.clone() };
            (id, disp, "3rd-party service".to_string(), SafetyTier::Caution)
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

    // Build set of exe names currently shown in a visible top-level window so multi-process
    // foreground apps (e.g. Zen/Chrome/Edge/VS Code tabs & GPU workers) are never misclassified
    // as background apps. Exclude generic shared hosts like msedgewebview2.
    let mut visible_exes: HashSet<String> = HashSet::new();
    for &vpid in &visible_pids {
        if let Some(vp) = procs.get(&vpid) {
            let vexe = vp.exe_name.trim_end_matches(".exe").to_ascii_lowercase();
            if !matches!(vexe.as_str(), "" | "msedgewebview2" | "svchost" | "rundll32" | "dllhost" | "conhost") {
                visible_exes.insert(vexe);
            }
        }
    }

    let has_visible_ancestor = |start_pid: u32| -> bool {
        let mut cur = procs.get(&start_pid).map(|p| p.parent_pid).unwrap_or(0);
        let mut depth = 0;
        while cur > 4 && depth < 8 {
            if visible_pids.contains(&cur) { return true; }
            let Some(parent) = procs.get(&cur) else { break; };
            cur = parent.parent_pid;
            depth += 1;
        }
        false
    };

    // 2. Add non-service background / tray processes (never touching active visible windows or their children!)
    // Also attach background msedgewebview2 GPU/renderer trees to their parent suite (e.g. SearchHost,
    // Spotify, Widgets) or to "Background WebViews" if their parent app already exited (orphaned VRAM!).
    for p in procs.values() {
        if service_pids.contains(&p.pid) || visible_pids.contains(&p.pid) || has_visible_ancestor(p.pid) {
            continue;
        }
        let exe_l = p.exe_name.trim_end_matches(".exe").to_ascii_lowercase();

        if exe_l == "msedgewebview2" {
            // Walk up ancestor chain (bounded) to see who owns this WebView2 tree
            let mut cur = p.parent_pid;
            let mut depth = 0;
            let mut owner_visible = false;
            let mut owner_rule: Option<&'static SuiteRule> = None;
            let mut alive_non_webview_parent = false;
            while cur > 4 && depth < 8 {
                if visible_pids.contains(&cur) {
                    owner_visible = true;
                    break;
                }
                let Some(parent) = procs.get(&cur) else { break; };
                let p_exe_l = parent.exe_name.trim_end_matches(".exe").to_ascii_lowercase();
                if p_exe_l != "msedgewebview2" {
                    alive_non_webview_parent = true;
                    if visible_exes.contains(&p_exe_l) {
                        owner_visible = true;
                    } else {
                        owner_rule = match_suite_rule(&parent.exe_name);
                    }
                    break;
                }
                cur = parent.parent_pid;
                depth += 1;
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

        if visible_exes.contains(&exe_l) || is_protected_process(&p.exe_name) { continue; }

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

fn close_user_pids_gracefully(pids: &[u32]) -> u32 {
    if pids.is_empty() { return 0; }
    // Snapshot current process parent links so child WebView2/GPU trees get closed with their parent,
    // while strictly refusing to expand into any visible foreground window or protected OS process.
    let procs = enumerate_processes();
    let visible_pids = collect_visible_window_pids();
    let links: Vec<(u32, u32)> = procs.values().map(|p| (p.pid, p.parent_pid)).collect();
    let root_set: HashSet<u32> = pids.iter().copied().collect();
    let all_pids: Vec<u32> = expand_process_tree(pids, &links)
        .into_iter()
        .filter(|&pid| {
            if root_set.contains(&pid) { return true; }
            if visible_pids.contains(&pid) { return false; }
            if let Some(p) = procs.get(&pid) {
                if is_protected_process(&p.exe_name) { return false; }
            }
            true
        })
        .collect();
    let target_set: HashSet<u32> = all_pids.iter().copied().collect();

    unsafe extern "system" fn post_close_cb(hwnd: HWND, param: LPARAM) -> BOOL {
        let set = &*(param as *const HashSet<u32>);
        let pid = get_window_pid(hwnd);
        if set.contains(&pid) {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        1
    }
    unsafe { EnumWindows(post_close_cb, &target_set as *const HashSet<u32> as LPARAM); }

    let deadline = Instant::now() + Duration::from_millis(550);
    while Instant::now() < deadline {
        if all_pids.iter().all(|&p| !is_process_alive(p)) { break; }
        thread::sleep(Duration::from_millis(50));
    }

    let mut closed = 0u32;
    for &pid in &all_pids {
        if !is_process_alive(pid) {
            closed += 1;
            continue;
        }
        let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
        if !h.is_null() {
            if unsafe { TerminateProcess(h, 0) } != 0 {
                closed += 1;
            }
            unsafe { CloseHandle(h); }
        }
    }
    closed
}

fn run_elevated_service_op(plan_content: &str, hwnd_owner: HWND) -> Result<(u32, u32), bool> {
    let dir = local_folder();
    let _ = fs::create_dir_all(&dir);
    let plan_path = dir.join("service-op.plan");
    let res_path = dir.join("service-op.result");
    let _ = fs::remove_file(&res_path);
    if save_text_atomic(plan_content, &plan_path).is_err() {
        return Err(false);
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
        return Err(err == 1223); // ERROR_CANCELLED
    }
    if !sei.hProcess.is_null() {
        unsafe {
            WaitForSingleObject(sei.hProcess, 30_000);
            CloseHandle(sei.hProcess);
        }
    }
    let _ = fs::remove_file(&plan_path);
    let mut ok_count = 0u32;
    let mut fail_count = 0u32;
    if let Ok(res) = fs::read_to_string(&res_path) {
        for part in res.split_whitespace() {
            if let Some(v) = part.strip_prefix("ok=") { ok_count = v.parse().unwrap_or(0); }
            if let Some(v) = part.strip_prefix("fail=") { fail_count = v.parse().unwrap_or(0); }
        }
    }
    let _ = fs::remove_file(&res_path);
    Ok((ok_count, fail_count))
}

pub fn pause_selected(targets: &[AppTarget], hwnd_owner: HWND) -> CleanResult {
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

    out.closed_procs = close_user_pids_gracefully(&pids);

    if !services.is_empty() {
        let mut plan = String::from("stop\n");
        for s in &services {
            plan.push_str(s);
            plan.push('\n');
        }
        match run_elevated_service_op(&plan, hwnd_owner) {
            Ok((stopped, failed)) => {
                out.stopped_services = stopped;
                out.failed_services = failed;
            }
            Err(cancelled) => {
                out.uac_cancelled = cancelled;
                out.failed_services = services.len() as u32;
            }
        }
    }

    out.message = if out.uac_cancelled {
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
    match run_elevated_service_op(&plan, hwnd_owner) {
        Ok((started, failed)) => {
            out.started_services = started;
            out.failed_services = failed;
            out.message = if failed == 0 {
                format!("Restored {} paused service(s).", started)
            } else {
                format!("Restored {} service(s) ({} could not start).", started, failed)
            };
        }
        Err(cancelled) => {
            out.uac_cancelled = cancelled;
            out.message = if cancelled {
                "Admin prompt cancelled — paused services were not restored.".into()
            } else {
                "Could not launch elevated service helper.".into()
            };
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

fn stop_single_service(scm: SC_HANDLE, svc_name: &str, paused_out: &mut Vec<PausedServiceRecord>) -> bool {
    let w = utf16(svc_name);
    let (full_mask, fallback_mask) = service_stop_access_masks();
    let mut can_change_config = true;
    let mut h = unsafe { OpenServiceW(scm, w.as_ptr(), full_mask) };
    if h.is_null() {
        can_change_config = false;
        h = unsafe { OpenServiceW(scm, w.as_ptr(), fallback_mask) };
    }
    if h.is_null() { return false; }

    // 1. Read original start type + display name before modifying
    let mut orig_start = if can_change_config { SERVICE_AUTO_START } else { 0 };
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
                        stop_single_service(scm, &dname, paused_out);
                    }
                }
            }
        }
    }

    // 3. Switch Auto-start -> Demand/Manual temporarily when permitted so SCM won't auto-respawn it
    let mut changed_config = false;
    if can_change_config && orig_start == SERVICE_AUTO_START {
        changed_config = unsafe {
            ChangeServiceConfigW(
                h, SERVICE_NO_CHANGE, SERVICE_DEMAND_START, SERVICE_NO_CHANGE,
                null(), null(), null_mut(), null(), null(), null(), null(),
            )
        } != 0;
    }

    // 4. Send SERVICE_CONTROL_STOP and wait up to 6s for SERVICE_STOPPED
    let mut st = SERVICE_STATUS::default();
    let _ = unsafe { ControlService(h, SERVICE_CONTROL_STOP, &mut st) };
    let mut stopped = st.dwCurrentState == SERVICE_STOPPED;
    let deadline = Instant::now() + Duration::from_secs(6);
    while !stopped && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(120));
        let mut ssp = SERVICE_STATUS_PROCESS::default();
        let mut bn: DWORD = 0;
        if unsafe {
            QueryServiceStatusEx(h, 0, &mut ssp as *mut _ as *mut u8, size_of::<SERVICE_STATUS_PROCESS>() as DWORD, &mut bn)
        } != 0 {
            if ssp.dwCurrentState == SERVICE_STOPPED {
                stopped = true;
                break;
            }
        }
    }

    if stopped {
        if !paused_out.iter().any(|r| r.name.eq_ignore_ascii_case(svc_name)) {
            paused_out.push(PausedServiceRecord {
                name: svc_name.to_string(),
                orig_start_type: if changed_config { orig_start } else { 0 },
                display_name: disp_name,
            });
        }
    } else if changed_config {
        // Roll back config change if stop failed
        unsafe {
            ChangeServiceConfigW(
                h, SERVICE_NO_CHANGE, orig_start, SERVICE_NO_CHANGE,
                null(), null(), null_mut(), null(), null(), null(), null(),
            );
        }
    }

    unsafe { CloseServiceHandle(h); }
    stopped
}

fn restore_single_service(scm: SC_HANDLE, rec: &PausedServiceRecord) -> bool {
    let w = utf16(&rec.name);
    let (full_mask, fallback_mask) = service_restore_access_masks();
    let wants_config = rec.orig_start_type == SERVICE_AUTO_START || rec.orig_start_type == SERVICE_DEMAND_START;
    let mut can_change_config = wants_config;
    let mut h = unsafe { OpenServiceW(scm, w.as_ptr(), if wants_config { full_mask } else { fallback_mask }) };
    if h.is_null() && wants_config {
        can_change_config = false;
        h = unsafe { OpenServiceW(scm, w.as_ptr(), fallback_mask) };
    }
    if h.is_null() { return false; }

    if can_change_config && wants_config {
        unsafe {
            ChangeServiceConfigW(
                h, SERVICE_NO_CHANGE, rec.orig_start_type, SERVICE_NO_CHANGE,
                null(), null(), null_mut(), null(), null(), null(), null(),
            );
        }
    }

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
    running
}

pub fn run_service_op_cli(args: &[String]) -> i32 {
    if args.len() < 3 { return 1; }
    let plan_path = &args[1];
    let res_path = &args[2];
    let Ok(plan) = fs::read_to_string(plan_path) else { return 2; };
    let mut lines = plan.lines();
    let Some(mode) = lines.next() else { return 2; };

    let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        let _ = fs::write(res_path, "ok=0 fail=1\n");
        return 5;
    }

    let mut ok_count = 0u32;
    let mut fail_count = 0u32;

    if mode == "stop" {
        let mut paused = load_paused_services();
        for svc_name in lines.map(str::trim).filter(|s| !s.is_empty()) {
            let bin = query_service_binary_path(scm, svc_name);
            if is_protected_service(svc_name, &bin) {
                fail_count += 1;
                continue;
            }
            if stop_single_service(scm, svc_name, &mut paused) {
                ok_count += 1;
            } else {
                fail_count += 1;
            }
        }
        let _ = save_text_atomic(&serialize_paused_services(&paused), &paused_services_path());
    } else if mode == "restore" {
        let mut remaining = Vec::new();
        for line in lines.map(str::trim).filter(|s| !s.is_empty()) {
            let parsed = parse_paused_services(line);
            if let Some(rec) = parsed.into_iter().next() {
                if restore_single_service(scm, &rec) {
                    ok_count += 1;
                } else {
                    fail_count += 1;
                    remaining.push(rec);
                }
            }
        }
        if remaining.is_empty() {
            let _ = fs::remove_file(paused_services_path());
        } else {
            let _ = save_text_atomic(&serialize_paused_services(&remaining), &paused_services_path());
        }
    }

    unsafe { CloseServiceHandle(scm); }
    let _ = fs::write(res_path, format!("ok={} fail={}\n", ok_count, fail_count));
    0
}
