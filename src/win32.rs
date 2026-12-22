#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

pub type HWND = *mut c_void;
pub type HDC = *mut c_void;
pub type HGDIOBJ = *mut c_void;
pub type HRGN = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HPEN = *mut c_void;
pub type HFONT = *mut c_void;
pub type HBITMAP = *mut c_void;
pub type HICON = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HMENU = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HMONITOR = *mut c_void;
pub type HANDLE = *mut c_void;
pub type HKEY = *mut c_void;
pub type BOOL = i32;
pub type DWORD = u32;
pub type UINT = u32;
pub type WORD = u16;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type HRESULT = i32;

pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
pub const INVALID_HANDLE_VALUE: HANDLE = (-1isize) as HANDLE;

#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MONITORINFO {
    pub cbSize: DWORD,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: DWORD,
}

#[repr(C)]
pub struct GUITHREADINFO {
    pub cbSize: DWORD,
    pub flags: DWORD,
    pub hwndActive: HWND,
    pub hwndFocus: HWND,
    pub hwndCapture: HWND,
    pub hwndMenuOwner: HWND,
    pub hwndMoveSize: HWND,
    pub hwndCaret: HWND,
    pub rcCaret: RECT,
}

#[repr(C)]
pub struct APPBARDATA {
    pub cbSize: DWORD,
    pub hWnd: HWND,
    pub uCallbackMessage: UINT,
    pub uEdge: UINT,
    pub rc: RECT,
    pub lParam: LPARAM,
}

#[repr(C)]
pub struct HIGHCONTRASTW {
    pub cbSize: UINT,
    pub dwFlags: DWORD,
    pub lpszDefaultScheme: *mut u16,
}

#[repr(C)]
pub struct MARGINS {
    pub cxLeftWidth: i32,
    pub cxRightWidth: i32,
    pub cyTopHeight: i32,
    pub cyBottomHeight: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: UINT,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: DWORD,
    pub pt: POINT,
}

pub type WNDPROC = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: UINT,
    pub style: UINT,
    pub lpfnWndProc: Option<WNDPROC>,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HCURSOR,
    pub hbrBackground: HBRUSH,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
    pub hIconSm: HICON,
}

#[repr(C)]
pub struct PAINTSTRUCT {
    pub hdc: HDC,
    pub fErase: BOOL,
    pub rcPaint: RECT,
    pub fRestore: BOOL,
    pub fIncUpdate: BOOL,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: DWORD,
    pub dwFlags: DWORD,
    pub hwndTrack: HWND,
    pub dwHoverTime: DWORD,
}

#[repr(C)]
pub struct LOGBRUSH {
    pub lbStyle: UINT,
    pub lbColor: DWORD,
    pub lbHatch: usize,
}

#[repr(C)]
pub struct BITMAPINFOHEADER {
    pub biSize: DWORD,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: WORD,
    pub biBitCount: WORD,
    pub biCompression: DWORD,
    pub biSizeImage: DWORD,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: DWORD,
    pub biClrImportant: DWORD,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[repr(C)]
pub struct SECURITY_ATTRIBUTES {
    pub nLength: DWORD,
    pub lpSecurityDescriptor: *mut c_void,
    pub bInheritHandle: BOOL,
}

#[repr(C)]
pub struct STARTUPINFOW {
    pub cb: DWORD,
    pub lpReserved: *mut u16,
    pub lpDesktop: *mut u16,
    pub lpTitle: *mut u16,
    pub dwX: DWORD,
    pub dwY: DWORD,
    pub dwXSize: DWORD,
    pub dwYSize: DWORD,
    pub dwXCountChars: DWORD,
    pub dwYCountChars: DWORD,
    pub dwFillAttribute: DWORD,
    pub dwFlags: DWORD,
    pub wShowWindow: WORD,
    pub cbReserved2: WORD,
    pub lpReserved2: *mut u8,
    pub hStdInput: HANDLE,
    pub hStdOutput: HANDLE,
    pub hStdError: HANDLE,
}

#[repr(C)]
pub struct PROCESS_INFORMATION {
    pub hProcess: HANDLE,
    pub hThread: HANDLE,
    pub dwProcessId: DWORD,
    pub dwThreadId: DWORD,
}

pub const STARTF_USESHOWWINDOW: DWORD = 0x0000_0001;
pub const STARTF_FORCEOFFFEEDBACK: DWORD = 0x0000_0080;
pub const CREATE_NO_WINDOW: DWORD = 0x0800_0000;

pub type SC_HANDLE = *mut c_void;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct PROCESS_MEMORY_COUNTERS_EX {
    pub cb: DWORD,
    pub PageFaultCount: DWORD,
    pub PeakWorkingSetSize: usize,
    pub WorkingSetSize: usize,
    pub QuotaPeakPagedPoolUsage: usize,
    pub QuotaPagedPoolUsage: usize,
    pub QuotaPeakNonPagedPoolUsage: usize,
    pub QuotaNonPagedPoolUsage: usize,
    pub PagefileUsage: usize,
    pub PeakPagefileUsage: usize,
    pub PrivateUsage: usize,
}

#[repr(C)]
pub struct SHELLEXECUTEINFOW {
    pub cbSize: DWORD,
    pub fMask: DWORD,
    pub hwnd: HWND,
    pub lpVerb: *const u16,
    pub lpFile: *const u16,
    pub lpParameters: *const u16,
    pub lpDirectory: *const u16,
    pub nShow: i32,
    pub hInstApp: HINSTANCE,
    pub lpIDList: *mut c_void,
    pub lpClass: *const u16,
    pub hkeyClass: HKEY,
    pub dwHotKey: DWORD,
    pub hIconOrMonitor: HANDLE,
    pub hProcess: HANDLE,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SERVICE_STATUS {
    pub dwServiceType: DWORD,
    pub dwCurrentState: DWORD,
    pub dwControlsAccepted: DWORD,
    pub dwWin32ExitCode: DWORD,
    pub dwServiceSpecificExitCode: DWORD,
    pub dwCheckPoint: DWORD,
    pub dwWaitHint: DWORD,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SERVICE_STATUS_PROCESS {
    pub dwServiceType: DWORD,
    pub dwCurrentState: DWORD,
    pub dwControlsAccepted: DWORD,
    pub dwWin32ExitCode: DWORD,
    pub dwServiceSpecificExitCode: DWORD,
    pub dwCheckPoint: DWORD,
    pub dwWaitHint: DWORD,
    pub dwProcessId: DWORD,
    pub dwServiceFlags: DWORD,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ENUM_SERVICE_STATUS_PROCESSW {
    pub lpServiceName: *mut u16,
    pub lpDisplayName: *mut u16,
    pub ServiceStatusProcess: SERVICE_STATUS_PROCESS,
}

#[repr(C)]
pub struct QUERY_SERVICE_CONFIGW {
    pub dwServiceType: DWORD,
    pub dwStartType: DWORD,
    pub dwErrorControl: DWORD,
    pub lpBinaryPathName: *mut u16,
    pub lpLoadOrderGroup: *mut u16,
    pub dwTagId: DWORD,
    pub lpDependencies: *mut u16,
    pub lpServiceStartName: *mut u16,
    pub lpDisplayName: *mut u16,
}

#[repr(C)]
pub struct PROCESSENTRY32W {
    pub dwSize: DWORD,
    pub cntUsage: DWORD,
    pub th32ProcessID: DWORD,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: DWORD,
    pub cntThreads: DWORD,
    pub th32ParentProcessID: DWORD,
    pub pcPriClassBase: i32,
    pub dwFlags: DWORD,
    pub szExeFile: [u16; 260],
}

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: DWORD,
    pub hWnd: HWND,
    pub uID: UINT,
    pub uFlags: UINT,
    pub uCallbackMessage: UINT,
    pub hIcon: HICON,
    pub szTip: [u16; 128],
    pub dwState: DWORD,
    pub dwStateMask: DWORD,
    pub szInfo: [u16; 256],
    pub uTimeoutOrVersion: UINT,
    pub szInfoTitle: [u16; 64],
    pub dwInfoFlags: DWORD,
    pub guidItem: GUID,
    pub hBalloonIcon: HICON,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct AccentPolicy {
    pub accent_state: i32,
    pub accent_flags: i32,
    pub gradient_color: i32,
    pub animation_id: i32,
}

#[repr(C)]
pub struct WindowCompositionAttributeData {
    pub attribute: i32,
    pub data: *mut c_void,
    pub size_of_data: usize,
}

#[derive(Copy, Clone, Default, Debug)]
pub struct ScreenPoint {
    pub x: f64,
    pub y: f64,
}

impl ScreenPoint {
    pub fn new(x: f64, y: f64) -> Self { Self { x, y } }
}

#[derive(Copy, Clone, Default, Debug, PartialEq)]
pub struct ScreenRect {
    has_value: bool,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenRect {
    pub const EMPTY: ScreenRect = ScreenRect { has_value: false, left: 0.0, top: 0.0, width: 0.0, height: 0.0 };

    pub fn new(left: f64, top: f64, width: f64, height: f64) -> Self {
        if width < 0.0 || height < 0.0 {
            return Self::EMPTY;
        }
        Self { has_value: true, left, top, width, height }
    }

    pub fn is_empty(&self) -> bool { !self.has_value }
    pub fn right(&self) -> f64 { self.left + self.width }
    pub fn bottom(&self) -> f64 { self.top + self.height }

    pub fn contains(&self, p: ScreenPoint) -> bool {
        self.has_value && p.x >= self.left && p.x <= self.right() && p.y >= self.top && p.y <= self.bottom()
    }

    pub fn intersects(&self, other: ScreenRect) -> bool {
        self.has_value && other.has_value
            && other.left <= self.right() && other.right() >= self.left
            && other.top <= self.bottom() && other.bottom() >= self.top
    }

    pub fn intersect(a: ScreenRect, b: ScreenRect) -> ScreenRect {
        if !a.intersects(b) { return Self::EMPTY; }
        let left = a.left.max(b.left);
        let top = a.top.max(b.top);
        let right = a.right().min(b.right());
        let bottom = a.bottom().min(b.bottom());
        ScreenRect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
    }

    pub fn union(a: ScreenRect, b: ScreenRect) -> ScreenRect {
        if a.is_empty() { return b; }
        if b.is_empty() { return a; }
        let left = a.left.min(b.left);
        let top = a.top.min(b.top);
        let right = a.right().max(b.right());
        let bottom = a.bottom().max(b.bottom());
        ScreenRect::new(left, top, right - left, bottom - top)
    }
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> HMODULE;
    pub fn LoadLibraryW(name: *const u16) -> HMODULE;
    pub fn GetProcAddress(module: HMODULE, name: *const u8) -> *const c_void;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GetCurrentProcessId() -> DWORD;
    pub fn GetTickCount64() -> u64;
    pub fn GetLastError() -> DWORD;
    pub fn SetLastError(err: DWORD);
    pub fn CloseHandle(h: HANDLE) -> BOOL;
    pub fn LocalFree(ptr: *mut c_void) -> *mut c_void;
    pub fn GlobalAlloc(flags: UINT, bytes: usize) -> *mut c_void;
    pub fn GlobalLock(mem: *mut c_void) -> *mut c_void;
    pub fn GlobalUnlock(mem: *mut c_void) -> BOOL;
    pub fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> HANDLE;
    pub fn TerminateProcess(proc: HANDLE, code: UINT) -> BOOL;
    pub fn GetExitCodeProcess(proc: HANDLE, code: *mut DWORD) -> BOOL;
    // Each FILETIME out-parameter is 8 little-endian bytes, so a u64 receives it directly.
    pub fn GetProcessTimes(proc: HANDLE, created: *mut u64, exited: *mut u64, kernel: *mut u64, user: *mut u64) -> BOOL;
    pub fn QueryFullProcessImageNameW(proc: HANDLE, flags: DWORD, buf: *mut u16, size: *mut DWORD) -> BOOL;
    pub fn WaitForSingleObject(handle: HANDLE, ms: DWORD) -> DWORD;
    pub fn CreateMutexW(sa: *const SECURITY_ATTRIBUTES, initial: BOOL, name: *const u16) -> HANDLE;
    pub fn ReleaseMutex(h: HANDLE) -> BOOL;
    pub fn CreateEventW(sa: *const SECURITY_ATTRIBUTES, manual: BOOL, initial: BOOL, name: *const u16) -> HANDLE;
    pub fn OpenEventW(access: DWORD, inherit: BOOL, name: *const u16) -> HANDLE;
    pub fn SetEvent(h: HANDLE) -> BOOL;
    pub fn CreateFileMappingW(file: HANDLE, sa: *const SECURITY_ATTRIBUTES, protect: DWORD, max_hi: DWORD, max_lo: DWORD, name: *const u16) -> HANDLE;
    pub fn MapViewOfFile(mapping: HANDLE, access: DWORD, off_hi: DWORD, off_lo: DWORD, bytes: usize) -> *mut c_void;
    pub fn UnmapViewOfFile(addr: *const c_void) -> BOOL;
    pub fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> HANDLE;
    pub fn Process32FirstW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn Process32NextW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn CreateFileW(name: *const u16, access: DWORD, share: DWORD, sa: *const SECURITY_ATTRIBUTES, disp: DWORD, flags: DWORD, tmpl: HANDLE) -> HANDLE;
    pub fn CreateProcessW(
        app: *const u16, cmd: *mut u16, proc_sa: *const SECURITY_ATTRIBUTES,
        thread_sa: *const SECURITY_ATTRIBUTES, inherit: BOOL, flags: DWORD,
        env: *mut c_void, dir: *const u16, si: *const STARTUPINFOW, pi: *mut PROCESS_INFORMATION,
    ) -> BOOL;
}

#[link(name = "psapi")]
extern "system" {
    pub fn EmptyWorkingSet(proc: HANDLE) -> BOOL;
    pub fn GetProcessMemoryInfo(proc: HANDLE, counters: *mut PROCESS_MEMORY_COUNTERS_EX, cb: DWORD) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(wc: *const WNDCLASSEXW) -> WORD;
    pub fn CreateWindowExW(ex: DWORD, cls: *const u16, title: *const u16, style: DWORD,
        x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: HMENU, inst: HINSTANCE, param: *mut c_void) -> HWND;
    pub fn DestroyWindow(hwnd: HWND) -> BOOL;
    pub fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    pub fn ShowWindowAsync(hwnd: HWND, cmd: i32) -> BOOL;
    pub fn UpdateWindow(hwnd: HWND) -> BOOL;
    pub fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    pub fn GetForegroundWindow() -> HWND;
    pub fn SetFocus(hwnd: HWND) -> HWND;
    pub fn SetCapture(hwnd: HWND) -> HWND;
    pub fn ReleaseCapture() -> BOOL;
    pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    pub fn RedrawWindow(hwnd: HWND, rect: *const RECT, rgn: HRGN, flags: UINT) -> BOOL;
    pub fn DefWindowProcW(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT;
    pub fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: UINT, max: UINT) -> BOOL;
    #[cfg(test)]
    pub fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: UINT, max: UINT, remove: UINT) -> BOOL;
    pub fn TranslateMessage(msg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    pub fn PostMessageW(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> BOOL;
    pub fn SendMessageTimeoutW(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM, flags: UINT, timeout: UINT, res: *mut usize) -> LRESULT;
    pub fn PostQuitMessage(code: i32);
    pub fn RegisterWindowMessageW(name: *const u16) -> UINT;
    pub fn RegisterShellHookWindow(hwnd: HWND) -> BOOL;
    pub fn DeregisterShellHookWindow(hwnd: HWND) -> BOOL;
    pub fn SetTimer(hwnd: HWND, id: usize, ms: UINT, cb: *const c_void) -> usize;
    pub fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
    pub fn FindWindowW(cls: *const u16, title: *const u16) -> HWND;
    pub fn FindWindowExW(parent: HWND, after: HWND, cls: *const u16, title: *const u16) -> HWND;
    pub fn GetShellWindow() -> HWND;
    pub fn GetWindow(hwnd: HWND, cmd: UINT) -> HWND;
    pub fn EnumWindows(cb: unsafe extern "system" fn(HWND, LPARAM) -> BOOL, param: LPARAM) -> BOOL;
    pub fn EnumChildWindows(parent: HWND, cb: unsafe extern "system" fn(HWND, LPARAM) -> BOOL, param: LPARAM) -> BOOL;
    pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
    pub fn IsZoomed(hwnd: HWND) -> BOOL;
    pub fn IsIconic(hwnd: HWND) -> BOOL;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn ClientToScreen(hwnd: HWND, pt: *mut POINT) -> BOOL;
    pub fn GetClassNameW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut DWORD) -> DWORD;
    pub fn GetWindowLongW(hwnd: HWND, idx: i32) -> i32;
    pub fn GetWindowLongPtrW(hwnd: HWND, idx: i32) -> isize;
    pub fn SetWindowLongPtrW(hwnd: HWND, idx: i32, val: isize) -> isize;
    pub fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, w: i32, h: i32, flags: UINT) -> BOOL;
    pub fn MoveWindow(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, repaint: BOOL) -> BOOL;
    pub fn SetLayeredWindowAttributes(hwnd: HWND, key: DWORD, alpha: u8, flags: DWORD) -> BOOL;
    pub fn SetPropW(hwnd: HWND, name: *const u16, data: HANDLE) -> BOOL;
    pub fn GetPropW(hwnd: HWND, name: *const u16) -> HANDLE;
    pub fn RemovePropW(hwnd: HWND, name: *const u16) -> HANDLE;
    pub fn GetWindowRgn(hwnd: HWND, rgn: HRGN) -> i32;
    pub fn SetWindowRgn(hwnd: HWND, rgn: HRGN, redraw: BOOL) -> i32;
    pub fn MonitorFromWindow(hwnd: HWND, flags: DWORD) -> HMONITOR;
    pub fn MonitorFromPoint(pt: POINT, flags: DWORD) -> HMONITOR;
    pub fn GetMonitorInfoW(mon: HMONITOR, info: *mut MONITORINFO) -> BOOL;
    pub fn GetCursorPos(pt: *mut POINT) -> BOOL;
    pub fn GetGUIThreadInfo(tid: DWORD, info: *mut GUITHREADINFO) -> BOOL;
    pub fn GetSystemMetrics(idx: i32) -> i32;
    pub fn SystemParametersInfoW(action: UINT, param: UINT, pv: *mut c_void, win_ini: UINT) -> BOOL;
    pub fn LoadIconW(inst: HINSTANCE, name: *const u16) -> HICON;
    pub fn CreateIconFromResourceEx(bits: *const u8, size: DWORD, is_icon: BOOL, ver: DWORD, cx: i32, cy: i32, flags: UINT) -> HICON;
    pub fn DestroyIcon(icon: HICON) -> BOOL;
    pub fn LoadCursorW(inst: HINSTANCE, name: *const u16) -> HCURSOR;
    pub fn SetCursor(cursor: HCURSOR) -> HCURSOR;
    pub fn MessageBoxW(hwnd: HWND, text: *const u16, title: *const u16, flags: UINT) -> i32;
    pub fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> BOOL;
    pub fn GetDC(hwnd: HWND) -> HDC;
    pub fn GetDCEx(hwnd: HWND, clip: HRGN, flags: DWORD) -> HDC;
    pub fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    pub fn FillRect(hdc: HDC, rc: *const RECT, br: HBRUSH) -> i32;
    pub fn DrawTextW(hdc: HDC, text: *const u16, len: i32, rc: *mut RECT, fmt: UINT) -> i32;
    pub fn TrackMouseEvent(tme: *mut TRACKMOUSEEVENT) -> BOOL;
    pub fn RegisterHotKey(hwnd: HWND, id: i32, mods: UINT, vk: UINT) -> BOOL;
    pub fn UnregisterHotKey(hwnd: HWND, id: i32) -> BOOL;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn GetKeyState(vk: i32) -> i16;
    pub fn OpenClipboard(hwnd: HWND) -> BOOL;
    pub fn CloseClipboard() -> BOOL;
    pub fn EmptyClipboard() -> BOOL;
    pub fn GetClipboardData(fmt: UINT) -> HANDLE;
    pub fn SetClipboardData(fmt: UINT, mem: HANDLE) -> HANDLE;
    pub fn DrawIconEx(hdc: HDC, x: i32, y: i32, icon: HICON, cx: i32, cy: i32, step: UINT, br: HBRUSH, flags: UINT) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateRectRgn(l: i32, t: i32, r: i32, b: i32) -> HRGN;
    pub fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> HRGN;
    pub fn CombineRgn(dst: HRGN, a: HRGN, b: HRGN, mode: i32) -> i32;
    pub fn EqualRgn(a: HRGN, b: HRGN) -> BOOL;
    pub fn DeleteObject(obj: HGDIOBJ) -> BOOL;
    pub fn PatBlt(hdc: HDC, x: i32, y: i32, w: i32, h: i32, rop: DWORD) -> BOOL;
    pub fn CreateFontW(h: i32, w: i32, esc: i32, ori: i32, weight: i32,
        italic: DWORD, underline: DWORD, strike: DWORD, charset: DWORD,
        out_prec: DWORD, clip_prec: DWORD, quality: DWORD, pitch: DWORD, face: *const u16) -> HFONT;
    pub fn CreateSolidBrush(color: DWORD) -> HBRUSH;
    pub fn CreatePen(style: i32, width: i32, color: DWORD) -> HPEN;
    pub fn ExtCreatePen(style: DWORD, width: DWORD, lb: *const LOGBRUSH, count: DWORD, styles: *const DWORD) -> HPEN;
    pub fn GetStockObject(idx: i32) -> HGDIOBJ;
    pub fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    pub fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    pub fn SetTextColor(hdc: HDC, color: DWORD) -> DWORD;
    pub fn RoundRect(hdc: HDC, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> BOOL;
    pub fn Rectangle(hdc: HDC, l: i32, t: i32, r: i32, b: i32) -> BOOL;
    pub fn Polyline(hdc: HDC, pts: *const POINT, count: i32) -> BOOL;
    pub fn GetTextExtentPoint32W(hdc: HDC, text: *const u16, len: i32, sz: *mut SIZE) -> BOOL;
    pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub fn DeleteDC(hdc: HDC) -> BOOL;
    pub fn CreateDIBSection(hdc: HDC, bmi: *const BITMAPINFOHEADER, usage: UINT, bits: *mut *mut c_void, sec: HANDLE, off: DWORD) -> HBITMAP;
    pub fn BitBlt(dst: HDC, x: i32, y: i32, w: i32, h: i32, src: HDC, sx: i32, sy: i32, rop: DWORD) -> BOOL;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHAppBarMessage(msg: DWORD, data: *mut APPBARDATA) -> usize;
    pub fn SHQueryUserNotificationState(state: *mut DWORD) -> HRESULT;
    pub fn Shell_NotifyIconW(msg: DWORD, data: *mut NOTIFYICONDATAW) -> BOOL;
    pub fn ShellExecuteExW(info: *mut SHELLEXECUTEINFOW) -> BOOL;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(key: HKEY, sub: *const u16, opts: DWORD, sam: DWORD, out: *mut HKEY) -> i32;
    pub fn RegCreateKeyExW(key: HKEY, sub: *const u16, res: DWORD, cls: *const u16, opts: DWORD,
        sam: DWORD, sa: *const SECURITY_ATTRIBUTES, out: *mut HKEY, disp: *mut DWORD) -> i32;
    pub fn RegQueryValueExW(key: HKEY, name: *const u16, res: *mut DWORD, kind: *mut DWORD, data: *mut u8, len: *mut DWORD) -> i32;
    pub fn RegSetValueExW(key: HKEY, name: *const u16, res: DWORD, kind: DWORD, data: *const u8, len: DWORD) -> i32;
    pub fn RegDeleteValueW(key: HKEY, name: *const u16) -> i32;
    pub fn RegCloseKey(key: HKEY) -> i32;
    pub fn OpenSCManagerW(machine: *const u16, db: *const u16, access: DWORD) -> SC_HANDLE;
    pub fn CloseServiceHandle(h: SC_HANDLE) -> BOOL;
    pub fn EnumServicesStatusExW(
        scm: SC_HANDLE, info_level: DWORD, svc_type: DWORD, svc_state: DWORD,
        buf: *mut u8, buf_size: DWORD, needed: *mut DWORD, returned: *mut DWORD,
        resume: *mut DWORD, group: *const u16,
    ) -> BOOL;
    pub fn OpenServiceW(scm: SC_HANDLE, name: *const u16, access: DWORD) -> SC_HANDLE;
    pub fn QueryServiceConfigW(svc: SC_HANDLE, cfg: *mut u8, size: DWORD, needed: *mut DWORD) -> BOOL;
    pub fn QueryServiceStatusEx(svc: SC_HANDLE, info_level: DWORD, buf: *mut u8, size: DWORD, needed: *mut DWORD) -> BOOL;
    pub fn ControlService(svc: SC_HANDLE, control: DWORD, status: *mut SERVICE_STATUS) -> BOOL;
    pub fn StartServiceW(svc: SC_HANDLE, argc: DWORD, argv: *const *const u16) -> BOOL;
    pub fn ChangeServiceConfigW(
        svc: SC_HANDLE, svc_type: DWORD, start_type: DWORD, err_ctrl: DWORD,
        bin_path: *const u16, load_group: *const u16, tag_id: *mut DWORD,
        deps: *const u16, start_name: *const u16, pass: *const u16, display_name: *const u16,
    ) -> BOOL;
    pub fn EnumDependentServicesW(
        svc: SC_HANDLE, state: DWORD, buf: *mut u8, size: DWORD, needed: *mut DWORD, returned: *mut DWORD,
    ) -> BOOL;
    pub fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16, rev: DWORD, sd: *mut *mut c_void, size: *mut DWORD) -> BOOL;
    pub fn SetNamedSecurityInfoW(
        name: *mut u16, obj_type: DWORD, sec_info: DWORD,
        owner: *mut c_void, group: *mut c_void, dacl: *mut c_void, sacl: *mut c_void) -> DWORD;
    pub fn GetNamedSecurityInfoW(
        name: *const u16, obj_type: DWORD, sec_info: DWORD,
        owner: *mut *mut c_void, group: *mut *mut c_void,
        dacl: *mut *mut c_void, sacl: *mut *mut c_void, sd: *mut *mut c_void) -> DWORD;
    pub fn ConvertStringSidToSidW(str_sid: *const u16, sid: *mut *mut c_void) -> BOOL;
    pub fn SetEntriesInAclW(count: DWORD, entries: *mut EXPLICIT_ACCESS_W, old_acl: *mut c_void, new_acl: *mut *mut c_void) -> DWORD;
}

#[repr(C)]
pub struct TRUSTEE_W {
    pub pMultipleTrustee: *mut c_void,
    pub MultipleTrusteeOperation: i32,
    pub TrusteeForm: i32,
    pub TrusteeType: i32,
    pub ptstrName: *mut c_void,
}

#[repr(C)]
pub struct EXPLICIT_ACCESS_W {
    pub grfAccessPermissions: DWORD,
    pub grfAccessMode: i32,
    pub grfInheritance: DWORD,
    pub Trustee: TRUSTEE_W,
}

#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(reserved: *mut c_void, coinit: DWORD) -> HRESULT;
    pub fn CoUninitialize();
    pub fn CoCreateInstance(clsid: *const GUID, outer: *mut c_void, clsctx: DWORD, iid: *const GUID, ppv: *mut *mut c_void) -> HRESULT;
}

#[link(name = "oleaut32")]
extern "system" {
    pub fn SysAllocStringLen(str_in: *const u16, len: UINT) -> *mut u16;
    pub fn SysStringLen(bstr: *const u16) -> UINT;
    pub fn SysFreeString(bstr: *mut u16);
}

// Dynamic API loaders for DLLs not guaranteed in MinGW self-contained .a archives (dwmapi, user32 Win10+, Windows.UI.Xaml)
type DwmGetAttrFn = unsafe extern "system" fn(HWND, DWORD, *mut c_void, DWORD) -> HRESULT;
type DwmSetAttrFn = unsafe extern "system" fn(HWND, DWORD, *const c_void, DWORD) -> HRESULT;
type DwmExtendFn = unsafe extern "system" fn(HWND, *const MARGINS) -> HRESULT;
type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> UINT;
type IsWindowArrangedFn = unsafe extern "system" fn(HWND) -> BOOL;
type WindowCompAttrFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttributeData) -> BOOL;

struct DynamicApis {
    dwm_get: Option<DwmGetAttrFn>,
    dwm_set: Option<DwmSetAttrFn>,
    dwm_extend: Option<DwmExtendFn>,
    get_dpi: Option<GetDpiForWindowFn>,
    is_arranged: Option<IsWindowArrangedFn>,
    get_wca: Option<WindowCompAttrFn>,
    set_wca: Option<WindowCompAttrFn>,
}

fn dyn_apis() -> &'static DynamicApis {
    static APIS: OnceLock<DynamicApis> = OnceLock::new();
    APIS.get_or_init(|| unsafe {
        let dwm = LoadLibraryW(utf16("dwmapi.dll").as_ptr());
        let u32_mod = GetModuleHandleW(utf16("user32.dll").as_ptr());
        let get_fn = |m: HMODULE, name: &[u8]| -> *const c_void {
            if m.is_null() { null() } else { GetProcAddress(m, name.as_ptr()) }
        };
        let p_dwm_get = get_fn(dwm, b"DwmGetWindowAttribute\0");
        let p_dwm_set = get_fn(dwm, b"DwmSetWindowAttribute\0");
        let p_dwm_ext = get_fn(dwm, b"DwmExtendFrameIntoClientArea\0");
        let p_dpi = get_fn(u32_mod, b"GetDpiForWindow\0");
        let p_arr = get_fn(u32_mod, b"IsWindowArranged\0");
        let p_gwca = get_fn(u32_mod, b"GetWindowCompositionAttribute\0");
        let p_swca = get_fn(u32_mod, b"SetWindowCompositionAttribute\0");
        DynamicApis {
            dwm_get: if p_dwm_get.is_null() { None } else { Some(std::mem::transmute(p_dwm_get)) },
            dwm_set: if p_dwm_set.is_null() { None } else { Some(std::mem::transmute(p_dwm_set)) },
            dwm_extend: if p_dwm_ext.is_null() { None } else { Some(std::mem::transmute(p_dwm_ext)) },
            get_dpi: if p_dpi.is_null() { None } else { Some(std::mem::transmute(p_dpi)) },
            is_arranged: if p_arr.is_null() { None } else { Some(std::mem::transmute(p_arr)) },
            get_wca: if p_gwca.is_null() { None } else { Some(std::mem::transmute(p_gwca)) },
            set_wca: if p_swca.is_null() { None } else { Some(std::mem::transmute(p_swca)) },
        }
    })
}

pub fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_utf16_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn dwm_set_attr_i32(hwnd: HWND, attr: DWORD, value: i32) -> HRESULT {
    if let Some(f) = dyn_apis().dwm_set {
        unsafe { f(hwnd, attr, &value as *const i32 as *const c_void, 4) }
    } else {
        -1
    }
}

pub fn dwm_extend_frame(hwnd: HWND, margins: &MARGINS) -> HRESULT {
    if let Some(f) = dyn_apis().dwm_extend {
        unsafe { f(hwnd, margins) }
    } else {
        -1
    }
}

pub fn get_dpi_for_window(hwnd: HWND) -> u32 {
    if hwnd.is_null() { return 96; }
    if let Some(f) = dyn_apis().get_dpi {
        let d = unsafe { f(hwnd) };
        if d > 0 { return d; }
    }
    96
}

pub fn is_window_arranged(hwnd: HWND) -> bool {
    if let Some(f) = dyn_apis().is_arranged {
        unsafe { f(hwnd) != 0 }
    } else {
        false
    }
}

pub fn try_get_accent_policy(hwnd: HWND) -> Option<AccentPolicy> {
    let f = dyn_apis().get_wca?;
    let mut policy = AccentPolicy::default();
    let mut data = WindowCompositionAttributeData {
        attribute: 19,
        data: &mut policy as *mut AccentPolicy as *mut c_void,
        size_of_data: size_of::<AccentPolicy>(),
    };
    if unsafe { f(hwnd, &mut data) } != 0 { Some(policy) } else { None }
}

pub fn try_set_accent_policy(hwnd: HWND, mut policy: AccentPolicy) -> bool {
    let Some(f) = dyn_apis().set_wca else { return false; };
    let mut data = WindowCompositionAttributeData {
        attribute: 19,
        data: &mut policy as *mut AccentPolicy as *mut c_void,
        size_of_data: size_of::<AccentPolicy>(),
    };
    unsafe { f(hwnd, &mut data) != 0 }
}

pub fn find_window(class_name: Option<&str>, window_name: Option<&str>) -> HWND {
    let c = class_name.map(utf16);
    let w = window_name.map(utf16);
    unsafe { FindWindowW(c.as_ref().map_or(null(), |v| v.as_ptr()), w.as_ref().map_or(null(), |v| v.as_ptr())) }
}

pub fn find_window_ex(parent: HWND, after: HWND, class_name: Option<&str>, window_name: Option<&str>) -> HWND {
    let c = class_name.map(utf16);
    let w = window_name.map(utf16);
    unsafe { FindWindowExW(parent, after, c.as_ref().map_or(null(), |v| v.as_ptr()), w.as_ref().map_or(null(), |v| v.as_ptr())) }
}

pub fn high_contrast_enabled() -> bool {
    unsafe {
        let mut hc: HIGHCONTRASTW = zeroed();
        hc.cbSize = size_of::<HIGHCONTRASTW>() as UINT;
        SystemParametersInfoW(0x0042, hc.cbSize, &mut hc as *mut _ as *mut c_void, 0) != 0 && (hc.dwFlags & 1) != 0
    }
}

pub fn window_bounds(hwnd: HWND) -> ScreenRect {
    if hwnd.is_null() { return ScreenRect::EMPTY; }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 || r.right <= r.left || r.bottom <= r.top {
        return ScreenRect::EMPTY;
    }
    ScreenRect::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
}

pub fn visible_window_bounds(hwnd: HWND) -> ScreenRect {
    if hwnd.is_null() { return ScreenRect::EMPTY; }
    let Some(f) = dyn_apis().dwm_get else { return ScreenRect::EMPTY; };
    let mut r = RECT::default();
    if unsafe { f(hwnd, 9, &mut r as *mut RECT as *mut c_void, size_of::<RECT>() as DWORD) } != 0
        || r.right <= r.left || r.bottom <= r.top
    {
        return ScreenRect::EMPTY;
    }
    ScreenRect::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
}

pub fn window_cloaked_reason(hwnd: HWND) -> u32 {
    let Some(f) = dyn_apis().dwm_get else { return 0; };
    let mut cloaked: u32 = 0;
    if unsafe { f(hwnd, 14, &mut cloaked as *mut u32 as *mut c_void, 4) == 0 } {
        cloaked
    } else {
        0
    }
}

pub fn is_window_cloaked(hwnd: HWND) -> bool {
    window_cloaked_reason(hwnd) != 0
}

pub fn is_resizable_window(hwnd: HWND) -> bool {
    const GWL_STYLE: i32 = -16;
    const WS_THICKFRAME: i32 = 0x0004_0000;
    (unsafe { GetWindowLongW(hwnd, GWL_STYLE) } & WS_THICKFRAME) != 0
}

pub fn try_read_extended_style(hwnd: HWND) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, -20) }
}

pub fn read_extended_style(hwnd: HWND) -> Result<isize, DWORD> {
    unsafe {
        SetLastError(0);
        let style = GetWindowLongPtrW(hwnd, -20);
        let err = GetLastError();
        if style == 0 && err != 0 { Err(err) } else { Ok(style) }
    }
}

pub fn write_extended_style(hwnd: HWND, style: isize) -> Result<(), DWORD> {
    unsafe {
        SetLastError(0);
        let prev = SetWindowLongPtrW(hwnd, -20, style);
        let err = GetLastError();
        if prev == 0 && err != 0 { Err(err) } else { Ok(()) }
    }
}

pub fn monitor_handle_for_window(hwnd: HWND) -> HMONITOR {
    if hwnd.is_null() { null_mut() } else { unsafe { MonitorFromWindow(hwnd, 2) } }
}

pub fn monitor_bounds(hwnd: HWND, work_area: bool) -> ScreenRect {
    if hwnd.is_null() { return ScreenRect::EMPTY; }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as DWORD,
        rcMonitor: RECT::default(),
        rcWork: RECT::default(),
        dwFlags: 0,
    };
    if unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, 2), &mut mi) } == 0 {
        return ScreenRect::EMPTY;
    }
    let b = if work_area { mi.rcWork } else { mi.rcMonitor };
    ScreenRect::new(b.left as f64, b.top as f64, (b.right - b.left) as f64, (b.bottom - b.top) as f64)
}

pub fn try_get_pointer() -> Option<ScreenPoint> {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) } != 0 {
        Some(ScreenPoint::new(pt.x as f64, pt.y as f64))
    } else {
        None
    }
}

pub fn is_d3d_fullscreen_active() -> bool {
    const QUNS_RUNNING_D3D_FULL_SCREEN: DWORD = 3;
    let mut state: DWORD = 0;
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN }
}

pub fn is_window_covering_monitor(window_rect: RECT, monitor_rect: RECT, is_zoomed: bool) -> bool {
    if is_zoomed { return false; }
    let mw = monitor_rect.right - monitor_rect.left;
    let mh = monitor_rect.bottom - monitor_rect.top;
    if mw <= 0 || mh <= 0 { return false; }
    window_rect.left <= monitor_rect.left
        && window_rect.top <= monitor_rect.top
        && window_rect.right >= monitor_rect.right
        && window_rect.bottom >= monitor_rect.bottom
}

pub fn is_fullscreen_app_on_monitor(hwnd: HWND, mon: HMONITOR) -> bool {
    if is_d3d_fullscreen_active() { return true; }
    if hwnd.is_null() || mon.is_null() { return false; }
    if unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 } { return false; }
    if monitor_handle_for_window(hwnd) != mon { return false; }
    let mut cls = [0u16; 64];
    let n = get_window_class_name(hwnd, &mut cls);
    if n > 0 {
        let s = String::from_utf16_lossy(&cls[..n]);
        if matches!(s.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
    }
    let mut wr = RECT::default();
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as DWORD,
        rcMonitor: RECT::default(),
        rcWork: RECT::default(),
        dwFlags: 0,
    };
    if unsafe { GetWindowRect(hwnd, &mut wr) == 0 || GetMonitorInfoW(mon, &mut mi) == 0 } {
        return false;
    }
    is_window_covering_monitor(wr, mi.rcMonitor, unsafe { IsZoomed(hwnd) != 0 })
}

pub fn is_any_fullscreen_game_active() -> bool {
    if is_d3d_fullscreen_active() { return true; }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() { return false; }
    let mon = monitor_handle_for_window(fg);
    is_fullscreen_app_on_monitor(fg, mon)
}

pub fn get_window_class_name(hwnd: HWND, buf: &mut [u16]) -> usize {
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n > 0 { n as usize } else { 0 }
}

pub fn get_window_pid(hwnd: HWND) -> u32 {
    if hwnd.is_null() { return 0; }
    let mut pid: DWORD = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid); }
    pid
}

pub fn is_taskbar_menu_open(hwnd: HWND) -> bool {
    if hwnd.is_null() { return false; }
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if tid == 0 { return false; }
    let mut info: GUITHREADINFO = unsafe { zeroed() };
    info.cbSize = size_of::<GUITHREADINFO>() as DWORD;
    const MENU_FLAGS: DWORD = 0x04 | 0x08 | 0x10;
    unsafe { GetGUIThreadInfo(tid, &mut info) != 0 && (info.flags & MENU_FLAGS) != 0 }
}

pub fn refresh_window_surface(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe { RedrawWindow(hwnd, null(), null_mut(), 0x0085); }
    }
}

// Zeros the 32-bpp premultiplied-alpha Win32 GDI redirection surface of Shell_TrayWnd to (0,0,0,0)
// so legacy GDI white erase rects never appear behind the DirectComposition XAML taskbar island.
// DCX_CLIPCHILDREN (0x08) MUST be omitted because DesktopWindowContentBridge is a full-size child.
pub fn clear_window_gdi_surface(hwnd: HWND) {
    if hwnd.is_null() { return; }
    let bounds = window_bounds(hwnd);
    if bounds.is_empty() { return; }
    let w = bounds.width.ceil() as i32;
    let h = bounds.height.ceil() as i32;

    const RDW_CANCEL_ERASE: UINT = 0x0008 | 0x0010 | 0x0020 | 0x0080 | 0x0800;
    unsafe { RedrawWindow(hwnd, null(), null_mut(), RDW_CANCEL_ERASE); }

    let glass = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    dwm_extend_frame(hwnd, &glass);

    const BLACKNESS: DWORD = 0x0000_0042;
    const DCX_WINDOW_CACHE: DWORD = 0x0001 | 0x0002;
    unsafe {
        let wdc = GetDCEx(hwnd, null_mut(), DCX_WINDOW_CACHE);
        if !wdc.is_null() {
            PatBlt(wdc, 0, 0, w, h, BLACKNESS);
            ReleaseDC(hwnd, wdc);
        }
    }
}

pub fn enable_dark_caption(hwnd: HWND) {
    dwm_set_attr_i32(hwnd, 20, 1);          // DWMWA_USE_IMMERSIVE_DARK_MODE
    dwm_set_attr_i32(hwnd, 35, 0x000D0A0B); // DWMWA_CAPTION_COLOR (#0B0A0D)
    dwm_set_attr_i32(hwnd, 36, 0x00F2EEF2); // DWMWA_TEXT_COLOR (#F2EEF2)
}

pub fn trim_process_memory() {
    unsafe { EmptyWorkingSet(GetCurrentProcess()); }
}

pub fn is_taskbar_auto_hidden() -> Option<bool> {
    let tb = find_window(Some("Shell_TrayWnd"), None);
    if tb.is_null() { return None; }
    let mut data: APPBARDATA = unsafe { zeroed() };
    data.cbSize = size_of::<APPBARDATA>() as DWORD;
    data.hWnd = tb;
    let state = unsafe { SHAppBarMessage(4, &mut data) }; // ABM_GETSTATE
    Some((state & 1) != 0)
}

pub fn set_taskbar_auto_hide(enabled: bool) -> bool {
    let tb = find_window(Some("Shell_TrayWnd"), None);
    if tb.is_null() { return false; }
    let mut data: APPBARDATA = unsafe { zeroed() };
    data.cbSize = size_of::<APPBARDATA>() as DWORD;
    data.hWnd = tb;
    data.lParam = (2 | if enabled { 1 } else { 0 }) as LPARAM; // ABS_ALWAYSONTOP | optional ABS_AUTOHIDE
    unsafe { SHAppBarMessage(10, &mut data); } // ABM_SETSTATE
    true
}

pub fn notify_theme_changed() {
    let immersive = utf16("ImmersiveColorSet");
    let tray = utf16("TraySettings");
    let mut res: usize = 0;
    unsafe {
        SendMessageTimeoutW(0xFFFFusize as HWND, 0x001A, 0, immersive.as_ptr() as LPARAM, 0x0002, 80, &mut res);
        let tb = find_window(Some("Shell_TrayWnd"), None);
        if !tb.is_null() {
            SendMessageTimeoutW(tb, 0x001A, 0, tray.as_ptr() as LPARAM, 0x0002, 80, &mut res);
        }
    }
}

pub fn get_prop(hwnd: HWND, name: &str) -> isize {
    let w = utf16(name);
    unsafe { GetPropW(hwnd, w.as_ptr()) as isize }
}

pub fn set_prop(hwnd: HWND, name: &str, value: isize) -> bool {
    let w = utf16(name);
    unsafe { SetPropW(hwnd, w.as_ptr(), value as HANDLE) != 0 }
}

pub fn remove_prop(hwnd: HWND, name: &str) {
    let w = utf16(name);
    unsafe { RemovePropW(hwnd, w.as_ptr()); }
}

pub fn current_exe_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

pub fn query_process_image_path(pid: u32) -> Option<String> {
    let proc = unsafe { OpenProcess(0x1000, 0, pid) }; // PROCESS_QUERY_LIMITED_INFORMATION
    if proc.is_null() { return None; }
    let mut buf = [0u16; 320];
    let mut cap = buf.len() as DWORD;
    let ok = unsafe { QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut cap) } != 0;
    unsafe { CloseHandle(proc); }
    if ok { Some(String::from_utf16_lossy(&buf[..cap as usize])) } else { None }
}

pub fn is_process_alive(pid: u32) -> bool {
    let proc = unsafe { OpenProcess(0x1000, 0, pid) };
    if proc.is_null() { return false; }
    let mut code: DWORD = 0;
    let alive = unsafe { GetExitCodeProcess(proc, &mut code) != 0 && code == 259 };
    unsafe { CloseHandle(proc); }
    alive
}

pub fn build_background_startup_info() -> STARTUPINFOW {
    let mut si: STARTUPINFOW = unsafe { zeroed() };
    si.cb = size_of::<STARTUPINFOW>() as DWORD;
    // STARTF_FORCEOFFFEEDBACK stops Windows from flashing the spinning busy cursor
    // (IDC_APPSTARTING) whenever we spawn a hidden GUI-subsystem helper process.
    si.dwFlags = STARTF_FORCEOFFFEEDBACK | STARTF_USESHOWWINDOW;
    si.wShowWindow = 0; // SW_HIDE
    si
}

pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.bytes().any(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) { out.push('\\'); }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes { out.push('\\'); }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) { out.push('\\'); }
    out.push('"');
    out
}

pub struct SpawnedProcess {
    handle: HANDLE,
}
unsafe impl Send for SpawnedProcess {}

impl SpawnedProcess {
    pub fn is_running(&self) -> bool {
        if self.handle.is_null() { return false; }
        let mut code: DWORD = 0;
        unsafe { GetExitCodeProcess(self.handle, &mut code) != 0 && code == 259 }
    }

    pub fn wait_timeout(&self, timeout_ms: DWORD) -> Option<i32> {
        if self.handle.is_null() { return None; }
        let w = unsafe { WaitForSingleObject(self.handle, timeout_ms) };
        if w != 0 { return None; }
        let mut code: DWORD = 0;
        if unsafe { GetExitCodeProcess(self.handle, &mut code) } != 0 {
            Some(code as i32)
        } else {
            Some(0)
        }
    }

    pub fn kill(&self) {
        if !self.handle.is_null() {
            unsafe {
                TerminateProcess(self.handle, 1);
                WaitForSingleObject(self.handle, 1000);
            }
        }
    }
}

impl Drop for SpawnedProcess {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { CloseHandle(self.handle); }
            self.handle = null_mut();
        }
    }
}

pub fn spawn_background_process(exe: &str, args: &[&str]) -> Option<SpawnedProcess> {
    if exe.is_empty() { return None; }
    let mut cmd = quote_windows_arg(exe);
    for a in args {
        cmd.push(' ');
        cmd.push_str(&quote_windows_arg(a));
    }
    let app_w = utf16(exe);
    let mut cmd_w = utf16(&cmd);
    let si = build_background_startup_info();
    let mut pi: PROCESS_INFORMATION = unsafe { zeroed() };
    let ok = unsafe {
        CreateProcessW(
            app_w.as_ptr(),
            cmd_w.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW,
            null_mut(),
            null(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 || pi.hProcess.is_null() {
        return None;
    }
    if !pi.hThread.is_null() {
        unsafe { CloseHandle(pi.hThread); }
    }
    Some(SpawnedProcess { handle: pi.hProcess })
}

// Create a crisp HICON directly from embedded ICO bytes at the requested pixel size.
pub fn create_icon_from_ico_bytes(ico: &[u8], desired_px: i32) -> HICON {
    if ico.len() < 6 { return null_mut(); }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if count == 0 || ico.len() < 6 + count * 16 { return null_mut(); }
    let mut best_idx = 0usize;
    let mut best_diff = i32::MAX;
    for i in 0..count {
        let base = 6 + i * 16;
        let w = if ico[base] == 0 { 256 } else { ico[base] as i32 };
        let diff = (w - desired_px).abs();
        if diff < best_diff {
            best_diff = diff;
            best_idx = i;
        }
    }
    let base = 6 + best_idx * 16;
    let size = u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]]) as usize;
    let off = u32::from_le_bytes([ico[base + 12], ico[base + 13], ico[base + 14], ico[base + 15]]) as usize;
    if off + size > ico.len() { return null_mut(); }
    unsafe {
        CreateIconFromResourceEx(ico[off..off + size].as_ptr(), size as DWORD, 1, 0x00030000, desired_px, desired_px, 0)
    }
}
