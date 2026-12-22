#![cfg_attr(not(test), no_std)]
#![allow(non_snake_case, non_camel_case_types, dead_code)]

use core::ffi::c_void;
use core::mem::{size_of, zeroed};
#[cfg(not(test))]
use core::panic::PanicInfo;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};

#[cfg(test)]
#[path = "../../tests/explorer.rs"]
mod explorer_tests;

#[cfg(test)]
#[path = "../../tests/start.rs"]
mod start_tests;

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        unsafe { Sleep(1000); }
    }
}

#[cfg(not(test))]
#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

// ============================================================================
// Constants & GUIDs
// ============================================================================

const S_OK: i32 = 0;
const S_FALSE: i32 = 1;
const E_FAIL: i32 = -2147467259i32; // 0x80004005
const E_NOINTERFACE: i32 = -2147467262i32; // 0x80004002
const E_POINTER: i32 = -2147467261i32; // 0x80004003
const E_OUTOFMEMORY: i32 = -2147024882i32; // 0x8007000E
const CLASS_E_NOAGGREGATION: i32 = -2147221232i32; // 0x80040110
const CLASS_E_CLASSNOTAVAILABLE: i32 = -2147221231i32; // 0x80040111

const SHARED_MAGIC: u32 = 0x54534232; // 'TSB2'
const SHARED_VERSION: u32 = 2;

const HOST_EXPLORER: u8 = 0;
const HOST_START_MENU: u8 = 1;
const HOST_SYSTEM_SETTINGS: u8 = 2;
const HOST_FOLDERS: u8 = 3;

fn explorer_role(taskbar_pid: u32, pid: u32) -> u8 {
    if taskbar_pid != 0 && taskbar_pid != pid { HOST_FOLDERS } else { HOST_EXPLORER }
}

fn should_advise_visual_tree(host_kind: u8) -> bool {
    matches!(host_kind, HOST_EXPLORER | HOST_START_MENU)
}

const MODE_FADE: u32 = 0;
const MODE_FROSTED: u32 = 1;
const MODE_TINTED: u32 = 2;

const TAP_STATE_NONE: u32 = 0;
const TAP_STATE_STARTING: u32 = 1;
const TAP_STATE_WATCHING: u32 = 2;
const TAP_STATE_APPLIED: u32 = 3;
const TAP_STATE_SHUTTING_DOWN: u32 = 4;

const TARGET_KIND_FILL: u8 = 1;
const TARGET_KIND_STROKE: u8 = 2;
const TARGET_KIND_SHELL_BACKDROP: u8 = 3;
const TARGET_KIND_START_SUGGESTIONS: u8 = 4;
const TARGET_KIND_START_SEARCH: u8 = 5;
const TARGET_KIND_SHELL_CLEAR: u8 = 6;
const TARGET_KIND_START_PINNED: u8 = 7;
const TARGET_KIND_START_FOLDER: u8 = 8;

const BRUSH_IFACE_NONE: u8 = 0;
const BRUSH_IFACE_SHAPE: u8 = 1;
const BRUSH_IFACE_BORDER: u8 = 2;
const BRUSH_IFACE_PANEL: u8 = 3;
const BRUSH_IFACE_CONTROL: u8 = 4;

const FLAG_TASKBAR_FRAME: u8 = 1;
const FLAG_TASKBAR_BG: u8 = 2;
const FLAG_FLYOUT_BG: u8 = 4;
const FLAG_ROOT_GRID: u8 = 8;
const FLAG_START_MAIN_MENU: u8 = 16;
const FLAG_START_SEARCH_BTN: u8 = 32;
// Each host has its own visual tree. These bits are Start-only.
const FLAG_START_GRID: u8 = 1;
const FLAG_START_PINNED_LIST: u8 = 2;
const FLAG_START_FOLDER: u8 = 4;
const FLAG_ROOT_SCROLL: u8 = 64;
const FLAG_SCROLL_PRESENTER: u8 = 128;

const MAX_NODES: usize = 8192;
const MAX_TARGETS: usize = 64;
const MAX_CANDIDATES: usize = 64;

#[derive(Copy, Clone)]
struct CandidateEntry {
    active: bool,
    handle: u64,
    kind: u8,
}

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

// Our custom TAP CLSID: {7C4E91A2-3B58-4D1F-9E62-8A4C5D30F127}
const CLSID_TASKBAR_BACKDROP_TAP: GUID = GUID {
    data1: 0x7C4E91A2,
    data2: 0x3B58,
    data3: 0x4D1F,
    data4: [0x9E, 0x62, 0x8A, 0x4C, 0x5D, 0x30, 0xF1, 0x27],
};

// Standard COM IIDs
const IID_IUNKNOWN: GUID = GUID {
    data1: 0x00000000, data2: 0x0000, data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};
const IID_ICLASSFACTORY: GUID = GUID {
    data1: 0x00000001, data2: 0x0000, data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};
const IID_IOBJECTWITHSITE: GUID = GUID {
    data1: 0xFC4801A3, data2: 0x2BA9, data3: 0x11CF,
    data4: [0xA2, 0x29, 0x00, 0xAA, 0x00, 0x3D, 0x73, 0x52],
};
const IID_IAGILEOBJECT: GUID = GUID {
    data1: 0x94EA2B94, data2: 0xE9CC, data3: 0x49E0,
    data4: [0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90],
};
const IID_IINSPECTABLE: GUID = GUID {
    data1: 0xAF86E2E0, data2: 0xB12D, data3: 0x4C6A,
    data4: [0x9C, 0x5A, 0xD7, 0xAA, 0x65, 0x10, 0x1E, 0x90],
};
const IID_IWEAKREFERENCESOURCE: GUID = GUID {
    data1: 0x00000038, data2: 0x0000, data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

// xamlom.h IIDs
const IID_IXAMLDIAGNOSTICS: GUID = GUID {
    data1: 0x18C9E2B6, data2: 0x3F43, data3: 0x4116,
    data4: [0x9F, 0x2B, 0xFF, 0x93, 0x5D, 0x77, 0x70, 0xD2],
};
const IID_IVISUALTREESERVICE: GUID = GUID {
    data1: 0xA593B11A, data2: 0xD17F, data3: 0x48BB,
    data4: [0x8F, 0x66, 0x83, 0x91, 0x07, 0x31, 0xC8, 0xA5],
};
const IID_IVISUALTREESERVICECALLBACK: GUID = GUID {
    data1: 0xAA7A8931, data2: 0x80E4, data3: 0x4FEC,
    data4: [0x8F, 0x3B, 0x55, 0x3F, 0x87, 0xB4, 0x96, 0x6E],
};
const IID_IVISUALTREESERVICECALLBACK2: GUID = GUID {
    data1: 0xBAD9EB88, data2: 0xAE77, data3: 0x4397,
    data4: [0xB9, 0x48, 0x5F, 0xA2, 0xDB, 0x0A, 0x19, 0xEA],
};

// Verified WinRT IIDs (from C:\Windows\System32\WinMetadata\*.winmd)
const IID_IUIELEMENT: GUID = GUID {
    data1: 0x676D0BE9, data2: 0xB65C, data3: 0x41C6,
    data4: [0xBA, 0x40, 0x58, 0xCF, 0x87, 0xF2, 0x01, 0xC1],
};
const IID_IDEPENDENCYOBJECT: GUID = GUID {
    data1: 0x5C526665, data2: 0xF60E, data3: 0x4912,
    data4: [0xAF, 0x59, 0x5F, 0xE0, 0x68, 0x0F, 0x08, 0x9D],
};
const IID_IDEPENDENCYPROPERTYSTATICS: GUID = GUID {
    data1: 0x49E5F28F, data2: 0x8259, data3: 0x4D5C,
    data4: [0xAA, 0xE0, 0x83, 0xD5, 0x6D, 0xBB, 0x68, 0xD9],
};
const IID_ISHAPE: GUID = GUID {
    data1: 0x786F2B75, data2: 0x9AA0, data3: 0x454D,
    data4: [0xAE, 0x06, 0xA2, 0x46, 0x6E, 0x37, 0xC8, 0x32],
};
const IID_ISHAPESTATICS: GUID = GUID {
    data1: 0x1D7B4C55, data2: 0x9DF3, data3: 0x48DC,
    data4: [0x91, 0x94, 0x9D, 0x30, 0x6F, 0xAA, 0x60, 0x89],
};
const IID_IBORDER: GUID = GUID {
    data1: 0x797C4539, data2: 0x45BD, data3: 0x4633,
    data4: [0xA0, 0x44, 0xBF, 0xB0, 0x2E, 0xF5, 0x17, 0x0F],
};
const IID_IBORDERSTATICS: GUID = GUID {
    data1: 0xB81D1639, data2: 0xE911, data3: 0x4FD7,
    data4: [0xA4, 0xC4, 0xB9, 0xC7, 0xF0, 0x08, 0xB7, 0xFC],
};
const IID_IPANEL: GUID = GUID {
    data1: 0xA50A4BBD, data2: 0x8361, data3: 0x469C,
    data4: [0x90, 0xDA, 0xE9, 0xA4, 0x0C, 0x74, 0x74, 0xDF],
};
const IID_IPANELSTATICS: GUID = GUID {
    data1: 0xF23D6B5D, data2: 0x8330, data3: 0x47A6,
    data4: [0xA0, 0x46, 0x25, 0xF5, 0x09, 0xB2, 0x52, 0x32],
};
const IID_ICONTROL: GUID = GUID {
    data1: 0xA8912263, data2: 0x2951, data3: 0x4F58,
    data4: [0xA9, 0xC5, 0x5A, 0x13, 0x4E, 0xAA, 0x7F, 0x07],
};
const IID_ICONTROLSTATICS: GUID = GUID {
    data1: 0x473B305B, data2: 0x877D, data3: 0x4C35,
    data4: [0x8F, 0xCA, 0x46, 0xA0, 0x5F, 0x96, 0x60, 0x7A],
};
const IID_IBRUSH: GUID = GUID {
    data1: 0x8806A321, data2: 0x1E06, data3: 0x422C,
    data4: [0xA1, 0xCC, 0x01, 0x69, 0x65, 0x59, 0xE0, 0x21],
};
const IID_ISOLIDCOLORBRUSHFACTORY: GUID = GUID {
    data1: 0xD935CE0C, data2: 0x86F5, data3: 0x4DA6,
    data4: [0x8A, 0x27, 0xB1, 0x61, 0x9E, 0xF7, 0xF9, 0x2B],
};
const IID_IACRYLICBRUSH: GUID = GUID {
    data1: 0x79BBCF4E, data2: 0xCD66, data3: 0x4F1B,
    data4: [0xA8, 0xB6, 0xCD, 0x6D, 0x29, 0x77, 0xC1, 0x8D],
};
const IID_IACRYLICBRUSH2: GUID = GUID {
    data1: 0xC9645383, data2: 0xB19E, data3: 0x5AC0,
    data4: [0x86, 0xFF, 0x3D, 0x90, 0x50, 0x6D, 0xBC, 0xDA],
};
const IID_IACRYLICBRUSHFACTORY: GUID = GUID {
    data1: 0x81A32568, data2: 0xF6CC, data3: 0x4013,
    data4: [0x83, 0x63, 0x92, 0x8A, 0xE2, 0x3B, 0x7A, 0x61],
};
const IID_IXAMLCOMPOSITIONBRUSHBASE: GUID = GUID {
    data1: 0x03E432D9, data2: 0xB35C, data3: 0x4A79,
    data4: [0x81, 0x1C, 0xC5, 0x65, 0x20, 0x04, 0xDA, 0x0E],
};
const IID_IPROPERTYVALUESTATICS: GUID = GUID {
    data1: 0x629BDBC8, data2: 0xD932, data3: 0x4FF4,
    data4: [0x96, 0xB9, 0x8D, 0x96, 0xC5, 0xC1, 0xE8, 0x58],
};
const IID_IREFERENCE_DOUBLE: GUID = GUID {
    data1: 0x2F2D6C29, data2: 0x5473, data3: 0x5F3E,
    data4: [0x92, 0xE7, 0x96, 0x57, 0x2B, 0xB9, 0x90, 0xE2],
};
const IID_ICOREDISPATCHER: GUID = GUID {
    data1: 0x60DB2FA8, data2: 0xB705, data3: 0x4FDE,
    data4: [0xA7, 0xD6, 0xEB, 0xBB, 0x18, 0x91, 0xD3, 0x9E],
};
const IID_DISPATCHEDHANDLER: GUID = GUID {
    data1: 0xD1F276C4, data2: 0x98D8, data3: 0x4636,
    data4: [0xBF, 0x49, 0xEB, 0x79, 0x50, 0x75, 0x48, 0xE9],
};
const IID_IWINDOW: GUID = GUID {
    data1: 0x3276167D, data2: 0xC9F6, data3: 0x462D,
    data4: [0x9D, 0xE2, 0xAE, 0x4C, 0x1F, 0xD8, 0xC2, 0xE5],
};
const IID_IWINDOWSTATICS: GUID = GUID {
    data1: 0x93328409, data2: 0x4EA1, data3: 0x4AFA,
    data4: [0x83, 0xDC, 0x0C, 0x4E, 0x73, 0xE8, 0x8B, 0xB1],
};
const IID_IFRAMEWORKELEMENT: GUID = GUID {
    data1: 0xA391D09B, data2: 0x4A99, data3: 0x4B7C,
    data4: [0x9D, 0x8D, 0x6F, 0xA5, 0xD0, 0x1F, 0x6F, 0xBF],
};
const IID_IVISUALTREEHELPERSTATICS: GUID = GUID {
    data1: 0xE75758C4, data2: 0xD25D, data3: 0x4B1D,
    data4: [0x97, 0x1F, 0x59, 0x6F, 0x17, 0xF1, 0x2B, 0xAA],
};

// ============================================================================
// Win32 / COM / WinRT Imports (only KERNEL32 static import)
// ============================================================================

#[repr(C)]
struct SRWLOCK {
    ptr: *mut c_void,
}

#[repr(C)]
struct HSTRING_HEADER {
    reserved: [u8; 24],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct WinColor {
    a: u8,
    r: u8,
    g: u8,
    b: u8,
}

impl WinColor {
    fn tint(argb: u32, transparency: u32) -> Self {
        Self {
            a: ((100u32.saturating_sub(transparency) * 255 + 50) / 100) as u8,
            r: (argb >> 16) as u8,
            g: (argb >> 8) as u8,
            b: argb as u8,
        }
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetProcessHeap() -> *mut c_void;
    fn HeapAlloc(heap: *mut c_void, flags: u32, bytes: usize) -> *mut c_void;
    fn HeapFree(heap: *mut c_void, flags: u32, mem: *mut c_void) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn GetTickCount64() -> u64;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn CreateThread(
        sa: *mut c_void,
        stack_size: usize,
        start: extern "system" fn(*mut c_void) -> u32,
        param: *mut c_void,
        flags: u32,
        tid: *mut u32,
    ) -> *mut c_void;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn Sleep(ms: u32);
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
    fn MapViewOfFile(mapping: *mut c_void, access: u32, hi: u32, lo: u32, bytes: usize) -> *mut c_void;
    fn UnmapViewOfFile(addr: *const c_void) -> i32;
    fn CreateEventW(sa: *mut c_void, manual: i32, initial: i32, name: *const u16) -> *mut c_void;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
    fn SetEvent(h: *mut c_void) -> i32;
    fn ResetEvent(h: *mut c_void) -> i32;
    fn CreateMutexW(sa: *mut c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
    fn ReleaseMutex(h: *mut c_void) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: *const *mut c_void, wait_all: i32, ms: u32) -> u32;
    fn AcquireSRWLockExclusive(lock: *mut SRWLOCK);
    fn ReleaseSRWLockExclusive(lock: *mut SRWLOCK);
    fn AcquireSRWLockShared(lock: *mut SRWLOCK);
    fn ReleaseSRWLockShared(lock: *mut SRWLOCK);
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, size: u32) -> u32;
    fn GetModuleHandleExW(flags: u32, name: *const c_void, out_mod: *mut *mut c_void) -> i32;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn FreeLibraryAndExitThread(module: *mut c_void, exit_code: u32) -> !;
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, new_prot: u32, old_prot: *mut u32) -> i32;
    fn DisableThreadLibraryCalls(module: *mut c_void) -> i32;
}

const HEAP_ZERO_MEMORY: u32 = 0x00000008;
const FILE_MAP_ALL_ACCESS: u32 = 0x000F001F;
const SYNCHRONIZE: u32 = 0x00100000;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_ABANDONED: u32 = 0x00000080;
const WAIT_TIMEOUT: u32 = 0x00000102;
const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x00000004;
const PAGE_READWRITE: u32 = 0x04;

type CoInitializeExFn = unsafe extern "system" fn(*mut c_void, u32) -> i32;
type CoUninitializeFn = unsafe extern "system" fn();
type WindowsCreateStringReferenceFn =
    unsafe extern "system" fn(*const u16, u32, *mut HSTRING_HEADER, *mut *mut c_void) -> i32;
type WindowsGetStringRawBufferFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> *const u16;
type WindowsDeleteStringFn = unsafe extern "system" fn(*mut c_void) -> i32;
type RoGetActivationFactoryFn =
    unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;

struct WinRtApi {
    co_init: Option<CoInitializeExFn>,
    co_uninit: Option<CoUninitializeFn>,
    create_str_ref: Option<WindowsCreateStringReferenceFn>,
    get_str_buf: Option<WindowsGetStringRawBufferFn>,
    del_str: Option<WindowsDeleteStringFn>,
    get_factory: Option<RoGetActivationFactoryFn>,
}

unsafe fn load_winrt_api() -> WinRtApi {
    let mut api = WinRtApi {
        co_init: None,
        co_uninit: None,
        create_str_ref: None,
        get_str_buf: None,
        del_str: None,
        get_factory: None,
    };
    const COMBASE_W: &[u16] = &[
        b'c' as u16, b'o' as u16, b'm' as u16, b'b' as u16, b'a' as u16, b's' as u16, b'e' as u16,
        b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    let combase = LoadLibraryW(COMBASE_W.as_ptr());
    if !combase.is_null() {
        let p1 = GetProcAddress(combase, b"CoInitializeEx\0".as_ptr());
        if !p1.is_null() { api.co_init = Some(core::mem::transmute(p1)); }
        let p2 = GetProcAddress(combase, b"CoUninitialize\0".as_ptr());
        if !p2.is_null() { api.co_uninit = Some(core::mem::transmute(p2)); }
        let p3 = GetProcAddress(combase, b"WindowsCreateStringReference\0".as_ptr());
        if !p3.is_null() { api.create_str_ref = Some(core::mem::transmute(p3)); }
        let p4 = GetProcAddress(combase, b"RoGetActivationFactory\0".as_ptr());
        if !p4.is_null() { api.get_factory = Some(core::mem::transmute(p4)); }
        let p5 = GetProcAddress(combase, b"WindowsGetStringRawBuffer\0".as_ptr());
        if !p5.is_null() { api.get_str_buf = Some(core::mem::transmute(p5)); }
        let p6 = GetProcAddress(combase, b"WindowsDeleteString\0".as_ptr());
        if !p6.is_null() { api.del_str = Some(core::mem::transmute(p6)); }
    }
    api
}

// ============================================================================
// xamlom.h Binary Layouts (x86_64 Windows ABI verified)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SourceInfo {
    pub file_name: *const u16,
    pub line_number: u32,
    pub column_number: u32,
    pub char_position: u32,
    pub hash: *const u16,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct VisualElement {
    pub handle: u64,
    pub src_info: SourceInfo,
    pub elem_type: *const u16,
    pub name: *const u16,
    pub num_children: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ParentChildRelation {
    pub parent: u64,
    pub child: u64,
    pub child_index: u32,
}

const _: [(); 32] = [(); size_of::<SourceInfo>()];
const _: [(); 64] = [(); size_of::<VisualElement>()];
const _: [(); 24] = [(); size_of::<ParentChildRelation>()];

// ============================================================================
// Shared Memory IPC Layout (v2 — 256 bytes max)
// ============================================================================

#[repr(C)]
pub struct SharedBackdropState {
    // Bytes 0..64: Core Taskbar & Session header
    pub magic: AtomicU32,              // 0
    pub version: AtomicU32,            // 4
    pub host_pid: AtomicU32,           // 8
    pub tap_explorer_pid: AtomicU32,   // 12
    pub command_seq: AtomicU32,        // 16
    pub applied_seq: AtomicU32,        // 20
    pub tracked_fills: AtomicU32,      // 24
    pub tracked_strokes: AtomicU32,    // 28
    pub enabled: AtomicU32,            // 32
    pub mode: AtomicU32,               // 36
    pub transparency: AtomicU32,       // 40
    pub hide_border: AtomicU32,        // 44
    pub tint_argb: AtomicU32,          // 48
    pub last_hresult: AtomicI32,       // 52
    pub tap_state: AtomicU32,          // 56
    pub shutdown: AtomicU32,           // 60
    // Bytes 64..96: Diagnostics
    pub diag_set_site_count: AtomicU32,// 64
    pub diag_advise_hr: AtomicI32,     // 68
    pub diag_total_nodes: AtomicU32,   // 72
    pub diag_frames_seen: AtomicU32,   // 76
    pub diag_bgs_seen: AtomicU32,      // 80
    pub diag_fills_seen: AtomicU32,    // 84
    pub diag_last_apply_hr: AtomicI32, // 88
    pub diag_init_flags: AtomicU32,    // 92
    // Bytes 96..224: Windows Shell Theme (Start Menu, File Explorer, Windows Settings)
    pub host_heartbeat: AtomicU32,     // 96
    pub shell_preset: AtomicU32,       // 100 (0 = Match Taskbar, 1 = Mafium Studio, 2 = Accent Glass)
    pub shell_transparency: AtomicU32, // 104 (0..100)
    pub shell_tint_argb: AtomicU32,    // 108 (0xFFRRGGBB)
    pub shell_border_argb: AtomicU32,  // 112 (0xAARRGGBB; alpha 0 = hidden)
    pub shell_mode: AtomicU32,         // 116 (1 = Frosted Acrylic, 2 = Tinted/Clear)
    pub enable_start_menu: AtomicU32,  // 120
    pub enable_explorer: AtomicU32,    // 124
    pub enable_settings: AtomicU32,    // 128
    pub start_tap_pid: AtomicU32,      // 132
    pub start_tap_state: AtomicU32,    // 136
    pub start_tracked_count: AtomicU32,// 140
    pub settings_tap_pid: AtomicU32,   // 144
    pub settings_tap_state: AtomicU32, // 148
    pub settings_tracked_count: AtomicU32, // 152
    pub explorer_themed_windows: AtomicU32,// 156
    pub test_host_override: AtomicU32, // 160 (0 = auto-detect from exe name; 1 = StartMenu; 2 = SystemSettings)
    pub explorer_light: AtomicU32,     // 164 (current Windows app theme)
    // Zero in a legacy host means inherit the main slider.
    pub explorer_transparency: AtomicU32, // 168
    pub reserved_search: AtomicU32, // 172
    pub reserved_suggestions: AtomicU32, // 176
    pub taskbar_owner: AtomicU32,       // 180 (set by the controller)
    pub folder_pid: AtomicU32,          // 184 (separate Explorer folder process)
    pub folder_state: AtomicU32,        // 188
    pub folder_windows: AtomicU32,      // 192
    pub start_pinned_panels: AtomicU32, // 196 (panel fills currently applied)
    pub start_folder_panels: AtomicU32, // 200
    // Zero means inherited color. Explicit black is 0xFF000000.
    pub explorer_tint_argb: AtomicU32, // 204
    pub start_pinned_tint_argb: AtomicU32, // 208
    pub start_folder_tint_argb: AtomicU32, // 212
    // Percent + 1, with zero reserved for legacy hosts' opaque backgrounds.
    pub start_pinned_transparency: AtomicU32, // 216
    pub start_folder_transparency: AtomicU32, // 220
    // Windows Settings overrides: zero means inherit Start background.
    pub settings_tint_argb: AtomicU32, // 224
    pub settings_transparency: AtomicU32, // 228
    // A Start activation can require a new composition brush at unchanged settings.
    pub start_refresh: AtomicU32,          // 232 (controller request)
    pub start_confirmed: AtomicU32,        // 236 (last verified request)
    pub start_main_level: AtomicU32,       // 240 (0 missing, 1..101 verified percent + 1)
    pub start_pinned_level: AtomicU32,     // 244
    pub start_folder_level: AtomicU32,     // 248
    pub start_checks: AtomicU32,           // 252 (main brush readbacks)
}

#[derive(Copy, Clone, PartialEq, Eq)]
struct BackdropSettings {
    taskbar_enabled: bool,
    taskbar_mode: u32,
    taskbar_transparency: u32,
    taskbar_hide_border: bool,
    taskbar_tint_argb: u32,
    shell_start_enabled: bool,
    shell_explorer_enabled: bool,
    shell_settings_enabled: bool,
    shell_mode: u32,
    shell_transparency: u32,
    shell_tint_argb: u32,
    shell_border_argb: u32,
    explorer_light: bool,
    explorer_transparency: u32,
    explorer_tint_argb: u32,
    start_pinned_tint_argb: u32,
    start_folder_tint_argb: u32,
    start_pinned_transparency: u32,
    start_folder_transparency: u32,
    settings_tint_argb: u32,
    settings_transparency: u32,
}

impl BackdropSettings {
    fn same_taskbar(&self, other: &Self) -> bool {
        self.taskbar_enabled == other.taskbar_enabled && self.taskbar_mode == other.taskbar_mode
            && self.taskbar_transparency == other.taskbar_transparency
            && self.taskbar_hide_border == other.taskbar_hide_border
            && self.taskbar_tint_argb == other.taskbar_tint_argb
    }

    fn same_start(&self, other: &Self) -> bool {
        self.shell_start_enabled == other.shell_start_enabled
            && self.shell_mode == other.shell_mode
            && self.shell_transparency == other.shell_transparency
            && self.shell_tint_argb == other.shell_tint_argb
            && self.shell_border_argb == other.shell_border_argb
            && self.start_pinned_tint_argb == other.start_pinned_tint_argb
            && self.start_folder_tint_argb == other.start_folder_tint_argb
            && self.start_pinned_transparency == other.start_pinned_transparency
            && self.start_folder_transparency == other.start_folder_transparency
    }

    fn same_settings(&self, other: &Self) -> bool {
        self.shell_settings_enabled == other.shell_settings_enabled
            && self.shell_mode == other.shell_mode
            && self.settings_transparency == other.settings_transparency
            && self.settings_tint_argb == other.settings_tint_argb
            && self.shell_tint_argb == other.shell_tint_argb
            && self.shell_border_argb == other.shell_border_argb
    }

    fn target_transparency(&self, host: u8, kind: u8) -> u32 {
        match kind {
            TARGET_KIND_FILL | TARGET_KIND_STROKE => self.taskbar_transparency,
            TARGET_KIND_SHELL_CLEAR => 100,
            TARGET_KIND_START_PINNED if host == HOST_START_MENU => self.start_pinned_transparency,
            TARGET_KIND_START_FOLDER if host == HOST_START_MENU => self.start_folder_transparency,
            _ if host == HOST_SYSTEM_SETTINGS => self.settings_transparency,
            _ => self.shell_transparency,
        }
    }

    fn target_tint(&self, host: u8, kind: u8) -> u32 {
        match kind {
            TARGET_KIND_FILL | TARGET_KIND_STROKE => self.taskbar_tint_argb,
            TARGET_KIND_START_PINNED if self.start_pinned_tint_argb != 0 => self.start_pinned_tint_argb,
            TARGET_KIND_START_FOLDER if self.start_folder_tint_argb != 0 => self.start_folder_tint_argb,
            TARGET_KIND_START_PINNED | TARGET_KIND_START_FOLDER => {
                // The default panel shade mixes a quarter of Start's tint into
                // dark #17161B. An explicit panel color always goes on unchanged.
                let mix = |shift: u32, base: u32| (((self.shell_tint_argb >> shift) & 255) + 3 * base + 2) / 4;
                0xFF000000 | (mix(16, 0x17) << 16) | (mix(8, 0x16) << 8) | mix(0, 0x1B)
            }
            _ if host == HOST_SYSTEM_SETTINGS && self.settings_tint_argb != 0 => self.settings_tint_argb,
            _ => self.shell_tint_argb,
        }
    }

    fn target_mode(&self, kind: u8, transparency: u32) -> u32 {
        match kind {
            TARGET_KIND_FILL | TARGET_KIND_STROKE if transparency == 0 => MODE_TINTED,
            TARGET_KIND_FILL | TARGET_KIND_STROKE => self.taskbar_mode,
            // Only the main backdrop needs blur. The endpoints are fully solid or clear.
            TARGET_KIND_SHELL_BACKDROP if (1..100).contains(&transparency) => self.shell_mode,
            _ => MODE_TINTED,
        }
    }

    fn default_native() -> Self {
        Self {
            taskbar_enabled: false,
            taskbar_mode: MODE_FADE,
            taskbar_transparency: 0,
            taskbar_hide_border: false,
            taskbar_tint_argb: 0xFF131216,
            shell_start_enabled: false,
            shell_explorer_enabled: false,
            shell_settings_enabled: false,
            shell_mode: MODE_FROSTED,
            shell_transparency: 0,
            shell_tint_argb: 0xFF131216,
            shell_border_argb: 0x448D6BE6,
            explorer_light: false,
            explorer_transparency: 0,
            explorer_tint_argb: 0,
            start_pinned_tint_argb: 0,
            start_folder_tint_argb: 0,
            start_pinned_transparency: 0,
            start_folder_transparency: 0,
            settings_tint_argb: 0,
            settings_transparency: 0,
        }
    }
}

const SHARED_MEM_NAME: &[u16] = &[
    b'L' as u16, b'o' as u16, b'c' as u16, b'a' as u16, b'l' as u16, b'\\' as u16,
    b'T' as u16, b'a' as u16, b's' as u16, b'k' as u16, b'b' as u16, b'a' as u16, b'r' as u16,
    b'S' as u16, b't' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, b'.' as u16,
    b'B' as u16, b'a' as u16, b'c' as u16, b'k' as u16, b'd' as u16, b'r' as u16, b'o' as u16, b'p' as u16,
    b'.' as u16, b'v' as u16, b'2' as u16, 0,
];

const SHARED_EVENT_EXPLORER: &[u16] = &[
    b'L' as u16, b'o' as u16, b'c' as u16, b'a' as u16, b'l' as u16, b'\\' as u16,
    b'T' as u16, b'a' as u16, b's' as u16, b'k' as u16, b'b' as u16, b'a' as u16, b'r' as u16,
    b'S' as u16, b't' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, b'.' as u16,
    b'B' as u16, b'a' as u16, b'c' as u16, b'k' as u16, b'd' as u16, b'r' as u16, b'o' as u16, b'p' as u16,
    b'.' as u16, b'E' as u16, b'v' as u16, b'e' as u16, b'n' as u16, b't' as u16,
    b'.' as u16, b'v' as u16, b'2' as u16, 0,
];

const SHARED_EVENT_FOLDERS: &[u16] = &[
    b'L' as u16, b'o' as u16, b'c' as u16, b'a' as u16, b'l' as u16, b'\\' as u16,
    b'T' as u16, b'a' as u16, b's' as u16, b'k' as u16, b'b' as u16, b'a' as u16, b'r' as u16,
    b'S' as u16, b't' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, b'.' as u16,
    b'F' as u16, b'o' as u16, b'l' as u16, b'd' as u16, b'e' as u16, b'r' as u16, b's' as u16,
    b'.' as u16, b'E' as u16, b'v' as u16, b'e' as u16, b'n' as u16, b't' as u16,
    b'.' as u16, b'v' as u16, b'2' as u16, 0,
];

const SHARED_EVENT_START: &[u16] = &[
    b'L' as u16, b'o' as u16, b'c' as u16, b'a' as u16, b'l' as u16, b'\\' as u16,
    b'T' as u16, b'a' as u16, b's' as u16, b'k' as u16, b'b' as u16, b'a' as u16, b'r' as u16,
    b'S' as u16, b't' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, b'.' as u16,
    b'S' as u16, b't' as u16, b'a' as u16, b'r' as u16, b't' as u16,
    b'.' as u16, b'E' as u16, b'v' as u16, b'e' as u16, b'n' as u16, b't' as u16,
    b'.' as u16, b'v' as u16, b'2' as u16, 0,
];

const SHARED_EVENT_SETTINGS: &[u16] = &[
    b'L' as u16, b'o' as u16, b'c' as u16, b'a' as u16, b'l' as u16, b'\\' as u16,
    b'T' as u16, b'a' as u16, b's' as u16, b'k' as u16, b'b' as u16, b'a' as u16, b'r' as u16,
    b'S' as u16, b't' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, b'.' as u16,
    b'S' as u16, b'e' as u16, b't' as u16, b't' as u16, b'i' as u16, b'n' as u16, b'g' as u16, b's' as u16,
    b'.' as u16, b'E' as u16, b'v' as u16, b'e' as u16, b'n' as u16, b't' as u16,
    b'.' as u16, b'v' as u16, b'2' as u16, 0,
];

// ============================================================================
// Raw COM VTable Invocation Helpers
// ============================================================================

#[inline]
unsafe fn vtable_slot(obj: *mut c_void, slot: usize) -> *const c_void {
    let vtbl = *(obj as *const *const *const c_void);
    *vtbl.add(slot)
}

unsafe fn com_query_interface(obj: *mut c_void, iid: &GUID) -> *mut c_void {
    if obj.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(obj, 0));
    let mut out = null_mut();
    let hr = f(obj, iid as *const GUID, &mut out);
    if hr >= 0 { out } else { null_mut() }
}

unsafe fn com_add_ref(obj: *mut c_void) -> u32 {
    if obj.is_null() { return 0; }
    let f: unsafe extern "system" fn(*mut c_void) -> u32 = core::mem::transmute(vtable_slot(obj, 1));
    f(obj)
}

unsafe fn com_release(obj: *mut c_void) -> u32 {
    if obj.is_null() { return 0; }
    let f: unsafe extern "system" fn(*mut c_void) -> u32 = core::mem::transmute(vtable_slot(obj, 2));
    f(obj)
}

unsafe fn get_weak_reference(obj: *mut c_void) -> *mut c_void {
    let src = com_query_interface(obj, &IID_IWEAKREFERENCESOURCE);
    if src.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(src, 3));
    let mut weak = null_mut();
    let hr = f(src, &mut weak);
    com_release(src);
    if hr >= 0 { weak } else { null_mut() }
}

unsafe fn weak_ref_resolve(weak: *mut c_void, riid: &GUID, out: *mut *mut c_void) -> i32 {
    if weak.is_null() {
        *out = null_mut();
        return E_POINTER;
    }
    let f: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(weak, 3));
    f(weak, riid as *const GUID, out)
}

unsafe fn query_brush_iface_for_candidate(inspectable: *mut c_void, candidate_kind: u8) -> (u8, *mut c_void) {
    if candidate_kind == TARGET_KIND_FILL {
        let iface = com_query_interface(inspectable, &IID_ISHAPE);
        if !iface.is_null() { return (BRUSH_IFACE_SHAPE, iface); }
    } else if candidate_kind >= TARGET_KIND_SHELL_BACKDROP {
        let iface = com_query_interface(inspectable, &IID_IBORDER);
        if !iface.is_null() { return (BRUSH_IFACE_BORDER, iface); }
        let iface = com_query_interface(inspectable, &IID_ICONTROL);
        if !iface.is_null() { return (BRUSH_IFACE_CONTROL, iface); }
        let iface = com_query_interface(inspectable, &IID_IPANEL);
        if !iface.is_null() { return (BRUSH_IFACE_PANEL, iface); }
    }
    (BRUSH_IFACE_NONE, null_mut())
}

unsafe fn query_brush_iface_by_kind(inspectable: *mut c_void, iface_kind: u8) -> *mut c_void {
    match iface_kind {
        BRUSH_IFACE_SHAPE => com_query_interface(inspectable, &IID_ISHAPE),
        BRUSH_IFACE_BORDER => com_query_interface(inspectable, &IID_IBORDER),
        BRUSH_IFACE_CONTROL => com_query_interface(inspectable, &IID_ICONTROL),
        BRUSH_IFACE_PANEL => com_query_interface(inspectable, &IID_IPANEL),
        _ => null_mut(),
    }
}

unsafe fn vts_advise(vts: *mut c_void, cb: *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(vts, 3));
    f(vts, cb)
}

unsafe fn vts_unadvise(vts: *mut c_void, cb: *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(vts, 4));
    f(vts, cb)
}

unsafe fn xaml_diag_get_dispatcher(diag: *mut c_void, out: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(diag, 3));
    f(diag, out)
}

unsafe fn xaml_diag_get_inspectable(diag: *mut c_void, handle: u64, out: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, u64, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(diag, 6));
    f(diag, handle, out)
}

unsafe fn com_identity_handle(obj: *mut c_void) -> u64 {
    let unk = com_query_interface(obj, &IID_IUNKNOWN);
    if unk.is_null() { return 0; }
    let h = unk as usize as u64;
    com_release(unk);
    h
}

unsafe fn inspectable_get_class_name(insp: *mut c_void, out_hstr: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(insp, 4));
    f(insp, out_hstr)
}

unsafe fn fe_get_name(fe: *mut c_void, out_hstr: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(fe, 33));
    f(fe, out_hstr)
}

unsafe fn hstring_as_ptr(api: &WinRtApi, hstr: *mut c_void) -> *const u16 {
    if hstr.is_null() { return null(); }
    match api.get_str_buf {
        Some(f) => {
            let mut len = 0u32;
            f(hstr, &mut len)
        }
        None => null(),
    }
}

unsafe fn hstring_delete(api: &WinRtApi, hstr: *mut c_void) {
    if hstr.is_null() { return; }
    if let Some(f) = api.del_str {
        let _ = f(hstr);
    }
}

unsafe fn window_get_current(api: &WinRtApi) -> *mut c_void {
    const CLS_WINDOW: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16, 0,
    ];
    let statics = get_winrt_factory(api, CLS_WINDOW, &IID_IWINDOWSTATICS);
    if statics.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(statics, 6));
    let mut win = null_mut();
    let hr = f(statics, &mut win);
    com_release(statics);
    if hr >= 0 { win } else { null_mut() }
}

unsafe fn window_get_content(win: *mut c_void) -> *mut c_void {
    if win.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(win, 8));
    let mut content = null_mut();
    let hr = f(win, &mut content);
    if hr >= 0 { content } else { null_mut() }
}

unsafe fn get_visual_tree_helper_statics(api: &WinRtApi) -> *mut c_void {
    const CLS_VTH: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'M' as u16,b'e' as u16,b'd' as u16,b'i' as u16,b'a' as u16,b'.' as u16,
        b'V' as u16,b'i' as u16,b's' as u16,b'u' as u16,b'a' as u16,b'l' as u16,b'T' as u16,b'r' as u16,
        b'e' as u16,b'e' as u16,b'H' as u16,b'e' as u16,b'l' as u16,b'p' as u16,b'e' as u16,b'r' as u16, 0,
    ];
    get_winrt_factory(api, CLS_VTH, &IID_IVISUALTREEHELPERSTATICS)
}

unsafe fn vth_get_child(vth: *mut c_void, dep: *mut c_void, idx: i32) -> *mut c_void {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void, i32, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(vth, 10));
    let mut child = null_mut();
    let hr = f(vth, dep, idx, &mut child);
    if hr >= 0 { child } else { null_mut() }
}

unsafe fn vth_get_children_count(vth: *mut c_void, dep: *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> i32 =
        core::mem::transmute(vtable_slot(vth, 11));
    let mut count = 0i32;
    let hr = f(vth, dep, &mut count);
    if hr >= 0 && count > 0 { count } else { 0 }
}

unsafe fn vth_get_parent(vth: *mut c_void, dep: *mut c_void) -> *mut c_void {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(vth, 12));
    let mut parent = null_mut();
    let hr = f(vth, dep, &mut parent);
    if hr >= 0 { parent } else { null_mut() }
}

unsafe fn settings_element_kind(elem_type: *const u16, name: *const u16, under_root_scroll_presenter: bool) -> u8 {
    if under_root_scroll_presenter
        && wstr_ends_with_ascii(elem_type, b".Border")
        && wstr_len(name) == 0
    {
        TARGET_KIND_SHELL_BACKDROP
    } else if wstr_ends_with_ascii(elem_type, b"Page")
        || wstr_eq_ascii(name, b"PaneRoot")
        || wstr_eq_ascii(name, b"SettingsPageBackground")
        || wstr_eq_ascii(name, b"SettingsPageBackground2")
    {
        TARGET_KIND_SHELL_CLEAR
    } else {
        0
    }
}

unsafe fn settings_should_descend(elem_type: *const u16) -> bool {
    if elem_type.is_null() { return true; }
    const LEAF_SUFFIXES: &[&[u8]] = &[
        b"TextBlock", b"Image", b"FontIcon", b"SymbolIcon", b"PathIcon", b"BitmapIcon",
        b"Rectangle", b"Path", b"Ellipse", b"Line", b"Polygon", b"Polyline",
        b"Button", b"ToggleSwitch", b"CheckBox", b"RadioButton", b"ComboBox", b"Slider",
        b"TextBox", b"PasswordBox", b"RichEditBox", b"AutoSuggestBox", b"ProgressBar", b"ProgressRing",
        b"ListView", b"GridView", b"ItemsControl", b"ItemsPresenter", b"ItemsStackPanel", b"ItemsWrapGrid",
        b"NavigationViewItem", b"ScrollBar", b"Thumb", b"RepeatButton", b"ToolTip", b"Glyph",
    ];
    for suffix in LEAF_SUFFIXES {
        if wstr_ends_with_ascii(elem_type, suffix) {
            return false;
        }
    }
    true
}

unsafe fn ui_get_opacity(ui: *mut c_void, out: *mut f64) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut f64) -> i32 =
        core::mem::transmute(vtable_slot(ui, 9));
    f(ui, out)
}

unsafe fn ui_put_opacity(ui: *mut c_void, value: f64) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, f64) -> i32 =
        core::mem::transmute(vtable_slot(ui, 10));
    f(ui, value)
}

unsafe fn dep_clear_value(dep: *mut c_void, dp: *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(dep, 8));
    f(dep, dp)
}

unsafe fn dep_read_local_value(dep: *mut c_void, dp: *mut c_void, out: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(dep, 9));
    f(dep, dp, out)
}

unsafe fn dep_get_dispatcher(dep: *mut c_void, out: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(dep, 11));
    f(dep, out)
}

// Generic Brush getter/setter across IShape (6/7), IBorder (10/11), IPanel (7/8), IControl (36/37)
unsafe fn iface_get_bg_brush(iface_kind: u8, ptr: *mut c_void, out: *mut *mut c_void) -> i32 {
    if ptr.is_null() { return E_FAIL; }
    let slot = match iface_kind {
        BRUSH_IFACE_SHAPE => 6,
        BRUSH_IFACE_BORDER => 10,
        BRUSH_IFACE_PANEL => 7,
        BRUSH_IFACE_CONTROL => 36,
        _ => return E_FAIL,
    };
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(ptr, slot));
    f(ptr, out)
}

unsafe fn iface_put_bg_brush(iface_kind: u8, ptr: *mut c_void, brush: *mut c_void) -> i32 {
    if ptr.is_null() { return E_FAIL; }
    let slot = match iface_kind {
        BRUSH_IFACE_SHAPE => 7,
        BRUSH_IFACE_BORDER => 11,
        BRUSH_IFACE_PANEL => 8,
        BRUSH_IFACE_CONTROL => 37,
        _ => return E_FAIL,
    };
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(ptr, slot));
    f(ptr, brush)
}

// IBorder slots 6 & 7: get_BorderBrush / put_BorderBrush
unsafe fn border_get_stroke_brush(border: *mut c_void, out: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(border, 6));
    f(border, out)
}

unsafe fn border_put_stroke_brush(border: *mut c_void, brush: *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(border, 7));
    f(border, brush)
}

unsafe fn disp_has_thread_access(disp: *mut c_void, out: *mut u8) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut u8) -> i32 =
        core::mem::transmute(vtable_slot(disp, 6));
    f(disp, out)
}

unsafe fn disp_run_async(disp: *mut c_void, priority: i32, handler: *mut c_void, out_action: *mut *mut c_void) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(disp, 8));
    f(disp, priority, handler, out_action)
}

unsafe fn get_winrt_factory(api: &WinRtApi, class_name: &[u16], iid: &GUID) -> *mut c_void {
    let create_str = match api.create_str_ref { Some(f) => f, None => return null_mut() };
    let get_fac = match api.get_factory { Some(f) => f, None => return null_mut() };
    let mut hdr: HSTRING_HEADER = zeroed();
    let mut hstr: *mut c_void = null_mut();
    let len = (class_name.len() - 1) as u32;
    if create_str(class_name.as_ptr(), len, &mut hdr, &mut hstr) < 0 {
        return null_mut();
    }
    let mut factory: *mut c_void = null_mut();
    if get_fac(hstr, iid as *const GUID, &mut factory) < 0 {
        return null_mut();
    }
    factory
}

unsafe fn get_statics_dp(api: &WinRtApi, class_name: &[u16], iid: &GUID, slot: usize) -> *mut c_void {
    let statics = get_winrt_factory(api, class_name, iid);
    if statics.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(statics, slot));
    let mut dp = null_mut();
    let hr = f(statics, &mut dp);
    com_release(statics);
    if hr >= 0 { dp } else { null_mut() }
}

unsafe fn get_bg_dp_for_iface(api: &WinRtApi, iface_kind: u8) -> *mut c_void {
    const CLS_SHAPE: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'S' as u16,b'h' as u16,b'a' as u16,b'p' as u16,b'e' as u16,b's' as u16,b'.' as u16,
        b'S' as u16,b'h' as u16,b'a' as u16,b'p' as u16,b'e' as u16, 0,
    ];
    const CLS_BORDER: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'C' as u16,b'o' as u16,b'n' as u16,b't' as u16,b'r' as u16,b'o' as u16,b'l' as u16,b's' as u16,b'.' as u16,
        b'B' as u16,b'o' as u16,b'r' as u16,b'd' as u16,b'e' as u16,b'r' as u16, 0,
    ];
    const CLS_PANEL: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'C' as u16,b'o' as u16,b'n' as u16,b't' as u16,b'r' as u16,b'o' as u16,b'l' as u16,b's' as u16,b'.' as u16,
        b'P' as u16,b'a' as u16,b'n' as u16,b'e' as u16,b'l' as u16, 0,
    ];
    const CLS_CONTROL: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'C' as u16,b'o' as u16,b'n' as u16,b't' as u16,b'r' as u16,b'o' as u16,b'l' as u16,b's' as u16,b'.' as u16,
        b'C' as u16,b'o' as u16,b'n' as u16,b't' as u16,b'r' as u16,b'o' as u16,b'l' as u16, 0,
    ];
    match iface_kind {
        BRUSH_IFACE_SHAPE => get_statics_dp(api, CLS_SHAPE, &IID_ISHAPESTATICS, 6),
        BRUSH_IFACE_BORDER => get_statics_dp(api, CLS_BORDER, &IID_IBORDERSTATICS, 8),
        BRUSH_IFACE_PANEL => get_statics_dp(api, CLS_PANEL, &IID_IPANELSTATICS, 6),
        BRUSH_IFACE_CONTROL => get_statics_dp(api, CLS_CONTROL, &IID_ICONTROLSTATICS, 21),
        _ => null_mut(),
    }
}

unsafe fn get_border_stroke_dp(api: &WinRtApi) -> *mut c_void {
    const CLS_BORDER: &[u16] = &[
        b'W' as u16,b'i' as u16,b'n' as u16,b'd' as u16,b'o' as u16,b'w' as u16,b's' as u16,b'.' as u16,
        b'U' as u16,b'I' as u16,b'.' as u16,b'X' as u16,b'a' as u16,b'm' as u16,b'l' as u16,b'.' as u16,
        b'C' as u16,b'o' as u16,b'n' as u16,b't' as u16,b'r' as u16,b'o' as u16,b'l' as u16,b's' as u16,b'.' as u16,
        b'B' as u16,b'o' as u16,b'r' as u16,b'd' as u16,b'e' as u16,b'r' as u16, 0,
    ];
    get_statics_dp(api, CLS_BORDER, &IID_IBORDERSTATICS, 6)
}

unsafe fn get_unset_value(api: &WinRtApi) -> *mut c_void {
    const CLS: &[u16] = &[
        b'W' as u16, b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16, b's' as u16, b'.' as u16,
        b'U' as u16, b'I' as u16, b'.' as u16, b'X' as u16, b'a' as u16, b'm' as u16, b'l' as u16, b'.' as u16,
        b'D' as u16, b'e' as u16, b'p' as u16, b'e' as u16, b'n' as u16, b'd' as u16, b'e' as u16, b'n' as u16,
        b'c' as u16, b'y' as u16, b'P' as u16, b'r' as u16, b'o' as u16, b'p' as u16, b'e' as u16, b'r' as u16,
        b't' as u16, b'y' as u16, 0,
    ];
    get_statics_dp(api, CLS, &IID_IDEPENDENCYPROPERTYSTATICS, 6)
}

unsafe fn create_solid_color_brush(api: &WinRtApi, color: WinColor) -> *mut c_void {
    const CLS: &[u16] = &[
        b'W' as u16, b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16, b's' as u16, b'.' as u16,
        b'U' as u16, b'I' as u16, b'.' as u16, b'X' as u16, b'a' as u16, b'm' as u16, b'l' as u16, b'.' as u16,
        b'M' as u16, b'e' as u16, b'd' as u16, b'i' as u16, b'a' as u16, b'.' as u16,
        b'S' as u16, b'o' as u16, b'l' as u16, b'i' as u16, b'd' as u16, b'C' as u16, b'o' as u16, b'l' as u16,
        b'o' as u16, b'r' as u16, b'B' as u16, b'r' as u16, b'u' as u16, b's' as u16, b'h' as u16, 0,
    ];
    let factory = get_winrt_factory(api, CLS, &IID_ISOLIDCOLORBRUSHFACTORY);
    if factory.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, WinColor, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(factory, 6));
    let mut brush_obj = null_mut();
    let hr = f(factory, color, &mut brush_obj);
    com_release(factory);
    if hr < 0 || brush_obj.is_null() { return null_mut(); }
    let ibrush = com_query_interface(brush_obj, &IID_IBRUSH);
    com_release(brush_obj);
    ibrush
}

unsafe fn create_double_reference(api: &WinRtApi, value: f64) -> *mut c_void {
    const CLS: &[u16] = &[
        b'W' as u16, b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16, b's' as u16, b'.' as u16,
        b'F' as u16, b'o' as u16, b'u' as u16, b'n' as u16, b'd' as u16, b'a' as u16, b't' as u16, b'i' as u16,
        b'o' as u16, b'n' as u16, b'.' as u16,
        b'P' as u16, b'r' as u16, b'o' as u16, b'p' as u16, b'e' as u16, b'r' as u16, b't' as u16, b'y' as u16,
        b'V' as u16, b'a' as u16, b'l' as u16, b'u' as u16, b'e' as u16, 0,
    ];
    let statics = get_winrt_factory(api, CLS, &IID_IPROPERTYVALUESTATICS);
    if statics.is_null() { return null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, f64, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(statics, 15));
    let mut pv = null_mut();
    let hr = f(statics, value, &mut pv);
    com_release(statics);
    if hr < 0 || pv.is_null() { return null_mut(); }
    let iref = com_query_interface(pv, &IID_IREFERENCE_DOUBLE);
    com_release(pv);
    iref
}

unsafe fn create_acrylic_brush(api: &WinRtApi, tint: WinColor, tint_opacity: f64, luminosity: f64) -> *mut c_void {
    const CLS: &[u16] = &[
        b'W' as u16, b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16, b's' as u16, b'.' as u16,
        b'U' as u16, b'I' as u16, b'.' as u16, b'X' as u16, b'a' as u16, b'm' as u16, b'l' as u16, b'.' as u16,
        b'M' as u16, b'e' as u16, b'd' as u16, b'i' as u16, b'a' as u16, b'.' as u16,
        b'A' as u16, b'c' as u16, b'r' as u16, b'y' as u16, b'l' as u16, b'i' as u16, b'c' as u16,
        b'B' as u16, b'r' as u16, b'u' as u16, b's' as u16, b'h' as u16, 0,
    ];
    let factory = get_winrt_factory(api, CLS, &IID_IACRYLICBRUSHFACTORY);
    if factory.is_null() { return null_mut(); }
    let create_inst: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void, *mut *mut c_void) -> i32 =
        core::mem::transmute(vtable_slot(factory, 6));
    let mut inner = null_mut();
    let mut acrylic = null_mut();
    let hr = create_inst(factory, null_mut(), &mut inner, &mut acrylic);
    com_release(factory);
    if !inner.is_null() { com_release(inner); }
    if hr < 0 || acrylic.is_null() { return null_mut(); }

    let ia = com_query_interface(acrylic, &IID_IACRYLICBRUSH);
    if !ia.is_null() {
        let put_src: unsafe extern "system" fn(*mut c_void, i32) -> i32 = core::mem::transmute(vtable_slot(ia, 7));
        let put_tint: unsafe extern "system" fn(*mut c_void, WinColor) -> i32 = core::mem::transmute(vtable_slot(ia, 9));
        let put_op: unsafe extern "system" fn(*mut c_void, f64) -> i32 = core::mem::transmute(vtable_slot(ia, 11));
        let put_fb: unsafe extern "system" fn(*mut c_void, u8) -> i32 = core::mem::transmute(vtable_slot(ia, 15));
        let _ = put_src(ia, 0); // HostBackdrop
        let _ = put_tint(ia, tint);
        let _ = put_op(ia, tint_opacity);
        let _ = put_fb(ia, 0);
        com_release(ia);
    }

    let ia2 = com_query_interface(acrylic, &IID_IACRYLICBRUSH2);
    if !ia2.is_null() {
        let lum_ref = create_double_reference(api, luminosity);
        if !lum_ref.is_null() {
            let put_lum: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
                core::mem::transmute(vtable_slot(ia2, 7));
            let _ = put_lum(ia2, lum_ref);
            com_release(lum_ref);
        }
        com_release(ia2);
    }

    let base = com_query_interface(acrylic, &IID_IXAMLCOMPOSITIONBRUSHBASE);
    if !base.is_null() {
        let put_fallback: unsafe extern "system" fn(*mut c_void, WinColor) -> i32 =
            core::mem::transmute(vtable_slot(base, 7));
        let alpha = (tint_opacity * 255.0 + 0.5) as u8;
        let _ = put_fallback(base, WinColor { a: alpha, r: tint.r, g: tint.g, b: tint.b });
        com_release(base);
    }

    let ibrush = com_query_interface(acrylic, &IID_IBRUSH);
    com_release(acrylic);
    ibrush
}

// ============================================================================
// UTF-16 & ASCII String Helpers
// ============================================================================

unsafe fn wstr_len(p: *const u16) -> usize {
    if p.is_null() { return 0; }
    let mut n = 0usize;
    while *p.add(n) != 0 && n < 260 {
        n += 1;
    }
    n
}

unsafe fn wstr_eq_ascii(p: *const u16, ascii: &[u8]) -> bool {
    if p.is_null() { return false; }
    for (i, &b) in ascii.iter().enumerate() {
        if *p.add(i) != b as u16 { return false; }
    }
    *p.add(ascii.len()) == 0
}

unsafe fn wstr_ends_with_ascii(p: *const u16, ascii: &[u8]) -> bool {
    let len = wstr_len(p);
    if len < ascii.len() { return false; }
    let start = len - ascii.len();
    for (i, &b) in ascii.iter().enumerate() {
        if *p.add(start + i) != b as u16 { return false; }
    }
    true
}

unsafe fn wstr_ends_with_ascii_ci(p: *const u16, ascii_lower: &[u8]) -> bool {
    let len = wstr_len(p);
    if len < ascii_lower.len() { return false; }
    let start = len - ascii_lower.len();
    for (i, &b) in ascii_lower.iter().enumerate() {
        let mut ch = *p.add(start + i);
        if ch >= b'A' as u16 && ch <= b'Z' as u16 {
            ch += 32;
        }
        if ch != b as u16 { return false; }
    }
    true
}

unsafe fn wstr_contains_ascii(p: *const u16, ascii: &[u8]) -> bool {
    let len = wstr_len(p);
    if len < ascii.len() || ascii.is_empty() { return false; }
    let limit = len - ascii.len();
    for start in 0..=limit {
        let mut ok = true;
        for (i, &b) in ascii.iter().enumerate() {
            if *p.add(start + i) != b as u16 {
                ok = false;
                break;
            }
        }
        if ok { return true; }
    }
    false
}

unsafe fn cstr_eq_ascii(p: *const u8, ascii: &[u8]) -> bool {
    if p.is_null() { return false; }
    for (i, &b) in ascii.iter().enumerate() {
        if *p.add(i) != b { return false; }
    }
    *p.add(ascii.len()) == 0
}

unsafe fn detect_process_host() -> (u8, bool) {
    let mut buf = [0u16; 264];
    let n = GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), 260);
    if n == 0 {
        return (HOST_EXPLORER, false);
    }
    let ptr = buf.as_ptr();
    if wstr_ends_with_ascii_ci(ptr, b"startmenuexperiencehost.exe") {
        (HOST_START_MENU, false)
    } else if wstr_ends_with_ascii_ci(ptr, b"systemsettings.exe") {
        (HOST_SYSTEM_SETTINGS, false)
    } else if wstr_ends_with_ascii_ci(ptr, b"\\explorer.exe") || wstr_eq_ascii(ptr, b"explorer.exe") {
        (HOST_EXPLORER, true)
    } else {
        (HOST_EXPLORER, false)
    }
}

// ============================================================================
// In-Process File Explorer (CabinetWClass) Theming Engine (explorer.exe only)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
struct NativeRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct DwmMargins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct AccentPolicy {
    accent_state: i32,
    accent_flags: i32,
    gradient_color: u32,
    animation_id: i32,
}

#[repr(C)]
struct WinCompAttrData {
    attribute: i32,
    data: *mut c_void,
    size_of_data: usize,
}

#[repr(C)]
struct LogBrush {
    style: u32,
    color: u32,
    hatch: usize,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels: i32,
    y_pels: i32,
    clr_used: u32,
    clr_important: u32,
}

const PANE_BITMAP: BitmapInfoHeader = BitmapInfoHeader {
    size: size_of::<BitmapInfoHeader>() as u32, width: 1, height: -1,
    planes: 1, bit_count: 32, compression: 0, size_image: 4,
    x_pels: 0, y_pels: 0, clr_used: 0, clr_important: 0,
};

type StretchDIBitsFn = unsafe extern "system" fn(
    *mut c_void, i32, i32, i32, i32, i32, i32, i32, i32,
    *const u32, *const BitmapInfoHeader, u32, u32,
) -> i32;

type EnumWindowsFn = unsafe extern "system" fn(unsafe extern "system" fn(*mut c_void, isize) -> i32, isize) -> i32;
type FindWindowExWFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *const u16, *const u16) -> *mut c_void;
type GetWindowThreadProcessIdFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> u32;
type GetClassNameWFn = unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32;
type IsWindowVisibleFn = unsafe extern "system" fn(*mut c_void) -> i32;
type WindowFromDCFn = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
type GetAncestorFn = unsafe extern "system" fn(*mut c_void, u32) -> *mut c_void;
type RedrawWindowFn = unsafe extern "system" fn(*mut c_void, *const NativeRect, *mut c_void, u32) -> i32;
type SetWinCompAttrFn = unsafe extern "system" fn(*mut c_void, *mut WinCompAttrData) -> i32;
type FillRectFn = unsafe extern "system" fn(*mut c_void, *const NativeRect, *mut c_void) -> i32;
type GetObjectWFn = unsafe extern "system" fn(*mut c_void, i32, *mut c_void) -> i32;
type CreateDIBSectionFn = unsafe extern "system" fn(*mut c_void, *const BitmapInfoHeader, u32, *mut *mut u32, *mut c_void, u32) -> *mut c_void;
type CreatePatternBrushFn = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
type DeleteObjectFn = unsafe extern "system" fn(*mut c_void) -> i32;
type GetBkColorFn = unsafe extern "system" fn(*mut c_void) -> u32;
type SetBkModeFn = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type ExtTextOutWFn = unsafe extern "system" fn(*mut c_void, i32, i32, u32, *const NativeRect, *const u16, u32, *const i32) -> i32;
type DwmGetWindowAttributeFn = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> i32;
type DwmSetWindowAttributeFn = unsafe extern "system" fn(*mut c_void, u32, *const c_void, u32) -> i32;
type DwmExtendFrameFn = unsafe extern "system" fn(*mut c_void, *const DwmMargins) -> i32;
type BeginBufferedPaintFn = unsafe extern "system" fn(*mut c_void, *const NativeRect, u32, *const c_void, *mut *mut c_void) -> *mut c_void;
type EndBufferedPaintFn = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type GetBufferedPaintBitsFn = unsafe extern "system" fn(*mut c_void, *mut *mut u32, *mut i32) -> i32;

// A background marker close to the pane color avoids dark fringes around
// antialiased light-mode glyphs. GDI can drop the alpha byte on pattern fills.
const MARKER_DARK: u32 = 0x011E201F;
const MARKER_LIGHT: u32 = 0x01FCFDFB;
const MAX_PAINT_PIXELS: usize = 16_777_216;
static EXPLORER_HOOK_ACTIVE: AtomicU32 = AtomicU32::new(0);
static IN_HOOK_CALLS: AtomicU32 = AtomicU32::new(0);
static EXPLORER_BG_PIXEL: AtomicU32 = AtomicU32::new(0);
static EXPLORER_LIGHT: AtomicU32 = AtomicU32::new(0);

static FN_WINDOW_FROM_DC: AtomicUsize = AtomicUsize::new(0);
static FN_GET_ANCESTOR: AtomicUsize = AtomicUsize::new(0);
static FN_GET_CLASS_NAME_W: AtomicUsize = AtomicUsize::new(0);
static FN_GET_OBJECT_W: AtomicUsize = AtomicUsize::new(0);
static FN_GET_BK_COLOR: AtomicUsize = AtomicUsize::new(0);
static FN_SET_BK_MODE: AtomicUsize = AtomicUsize::new(0);
static FN_GET_BUFFERED_BITS: AtomicUsize = AtomicUsize::new(0);
static FN_STRETCH_DIBITS: AtomicUsize = AtomicUsize::new(0);

static REAL_BEGIN_BUFFERED_PAINT: AtomicUsize = AtomicUsize::new(0);
static REAL_END_BUFFERED_PAINT: AtomicUsize = AtomicUsize::new(0);
static REAL_FILL_RECT: AtomicUsize = AtomicUsize::new(0);
static REAL_EXT_TEXT_OUT_W: AtomicUsize = AtomicUsize::new(0);

static BRUSH_SENTINEL: AtomicUsize = AtomicUsize::new(0);
static BRUSH_DIRECT_BG: AtomicUsize = AtomicUsize::new(0);
static mut BRUSH_LOCK: SRWLOCK = SRWLOCK { ptr: null_mut() };

// State: 0 = free, 1 = being written/cleared, 2 = live ready entry.
// Timestamps allow reclaiming orphaned handles if an unhooked module ends a paint.
const PAINT_SLOT_STALE_MS: u32 = 5000;

struct PaintSlot {
    state: AtomicU32,
    hbp: AtomicUsize,
    hdc: AtomicUsize,
    rows: AtomicU32,
    width: AtomicU32,
    tick: AtomicU32,
}

const MAX_PAINT_SLOTS: usize = 32;
static PAINT_SLOTS: [PaintSlot; MAX_PAINT_SLOTS] = [const { PaintSlot {
    state: AtomicU32::new(0),
    hbp: AtomicUsize::new(0), hdc: AtomicUsize::new(0),
    rows: AtomicU32::new(0), width: AtomicU32::new(0),
    tick: AtomicU32::new(0),
} }; MAX_PAINT_SLOTS];

unsafe fn paint_slot_register(hbp: usize, hdc: usize, width: u32, rows: u32, now_ms: u32) -> bool {
    if hbp == 0 || hdc == 0 { return false; }
    for pass in 0..2 {
        for slot in PAINT_SLOTS.iter() {
            let claimed = if pass == 0 {
                slot.state.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed).is_ok()
            } else {
                slot.state.load(Ordering::Acquire) == 2
                    && now_ms.wrapping_sub(slot.tick.load(Ordering::Relaxed)) >= PAINT_SLOT_STALE_MS
                    && slot.state.compare_exchange(2, 1, Ordering::AcqRel, Ordering::Relaxed).is_ok()
            };
            if claimed {
                slot.hbp.store(hbp, Ordering::Relaxed);
                slot.hdc.store(hdc, Ordering::Relaxed);
                slot.rows.store(rows, Ordering::Relaxed);
                slot.width.store(width, Ordering::Relaxed);
                slot.tick.store(now_ms, Ordering::Relaxed);
                slot.state.store(2, Ordering::Release);
                return true;
            }
        }
    }
    false
}

unsafe fn paint_slot_take(hbp: usize) -> Option<(usize, u32)> {
    if hbp == 0 { return None; }
    for slot in PAINT_SLOTS.iter() {
        if slot.state.load(Ordering::Acquire) == 2 && slot.hbp.load(Ordering::Relaxed) == hbp {
            if slot.state.compare_exchange(2, 1, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
                if slot.hbp.load(Ordering::Relaxed) == hbp {
                    let rows = slot.rows.load(Ordering::Relaxed);
                    let width = slot.width.load(Ordering::Relaxed) as usize;
                    slot.hdc.store(0, Ordering::Relaxed);
                    slot.hbp.store(0, Ordering::Relaxed);
                    slot.rows.store(0, Ordering::Relaxed);
                    slot.width.store(0, Ordering::Relaxed);
                    slot.state.store(0, Ordering::Release);
                    return Some((width, rows));
                }
                slot.state.store(2, Ordering::Release);
            }
        }
    }
    None
}

struct HookGuard;
impl HookGuard {
    #[inline]
    fn enter() -> Self {
        IN_HOOK_CALLS.fetch_add(1, Ordering::AcqRel);
        HookGuard
    }
}
impl Drop for HookGuard {
    #[inline]
    fn drop(&mut self) {
        IN_HOOK_CALLS.fetch_sub(1, Ordering::AcqRel);
    }
}

unsafe fn is_cabinet_dc(hdc: *mut c_void) -> bool {
    if hdc.is_null() { return false; }
    let wfdc_p = FN_WINDOW_FROM_DC.load(Ordering::Relaxed);
    let ganc_p = FN_GET_ANCESTOR.load(Ordering::Relaxed);
    let gcls_p = FN_GET_CLASS_NAME_W.load(Ordering::Relaxed);
    if wfdc_p == 0 || ganc_p == 0 || gcls_p == 0 { return false; }
    let wfdc: WindowFromDCFn = core::mem::transmute(wfdc_p);
    let ganc: GetAncestorFn = core::mem::transmute(ganc_p);
    let gcls: GetClassNameWFn = core::mem::transmute(gcls_p);

    let hwnd = wfdc(hdc);
    if hwnd.is_null() { return false; }
    let root = ganc(hwnd, 2); // GA_ROOT
    if root.is_null() { return false; }
    let mut cls = [0u16; 32];
    let n = gcls(root, cls.as_mut_ptr(), 30);
    n == 13 && wstr_eq_ascii(cls.as_ptr(), b"CabinetWClass")
}

unsafe fn is_tracked_paint_dc(hdc: *mut c_void) -> bool {
    let key = hdc as usize;
    if key == 0 { return false; }
    for i in 0..MAX_PAINT_SLOTS {
        if PAINT_SLOTS[i].state.load(Ordering::Acquire) == 2
            && PAINT_SLOTS[i].hdc.load(Ordering::Relaxed) == key
        {
            return true;
        }
    }
    false
}

#[inline]
fn pane_color(color: u32, light: bool) -> bool {
    // Only near-neutral base fills in the active app theme. Preserve Explorer's
    // own hover, selection, focus and accent colors, including neutral highlights.
    let r = color & 255;
    let g = (color >> 8) & 255;
    let b = (color >> 16) & 255;
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    hi - lo <= 4 && if light { lo >= 244 } else { lo >= 16 && hi <= 40 }
}

#[inline]
fn valid_paint(width: usize, height: usize, stride: i32) -> bool {
    width > 0 && height > 0 && stride > 0 && width <= stride as usize
        && (stride as usize).saturating_mul(height) <= MAX_PAINT_PIXELS
}

fn finish_row(row: &mut [u32], bg: u32, light: bool) {
    let mut i = 0;
    while i < row.len() {
        let px = row[i];
        if px == MARKER_DARK || px == MARKER_LIGHT
            || px == (MARKER_DARK & 0xFFFFFF) || px == (MARKER_LIGHT & 0xFFFFFF)
        {
            row[i] = bg;
        } else if px >> 24 == 0 {
            // Some panes paint an unmarked GDI background. Require a flat run
            // rather than turning isolated dark glyphs and icon detail into holes.
            if pane_color(px, light) {
                let mut end = i + 1;
                while end < row.len() && row[end] == px { end += 1; }
                let fill = if end - i >= 16 { bg } else { px | 0xFF000000 };
                row[i..end].fill(fill);
                i = end;
                continue;
            }
            row[i] = px | 0xFF000000;
        }
        i += 1;
    }
}

// Pattern fills can discard the high byte. Copy all four bytes directly on
// unbuffered panes, where there is no finish_row pass to restore the shade.
unsafe fn copy_pane_pixel(copy: StretchDIBitsFn, hdc: *mut c_void, rc: &NativeRect, pixel: u32) -> bool {
    const SRCCOPY: u32 = 0x00CC0020;
    let width = rc.right.saturating_sub(rc.left);
    let height = rc.bottom.saturating_sub(rc.top);
    if width <= 0 || height <= 0 { return false; }
    copy(hdc, rc.left, rc.top, width, height, 0, 0, 1, 1, &pixel, &PANE_BITMAP, 0, SRCCOPY) > 0
}

unsafe fn fill_pane(fill: FillRectFn, hdc: *mut c_void, rc: *const NativeRect, buffered: bool) -> bool {
    if !buffered && EXPLORER_BG_PIXEL.load(Ordering::Relaxed) != 0 {
        let copy = FN_STRETCH_DIBITS.load(Ordering::Acquire);
        if copy != 0 && copy_pane_pixel(core::mem::transmute(copy), hdc, &*rc, EXPLORER_BG_PIXEL.load(Ordering::Acquire)) {
            return true;
        }
    }

    // Keep the marker for buffered paints and the brush fallback for older DCs.
    let lock = core::ptr::addr_of_mut!(BRUSH_LOCK);
    AcquireSRWLockShared(lock);
    let brush = if buffered { &BRUSH_SENTINEL } else { &BRUSH_DIRECT_BG };
    let handle = brush.load(Ordering::Relaxed);
    let ok = handle != 0 && fill(hdc, rc, handle as *mut c_void) != 0;
    ReleaseSRWLockShared(lock);
    ok
}

unsafe extern "system" fn hook_begin_buffered_paint(
    hdc_target: *mut c_void,
    prc_target: *const NativeRect,
    dw_format: u32,
    paint_params: *const c_void,
    phdc: *mut *mut c_void,
) -> *mut c_void {
    let _g = HookGuard::enter();
    let real_p = REAL_BEGIN_BUFFERED_PAINT.load(Ordering::Acquire);
    if real_p == 0 { return null_mut(); }
    let real_fn: BeginBufferedPaintFn = core::mem::transmute(real_p);

    if EXPLORER_HOOK_ACTIVE.load(Ordering::Relaxed) == 0 || !is_cabinet_dc(hdc_target) {
        return real_fn(hdc_target, prc_target, dw_format, paint_params, phdc);
    }

    if prc_target.is_null() || phdc.is_null() || FN_GET_BUFFERED_BITS.load(Ordering::Acquire) == 0 {
        return real_fn(hdc_target, prc_target, dw_format, paint_params, phdc);
    }
    let rect = &*prc_target;
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    if !valid_paint(width as usize, height as usize, width) {
        return real_fn(hdc_target, prc_target, dw_format, paint_params, phdc);
    }

    let hbp = real_fn(hdc_target, prc_target, 2, paint_params, phdc); // BPBF_TOPDOWNDIB
    if !hbp.is_null() && !(*phdc).is_null() {
        let get_bits: GetBufferedPaintBitsFn = core::mem::transmute(FN_GET_BUFFERED_BITS.load(Ordering::Acquire));
        let mut bits: *mut u32 = null_mut();
        let mut stride = 0;
        if get_bits(hbp, &mut bits, &mut stride) >= 0 && !bits.is_null()
            && valid_paint(width as usize, height as usize, stride)
        {
            if paint_slot_register(hbp as usize, *phdc as usize, width as u32, height as u32, GetTickCount64() as u32) {
                let marker = if EXPLORER_LIGHT.load(Ordering::Acquire) != 0 { MARKER_LIGHT } else { MARKER_DARK };
                for y in 0..height as usize {
                    let row = core::slice::from_raw_parts_mut(bits.add(y * stride as usize), width as usize);
                    row.fill(marker);
                }
            }
        }
    }
    hbp
}

unsafe extern "system" fn hook_end_buffered_paint(hbp: *mut c_void, update_target: i32) -> i32 {
    let _g = HookGuard::enter();
    let real_p = REAL_END_BUFFERED_PAINT.load(Ordering::Acquire);
    if real_p == 0 { return E_FAIL; }
    let real_fn: EndBufferedPaintFn = core::mem::transmute(real_p);

    let (width, matched_rows) = paint_slot_take(hbp as usize).unwrap_or((0, 0));

    if matched_rows > 0 && update_target != 0 {
        let get_bits: GetBufferedPaintBitsFn = core::mem::transmute(FN_GET_BUFFERED_BITS.load(Ordering::Acquire));
        let mut bits: *mut u32 = null_mut();
        let mut stride = 0;
        if get_bits(hbp, &mut bits, &mut stride) >= 0 && !bits.is_null()
            && valid_paint(width, matched_rows as usize, stride)
        {
            let light = EXPLORER_LIGHT.load(Ordering::Acquire) != 0;
            let bg = if EXPLORER_HOOK_ACTIVE.load(Ordering::Acquire) != 0 {
                EXPLORER_BG_PIXEL.load(Ordering::Acquire)
            } else if light { 0xFFFFFFFF } else { 0xFF202020 };
            for y in 0..matched_rows as usize {
                let row = core::slice::from_raw_parts_mut(bits.add(y * stride as usize), width);
                finish_row(row, bg, light);
            }
        }
    }

    real_fn(hbp, update_target)
}

unsafe extern "system" fn hook_fill_rect(
    hdc: *mut c_void,
    lprc: *const NativeRect,
    hbr: *mut c_void,
) -> i32 {
    let _g = HookGuard::enter();
    let real_p = REAL_FILL_RECT.load(Ordering::Acquire);
    if real_p == 0 { return 0; }
    let real_fn: FillRectFn = core::mem::transmute(real_p);

    if EXPLORER_HOOK_ACTIVE.load(Ordering::Relaxed) != 0
        && !hdc.is_null()
        && !lprc.is_null()
        && (hbr as usize) > 32
    {
        let in_buf = is_tracked_paint_dc(hdc);
        if in_buf || is_cabinet_dc(hdc) {
            let get_obj_p = FN_GET_OBJECT_W.load(Ordering::Relaxed);
            if get_obj_p != 0 {
                let get_obj: GetObjectWFn = core::mem::transmute(get_obj_p);
                let mut lb: LogBrush = zeroed();
                if get_obj(hbr, size_of::<LogBrush>() as i32, &mut lb as *mut _ as *mut c_void) > 0 && lb.style == 0 {
                    if pane_color(lb.color, EXPLORER_LIGHT.load(Ordering::Acquire) != 0)
                        && fill_pane(real_fn, hdc, lprc, in_buf) {
                        return 1;
                    }
                }
            }
        }
    }
    real_fn(hdc, lprc, hbr)
}

unsafe extern "system" fn hook_ext_text_out_w(
    hdc: *mut c_void,
    x: i32,
    y: i32,
    options: u32,
    lprect: *const NativeRect,
    lp_string: *const u16,
    c: u32,
    lp_dx: *const i32,
) -> i32 {
    let _g = HookGuard::enter();
    let real_p = REAL_EXT_TEXT_OUT_W.load(Ordering::Acquire);
    if real_p == 0 { return 0; }
    let real_fn: ExtTextOutWFn = core::mem::transmute(real_p);

    const ETO_OPAQUE: u32 = 0x0002;
    if EXPLORER_HOOK_ACTIVE.load(Ordering::Relaxed) != 0
        && (options & ETO_OPAQUE) != 0
        && !hdc.is_null()
    {
        let in_buf = is_tracked_paint_dc(hdc);
        if in_buf || is_cabinet_dc(hdc) {
            let get_bk_p = FN_GET_BK_COLOR.load(Ordering::Relaxed);
            let set_mode_p = FN_SET_BK_MODE.load(Ordering::Relaxed);
            let fill_p = REAL_FILL_RECT.load(Ordering::Relaxed);
            if get_bk_p != 0 && set_mode_p != 0 && fill_p != 0 {
                let get_bk: GetBkColorFn = core::mem::transmute(get_bk_p);
                let set_mode: SetBkModeFn = core::mem::transmute(set_mode_p);
                let fill_fn: FillRectFn = core::mem::transmute(fill_p);
                let color = get_bk(hdc);
                if !lprect.is_null() && color != 0xFFFFFFFF
                    && pane_color(color, EXPLORER_LIGHT.load(Ordering::Acquire) != 0)
                    && fill_pane(fill_fn, hdc, lprect, in_buf)
                {
                    let previous = set_mode(hdc, 1); // TRANSPARENT
                    if previous != 0 {
                        let result = real_fn(hdc, x, y, options & !ETO_OPAQUE, lprect, lp_string, c, lp_dx);
                        set_mode(hdc, previous);
                        return result;
                    }
                }
            }
        }
    }
    real_fn(hdc, x, y, options, lprect, lp_string, c, lp_dx)
}

#[derive(Copy, Clone)]
struct SavedIatSlot {
    active: bool,
    slot_addr: *mut usize,
    hook_fn: usize,
    restore_fn: usize,
}

#[derive(Copy, Clone, PartialEq, Eq)]
struct ExplorerStyle {
    tint: u32,
    transparency: u32,
    border: u32,
    frosted: bool,
    light: bool,
}

impl ExplorerStyle {
    fn from_settings(s: BackdropSettings) -> Self {
        let transparency = s.explorer_transparency.min(100);
        let tint = if s.explorer_tint_argb == 0 { s.shell_tint_argb } else { s.explorer_tint_argb };
        Self {
            tint,
            transparency,
            // Keep the shared hairline policy but color the rim from the
            // unshaded Explorer tint, independently of Start's background.
            border: (s.shell_border_argb & 0xFF000000) | (tint & 0x00FFFFFF),
            frosted: s.shell_mode == MODE_FROSTED && transparency < 100,
            light: s.explorer_light,
        }
    }

    fn alpha(self) -> u32 { ((100 - self.transparency) * 255 + 50) / 100 }

    // Explorer can discard alpha when it copies a painted pane to its client DC.
    // Compose the shade and tint into the acrylic backdrop itself. The caption
    // and border retain the unshaded tint.
    fn pane_layers(self) -> (u32, u32) {
        let a = self.alpha();
        let shade = if self.light { 0 } else { a.min(128) };
        let tint = (a * (255 - shade) + 127) / 255;
        (shade + tint, tint)
    }

    fn pane_pixel(self, frame_accent: bool) -> u32 {
        if frame_accent { return 0; }
        let (alpha, tint) = self.pane_layers();
        let channel = |shift: u32| (((self.tint >> shift) & 255) * tint + 127) / 255;
        (alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
    }

    fn accent_abgr(self) -> u32 {
        let (alpha, tint) = self.pane_layers();
        if alpha == 0 { return 0; }
        let channel = |shift: u32| (((self.tint >> shift) & 255) * tint + alpha / 2) / alpha;
        (alpha << 24) | (channel(0) << 16) | (channel(8) << 8) | channel(16)
    }

    fn caption_colorref(self) -> u32 {
        // DWM takes an opaque COLORREF, independent of the pane's glass level.
        (self.tint & 255) << 16 | (self.tint & 0xFF00) | (self.tint >> 16) & 255
    }

    fn border_colorref(self) -> u32 {
        let a = self.border >> 24;
        if a == 0 { return 0xFFFFFFFE; } // DWMWA_COLOR_NONE
        // DWM accepts opaque COLORREF only. Honor the configured hairline alpha.
        let blend = |shift: u32| {
            let accent = (self.border >> shift) & 255;
            let base = (self.tint >> shift) & 255;
            (accent * a + base * (255 - a) + 127) / 255
        };
        blend(16) | (blend(8) << 8) | (blend(0) << 16)
    }
}

#[derive(Copy, Clone)]
struct TrackedCabinet {
    active: bool,
    hwnd: *mut c_void,
    style: ExplorerStyle,
    original_backdrop: u32,
    original_border: u32,
    original_caption: u32,
    original_accent: AccentPolicy,
    extended: bool,
    visible: bool,
    refresh_at: u64,
    final_refresh: bool,
}

struct ExplorerThemeManager {
    initialized_apis: bool,
    hooks_installed: bool,
    patched_dui70: bool,
    patched_explorerframe: bool,
    patched_comctl32: bool,
    saved_slots: [SavedIatSlot; 32],
    cabinets: [TrackedCabinet; 32],
    next_refresh: u64,
    brushes_ready: bool,
    enum_windows: Option<EnumWindowsFn>,
    find_window_ex: Option<FindWindowExWFn>,
    get_wtpid: Option<GetWindowThreadProcessIdFn>,
    get_class_name: Option<GetClassNameWFn>,
    is_visible: Option<IsWindowVisibleFn>,
    get_foreground: Option<unsafe extern "system" fn() -> *mut c_void>,
    redraw_window: Option<RedrawWindowFn>,
    get_wca: Option<SetWinCompAttrFn>,
    set_wca: Option<SetWinCompAttrFn>,
    create_dib: Option<CreateDIBSectionFn>,
    create_pat_brush: Option<CreatePatternBrushFn>,
    delete_obj: Option<DeleteObjectFn>,
    dwm_get_attr: Option<DwmGetWindowAttributeFn>,
    dwm_set_attr: Option<DwmSetWindowAttributeFn>,
    dwm_extend: Option<DwmExtendFrameFn>,
}

impl ExplorerThemeManager {
    unsafe fn ensure_apis(&mut self) -> bool {
        if self.initialized_apis {
            return self.enum_windows.is_some() && self.dwm_set_attr.is_some();
        }

        const U32_W: &[u16] = &[b'u' as u16,b's' as u16,b'e' as u16,b'r' as u16,b'3' as u16,b'2' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];
        const G32_W: &[u16] = &[b'g' as u16,b'd' as u16,b'i' as u16,b'3' as u16,b'2' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];
        const DWM_W: &[u16] = &[b'd' as u16,b'w' as u16,b'm' as u16,b'a' as u16,b'p' as u16,b'i' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];
        const UXT_W: &[u16] = &[b'U' as u16,b'x' as u16,b'T' as u16,b'h' as u16,b'e' as u16,b'm' as u16,b'e' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];

        let u32_m = LoadLibraryW(U32_W.as_ptr());
        let g32_m = LoadLibraryW(G32_W.as_ptr());
        let dwm_m = LoadLibraryW(DWM_W.as_ptr());
        let uxt_m = LoadLibraryW(UXT_W.as_ptr());
        if u32_m.is_null() || g32_m.is_null() || dwm_m.is_null() || uxt_m.is_null() {
            return false;
        }

        macro_rules! resolve_opt {
            ($m:expr, $s:literal) => {{
                let p = GetProcAddress($m, concat!($s, "\0").as_ptr());
                if p.is_null() { None } else { Some(core::mem::transmute(p)) }
            }};
        }

        self.enum_windows = resolve_opt!(u32_m, "EnumWindows");
        self.find_window_ex = resolve_opt!(u32_m, "FindWindowExW");
        self.get_wtpid = resolve_opt!(u32_m, "GetWindowThreadProcessId");
        self.get_class_name = resolve_opt!(u32_m, "GetClassNameW");
        self.is_visible = resolve_opt!(u32_m, "IsWindowVisible");
        self.get_foreground = resolve_opt!(u32_m, "GetForegroundWindow");
        self.redraw_window = resolve_opt!(u32_m, "RedrawWindow");
        self.get_wca = resolve_opt!(u32_m, "GetWindowCompositionAttribute");
        self.set_wca = resolve_opt!(u32_m, "SetWindowCompositionAttribute");

        self.create_dib = resolve_opt!(g32_m, "CreateDIBSection");
        self.create_pat_brush = resolve_opt!(g32_m, "CreatePatternBrush");
        self.delete_obj = resolve_opt!(g32_m, "DeleteObject");

        self.dwm_get_attr = resolve_opt!(dwm_m, "DwmGetWindowAttribute");
        self.dwm_set_attr = resolve_opt!(dwm_m, "DwmSetWindowAttribute");
        self.dwm_extend = resolve_opt!(dwm_m, "DwmExtendFrameIntoClientArea");

        FN_WINDOW_FROM_DC.store(GetProcAddress(u32_m, b"WindowFromDC\0".as_ptr()) as usize, Ordering::Release);
        FN_GET_ANCESTOR.store(GetProcAddress(u32_m, b"GetAncestor\0".as_ptr()) as usize, Ordering::Release);
        FN_GET_CLASS_NAME_W.store(GetProcAddress(u32_m, b"GetClassNameW\0".as_ptr()) as usize, Ordering::Release);
        FN_GET_OBJECT_W.store(GetProcAddress(g32_m, b"GetObjectW\0".as_ptr()) as usize, Ordering::Release);
        FN_GET_BK_COLOR.store(GetProcAddress(g32_m, b"GetBkColor\0".as_ptr()) as usize, Ordering::Release);
        FN_SET_BK_MODE.store(GetProcAddress(g32_m, b"SetBkMode\0".as_ptr()) as usize, Ordering::Release);
        FN_GET_BUFFERED_BITS.store(GetProcAddress(uxt_m, b"GetBufferedPaintBits\0".as_ptr()) as usize, Ordering::Release);
        FN_STRETCH_DIBITS.store(GetProcAddress(g32_m, b"StretchDIBits\0".as_ptr()) as usize, Ordering::Release);

        REAL_BEGIN_BUFFERED_PAINT.store(GetProcAddress(uxt_m, b"BeginBufferedPaint\0".as_ptr()) as usize, Ordering::Release);
        REAL_END_BUFFERED_PAINT.store(GetProcAddress(uxt_m, b"EndBufferedPaint\0".as_ptr()) as usize, Ordering::Release);
        REAL_FILL_RECT.store(GetProcAddress(u32_m, b"FillRect\0".as_ptr()) as usize, Ordering::Release);
        REAL_EXT_TEXT_OUT_W.store(GetProcAddress(g32_m, b"ExtTextOutW\0".as_ptr()) as usize, Ordering::Release);

        self.initialized_apis = self.enum_windows.is_some() && self.dwm_set_attr.is_some()
            && self.get_wtpid.is_some() && self.get_class_name.is_some() && self.is_visible.is_some();
        self.initialized_apis
    }

    unsafe fn create_argb_brush(&self, pixel_argb: u32) -> *mut c_void {
        let create_dib = match self.create_dib { Some(f) => f, None => return null_mut() };
        let create_pat = match self.create_pat_brush { Some(f) => f, None => return null_mut() };
        let del_obj = match self.delete_obj { Some(f) => f, None => return null_mut() };

        let mut bits: *mut u32 = null_mut();
        let hbmp = create_dib(null_mut(), &PANE_BITMAP, 0, &mut bits, null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            if !hbmp.is_null() { del_obj(hbmp); }
            return null_mut();
        }
        *bits = pixel_argb;
        let hbr = create_pat(hbmp);
        del_obj(hbmp);
        hbr
    }

    unsafe fn replace_brushes(&mut self, marker: usize, direct: usize) {
        let lock = core::ptr::addr_of_mut!(BRUSH_LOCK);
        AcquireSRWLockExclusive(lock);
        let prev_marker = BRUSH_SENTINEL.swap(marker, Ordering::AcqRel);
        let prev_bg = BRUSH_DIRECT_BG.swap(direct, Ordering::AcqRel);
        ReleaseSRWLockExclusive(lock);
        if let Some(del) = self.delete_obj {
            if prev_marker != 0 { del(prev_marker as *mut c_void); }
            if prev_bg != 0 { del(prev_bg as *mut c_void); }
        }
    }

    unsafe fn update_brushes(&mut self, style: ExplorerStyle) -> bool {
        let pixel = style.pane_pixel(self.set_wca.is_some());
        if self.brushes_ready && EXPLORER_BG_PIXEL.load(Ordering::Acquire) == pixel
            && EXPLORER_LIGHT.load(Ordering::Acquire) == style.light as u32 { return true; }

        let marker = self.create_argb_brush(if style.light { MARKER_LIGHT } else { MARKER_DARK });
        let direct = self.create_argb_brush(pixel);
        if marker.is_null() || direct.is_null() {
            if let Some(del) = self.delete_obj {
                if !marker.is_null() { del(marker); }
                if !direct.is_null() { del(direct); }
            }
            return false;
        }
        self.replace_brushes(marker as usize, direct as usize);
        EXPLORER_BG_PIXEL.store(pixel, Ordering::Release);
        EXPLORER_LIGHT.store(style.light as u32, Ordering::Release);
        self.brushes_ready = true;
        true
    }

    unsafe fn patch_single_slot(&mut self, slot: *mut usize, hook_fn: usize, restore_fn: usize) {
        if slot.is_null() || hook_fn == 0 || restore_fn == 0 { return; }
        for s in self.saved_slots.iter() {
            if s.active && s.slot_addr == slot {
                return;
            }
        }
        let mut old_prot = 0u32;
        if VirtualProtect(slot as *mut c_void, size_of::<usize>(), PAGE_READWRITE, &mut old_prot) != 0 {
            let atomic_slot = &*(slot as *const AtomicUsize);
            atomic_slot.store(hook_fn, Ordering::Release);
            let mut dummy = 0u32;
            let _ = VirtualProtect(slot as *mut c_void, size_of::<usize>(), old_prot, &mut dummy);
            for s in self.saved_slots.iter_mut() {
                if !s.active {
                    *s = SavedIatSlot { active: true, slot_addr: slot, hook_fn, restore_fn };
                    break;
                }
            }
        }
    }

    unsafe fn patch_module_imports(&mut self, mod_name: &[u16]) -> bool {
        let base = GetModuleHandleW(mod_name.as_ptr()) as *mut u8;
        if base.is_null() { return false; }

        let dos_magic = *(base as *const u16);
        if dos_magic != 0x5A4D { return false; } // 'MZ'
        let pe_off = *(base.add(0x3C) as *const u32) as usize;
        if *(base.add(pe_off) as *const u32) != 0x00004550 { return false; } // 'PE\0\0'
        if *(base.add(pe_off + 24) as *const u16) != 0x020B { return false; } // PE32+

        let real_bbp = REAL_BEGIN_BUFFERED_PAINT.load(Ordering::Acquire);
        let real_ebp = REAL_END_BUFFERED_PAINT.load(Ordering::Acquire);
        let real_fr = REAL_FILL_RECT.load(Ordering::Acquire);
        let real_eto = REAL_EXT_TEXT_OUT_W.load(Ordering::Acquire);

        // 1. Standard IAT (DataDirectory[1] at pe_off + 144)
        let imp_rva = *(base.add(pe_off + 144) as *const u32) as usize;
        if imp_rva != 0 {
            let mut desc = base.add(imp_rva);
            loop {
                let oft_rva = *(desc as *const u32) as usize;
                let name_rva = *(desc.add(12) as *const u32) as usize;
                let ft_rva = *(desc.add(16) as *const u32) as usize;
                if name_rva == 0 || ft_rva == 0 { break; }
                let mut int_p = base.add(if oft_rva != 0 { oft_rva } else { ft_rva }) as *const u64;
                let mut iat_p = base.add(ft_rva) as *mut usize;
                while *int_p != 0 {
                    let entry = *int_p;
                    if (entry & (1u64 << 63)) == 0 {
                        let fn_name = base.add((entry as usize) + 2);
                        if cstr_eq_ascii(fn_name, b"FillRect") {
                            self.patch_single_slot(iat_p, hook_fill_rect as *const () as usize, real_fr);
                        } else if cstr_eq_ascii(fn_name, b"ExtTextOutW") {
                            self.patch_single_slot(iat_p, hook_ext_text_out_w as *const () as usize, real_eto);
                        } else if cstr_eq_ascii(fn_name, b"BeginBufferedPaint") {
                            self.patch_single_slot(iat_p, hook_begin_buffered_paint as *const () as usize, real_bbp);
                        } else if cstr_eq_ascii(fn_name, b"EndBufferedPaint") {
                            self.patch_single_slot(iat_p, hook_end_buffered_paint as *const () as usize, real_ebp);
                        }
                    }
                    int_p = int_p.add(1);
                    iat_p = iat_p.add(1);
                }
                desc = desc.add(20);
            }
        }

        // 2. Delay-Load IAT (DataDirectory[13] at pe_off + 240, 32-byte ImgDelayDescr)
        let dly_rva = *(base.add(pe_off + 240) as *const u32) as usize;
        let dly_sz = *(base.add(pe_off + 244) as *const u32) as usize;
        if dly_rva != 0 && dly_sz >= 32 {
            let mut desc = base.add(dly_rva);
            loop {
                let attrs = *(desc as *const u32);
                let name_rva = *(desc.add(4) as *const u32) as usize;
                let iat_rva = *(desc.add(12) as *const u32) as usize;
                let int_rva = *(desc.add(16) as *const u32) as usize;
                if name_rva == 0 || iat_rva == 0 || int_rva == 0 { break; }
                if (attrs & 1) != 0 {
                    let mut int_p = base.add(int_rva) as *const u64;
                    let mut iat_p = base.add(iat_rva) as *mut usize;
                    while *int_p != 0 {
                        let entry = *int_p;
                        if (entry & (1u64 << 63)) == 0 {
                            let fn_name = base.add((entry as usize) + 2);
                            if cstr_eq_ascii(fn_name, b"BeginBufferedPaint") {
                                self.patch_single_slot(iat_p, hook_begin_buffered_paint as *const () as usize, real_bbp);
                            } else if cstr_eq_ascii(fn_name, b"EndBufferedPaint") {
                                self.patch_single_slot(iat_p, hook_end_buffered_paint as *const () as usize, real_ebp);
                            } else if cstr_eq_ascii(fn_name, b"FillRect") {
                                self.patch_single_slot(iat_p, hook_fill_rect as *const () as usize, real_fr);
                            } else if cstr_eq_ascii(fn_name, b"ExtTextOutW") {
                                self.patch_single_slot(iat_p, hook_ext_text_out_w as *const () as usize, real_eto);
                            }
                        }
                        int_p = int_p.add(1);
                        iat_p = iat_p.add(1);
                    }
                }
                desc = desc.add(32);
            }
        }

        true
    }

    unsafe fn ensure_hooks(&mut self) {
        const DUI_W: &[u16] = &[b'D' as u16,b'U' as u16,b'I' as u16,b'7' as u16,b'0' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];
        const EXP_W: &[u16] = &[b'e' as u16,b'x' as u16,b'p' as u16,b'l' as u16,b'o' as u16,b'r' as u16,b'e' as u16,b'r' as u16,b'f' as u16,b'r' as u16,b'a' as u16,b'm' as u16,b'e' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];
        const CTL_W: &[u16] = &[b'c' as u16,b'o' as u16,b'm' as u16,b'c' as u16,b't' as u16,b'l' as u16,b'3' as u16,b'2' as u16,b'.' as u16,b'd' as u16,b'l' as u16,b'l' as u16,0];

        if !self.patched_dui70 { self.patched_dui70 = self.patch_module_imports(DUI_W); }
        if !self.patched_explorerframe { self.patched_explorerframe = self.patch_module_imports(EXP_W); }
        if !self.patched_comctl32 { self.patched_comctl32 = self.patch_module_imports(CTL_W); }
        self.hooks_installed = self.patched_dui70 || self.patched_explorerframe || self.patched_comctl32;
    }

    unsafe fn unhook_all(&mut self) {
        EXPLORER_HOOK_ACTIVE.store(0, Ordering::Release);
        for s in self.saved_slots.iter_mut() {
            if s.active && !s.slot_addr.is_null() && s.restore_fn != 0 {
                let mut old_prot = 0u32;
                if VirtualProtect(s.slot_addr as *mut c_void, size_of::<usize>(), PAGE_READWRITE, &mut old_prot) != 0 {
                    let atomic_slot = &*(s.slot_addr as *const AtomicUsize);
                    // Only restore if this DLL's hook is still installed (never clobber another module).
                    let _ = atomic_slot.compare_exchange(s.hook_fn, s.restore_fn, Ordering::AcqRel, Ordering::Acquire);
                    let mut dummy = 0u32;
                    let _ = VirtualProtect(s.slot_addr as *mut c_void, size_of::<usize>(), old_prot, &mut dummy);
                }
                s.active = false;
            }
        }
        self.patched_dui70 = false;
        self.patched_explorerframe = false;
        self.patched_comctl32 = false;
        self.hooks_installed = false;
    }

    unsafe fn sync_cabinets(&mut self, settings: BackdropSettings, shell_wake: bool) -> u32 {
        self.next_refresh = 0;
        if !settings.shell_explorer_enabled {
            if self.brushes_ready || self.hooks_installed { self.restore_all_cabinets(false); }
            return 0;
        }
        if !self.ensure_apis() { return 0; }
        let mut list: [*mut c_void; 32] = [null_mut(); 32];
        let mut count = 0usize;
        let my_pid = GetCurrentProcessId();
        let get_wtpid = self.get_wtpid.unwrap();
        let is_vis = self.is_visible.unwrap();
        if let Some(find_ex) = self.find_window_ex {
            const CABINET_W: &[u16] = &[
                b'C' as u16, b'a' as u16, b'b' as u16, b'i' as u16, b'n' as u16, b'e' as u16,
                b't' as u16, b'W' as u16, b'C' as u16, b'l' as u16, b'a' as u16, b's' as u16,
                b's' as u16, 0,
            ];
            let mut cur = null_mut();
            while count < 32 {
                cur = find_ex(null_mut(), cur, CABINET_W.as_ptr(), null());
                if cur.is_null() { break; }
                if is_vis(cur) == 0 { continue; }
                let mut pid = 0u32;
                get_wtpid(cur, &mut pid);
                if pid == my_pid {
                    list[count] = cur;
                    count += 1;
                }
            }
        } else {
            struct FindCtx {
                pid: u32,
                get_wtpid: GetWindowThreadProcessIdFn,
                get_cls: GetClassNameWFn,
                is_vis: IsWindowVisibleFn,
                list: [*mut c_void; 32],
                count: usize,
            }
            unsafe extern "system" fn enum_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
                let ctx = &mut *(lparam as *mut FindCtx);
                if ctx.count >= 32 { return 0; }
                if (ctx.is_vis)(hwnd) == 0 { return 1; }
                let mut pid = 0u32;
                (ctx.get_wtpid)(hwnd, &mut pid);
                if pid != ctx.pid { return 1; }
                let mut cls = [0u16; 32];
                let n = (ctx.get_cls)(hwnd, cls.as_mut_ptr(), 30);
                if n == 13 && wstr_eq_ascii(cls.as_ptr(), b"CabinetWClass") {
                    ctx.list[ctx.count] = hwnd;
                    ctx.count += 1;
                }
                1
            }
            let mut ctx = FindCtx {
                pid: my_pid,
                get_wtpid,
                get_cls: self.get_class_name.unwrap(),
                is_vis,
                list: [null_mut(); 32],
                count: 0,
            };
            (self.enum_windows.unwrap())(enum_cb, &mut ctx as *mut _ as isize);
            list = ctx.list;
            count = ctx.count;
        }

        let style = ExplorerStyle::from_settings(settings);
        // Leave the taskbar/desktop GDI path untouched whenever no Explorer folder is open.
        if count != 0 {
            if !self.update_brushes(style) { return 0; }
            self.ensure_hooks();
            EXPLORER_HOOK_ACTIVE.store(1, Ordering::Release);
        } else {
            EXPLORER_HOOK_ACTIVE.store(0, Ordering::Release);
        }

        let activated = if shell_wake {
            self.get_foreground.map_or(null_mut(), |get| get())
        } else {
            null_mut()
        };
        self.sync_visible_cabinets(&list[..count], style, GetTickCount64(), activated)
    }

    unsafe fn sync_visible_cabinets(
        &mut self, windows: &[*mut c_void], style: ExplorerStyle, now: u64, activated: *mut c_void,
    ) -> u32 {
        self.next_refresh = 0;
        for i in 0..self.cabinets.len() {
            let c = self.cabinets[i];
            if c.active && !windows.contains(&c.hwnd) {
                // Explorer can hide and reuse a frame. Keep its original attributes
                // until the HWND is gone, but treat the next show as a fresh open.
                self.cabinets[i].visible = false;
                self.cabinets[i].active = self.is_current_cabinet(c.hwnd);
            }
        }

        let mut themed = 0;
        for &hwnd in windows {
            let existing = self.cabinets.iter().position(|c| c.active && c.hwnd == hwnd);
            let index = match existing.or_else(|| self.cabinets.iter().position(|c| !c.active)) {
                Some(i) => i,
                None => continue, // Never change a frame without a restore record.
            };
            let mut c = self.cabinets[index];
            if existing.is_none() {
                c.hwnd = hwnd;
                c.original_backdrop = self.read_dwm(hwnd, 38, 2);
                c.original_border = self.read_dwm(hwnd, 34, 0xFFFFFFFF);
                c.original_caption = self.read_dwm(hwnd, 35, 0xFFFFFFFF);
                c.original_accent = zeroed();
                if let Some(get) = self.get_wca { Self::accent_policy(get, hwnd, &mut c.original_accent); }
                c.extended = false;
            }
            // Explorer can replace the accent during first layout and the opening
            // animation. Reapply only this frame, without resaving its originals.
            let opening = !c.active || !c.visible;
            let retry = c.refresh_at != 0 && now >= c.refresh_at;
            if opening {
                c.refresh_at = now + 140;
                c.final_refresh = false;
            } else if retry {
                c.refresh_at = if c.final_refresh { 0 } else { c.refresh_at + 600 };
                c.final_refresh = true;
            }
            if opening || retry || c.style != style {
                self.apply_style_to_cabinet(&mut c, style, opening || retry);
                self.cabinets[index] = c;
            } else if hwnd == activated {
                // Activation can restore the system title-bar accent. Leave the glass alone.
                self.set_dwm(hwnd, 35, style.caption_colorref());
            }
            if c.refresh_at != 0 && (self.next_refresh == 0 || c.refresh_at < self.next_refresh) {
                self.next_refresh = c.refresh_at;
            }
            themed += 1;
        }
        themed
    }

    unsafe fn is_current_cabinet(&self, hwnd: *mut c_void) -> bool {
        if let (Some(get_pid), Some(get_class)) = (self.get_wtpid, self.get_class_name) {
            let mut pid = 0;
            let mut cls = [0u16; 32];
            get_pid(hwnd, &mut pid);
            pid == GetCurrentProcessId() && get_class(hwnd, cls.as_mut_ptr(), 30) == 13
                && wstr_eq_ascii(cls.as_ptr(), b"CabinetWClass")
        } else { false }
    }

    unsafe fn read_dwm(&self, hwnd: *mut c_void, attr: u32, fallback: u32) -> u32 {
        let mut value = 0u32;
        if let Some(get) = self.dwm_get_attr {
            if get(hwnd, attr, &mut value as *mut _ as *mut c_void, 4) >= 0 { return value; }
        }
        fallback
    }

    unsafe fn set_dwm(&self, hwnd: *mut c_void, attr: u32, value: u32) {
        if let Some(set) = self.dwm_set_attr {
            set(hwnd, attr, &value as *const _ as *const c_void, 4);
        }
    }

    unsafe fn accent_policy(func: SetWinCompAttrFn, hwnd: *mut c_void, policy: &mut AccentPolicy) {
        let mut data = WinCompAttrData {
            attribute: 19, data: policy as *mut _ as *mut c_void, size_of_data: size_of::<AccentPolicy>()
        };
        func(hwnd, &mut data);
    }

    unsafe fn redraw_cabinet(&self, hwnd: *mut c_void, frame: bool) {
        if let Some(redraw) = self.redraw_window {
            // Let Windows coalesce invalidations. Never paint a black frame between slider steps.
            let flags = 0x0001 | 0x0080 | 0x0004 | if frame { 0x0400 } else { 0 };
            redraw(hwnd, null(), null_mut(), flags);
        }
    }

    unsafe fn apply_style_to_cabinet(&self, c: &mut TrackedCabinet, style: ExplorerStyle, refresh: bool) {
        let hwnd = c.hwnd;
        let material_changed = refresh || c.style.frosted != style.frosted;
        let border_changed = refresh || c.style.border_colorref() != style.border_colorref();
        let frame_accent = self.set_wca.is_some();
        let pane_changed = !c.active || c.style.light != style.light
            || c.style.pane_pixel(frame_accent) != style.pane_pixel(frame_accent);
        if border_changed { self.set_dwm(hwnd, 34, style.border_colorref()); }
        if refresh || c.style.tint != style.tint {
            self.set_dwm(hwnd, 35, style.caption_colorref());
        }
        // A full sheet also extends the *opaque caption color* across Explorer's
        // navigation and status panes until focus changes. The accent policy
        // already paints the client area, so preserve Explorer's own margins.
        if refresh && !frame_accent {
            if let Some(extend) = self.dwm_extend {
                let sheet = DwmMargins { left: -1, right: -1, top: -1, bottom: -1 };
                c.extended |= extend(hwnd, &sheet) >= 0;
            }
        }
        if let Some(set) = self.set_wca {
            // The system acrylic backdrop supplies its own neutral tint. Turn
            // it off before setting our colored acrylic or flat glass.
            if refresh { self.set_dwm(hwnd, 38, 1); }
            let mut tint = AccentPolicy {
                accent_state: if style.frosted { 4 } else { 2 },
                accent_flags: 2, gradient_color: style.accent_abgr(), animation_id: 0
            };
            Self::accent_policy(set, hwnd, &mut tint);
        } else if material_changed {
            self.set_dwm(hwnd, 38, if style.frosted { 3 } else { 1 });
        }
        c.style = style;
        c.active = true;
        c.visible = true;
        // A change to just the shade invalidates only the client background.
        if material_changed || border_changed || pane_changed {
            self.redraw_cabinet(hwnd, material_changed || border_changed);
        }
    }

    unsafe fn restore_all_cabinets(&mut self, final_unload: bool) {
        self.next_refresh = 0;
        if self.hooks_installed {
            self.unhook_all();
        }
        for i in 0..self.cabinets.len() {
            let mut c = self.cabinets[i];
            if !c.active { continue; }
            self.cabinets[i].active = false;
            if !self.is_current_cabinet(c.hwnd) { continue; }
            if let Some(set) = self.set_wca {
                Self::accent_policy(set, c.hwnd, &mut c.original_accent);
            }
            if c.extended {
                if let Some(extend) = self.dwm_extend {
                    let reset: DwmMargins = zeroed();
                    extend(c.hwnd, &reset);
                }
            }
            self.set_dwm(c.hwnd, 38, c.original_backdrop);
            self.set_dwm(c.hwnd, 34, c.original_border);
            self.set_dwm(c.hwnd, 35, c.original_caption);
            self.redraw_cabinet(c.hwnd, true);
        }
        if final_unload {
            for _ in 0..80 {
                if IN_HOOK_CALLS.load(Ordering::Acquire) == 0 { break; }
                Sleep(5);
            }
            if IN_HOOK_CALLS.load(Ordering::Acquire) == 0 {
                Sleep(25);
            }
        }
        if self.brushes_ready {
            self.replace_brushes(0, 0);
            self.brushes_ready = false;
        }
    }
}

// ============================================================================
// Heap Allocation Helper
// ============================================================================

unsafe fn alloc_zeroed<T>() -> *mut T {
    HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size_of::<T>()) as *mut T
}

unsafe fn free_mem<T>(ptr: *mut T) {
    if !ptr.is_null() {
        HeapFree(GetProcessHeap(), 0, ptr as *mut c_void);
    }
}

// ============================================================================
// Open-Addressing Node Table (handle -> parent + flags)
// ============================================================================

// Zero is never a visual handle. Separate arrays avoid padding every pair of
// 64-bit handles to 24 bytes and keep probes on the keys until we find a match.
struct NodeMap {
    handles: [u64; MAX_NODES],
    parents: [u64; MAX_NODES],
    flags: [u8; MAX_NODES],
}

// Classify only background candidates. Folder popups can live in their own
// visual tree, so their specific container matters more than the main menu.
unsafe fn start_element(element: &VisualElement) -> (u8, u8) {
    let ty = element.elem_type;
    let name = element.name;
    let mut flags = 0;
    if wstr_eq_ascii(name, b"MainMenu") || wstr_ends_with_ascii(ty, b"StartBlendedFlexFrame") {
        flags |= FLAG_START_MAIN_MENU;
    }
    if wstr_ends_with_ascii(ty, b"SearchBoxToggleButton") || wstr_eq_ascii(name, b"SearchBoxToggleButton") {
        flags |= FLAG_START_SEARCH_BTN;
    }
    if wstr_eq_ascii(ty, b"StartMenu.PinnedList") || wstr_eq_ascii(name, b"StartMenuPinnedList") {
        flags |= FLAG_START_PINNED_LIST;
    }
    if wstr_eq_ascii(ty, b"StartMenu.ExpandedFolderList") || wstr_eq_ascii(ty, b"StartMenu.FolderModal") {
        flags |= FLAG_START_FOLDER;
    }
    if wstr_ends_with_ascii(ty, b".Grid") || wstr_eq_ascii(ty, b"Grid") {
        flags |= FLAG_START_GRID;
    }
    let kind = if wstr_eq_ascii(name, b"AcrylicBorder") {
        TARGET_KIND_SHELL_BACKDROP
    } else if wstr_eq_ascii(name, b"AcrylicOverlay") {
        TARGET_KIND_SHELL_CLEAR
    } else if wstr_eq_ascii(name, b"MoreSuggestionsBackground") {
        TARGET_KIND_START_SUGGESTIONS
    } else if wstr_eq_ascii(name, b"BorderElement") {
        TARGET_KIND_START_SEARCH
    } else if flags & FLAG_START_GRID != 0 && wstr_eq_ascii(name, b"Root") {
        TARGET_KIND_START_PINNED
    } else if wstr_ends_with_ascii(ty, b".Border") || wstr_eq_ascii(ty, b"Border") {
        TARGET_KIND_START_FOLDER
    } else {
        0
    };
    (flags, kind)
}

impl NodeMap {
    fn hash(mut h: u64) -> usize {
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51afd7ed558ccd);
        h ^= h >> 33;
        (h as usize) & (MAX_NODES - 1)
    }

    // Return the matching slot or the first free one. Even a completely full
    // table has a bounded search and still accepts updates to existing nodes.
    fn slot(&self, handle: u64) -> Option<usize> {
        if handle == 0 { return None; }
        let mut idx = Self::hash(handle);
        for _ in 0..MAX_NODES {
            if self.handles[idx] == 0 || self.handles[idx] == handle { return Some(idx); }
            idx = (idx + 1) & (MAX_NODES - 1);
        }
        None
    }

    fn insert(&mut self, handle: u64, parent: u64, flags: u8) {
        let Some(i) = self.slot(handle) else { return; };
        if self.handles[i] == 0 {
            self.handles[i] = handle;
            self.parents[i] = parent;
            self.flags[i] = flags;
        } else {
            if parent != 0 { self.parents[i] = parent; }
            self.flags[i] |= flags;
        }
    }

    fn get(&self, handle: u64) -> Option<(u64, u8)> {
        let i = self.slot(handle)?;
        (self.handles[i] != 0).then(|| (self.parents[i], self.flags[i]))
    }

    // A missing ancestor can arrive after the child. Keep that candidate pending,
    // but retire unrelated button borders as soon as their ancestry is known.
    fn start_target_matches(&self, kind: u8, mut parent: u64) -> Option<bool> {
        // Apply one fill to the pinned list's inner Grid, leaving the outer
        // acrylic visible. Never restyle an individual tile or its hover state.
        if kind == TARGET_KIND_START_PINNED {
            if parent == 0 { return Some(false); }
            return Some(self.get(parent)?.1 & FLAG_START_PINNED_LIST != 0);
        }
        if kind == TARGET_KIND_START_FOLDER {
            if parent == 0 { return Some(false); }
            let (owner, flags) = self.get(parent)?;
            if owner == 0 || flags & FLAG_START_GRID == 0 { return Some(false); }
            return Some(self.get(owner)?.1 & FLAG_START_FOLDER != 0);
        }
        let (flag, depth) = if kind == TARGET_KIND_START_SEARCH {
            (FLAG_START_SEARCH_BTN, 3)
        } else {
            (FLAG_START_MAIN_MENU, 14)
        };
        for _ in 0..depth {
            if parent == 0 { break; }
            let (next, flags) = self.get(parent)?;
            if flags & flag != 0 { return Some(true); }
            parent = next;
        }
        Some(false)
    }

    fn remove(&mut self, handle: u64) {
        let Some(mut hole) = self.slot(handle) else { return; };
        if self.handles[hole] == 0 { return; }
        // Backward-shift deletion. Move only keys whose probe path crosses
        // the hole, including clusters that wrap around the end of the table.
        let mask = MAX_NODES - 1;
        let mut i = hole;
        for _ in 1..MAX_NODES {
            i = (i + 1) & mask;
            let key = self.handles[i];
            if key == 0 { break; }
            let home = Self::hash(key);
            if (hole.wrapping_sub(home) & mask) < (i.wrapping_sub(home) & mask) {
                self.handles[hole] = key;
                self.parents[hole] = self.parents[i];
                self.flags[hole] = self.flags[i];
                hole = i;
            }
        }
        self.handles[hole] = 0;
    }

    fn clear(&mut self) {
        self.handles.fill(0);
    }
}

// ============================================================================
// Tracked XAML Visual Targets (Taskbar, Start Menu, Windows Settings)
// ============================================================================

#[derive(Copy, Clone)]
struct TrackedTarget {
    active: bool,
    handle: u64,
    kind: u8,
    brush_iface_kind: u8,
    // Always hold ONLY an IWeakReference to XAML visual tree elements — never strong
    // IUIElement/IDependencyObject/IPanel/IBorder refs. Pinning a ControlTemplate element
    // (e.g. SplitView's PaneRoot in SystemSettings) prevents synchronous template teardown
    // during CFrameworkElement::ApplyTemplate and crashes with E_INVALIDARG (0xc000027b).
    weak_ref: *mut c_void,
    dispatcher: *mut c_void,
    original_fill: *mut c_void,
    applied_brush: *mut c_void,
    original_stroke: *mut c_void,
    applied_stroke: *mut c_void,
    had_local_fill: bool,
    fill_overridden: bool,
    had_local_stroke: bool,
    stroke_overridden: bool,
    opacity_overridden: bool,
    applied_mode: u32,
    applied_transparency: u32,
    applied_tint: u32,
    applied_border_argb: u32,
    start_refresh: u32,
    verified: bool,
}

impl TrackedTarget {
    fn empty() -> Self {
        Self {
            active: false,
            handle: 0,
            kind: 0,
            brush_iface_kind: BRUSH_IFACE_NONE,
            weak_ref: null_mut(),
            dispatcher: null_mut(),
            original_fill: null_mut(),
            applied_brush: null_mut(),
            original_stroke: null_mut(),
            applied_stroke: null_mut(),
            had_local_fill: false,
            fill_overridden: false,
            had_local_stroke: false,
            stroke_overridden: false,
            opacity_overridden: false,
            applied_mode: 0,
            applied_transparency: 0,
            applied_tint: 0,
            applied_border_argb: 0,
            start_refresh: 0,
            verified: false,
        }
    }

    unsafe fn release_all(&mut self) {
        if !self.applied_stroke.is_null() { com_release(self.applied_stroke); self.applied_stroke = null_mut(); }
        if !self.original_stroke.is_null() { com_release(self.original_stroke); self.original_stroke = null_mut(); }
        if !self.applied_brush.is_null() { com_release(self.applied_brush); self.applied_brush = null_mut(); }
        if !self.original_fill.is_null() { com_release(self.original_fill); self.original_fill = null_mut(); }
        if !self.dispatcher.is_null() { com_release(self.dispatcher); self.dispatcher = null_mut(); }
        if !self.weak_ref.is_null() { com_release(self.weak_ref); self.weak_ref = null_mut(); }
        self.active = false;
    }
}

#[derive(Copy, Clone)]
struct TargetSnapshot {
    handle: u64,
    kind: u8,
    brush_iface_kind: u8,
    weak_ref: *mut c_void,
    dispatcher: *mut c_void,
    original_fill: *mut c_void,
    applied_brush: *mut c_void,
    original_stroke: *mut c_void,
    applied_stroke: *mut c_void,
    had_local_fill: bool,
    fill_overridden: bool,
    had_local_stroke: bool,
    stroke_overridden: bool,
    opacity_overridden: bool,
    applied_mode: u32,
    applied_transparency: u32,
    applied_tint: u32,
    applied_border_argb: u32,
    start_refresh: u32,
    verified: bool,
}

impl TargetSnapshot {
    unsafe fn release(&mut self) {
        if !self.applied_stroke.is_null() { com_release(self.applied_stroke); self.applied_stroke = null_mut(); }
        if !self.original_stroke.is_null() { com_release(self.original_stroke); self.original_stroke = null_mut(); }
        if !self.applied_brush.is_null() { com_release(self.applied_brush); self.applied_brush = null_mut(); }
        if !self.original_fill.is_null() { com_release(self.original_fill); self.original_fill = null_mut(); }
        if !self.dispatcher.is_null() { com_release(self.dispatcher); self.dispatcher = null_mut(); }
        if !self.weak_ref.is_null() { com_release(self.weak_ref); self.weak_ref = null_mut(); }
    }
}

// ============================================================================
// Global Engine State
// ============================================================================

static ACTIVE_GENERATION: AtomicU32 = AtomicU32::new(0);
static ACTIVE_CALLBACKS: AtomicU32 = AtomicU32::new(0);
static ACTIVE_WORKERS: AtomicU32 = AtomicU32::new(0);

// Formats a process-scoped Win32 kernel object name (e.g. "Local\\TS.TapMtx.1234\0") without std.
fn format_pid_object_name(prefix: &[u8], pid: u32, buf: &mut [u16; 64]) -> *const u16 {
    let mut n = 0usize;
    for &b in prefix {
        if n + 1 >= buf.len() { break; }
        buf[n] = b as u16;
        n += 1;
    }
    let mut digits = [0u8; 10];
    let mut d = 0usize;
    let mut v = pid;
    if v == 0 {
        digits[0] = b'0';
        d = 1;
    } else {
        while v > 0 && d < digits.len() {
            digits[d] = b'0' + (v % 10) as u8;
            v /= 10;
            d += 1;
        }
    }
    while d > 0 && n + 1 < buf.len() {
        d -= 1;
        buf[n] = digits[d] as u16;
        n += 1;
    }
    buf[n] = 0;
    buf.as_ptr()
}

struct TapEngine {
    ref_count: AtomicU32,
    generation: u32,
    host_kind: u8,
    is_real_explorer_exe: bool,
    lock: SRWLOCK,
    site: *mut c_void,
    xaml_diag: *mut c_void,
    vts: *mut c_void,
    settings_dispatcher: *mut c_void,
    watcher: *mut VisualTreeWatcher,
    api: WinRtApi,
    nodes: *mut NodeMap,
    explorer_mgr: *mut ExplorerThemeManager,
    candidates: [CandidateEntry; MAX_CANDIDATES],
    targets: [TrackedTarget; MAX_TARGETS],
    shared_mapping: *mut c_void,
    shared_view: *mut SharedBackdropState,
    update_event: *mut c_void,
    stop_event: *mut c_void,
    worker_thread: *mut c_void,
    module_pin: *mut c_void,
    start_layout_dirty: AtomicU32,
    pending_apply: AtomicU32,
    standby: AtomicU32,
    shutting_down: AtomicU32,
}

impl TapEngine {
    unsafe fn create(site: *mut c_void, generation: u32) -> *mut Self {
        let engine = alloc_zeroed::<TapEngine>();
        if engine.is_null() { return null_mut(); }
        let nodes = alloc_zeroed::<NodeMap>();
        if nodes.is_null() {
            free_mem(engine);
            return null_mut();
        }
        let exp_mgr = alloc_zeroed::<ExplorerThemeManager>();
        if exp_mgr.is_null() {
            free_mem(nodes);
            free_mem(engine);
            return null_mut();
        }

        let (detected_host, is_real_exp) = detect_process_host();
        (*engine).ref_count = AtomicU32::new(1);
        (*engine).generation = generation;
        (*engine).host_kind = detected_host;
        (*engine).is_real_explorer_exe = is_real_exp;
        (*engine).nodes = nodes;
        (*engine).explorer_mgr = exp_mgr;
        (*engine).api = load_winrt_api();
        (*engine).start_layout_dirty = AtomicU32::new(0);
        (*engine).pending_apply = AtomicU32::new(0);
        (*engine).standby = AtomicU32::new(0);

        (*engine).stop_event = CreateEventW(null_mut(), 1, 0, null());
        (*engine).open_shared_ipc();
        if !(*engine).shared_view.is_null() {
            let s = &*(*engine).shared_view;
            let ov = s.test_host_override.load(Ordering::Acquire);
            if ov == 1 {
                (*engine).host_kind = HOST_START_MENU;
                (*engine).is_real_explorer_exe = false;
            } else if ov == 2 {
                (*engine).host_kind = HOST_SYSTEM_SETTINGS;
                (*engine).is_real_explorer_exe = false;
            }
        }
        (*engine).bind_site_for_host(site);
        if !(*engine).shared_view.is_null() {
            let s = &*(*engine).shared_view;
            (*engine).write_host_pid_and_state(GetCurrentProcessId(), TAP_STATE_STARTING);
            if (*engine).host_kind == HOST_EXPLORER {
                s.diag_set_site_count.fetch_add(1, Ordering::Relaxed);
                let mut flags = 0u32;
                if !(*engine).xaml_diag.is_null() { flags |= 1; }
                if !(*engine).vts.is_null() { flags |= 2; }
                s.diag_init_flags.store(flags, Ordering::Release);
            }
        }
        engine
    }

    unsafe fn bind_site_for_host(&mut self, site: *mut c_void) {
        if site.is_null() { return; }
        if self.host_kind == HOST_SYSTEM_SETTINGS {
            // SystemSettings must NOT retain any reference to XamlDiagnostics (site/xaml_diag/vts):
            // DebugTool::CreateDiagnostics sets RuntimeEnabledFeatureDetector::SetFeatureOverride(5, true)
            // which breaks SplitView::ApplyTemplate (0xc000027b E_INVALIDARG on Personalization -> Background
            // and wallpaper changes) until ~XamlDiagnostics() runs and resets the feature override.
            // Extract only CoreDispatcher transiently here and release XamlDiagnostics immediately.
            let diag = com_query_interface(site, &IID_IXAMLDIAGNOSTICS);
            if !diag.is_null() {
                let mut insp = null_mut();
                if xaml_diag_get_dispatcher(diag, &mut insp) >= 0 && !insp.is_null() {
                    self.settings_dispatcher = com_query_interface(insp, &IID_ICOREDISPATCHER);
                    com_release(insp);
                }
                com_release(diag);
            }
        } else {
            com_add_ref(site);
            self.site = site;
            self.xaml_diag = com_query_interface(site, &IID_IXAMLDIAGNOSTICS);
            self.vts = com_query_interface(site, &IID_IVISUALTREESERVICE);
        }
    }

    unsafe fn add_ref(this: *mut Self) -> u32 {
        (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe fn release(this: *mut Self) -> u32 {
        let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            (*this).destroy();
            return 0;
        }
        prev - 1
    }

    unsafe fn write_host_pid_and_state(&mut self, pid: u32, state: u32) {
        AcquireSRWLockShared(&mut self.lock);
        if !self.shared_view.is_null() {
            let s = &*self.shared_view;
            match self.host_kind {
                HOST_EXPLORER => {
                    s.tap_explorer_pid.store(pid, Ordering::Release);
                    s.tap_state.store(state, Ordering::Release);
                }
                HOST_FOLDERS => {
                    s.folder_pid.store(pid, Ordering::Release);
                    s.folder_state.store(state, Ordering::Release);
                }
                HOST_START_MENU => {
                    s.start_tap_pid.store(pid, Ordering::Release);
                    s.start_tap_state.store(state, Ordering::Release);
                }
                HOST_SYSTEM_SETTINGS => {
                    s.settings_tap_pid.store(pid, Ordering::Release);
                    s.settings_tap_state.store(state, Ordering::Release);
                }
                _ => {}
            }
        }
        ReleaseSRWLockShared(&mut self.lock);
    }

    unsafe fn write_host_state(&mut self, state: u32) {
        AcquireSRWLockShared(&mut self.lock);
        if !self.shared_view.is_null() {
            let s = &*self.shared_view;
            match self.host_kind {
                HOST_EXPLORER => s.tap_state.store(state, Ordering::Release),
                HOST_FOLDERS => s.folder_state.store(state, Ordering::Release),
                HOST_START_MENU => s.start_tap_state.store(state, Ordering::Release),
                HOST_SYSTEM_SETTINGS => s.settings_tap_state.store(state, Ordering::Release),
                _ => {}
            }
        }
        ReleaseSRWLockShared(&mut self.lock);
    }

    unsafe fn read_host_state(&mut self) -> u32 {
        AcquireSRWLockShared(&mut self.lock);
        let st = if !self.shared_view.is_null() {
            let s = &*self.shared_view;
            match self.host_kind {
                HOST_EXPLORER => s.tap_state.load(Ordering::Acquire),
                HOST_FOLDERS => s.folder_state.load(Ordering::Acquire),
                HOST_START_MENU => s.start_tap_state.load(Ordering::Acquire),
                HOST_SYSTEM_SETTINGS => s.settings_tap_state.load(Ordering::Acquire),
                _ => TAP_STATE_NONE,
            }
        } else {
            TAP_STATE_NONE
        };
        ReleaseSRWLockShared(&mut self.lock);
        st
    }

    unsafe fn close_shared_ipc(&mut self) {
        AcquireSRWLockExclusive(&mut self.lock);
        let view = self.shared_view;
        let map = self.shared_mapping;
        let ev = self.update_event;
        self.shared_view = null_mut();
        self.shared_mapping = null_mut();
        self.update_event = null_mut();
        ReleaseSRWLockExclusive(&mut self.lock);
        if !view.is_null() { UnmapViewOfFile(view as *const c_void); }
        if !map.is_null() { CloseHandle(map); }
        if !ev.is_null() { CloseHandle(ev); }
    }

    unsafe fn open_shared_ipc(&mut self) {
        if self.shared_view.is_null() {
            let map = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, SHARED_MEM_NAME.as_ptr());
            if !map.is_null() {
                let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, size_of::<SharedBackdropState>());
                if !view.is_null() {
                    let s = view as *mut SharedBackdropState;
                    if (*s).magic.load(Ordering::Acquire) == SHARED_MAGIC
                        && (*s).version.load(Ordering::Acquire) == SHARED_VERSION
                    {
                        AcquireSRWLockExclusive(&mut self.lock);
                        self.shared_mapping = map;
                        self.shared_view = s;
                        let ov = (*s).test_host_override.load(Ordering::Acquire);
                        if ov == 1 { self.host_kind = HOST_START_MENU; self.is_real_explorer_exe = false; }
                        else if ov == 2 { self.host_kind = HOST_SYSTEM_SETTINGS; self.is_real_explorer_exe = false; }
                        else if self.is_real_explorer_exe {
                            self.host_kind = explorer_role((*s).taskbar_owner.load(Ordering::Acquire), GetCurrentProcessId());
                        }
                        let is_shutdown = (*s).shutdown.load(Ordering::Acquire) != 0;
                        ReleaseSRWLockExclusive(&mut self.lock);
                        if !is_shutdown && self.standby.load(Ordering::Acquire) == 0 {
                            self.write_host_pid_and_state(GetCurrentProcessId(), TAP_STATE_STARTING);
                        }
                    } else {
                        UnmapViewOfFile(view);
                        CloseHandle(map);
                    }
                } else {
                    CloseHandle(map);
                }
            }
        }
        if self.update_event.is_null() {
            let ev_name = match self.host_kind {
                HOST_START_MENU => SHARED_EVENT_START.as_ptr(),
                HOST_FOLDERS => SHARED_EVENT_FOLDERS.as_ptr(),
                HOST_SYSTEM_SETTINGS => SHARED_EVENT_SETTINGS.as_ptr(),
                _ => SHARED_EVENT_EXPLORER.as_ptr(),
            };
            let ev = OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, 0, ev_name);
            if !ev.is_null() {
                AcquireSRWLockExclusive(&mut self.lock);
                self.update_event = ev;
                ReleaseSRWLockExclusive(&mut self.lock);
            }
        }
    }

    unsafe fn read_shared_settings(&mut self) -> BackdropSettings {
        if self.shutting_down.load(Ordering::Acquire) != 0
            || self.standby.load(Ordering::Acquire) != 0
        {
            return BackdropSettings::default_native();
        }
        AcquireSRWLockShared(&mut self.lock);
        let cfg = if !self.shared_view.is_null() {
            let s = &*self.shared_view;
            let main = s.shell_transparency.load(Ordering::Acquire).min(100);
            let explorer_transparency = match s.explorer_transparency.load(Ordering::Acquire) {
                0 => main,
                encoded => (encoded - 1).min(100),
            };
            let settings_transparency = match s.settings_transparency.load(Ordering::Acquire) {
                0 => main,
                encoded => (encoded - 1).min(100),
            };
            BackdropSettings {
                taskbar_enabled: s.enabled.load(Ordering::Acquire) != 0,
                taskbar_mode: s.mode.load(Ordering::Acquire),
                taskbar_transparency: s.transparency.load(Ordering::Acquire).min(100),
                taskbar_hide_border: s.hide_border.load(Ordering::Acquire) != 0,
                taskbar_tint_argb: s.tint_argb.load(Ordering::Acquire),
                shell_start_enabled: s.enable_start_menu.load(Ordering::Acquire) != 0,
                shell_explorer_enabled: s.enable_explorer.load(Ordering::Acquire) != 0,
                shell_settings_enabled: s.enable_settings.load(Ordering::Acquire) != 0,
                shell_mode: s.shell_mode.load(Ordering::Acquire),
                shell_transparency: main,
                shell_tint_argb: s.shell_tint_argb.load(Ordering::Acquire),
                shell_border_argb: s.shell_border_argb.load(Ordering::Acquire),
                explorer_light: s.explorer_light.load(Ordering::Acquire) != 0,
                explorer_transparency,
                explorer_tint_argb: s.explorer_tint_argb.load(Ordering::Acquire),
                start_pinned_tint_argb: s.start_pinned_tint_argb.load(Ordering::Acquire),
                start_folder_tint_argb: s.start_folder_tint_argb.load(Ordering::Acquire),
                start_pinned_transparency: s.start_pinned_transparency.load(Ordering::Acquire).saturating_sub(1).min(100),
                start_folder_transparency: s.start_folder_transparency.load(Ordering::Acquire).saturating_sub(1).min(100),
                settings_tint_argb: s.settings_tint_argb.load(Ordering::Acquire),
                settings_transparency,
            }
        } else {
            BackdropSettings::default_native()
        };
        ReleaseSRWLockShared(&mut self.lock);
        cfg
    }

    fn host_xaml_enabled(&self, settings: BackdropSettings) -> bool {
        match self.host_kind {
            HOST_EXPLORER => settings.taskbar_enabled,
            HOST_START_MENU => settings.shell_start_enabled,
            HOST_SYSTEM_SETTINGS => settings.shell_settings_enabled,
            _ => false,
        }
    }

    // Caller MUST hold `self.lock` (shared or exclusive) so `self.update_event` cannot race with close_shared_ipc.
    unsafe fn mark_start_layout_locked(&self) {
        if self.host_kind == HOST_START_MENU && self.start_layout_dirty.swap(1, Ordering::AcqRel) == 0
            && !self.update_event.is_null() {
            SetEvent(self.update_event);
        }
    }

    unsafe fn locked_target_count(&mut self) -> u32 {
        AcquireSRWLockExclusive(&mut self.lock);
        let count = self.update_target_counts();
        ReleaseSRWLockExclusive(&mut self.lock);
        count
    }

    // Caller owns the target lock.
    unsafe fn update_target_counts(&self) -> u32 {
        let mut fills = 0u32;
        let mut strokes = 0u32;
        let mut shell_cnt = 0u32;
        let mut pinned = 0u32;
        let mut folders = 0u32;
        let mut levels = [0u32; 3];
        let mut confirmed = 0;
        let mut overlay_ready = true;
        for t in self.targets.iter() {
            if t.active {
                if t.kind == TARGET_KIND_FILL { fills += 1; }
                else if t.kind == TARGET_KIND_STROKE { strokes += 1; }
                else { shell_cnt += 1; }
                if t.kind == TARGET_KIND_SHELL_CLEAR && !t.verified { overlay_ready = false; }
                if t.verified && t.fill_overridden {
                    let level = t.applied_transparency + 1;
                    match t.kind {
                        TARGET_KIND_SHELL_BACKDROP => { levels[0] = level; confirmed = t.start_refresh; }
                        TARGET_KIND_START_PINNED => levels[1] = level,
                        TARGET_KIND_START_FOLDER => levels[2] = level,
                        _ => {}
                    }
                }
                if t.fill_overridden {
                    if t.kind == TARGET_KIND_START_PINNED { pinned += 1; }
                    if t.kind == TARGET_KIND_START_FOLDER { folders += 1; }
                }
            }
        }
        if !self.shared_view.is_null() {
            let s = &*self.shared_view;
            match self.host_kind {
                HOST_EXPLORER => {
                    s.tracked_fills.store(fills, Ordering::Release);
                    s.tracked_strokes.store(strokes, Ordering::Release);
                }
                HOST_START_MENU => {
                    s.start_tracked_count.store(shell_cnt, Ordering::Release);
                    s.start_pinned_panels.store(pinned, Ordering::Release);
                    s.start_folder_panels.store(folders, Ordering::Release);
                    s.start_main_level.store(levels[0], Ordering::Release);
                    s.start_pinned_level.store(levels[1], Ordering::Release);
                    s.start_folder_level.store(levels[2], Ordering::Release);
                    let ready = overlay_ready && levels[0] == s.shell_transparency.load(Ordering::Acquire) + 1
                        && confirmed == s.start_refresh.load(Ordering::Acquire);
                    if ready { s.start_confirmed.store(confirmed, Ordering::Release); }
                    if self.shutting_down.load(Ordering::Acquire) == 0 && s.enable_start_menu.load(Ordering::Acquire) != 0 {
                        s.start_tap_state.store(if ready { TAP_STATE_APPLIED } else { TAP_STATE_WATCHING }, Ordering::Release);
                    }
                }
                HOST_SYSTEM_SETTINGS => {
                    s.settings_tracked_count.store(shell_cnt, Ordering::Release);
                }
                _ => {}
            }
        }
        if self.host_kind == HOST_EXPLORER { fills } else { shell_cnt }
    }

    unsafe fn publish_folders(&mut self, count: u32) {
        AcquireSRWLockShared(&mut self.lock);
        if !self.shared_view.is_null() {
            let s = &*self.shared_view;
            if self.host_kind == HOST_FOLDERS {
                s.folder_windows.store(count, Ordering::Release);
            } else if self.host_kind == HOST_EXPLORER {
                s.explorer_themed_windows.store(count, Ordering::Release);
            }
        }
        ReleaseSRWLockShared(&mut self.lock);
    }

    unsafe fn record_apply_hr(&mut self, hr: i32) {
        AcquireSRWLockShared(&mut self.lock);
        if !self.shared_view.is_null() && self.host_kind == HOST_EXPLORER {
            (*self.shared_view).diag_last_apply_hr.store(hr, Ordering::Release);
        }
        ReleaseSRWLockShared(&mut self.lock);
    }

    unsafe fn record_hresult(&mut self, hr: i32) {
        AcquireSRWLockShared(&mut self.lock);
        if !self.shared_view.is_null() {
            (*self.shared_view).last_hresult.store(hr, Ordering::Release);
        }
        ReleaseSRWLockShared(&mut self.lock);
    }

    unsafe fn destroy(&mut self) {
        // Only orphaned entries (no live dispatcher) should reach final destruction.
        self.release_targets(null_mut());
        AcquireSRWLockExclusive(&mut self.lock);
        if !self.nodes.is_null() {
            free_mem(self.nodes);
            self.nodes = null_mut();
        }
        if !self.explorer_mgr.is_null() {
            free_mem(self.explorer_mgr);
            self.explorer_mgr = null_mut();
        }
        let watcher = self.watcher; self.watcher = null_mut();
        let vts = self.vts; self.vts = null_mut();
        let diag = self.xaml_diag; self.xaml_diag = null_mut();
        let sdisp = self.settings_dispatcher; self.settings_dispatcher = null_mut();
        let site = self.site; self.site = null_mut();
        ReleaseSRWLockExclusive(&mut self.lock);

        if !watcher.is_null() { com_release(watcher as *mut c_void); }
        if !vts.is_null() { com_release(vts); }
        if !diag.is_null() { com_release(diag); }
        if !sdisp.is_null() { com_release(sdisp); }
        if !site.is_null() { com_release(site); }
        if !self.worker_thread.is_null() { CloseHandle(self.worker_thread); self.worker_thread = null_mut(); }
        if !self.stop_event.is_null() { CloseHandle(self.stop_event); self.stop_event = null_mut(); }
        if !self.update_event.is_null() { CloseHandle(self.update_event); self.update_event = null_mut(); }
        if !self.shared_view.is_null() {
            UnmapViewOfFile(self.shared_view as *const c_void);
            self.shared_view = null_mut();
        }
        if !self.shared_mapping.is_null() {
            CloseHandle(self.shared_mapping);
            self.shared_mapping = null_mut();
        }

        let ptr = self as *mut TapEngine;
        free_mem(ptr);
    }

    unsafe fn request_stop(&mut self) {
        self.shutting_down.store(1, Ordering::Release);
        if !self.stop_event.is_null() {
            SetEvent(self.stop_event);
        }
    }

    unsafe fn start_worker(engine: *mut TapEngine) -> bool {
        let watcher = VisualTreeWatcher::create(engine);
        if watcher.is_null() { return false; }
        (*engine).watcher = watcher;

        // Pin the DLL synchronously BEFORE CreateThread so COM cannot unload the module
        // in the window between SetSite returning and worker_thread_proc starting.
        let mut pin: *mut c_void = null_mut();
        let _ = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            DllGetClassObject as *const c_void,
            &mut pin,
        );
        (*engine).module_pin = pin;
        ACTIVE_WORKERS.fetch_add(1, Ordering::AcqRel);

        Self::add_ref(engine);
        let thread = CreateThread(null_mut(), 0, worker_thread_proc, engine as *mut c_void, 0, null_mut());
        if thread.is_null() {
            ACTIVE_WORKERS.fetch_sub(1, Ordering::AcqRel);
            (*engine).module_pin = null_mut();
            if !pin.is_null() { FreeLibrary(pin); }
            (*engine).watcher = null_mut();
            com_release(watcher as *mut c_void);
            Self::release(engine);
            return false;
        }
        (*engine).worker_thread = thread;
        true
    }

    unsafe fn apply_to_target_on_ui_thread(&mut self, handle: u64, settings: BackdropSettings) {
        let mut snap_opt: Option<TargetSnapshot> = None;
        AcquireSRWLockExclusive(&mut self.lock);
        for t in self.targets.iter() {
            if t.active && t.handle == handle {
                com_add_ref(t.weak_ref);
                com_add_ref(t.dispatcher);
                com_add_ref(t.original_fill);
                com_add_ref(t.applied_brush);
                com_add_ref(t.original_stroke);
                com_add_ref(t.applied_stroke);
                snap_opt = Some(TargetSnapshot {
                    handle: t.handle,
                    kind: t.kind,
                    brush_iface_kind: t.brush_iface_kind,
                    weak_ref: t.weak_ref,
                    dispatcher: t.dispatcher,
                    original_fill: t.original_fill,
                    applied_brush: t.applied_brush,
                    original_stroke: t.original_stroke,
                    applied_stroke: t.applied_stroke,
                    had_local_fill: t.had_local_fill,
                    fill_overridden: t.fill_overridden,
                    had_local_stroke: t.had_local_stroke,
                    stroke_overridden: t.stroke_overridden,
                    opacity_overridden: t.opacity_overridden,
                    applied_mode: t.applied_mode,
                    applied_transparency: t.applied_transparency,
                    applied_tint: t.applied_tint,
                    applied_border_argb: t.applied_border_argb,
                    start_refresh: t.start_refresh,
                    verified: t.verified,
                });
                break;
            }
        }
        ReleaseSRWLockExclusive(&mut self.lock);

        let mut snap = match snap_opt { Some(s) => s, None => return };
        if snap.weak_ref.is_null() {
            snap.release();
            return;
        }

        if !snap.dispatcher.is_null() {
            let mut has_access: u8 = 0;
            if disp_has_thread_access(snap.dispatcher, &mut has_access) >= 0 && has_access == 0 {
                snap.release();
                return;
            }
        }

        // Resolve the tracked XAML element transiently for this UI-thread call only; all
        // strong refs are released before returning so ControlTemplate teardown is never blocked.
        let mut inspectable = null_mut();
        if weak_ref_resolve(snap.weak_ref, &IID_IINSPECTABLE, &mut inspectable) < 0 || inspectable.is_null() {
            let mut retired: Option<TrackedTarget> = None;
            AcquireSRWLockExclusive(&mut self.lock);
            for t in self.targets.iter_mut() {
                if t.active && t.handle == handle && t.weak_ref == snap.weak_ref {
                    retired = Some(core::mem::replace(t, TrackedTarget::empty()));
                    self.update_target_counts();
                    break;
                }
            }
            ReleaseSRWLockExclusive(&mut self.lock);
            if let Some(mut r) = retired { r.release_all(); }
            snap.release();
            return;
        }
        let ui_element = com_query_interface(inspectable, &IID_IUIELEMENT);
        let dep_obj = com_query_interface(inspectable, &IID_IDEPENDENCYOBJECT);
        let brush_iface = query_brush_iface_by_kind(inspectable, snap.brush_iface_kind);
        com_release(inspectable);
        if ui_element.is_null() {
            if !brush_iface.is_null() { com_release(brush_iface); }
            if !dep_obj.is_null() { com_release(dep_obj); }
            snap.release();
            return;
        }

        let mut new_fill_overridden = snap.fill_overridden;
        let mut new_had_local_fill = snap.had_local_fill;
        let mut new_original_fill = snap.original_fill;
        let mut original_fill_updated = false;
        let mut new_applied_brush = null_mut();
        let mut applied_brush_updated = false;

        let mut new_stroke_overridden = snap.stroke_overridden;
        let mut new_had_local_stroke = snap.had_local_stroke;
        let mut new_original_stroke = snap.original_stroke;
        let mut original_stroke_updated = false;
        let mut new_applied_stroke = null_mut();
        let mut applied_stroke_updated = false;

        let mut new_opacity_overridden = snap.opacity_overridden;

        let is_shell_target = snap.kind >= TARGET_KIND_SHELL_BACKDROP;
        let active_enabled = if is_shell_target {
            self.host_xaml_enabled(settings)
        } else {
            settings.taskbar_enabled
        };
        let (check_start, request) = if self.host_kind == HOST_START_MENU {
            AcquireSRWLockShared(&mut self.lock);
            let res = if !self.shared_view.is_null() {
                (true, (*self.shared_view).start_refresh.load(Ordering::Acquire))
            } else {
                (false, 0)
            };
            ReleaseSRWLockShared(&mut self.lock);
            res
        } else {
            (false, 0)
        };
        let mut verified = false;
        let active_trans = settings.target_transparency(self.host_kind, snap.kind);
        let active_mode = settings.target_mode(snap.kind, active_trans);
        let active_tint = settings.target_tint(self.host_kind, snap.kind);
        let active_border = (settings.shell_border_argb & 0xFF000000) | (active_tint & 0x00FFFFFF);

        let alpha_ratio = (100u32.saturating_sub(active_trans.min(100))) as f64 / 100.0;

        if snap.kind == TARGET_KIND_STROKE {
            let wanted_opacity = if !active_enabled {
                1.0
            } else if settings.taskbar_hide_border {
                0.0
            } else {
                alpha_ratio.max(0.0).min(1.0)
            };

            if !active_enabled {
                if snap.opacity_overridden {
                    let _ = ui_put_opacity(ui_element, 1.0);
                    new_opacity_overridden = false;
                }
            } else {
                let mut cur = 1.0f64;
                let got = ui_get_opacity(ui_element, &mut cur);
                if got < 0 || (cur - wanted_opacity).abs() > 0.002 {
                    let hr = ui_put_opacity(ui_element, wanted_opacity);
                    if hr >= 0 { new_opacity_overridden = true; }
                    else { self.record_hresult(hr); }
                } else if wanted_opacity < 0.999 {
                    new_opacity_overridden = true;
                }
            }
        } else {
            // Keep shell content at its native opacity, even with a fully clear background.
            let want_custom_fill = active_enabled && (is_shell_target
                || (active_trans < 100
                    && (active_mode == MODE_FROSTED || active_mode == MODE_TINTED)));
            let start_region = matches!(snap.kind, TARGET_KIND_START_SEARCH | TARGET_KIND_START_SUGGESTIONS);
            let want_custom_stroke = snap.brush_iface_kind == BRUSH_IFACE_BORDER
                && active_enabled
                && (snap.kind == TARGET_KIND_SHELL_BACKDROP || start_region);

            // Restore BorderBrush if no longer overriding stroke
            if !want_custom_stroke && snap.stroke_overridden && !brush_iface.is_null() {
                if snap.had_local_stroke && !snap.original_stroke.is_null() {
                    let _ = border_put_stroke_brush(brush_iface, snap.original_stroke);
                } else if !dep_obj.is_null() {
                    let dp = get_border_stroke_dp(&self.api);
                    if !dp.is_null() {
                        let _ = dep_clear_value(dep_obj, dp);
                        com_release(dp);
                    } else if !snap.original_stroke.is_null() {
                        let _ = border_put_stroke_brush(brush_iface, snap.original_stroke);
                    }
                }
                new_stroke_overridden = false;
                new_applied_stroke = null_mut();
                applied_stroke_updated = true;
            }

            // Restore Fill/Background if no longer overriding fill
            if !want_custom_fill && snap.fill_overridden && !brush_iface.is_null() {
                if snap.had_local_fill && !snap.original_fill.is_null() {
                    let _ = iface_put_bg_brush(snap.brush_iface_kind, brush_iface, snap.original_fill);
                } else if !dep_obj.is_null() {
                    let dp = get_bg_dp_for_iface(&self.api, snap.brush_iface_kind);
                    if !dp.is_null() {
                        let _ = dep_clear_value(dep_obj, dp);
                        com_release(dp);
                    } else if !snap.original_fill.is_null() {
                        let _ = iface_put_bg_brush(snap.brush_iface_kind, brush_iface, snap.original_fill);
                    }
                }
                new_fill_overridden = false;
                new_applied_brush = null_mut();
                applied_brush_updated = true;
            }

            if !active_enabled {
                if snap.opacity_overridden {
                    let _ = ui_put_opacity(ui_element, 1.0);
                    new_opacity_overridden = false;
                }
            } else if !want_custom_fill {
                // 100% clear (any mode) or Taskbar Fade mode: smoothly scale element Opacity!
                let wanted_op = if active_trans >= 100 { 0.0 } else { alpha_ratio };
                let mut cur = 1.0f64;
                let got = ui_get_opacity(ui_element, &mut cur);
                if got < 0 || (cur - wanted_op).abs() > 0.002 {
                    let hr = ui_put_opacity(ui_element, wanted_op);
                    self.record_apply_hr(hr);
                    if hr >= 0 { new_opacity_overridden = true; }
                    else { self.record_hresult(hr); }
                } else if wanted_op < 0.999 {
                    new_opacity_overridden = true;
                }
            } else if !brush_iface.is_null() {
                // Capture original background brush once before overriding
                if !snap.fill_overridden && snap.original_fill.is_null() && !dep_obj.is_null() {
                    let dp = get_bg_dp_for_iface(&self.api, snap.brush_iface_kind);
                    let unset = get_unset_value(&self.api);
                    if !dp.is_null() {
                        let mut local = null_mut();
                        if dep_read_local_value(dep_obj, dp, &mut local) >= 0 && !local.is_null() {
                            if !unset.is_null() && local == unset {
                                new_had_local_fill = false;
                                com_release(local);
                            } else {
                                new_had_local_fill = true;
                                new_original_fill = local;
                                original_fill_updated = true;
                            }
                        }
                        com_release(dp);
                    }
                    if !unset.is_null() { com_release(unset); }
                    if !original_fill_updated {
                        let mut cur_fill = null_mut();
                        if iface_get_bg_brush(snap.brush_iface_kind, brush_iface, &mut cur_fill) >= 0 && !cur_fill.is_null() {
                            new_original_fill = cur_fill;
                            original_fill_updated = true;
                        }
                    }
                }

                let mut current_fill = null_mut();
                let _ = iface_get_bg_brush(snap.brush_iface_kind, brush_iface, &mut current_fill);
                let brush_still_matches = snap.fill_overridden
                    && !snap.applied_brush.is_null()
                    && current_fill == snap.applied_brush
                    && snap.start_refresh == request
                    && snap.applied_mode == active_mode
                    && snap.applied_transparency == active_trans
                    && snap.applied_tint == active_tint;
                if !current_fill.is_null() { com_release(current_fill); }

                verified = check_start && brush_still_matches;
                if !brush_still_matches {
                    let color = WinColor::tint(active_tint, active_trans);
                    let brush = if active_mode == MODE_FROSTED {
                        // Apply the slider once, with the same glass tint on every host.
                        let acrylic = create_acrylic_brush(&self.api, WinColor { a: 255, ..color }, alpha_ratio, alpha_ratio);
                        if acrylic.is_null() {
                            create_solid_color_brush(&self.api, color)
                        } else { acrylic }
                    } else {
                        create_solid_color_brush(&self.api, color)
                    };

                    if !brush.is_null() {
                        let hr = iface_put_bg_brush(snap.brush_iface_kind, brush_iface, brush);
                        self.record_apply_hr(hr);
                        if hr >= 0 {
                            new_fill_overridden = true;
                            new_applied_brush = brush;
                            applied_brush_updated = true;
                            if check_start {
                                // A template can replace the local fill even after a successful setter.
                                let mut actual = null_mut();
                                verified = iface_get_bg_brush(snap.brush_iface_kind, brush_iface, &mut actual) >= 0
                                    && actual == brush;
                                com_release(actual);
                            }
                        } else {
                            self.record_hresult(hr);
                            com_release(brush);
                        }
                    } else if snap.kind == TARGET_KIND_FILL {
                        let _ = ui_put_opacity(ui_element, alpha_ratio);
                        new_opacity_overridden = true;
                    }
                }

                if new_fill_overridden && snap.kind == TARGET_KIND_FILL {
                    // Switching from native Fade must remove its previous element opacity.
                    let mut cur = 1.0f64;
                    if ui_get_opacity(ui_element, &mut cur) < 0 || (cur - 1.0).abs() > 0.002 {
                        let _ = ui_put_opacity(ui_element, 1.0);
                    }
                    new_opacity_overridden = false;
                }
            }

            // Apply custom Mafium / Accent BorderBrush on Start Menu Border targets
            if want_custom_stroke && !brush_iface.is_null() {
                if !snap.stroke_overridden && snap.original_stroke.is_null() && !dep_obj.is_null() {
                    let dp = get_border_stroke_dp(&self.api);
                    let unset = get_unset_value(&self.api);
                    if !dp.is_null() {
                        let mut local = null_mut();
                        if dep_read_local_value(dep_obj, dp, &mut local) >= 0 && !local.is_null() {
                            if !unset.is_null() && local == unset {
                                new_had_local_stroke = false;
                                com_release(local);
                            } else {
                                new_had_local_stroke = true;
                                new_original_stroke = local;
                                original_stroke_updated = true;
                            }
                        }
                        com_release(dp);
                    }
                    if !unset.is_null() { com_release(unset); }
                    if !original_stroke_updated {
                        let mut cur_st = null_mut();
                        if border_get_stroke_brush(brush_iface, &mut cur_st) >= 0 && !cur_st.is_null() {
                            new_original_stroke = cur_st;
                            original_stroke_updated = true;
                        }
                    }
                }

                let mut cur_stroke = null_mut();
                let _ = border_get_stroke_brush(brush_iface, &mut cur_stroke);
                let stroke_matches = snap.stroke_overridden
                    && !snap.applied_stroke.is_null()
                    && cur_stroke == snap.applied_stroke
                    && snap.applied_border_argb == active_border;
                if !cur_stroke.is_null() { com_release(cur_stroke); }

                if !stroke_matches {
                    let ba = ((active_border >> 24) & 0xFF) as u8;
                    let br = ((active_border >> 16) & 0xFF) as u8;
                    let bg = ((active_border >> 8) & 0xFF) as u8;
                    let bb = (active_border & 0xFF) as u8;
                    let eff_a = if start_region { (ba as u32 * 3 / 4) as u8 } else { ba };
                    let sbrush = create_solid_color_brush(&self.api, WinColor { a: eff_a, r: br, g: bg, b: bb });
                    if !sbrush.is_null() {
                        if border_put_stroke_brush(brush_iface, sbrush) >= 0 {
                            new_stroke_overridden = true;
                            new_applied_stroke = sbrush;
                            applied_stroke_updated = true;
                        } else {
                            com_release(sbrush);
                        }
                    }
                }
            }
        }

        if check_start && snap.kind == TARGET_KIND_SHELL_BACKDROP && active_enabled {
            AcquireSRWLockShared(&mut self.lock);
            if !self.shared_view.is_null() {
                (*self.shared_view).start_checks.fetch_add(1, Ordering::Relaxed);
            }
            ReleaseSRWLockShared(&mut self.lock);
        }
        let mut orphan_orig = if original_fill_updated { new_original_fill } else { null_mut() };
        let mut orphan_brush = if applied_brush_updated { new_applied_brush } else { null_mut() };
        let mut orphan_orig_st = if original_stroke_updated { new_original_stroke } else { null_mut() };
        let mut orphan_st = if applied_stroke_updated { new_applied_stroke } else { null_mut() };
        // Never invoke com_release() while holding self.lock: releasing a XAML brush or element
        // can reenter OnVisualTreeChange on this same UI thread and self-deadlock on SRWLOCK.
        let mut old_orig_fill = null_mut();
        let mut old_applied_brush = null_mut();
        let mut old_orig_stroke = null_mut();
        let mut old_applied_stroke = null_mut();

        AcquireSRWLockExclusive(&mut self.lock);
        for t in self.targets.iter_mut() {
            if t.active && t.handle == handle && t.weak_ref == snap.weak_ref {
                t.verified = verified;
                if verified { t.start_refresh = request; }
                t.fill_overridden = new_fill_overridden;
                t.had_local_fill = new_had_local_fill;
                t.stroke_overridden = new_stroke_overridden;
                t.had_local_stroke = new_had_local_stroke;
                t.opacity_overridden = new_opacity_overridden;
                if original_fill_updated {
                    old_orig_fill = t.original_fill;
                    t.original_fill = orphan_orig;
                    orphan_orig = null_mut();
                }
                if applied_brush_updated {
                    old_applied_brush = t.applied_brush;
                    t.applied_brush = orphan_brush;
                    orphan_brush = null_mut();
                    t.applied_mode = active_mode;
                    t.applied_transparency = active_trans;
                    t.applied_tint = active_tint;
                }
                if original_stroke_updated {
                    old_orig_stroke = t.original_stroke;
                    t.original_stroke = orphan_orig_st;
                    orphan_orig_st = null_mut();
                }
                if applied_stroke_updated {
                    old_applied_stroke = t.applied_stroke;
                    t.applied_stroke = orphan_st;
                    orphan_st = null_mut();
                    t.applied_border_argb = active_border;
                }
                break;
            }
        }
        if check_start && (snap.verified != verified || applied_brush_updated
            || snap.fill_overridden != new_fill_overridden)
        {
            self.update_target_counts();
        }
        ReleaseSRWLockExclusive(&mut self.lock);

        if !old_orig_fill.is_null() { com_release(old_orig_fill); }
        if !old_applied_brush.is_null() { com_release(old_applied_brush); }
        if !old_orig_stroke.is_null() { com_release(old_orig_stroke); }
        if !old_applied_stroke.is_null() { com_release(old_applied_stroke); }
        if !orphan_orig.is_null() { com_release(orphan_orig); }
        if !orphan_brush.is_null() { com_release(orphan_brush); }
        if !orphan_orig_st.is_null() { com_release(orphan_orig_st); }
        if !orphan_st.is_null() { com_release(orphan_st); }
        if !brush_iface.is_null() { com_release(brush_iface); }
        if !dep_obj.is_null() { com_release(dep_obj); }
        com_release(ui_element);
        snap.release();
    }

    unsafe fn init_settings_dispatcher(&mut self) -> bool {
        AcquireSRWLockShared(&mut self.lock);
        if !self.settings_dispatcher.is_null() {
            ReleaseSRWLockShared(&mut self.lock);
            return true;
        }
        let diag = self.xaml_diag;
        if !diag.is_null() { com_add_ref(diag); }
        ReleaseSRWLockShared(&mut self.lock);
        if diag.is_null() { return false; }

        let mut insp = null_mut();
        let hr = xaml_diag_get_dispatcher(diag, &mut insp);
        com_release(diag);
        if hr < 0 || insp.is_null() {
            self.record_hresult(hr);
            return false;
        }
        let disp = com_query_interface(insp, &IID_ICOREDISPATCHER);
        com_release(insp);
        if disp.is_null() { return false; }

        let mut old = null_mut();
        AcquireSRWLockExclusive(&mut self.lock);
        if self.settings_dispatcher.is_null() {
            self.settings_dispatcher = disp;
        } else {
            old = disp;
        }
        ReleaseSRWLockExclusive(&mut self.lock);
        if !old.is_null() { com_release(old); }
        true
    }

    unsafe fn upsert_settings_target(&mut self, obj: *mut c_void, disp: *mut c_void, candidate_kind: u8) {
        let handle = com_identity_handle(obj);
        if handle == 0 { return; }

        // Reuse existing live target so original_fill / applied_brush survive across walks.
        let mut existing_weak = null_mut();
        AcquireSRWLockShared(&mut self.lock);
        for t in self.targets.iter() {
            if t.active && t.handle == handle {
                existing_weak = t.weak_ref;
                if !existing_weak.is_null() { com_add_ref(existing_weak); }
                break;
            }
        }
        ReleaseSRWLockShared(&mut self.lock);
        if !existing_weak.is_null() {
            let mut resolved = null_mut();
            let same = weak_ref_resolve(existing_weak, &IID_IINSPECTABLE, &mut resolved) >= 0
                && !resolved.is_null()
                && com_identity_handle(resolved) == handle;
            if !resolved.is_null() { com_release(resolved); }
            com_release(existing_weak);
            if same { return; }
        }

        let weak_ref = get_weak_reference(obj);
        let ui = com_query_interface(obj, &IID_IUIELEMENT);
        let is_ui = !ui.is_null();
        let (brush_iface_kind, brush_iface) = query_brush_iface_for_candidate(obj, candidate_kind);
        if !brush_iface.is_null() { com_release(brush_iface); }
        if !ui.is_null() { com_release(ui); }
        if !is_ui || weak_ref.is_null() {
            if !weak_ref.is_null() { com_release(weak_ref); }
            return;
        }

        let mut inserted = false;
        let mut old_entry: Option<TrackedTarget> = None;
        AcquireSRWLockExclusive(&mut self.lock);
        let mut slot = None;
        for i in 0..MAX_TARGETS {
            if self.shutting_down.load(Ordering::Acquire) != 0 { break; }
            if self.targets[i].active && self.targets[i].handle == handle {
                old_entry = Some(self.targets[i]);
                slot = Some(i);
                break;
            }
            if !self.targets[i].active && slot.is_none() {
                slot = Some(i);
            }
        }
        if let Some(idx) = slot {
            if !disp.is_null() { com_add_ref(disp); }
            self.targets[idx] = TrackedTarget {
                active: true,
                handle,
                kind: candidate_kind,
                brush_iface_kind,
                weak_ref,
                dispatcher: disp,
                original_fill: null_mut(),
                applied_brush: null_mut(),
                original_stroke: null_mut(),
                applied_stroke: null_mut(),
                had_local_fill: false,
                fill_overridden: false,
                had_local_stroke: false,
                stroke_overridden: false,
                opacity_overridden: false,
                applied_mode: 0,
                applied_transparency: 0,
                applied_tint: 0,
                applied_border_argb: 0,
                start_refresh: 0,
                verified: false,
            };
            inserted = true;
            self.update_target_counts();
        }
        ReleaseSRWLockExclusive(&mut self.lock);

        if let Some(mut old) = old_entry { old.release_all(); }
        if !inserted { com_release(weak_ref); }
    }

    unsafe fn sync_settings_visual_tree_on_ui_thread(&mut self, disp: *mut c_void) {
        let win = window_get_current(&self.api);
        if win.is_null() { return; }
        let content = window_get_content(win);
        com_release(win);
        if content.is_null() { return; }

        let vth = get_visual_tree_helper_statics(&self.api);
        if vth.is_null() {
            com_release(content);
            return;
        }

        // 1. Walk UP from Window.Current.Content to locate the single root backdrop Border
        //    under ScrollContentPresenter -> RootScrollViewer.
        let mut cur = com_query_interface(content, &IID_IDEPENDENCYOBJECT);
        for _ in 0..8 {
            if cur.is_null() { break; }
            let parent = vth_get_parent(vth, cur);
            if parent.is_null() { break; }
            let gp = vth_get_parent(vth, parent);
            let mut found_backdrop = false;
            if !gp.is_null() {
                let mut p_cls = null_mut();
                let mut gp_cls = null_mut();
                let _ = inspectable_get_class_name(parent, &mut p_cls);
                let _ = inspectable_get_class_name(gp, &mut gp_cls);
                let p_ptr = hstring_as_ptr(&self.api, p_cls);
                let gp_ptr = hstring_as_ptr(&self.api, gp_cls);
                let is_root_presenter = wstr_ends_with_ascii(p_ptr, b"ScrollContentPresenter")
                    && (wstr_ends_with_ascii(gp_ptr, b"RootScrollViewer")
                        || wstr_ends_with_ascii(gp_ptr, b"ScrollViewer"));
                hstring_delete(&self.api, p_cls);
                hstring_delete(&self.api, gp_cls);
                if is_root_presenter {
                    let mut c_cls = null_mut();
                    let mut c_name = null_mut();
                    let _ = inspectable_get_class_name(cur, &mut c_cls);
                    let fe = com_query_interface(cur, &IID_IFRAMEWORKELEMENT);
                    if !fe.is_null() {
                        let _ = fe_get_name(fe, &mut c_name);
                        com_release(fe);
                    }
                    let kind = settings_element_kind(
                        hstring_as_ptr(&self.api, c_cls),
                        hstring_as_ptr(&self.api, c_name),
                        true,
                    );
                    hstring_delete(&self.api, c_cls);
                    hstring_delete(&self.api, c_name);
                    if kind == TARGET_KIND_SHELL_BACKDROP {
                        self.upsert_settings_target(cur, disp, kind);
                        found_backdrop = true;
                    }
                }
                com_release(gp);
            }
            if found_backdrop {
                com_release(parent);
                break;
            }
            com_release(cur);
            cur = parent;
        }
        if !cur.is_null() { com_release(cur); }

        // 2. Bounded BFS walk DOWN the shell skeleton from Window.Current.Content to clear
        //    *Page, PaneRoot, SettingsPageBackground, and SettingsPageBackground2 transiently.
        const QUEUE_CAP: usize = 256;
        const MAX_VISITS: usize = 384;
        const MAX_DEPTH: u8 = 20;
        let mut queue: [(*mut c_void, u8); QUEUE_CAP] = [(null_mut(), 0); QUEUE_CAP];
        let mut q_head = 0usize;
        let mut q_tail = 0usize;
        let mut q_len = 0usize;

        let root_dep = com_query_interface(content, &IID_IDEPENDENCYOBJECT);
        com_release(content);
        if !root_dep.is_null() {
            queue[q_tail] = (root_dep, 0);
            q_tail = (q_tail + 1) % QUEUE_CAP;
            q_len = 1;
        }

        let mut visited = 0usize;
        while q_len > 0 && visited < MAX_VISITS {
            let (node, depth) = queue[q_head];
            queue[q_head] = (null_mut(), 0);
            q_head = (q_head + 1) % QUEUE_CAP;
            q_len -= 1;
            visited += 1;

            let mut cls_h = null_mut();
            let mut name_h = null_mut();
            let _ = inspectable_get_class_name(node, &mut cls_h);
            let fe = com_query_interface(node, &IID_IFRAMEWORKELEMENT);
            if !fe.is_null() {
                let _ = fe_get_name(fe, &mut name_h);
                com_release(fe);
            }
            let cls_ptr = hstring_as_ptr(&self.api, cls_h);
            let name_ptr = hstring_as_ptr(&self.api, name_h);
            let kind = settings_element_kind(cls_ptr, name_ptr, false);
            let descend = depth < MAX_DEPTH && settings_should_descend(cls_ptr);
            hstring_delete(&self.api, cls_h);
            hstring_delete(&self.api, name_h);

            if kind != 0 {
                self.upsert_settings_target(node, disp, kind);
            }

            if descend {
                let child_count = vth_get_children_count(vth, node);
                let limit = if child_count > 64 { 64 } else { child_count };
                for idx in 0..limit {
                    if q_len >= QUEUE_CAP { break; }
                    let child = vth_get_child(vth, node, idx);
                    if !child.is_null() {
                        queue[q_tail] = (child, depth + 1);
                        q_tail = (q_tail + 1) % QUEUE_CAP;
                        q_len += 1;
                    }
                }
            }
            com_release(node);
        }

        while q_len > 0 {
            let (node, _) = queue[q_head];
            queue[q_head] = (null_mut(), 0);
            q_head = (q_head + 1) % QUEUE_CAP;
            q_len -= 1;
            if !node.is_null() { com_release(node); }
        }
        com_release(vth);
    }

    unsafe fn dispatch_apply_all(engine: *mut TapEngine, settings: BackdropSettings, wait_ms: u32) {
        let mut dispatchers: [*mut c_void; MAX_TARGETS] = [null_mut(); MAX_TARGETS];
        let mut disp_count = 0usize;

        AcquireSRWLockExclusive(&mut (*engine).lock);
        if (*engine).host_kind == HOST_SYSTEM_SETTINGS && !(*engine).settings_dispatcher.is_null() {
            com_add_ref((*engine).settings_dispatcher);
            dispatchers[0] = (*engine).settings_dispatcher;
            disp_count = 1;
        }
        for t in (*engine).targets.iter() {
            if t.active && !t.dispatcher.is_null() {
                let mut seen = false;
                for i in 0..disp_count {
                    if dispatchers[i] == t.dispatcher {
                        seen = true;
                        break;
                    }
                }
                if !seen && disp_count < MAX_TARGETS {
                    com_add_ref(t.dispatcher);
                    dispatchers[disp_count] = t.dispatcher;
                    disp_count += 1;
                }
            }
        }
        ReleaseSRWLockExclusive(&mut (*engine).lock);

        if disp_count == 0 { return; }

        let mut callbacks: [*mut DispatchCallback; MAX_TARGETS] = [null_mut(); MAX_TARGETS];
        let mut events: [*mut c_void; MAX_TARGETS] = [null_mut(); MAX_TARGETS];
        let mut cb_count = 0usize;

        for i in 0..disp_count {
            let disp = dispatchers[i];
            let cb = DispatchCallback::create(engine, disp, settings, wait_ms > 0);
            if !cb.is_null() {
                let mut action = null_mut();
                let hr = disp_run_async(disp, 0, cb as *mut c_void, &mut action);
                if !action.is_null() { com_release(action); }
                if hr >= 0 && wait_ms > 0 && !(*cb).done_event.is_null() {
                    callbacks[cb_count] = cb;
                    events[cb_count] = (*cb).done_event;
                    cb_count += 1;
                } else {
                    com_release(cb as *mut c_void);
                }
            }
            com_release(disp);
        }

        if cb_count > 0 && wait_ms > 0 {
            WaitForMultipleObjects(cb_count as u32, events.as_ptr(), 1, wait_ms);
        }
        for i in 0..cb_count {
            com_release(callbacks[i] as *mut c_void);
        }
    }

    // Release XAML objects on the thread that owns them. COM callbacks can
    // reenter the visual tree, so never call Release while holding the map lock.
    unsafe fn release_targets(&mut self, disp: *mut c_void) {
        let mut retired = [TrackedTarget::empty(); MAX_TARGETS];
        let mut count = 0;
        AcquireSRWLockExclusive(&mut self.lock);
        for entry in self.targets.iter_mut() {
            if entry.active && (disp.is_null() || entry.dispatcher == disp) {
                retired[count] = core::mem::replace(entry, TrackedTarget::empty());
                count += 1;
            }
        }
        ReleaseSRWLockExclusive(&mut self.lock);
        for entry in retired[..count].iter_mut() { entry.release_all(); }
    }

    unsafe fn apply_all_on_this_dispatcher(&mut self, disp: *mut c_void, settings: BackdropSettings) {
        // A queued slider update may reach the UI after shutdown has begun.
        let retiring = self.shutting_down.load(Ordering::Acquire) != 0;
        // Queued work can resume after the menu was suspended. Do not replay
        // an out-of-date slider value over what is currently linked to General.
        let settings = if retiring { BackdropSettings::default_native() }
            else if self.host_kind == HOST_START_MENU { self.read_shared_settings() }
            else { settings };
        if self.host_kind == HOST_SYSTEM_SETTINGS && !retiring && settings.shell_settings_enabled {
            self.sync_settings_visual_tree_on_ui_thread(disp);
        }
        let mut handles: [u64; MAX_TARGETS] = [0; MAX_TARGETS];
        let mut count = 0usize;

        AcquireSRWLockExclusive(&mut self.lock);
        for t in self.targets.iter() {
            if t.active && (t.dispatcher == disp || disp.is_null()) {
                handles[count] = t.handle;
                count += 1;
            }
        }
        ReleaseSRWLockExclusive(&mut self.lock);

        for i in 0..count {
            self.apply_to_target_on_ui_thread(handles[i], settings);
        }
        if self.host_kind == HOST_SYSTEM_SETTINGS {
            self.locked_target_count();
        }
        if retiring { self.release_targets(disp); }
    }

    unsafe fn on_visual_tree_change(
        &mut self,
        relation: &ParentChildRelation,
        element: &VisualElement,
        mutation: u32,
    ) {
        if self.shutting_down.load(Ordering::Acquire) != 0 { return; }

        if mutation == 1 {
            let mut removed: Option<TrackedTarget> = None;
            AcquireSRWLockExclusive(&mut self.lock);
            if !self.nodes.is_null() {
                (*self.nodes).remove(element.handle);
            }
            for c in self.candidates.iter_mut() {
                if c.active && c.handle == element.handle {
                    c.active = false;
                }
            }
            for t in self.targets.iter_mut() {
                if t.active && t.handle == element.handle {
                    removed = Some(*t);
                    *t = TrackedTarget::empty();
                    break;
                }
            }
            self.update_target_counts();
            ReleaseSRWLockExclusive(&mut self.lock);
            if let Some(mut r) = removed {
                r.release_all();
            }
            return;
        }

        let mut flags = 0u8;
        let mut candidate_kind = 0u8;
        let mut diag_frame = false;
        let mut diag_bg = false;
        let mut diag_fill = false;

        if self.host_kind == HOST_EXPLORER {
            if wstr_ends_with_ascii(element.elem_type, b"TaskbarFrame") {
                flags |= FLAG_TASKBAR_FRAME;
                diag_frame = true;
            }
            if wstr_ends_with_ascii(element.elem_type, b"TaskbarBackground") {
                if wstr_contains_ascii(element.name, b"Flyout") {
                    flags |= FLAG_FLYOUT_BG;
                } else {
                    flags |= FLAG_TASKBAR_BG;
                    diag_bg = true;
                }
            }
            if wstr_contains_ascii(element.name, b"Flyout") {
                flags |= FLAG_FLYOUT_BG;
            }
            if wstr_eq_ascii(element.name, b"RootGrid") {
                flags |= FLAG_ROOT_GRID;
            }

            if wstr_eq_ascii(element.name, b"BackgroundFill") {
                diag_fill = true;
                candidate_kind = TARGET_KIND_FILL;
            } else if wstr_eq_ascii(element.name, b"BackgroundStroke")
                || wstr_eq_ascii(element.name, b"ScreenEdgeStroke")
            {
                candidate_kind = TARGET_KIND_STROKE;
            }
        } else if self.host_kind == HOST_START_MENU {
            (flags, candidate_kind) = start_element(element);
        } else if self.host_kind == HOST_SYSTEM_SETTINGS {
            if wstr_ends_with_ascii(element.elem_type, b"RootScrollViewer") {
                flags |= FLAG_ROOT_SCROLL;
            }
            if wstr_ends_with_ascii(element.elem_type, b"ScrollContentPresenter") {
                flags |= FLAG_SCROLL_PRESENTER;
            }

            if wstr_ends_with_ascii(element.elem_type, b".Border") && wstr_len(element.name) == 0 {
                candidate_kind = TARGET_KIND_SHELL_BACKDROP;
            } else if wstr_ends_with_ascii(element.elem_type, b"Page")
                || wstr_eq_ascii(element.name, b"PaneRoot")
                || wstr_eq_ascii(element.name, b"SettingsPageBackground")
                || wstr_eq_ascii(element.name, b"SettingsPageBackground2")
            {
                candidate_kind = TARGET_KIND_SHELL_CLEAR;
            }
        }

        let mut matched: [(u64, u8); MAX_CANDIDATES] = [(0, 0); MAX_CANDIDATES];
        let mut matched_count = 0usize;

        AcquireSRWLockExclusive(&mut self.lock);
        if !self.shared_view.is_null() && self.host_kind == HOST_EXPLORER {
            let s = &*self.shared_view;
            s.diag_total_nodes.fetch_add(1, Ordering::Relaxed);
            if diag_frame { s.diag_frames_seen.fetch_add(1, Ordering::Relaxed); }
            if diag_bg { s.diag_bgs_seen.fetch_add(1, Ordering::Relaxed); }
            if diag_fill { s.diag_fills_seen.fetch_add(1, Ordering::Relaxed); }
        }
        if !self.nodes.is_null() {
            (*self.nodes).insert(element.handle, relation.parent, flags);

            if candidate_kind != 0 {
                let mut already_tracked = false;
                for t in self.targets.iter() {
                    if t.active && t.handle == element.handle {
                        already_tracked = true;
                        break;
                    }
                }
                if already_tracked && matches!(candidate_kind, TARGET_KIND_SHELL_BACKDROP | TARGET_KIND_SHELL_CLEAR) {
                    self.mark_start_layout_locked();
                }
                if !already_tracked {
                    let mut cslot = None;
                    for i in 0..MAX_CANDIDATES {
                        if self.candidates[i].active && self.candidates[i].handle == element.handle {
                            cslot = Some(i);
                            break;
                        }
                        if !self.candidates[i].active && cslot.is_none() {
                            cslot = Some(i);
                        }
                    }
                    if let Some(idx) = cslot {
                        self.candidates[idx] = CandidateEntry {
                            active: true,
                            handle: element.handle,
                            kind: candidate_kind,
                        };
                    }
                }
            }

            for i in 0..MAX_CANDIDATES {
                if !self.candidates[i].active { continue; }
                let chandle = self.candidates[i].handle;
                let ckind = self.candidates[i].kind;

                let direct_parent = match (*self.nodes).get(chandle) {
                    Some((p, _)) => p,
                    None => continue,
                };

                if self.host_kind == HOST_EXPLORER {
                    let mut cur = direct_parent;
                    let mut saw_bg = false;
                    let mut saw_frame = false;
                    let mut saw_flyout = false;
                    for _ in 0..12 {
                        if cur == 0 { break; }
                        if let Some((p, f)) = (*self.nodes).get(cur) {
                            if (f & FLAG_FLYOUT_BG) != 0 { saw_flyout = true; break; }
                            if (f & FLAG_TASKBAR_BG) != 0 { saw_bg = true; }
                            if (f & FLAG_TASKBAR_FRAME) != 0 { saw_frame = true; }
                            if saw_bg && saw_frame { break; }
                            cur = p;
                        } else {
                            break;
                        }
                    }
                    if saw_flyout {
                        self.candidates[i].active = false;
                    } else {
                        let ok = if ckind == TARGET_KIND_FILL { saw_bg } else { saw_bg || saw_frame };
                        if ok && matched_count < MAX_CANDIDATES {
                            self.candidates[i].active = false;
                            matched[matched_count] = (chandle, ckind);
                            matched_count += 1;
                        }
                    }
                } else if self.host_kind == HOST_START_MENU {
                    if let Some(eligible) = (*self.nodes).start_target_matches(ckind, direct_parent) {
                        self.candidates[i].active = false;
                        if eligible && matched_count < MAX_CANDIDATES {
                            matched[matched_count] = (chandle, ckind);
                            matched_count += 1;
                        }
                    }
                } else if self.host_kind == HOST_SYSTEM_SETTINGS {
                    if ckind == TARGET_KIND_SHELL_BACKDROP {
                        // Match ONLY the single root Border whose parent is ScrollContentPresenter under RootScrollViewer!
                        if let Some((gp, pf)) = (*self.nodes).get(direct_parent) {
                            if (pf & FLAG_SCROLL_PRESENTER) != 0 {
                                if let Some((_, gpf)) = (*self.nodes).get(gp) {
                                    if (gpf & FLAG_ROOT_SCROLL) != 0 && matched_count < MAX_CANDIDATES {
                                        self.candidates[i].active = false;
                                        matched[matched_count] = (chandle, ckind);
                                        matched_count += 1;
                                    }
                                }
                            } else {
                                // Unnamed border somewhere deep in page — discard immediately so candidates table stays free!
                                self.candidates[i].active = false;
                            }
                        }
                    } else if ckind == TARGET_KIND_SHELL_CLEAR && direct_parent != 0 && matched_count < MAX_CANDIDATES {
                        self.candidates[i].active = false;
                        matched[matched_count] = (chandle, ckind);
                        matched_count += 1;
                    }
                }
            }
        }
        ReleaseSRWLockExclusive(&mut self.lock);

        if matched_count == 0 {
            return;
        }

        AcquireSRWLockExclusive(&mut self.lock);
        let diag = self.xaml_diag;
        if !diag.is_null() { com_add_ref(diag); }
        ReleaseSRWLockExclusive(&mut self.lock);
        if diag.is_null() {
            return;
        }

        let settings = self.read_shared_settings();
        for m_idx in 0..matched_count {
            let (m_handle, m_kind) = matched[m_idx];
            if !self.promote_matched_target(diag, m_handle, m_kind, settings) {
                AcquireSRWLockExclusive(&mut self.lock);
                for i in 0..MAX_CANDIDATES {
                    if !self.candidates[i].active {
                        self.candidates[i] = CandidateEntry {
                            active: true,
                            handle: m_handle,
                            kind: m_kind,
                        };
                        break;
                    }
                }
                ReleaseSRWLockExclusive(&mut self.lock);
            }
        }
        com_release(diag);
    }

    unsafe fn promote_matched_target(
        &mut self,
        diag: *mut c_void,
        target_handle: u64,
        candidate_kind: u8,
        settings: BackdropSettings,
    ) -> bool {
        let mut inspectable = null_mut();
        let hr = xaml_diag_get_inspectable(diag, target_handle, &mut inspectable);
        if hr < 0 || inspectable.is_null() {
            self.record_hresult(hr);
            return false;
        }

        // Convert to IWeakReference and probe interfaces/dispatcher, then release EVERY strong
        // COM reference to the XAML element immediately so detached ControlTemplates can tear down.
        let weak_ref = get_weak_reference(inspectable);
        let ui = com_query_interface(inspectable, &IID_IUIELEMENT);
        let is_ui = !ui.is_null();
        let dep = com_query_interface(inspectable, &IID_IDEPENDENCYOBJECT);
        let (brush_iface_kind, brush_iface) = query_brush_iface_for_candidate(inspectable, candidate_kind);
        let mut disp = null_mut();
        if !dep.is_null() {
            let _ = dep_get_dispatcher(dep, &mut disp);
        }
        if !brush_iface.is_null() { com_release(brush_iface); }
        if !dep.is_null() { com_release(dep); }
        if !ui.is_null() { com_release(ui); }
        com_release(inspectable);

        if !is_ui || weak_ref.is_null() {
            if !disp.is_null() { com_release(disp); }
            if !weak_ref.is_null() { com_release(weak_ref); }
            return false;
        }

        let mut inserted = false;
        let mut old_entry: Option<TrackedTarget> = None;

        AcquireSRWLockExclusive(&mut self.lock);
        let mut slot = None;
        for i in 0..MAX_TARGETS {
            if self.shutting_down.load(Ordering::Acquire) != 0 { break; }
            if self.targets[i].active && self.targets[i].handle == target_handle {
                old_entry = Some(self.targets[i]);
                slot = Some(i);
                break;
            }
            if !self.targets[i].active && slot.is_none() {
                slot = Some(i);
            }
        }
        if let Some(idx) = slot {
            self.targets[idx] = TrackedTarget {
                active: true,
                handle: target_handle,
                kind: candidate_kind,
                brush_iface_kind,
                weak_ref,
                dispatcher: disp,
                original_fill: null_mut(),
                applied_brush: null_mut(),
                original_stroke: null_mut(),
                applied_stroke: null_mut(),
                had_local_fill: false,
                fill_overridden: false,
                had_local_stroke: false,
                stroke_overridden: false,
                opacity_overridden: false,
                applied_mode: 0,
                applied_transparency: 0,
                applied_tint: 0,
                applied_border_argb: 0,
                start_refresh: 0,
                verified: false,
            };
            inserted = true;
            self.update_target_counts();
        }
        ReleaseSRWLockExclusive(&mut self.lock);

        if let Some(mut old) = old_entry {
            old.release_all();
        }

        if !inserted {
            if !disp.is_null() { com_release(disp); }
            com_release(weak_ref);
            return false;
        }

        // Never mutate XAML brushes synchronously inside OnVisualTreeChange (which runs
        // inside Windows.UI.Xaml.dll's AdviseVisualTreeChange / tree-mutation walk and can
        // trigger 0xc000027b E_UNEXPECTED FailFast). Schedule async apply on the worker thread.
        if self.standby.load(Ordering::Acquire) == 0 && self.host_xaml_enabled(settings) {
            if self.host_kind == HOST_START_MENU {
                self.start_layout_dirty.swap(1, Ordering::AcqRel);
            }
            self.pending_apply.store(1, Ordering::Release);
            AcquireSRWLockShared(&mut self.lock);
            if !self.update_event.is_null() {
                SetEvent(self.update_event);
            }
            ReleaseSRWLockShared(&mut self.lock);
        }
        true
    }
}

// ============================================================================
// Worker Thread
// ============================================================================

// Keep follow-up work bounded. First layout and the opening animation can
// both replace brushes, even without any change in the setting values.
#[derive(Default)]
struct StartRefresh {
    revision: u32,
    next_at: u64,
    final_check: bool,
}

impl StartRefresh {
    fn poll(&mut self, now: u64, enabled: bool, revision: u32, changed: bool, layout: bool) -> bool {
        let activated = self.revision != revision;
        self.revision = revision;
        if !enabled {
            self.next_at = 0;
            return false;
        }
        if activated || changed || layout {
            self.next_at = now + 165;
            self.final_check = false;
            return activated || changed;
        }
        if self.next_at != 0 && now >= self.next_at {
            self.next_at = if self.final_check { 0 } else { now + 600 };
            self.final_check = true;
            return true;
        }
        false
    }

    fn wait(&self, now: u64, default_wait: u32) -> u32 {
        if self.next_at == 0 { default_wait }
        else { self.next_at.saturating_sub(now).min(default_wait as u64) as u32 }
    }
}

extern "system" fn worker_thread_proc(param: *mut c_void) -> u32 {
    unsafe {
        let engine = param as *mut TapEngine;
        let module_pin = (*engine).module_pin;
        (*engine).module_pin = null_mut();
        let co_hr = if let Some(co_init) = (*engine).api.co_init {
            co_init(null_mut(), 0)
        } else {
            -1
        };

        let is_resident_explorer = (*engine).host_kind == HOST_EXPLORER && (*engine).is_real_explorer_exe;

        // Process-scoped handoff across TapSite instances and across DLL rebuild hashes.
        // On Windows 11 24H2 explorer.exe, calling AdviseVisualTreeChange a second time in
        // the same process triggers a Microsoft fail-fast in Windows.UI.Xaml.dll!GiveRootsToCallback
        // -> Diagnostics::GetRuntimeElement (0xc000027b / E_UNEXPECTED) on twinui.pcshell.dll.
        // For HOST_EXPLORER we therefore attach and advise ONCE for the lifetime of explorer.exe,
        // restoring native appearance and sleeping on Local\TS.TapWake.<pid> whenever the host
        // exits, and any subsequent launch simply wakes the resident tap without re-advising.
        let self_pid = GetCurrentProcessId();
        let mut mtx_name = [0u16; 64];
        let mut stop_name = [0u16; 64];
        let mut wake_name = [0u16; 64];
        let proc_mtx = CreateMutexW(null_mut(), 0, format_pid_object_name(b"Local\\TS.TapMtx.", self_pid, &mut mtx_name));
        let proc_stop = if is_resident_explorer {
            null_mut()
        } else {
            CreateEventW(null_mut(), 1, 0, format_pid_object_name(b"Local\\TS.TapStop.", self_pid, &mut stop_name))
        };
        let mut wake_event: *mut c_void = null_mut();
        let mut owns_proc_mtx = false;
        if !proc_mtx.is_null() {
            if is_resident_explorer {
                let w = WaitForSingleObject(proc_mtx, 0);
                if w == WAIT_OBJECT_0 || w == WAIT_ABANDONED {
                    owns_proc_mtx = true;
                    wake_event = CreateEventW(
                        null_mut(),
                        0, // auto-reset so a wake signaled right before standby is never lost
                        0,
                        format_pid_object_name(b"Local\\TS.TapWake.", self_pid, &mut wake_name),
                    );
                } else {
                    // Another resident tap already owns this explorer.exe: wake it and exit
                    // without calling AdviseVisualTreeChange a second time.
                    let existing_wake = OpenEventW(
                        EVENT_MODIFY_STATE,
                        0,
                        format_pid_object_name(b"Local\\TS.TapWake.", self_pid, &mut wake_name),
                    );
                    if !existing_wake.is_null() {
                        SetEvent(existing_wake);
                        CloseHandle(existing_wake);
                    }
                }
            } else {
                for _ in 0..35 {
                    if !proc_stop.is_null() { SetEvent(proc_stop); }
                    let w = WaitForSingleObject(proc_mtx, 100);
                    if w == WAIT_OBJECT_0 || w == WAIT_ABANDONED {
                        owns_proc_mtx = true;
                        break;
                    }
                    if (*engine).shutting_down.load(Ordering::Acquire) != 0
                        || ACTIVE_GENERATION.load(Ordering::Acquire) != (*engine).generation
                    {
                        break;
                    }
                }
                if owns_proc_mtx && !proc_stop.is_null() {
                    ResetEvent(proc_stop);
                }
            }
        } else {
            owns_proc_mtx = true;
        }

        let mut advised = false;
        AcquireSRWLockExclusive(&mut (*engine).lock);
        let vts_init = (*engine).vts;
        let watcher_init = (*engine).watcher as *mut c_void;
        if !vts_init.is_null() { com_add_ref(vts_init); }
        if !watcher_init.is_null() { com_add_ref(watcher_init); }
        ReleaseSRWLockExclusive(&mut (*engine).lock);

        // A separate folder process has no taskbar tree. Only its Win32 panes
        // need updates, so don't subscribe to unrelated XAML changes.
        // SystemSettings must ALSO never call AdviseVisualTreeChange: Windows.UI.Xaml's
        // Diagnostics::RuntimeObjectCache pins every visual tree element strongly while
        // advised, breaking SplitView::ApplyTemplate (PaneRoot) with E_INVALIDARG (0xc000027b).
        if !owns_proc_mtx {
            (*engine).shutting_down.store(1, Ordering::Release);
        } else if (*engine).host_kind == HOST_FOLDERS {
            (*engine).write_host_state(TAP_STATE_APPLIED);
        } else if (*engine).host_kind == HOST_SYSTEM_SETTINGS {
            if (*engine).init_settings_dispatcher() {
                (*engine).write_host_state(TAP_STATE_WATCHING);
            }
        } else if should_advise_visual_tree((*engine).host_kind) && !vts_init.is_null() && !watcher_init.is_null() {
            // Always mark `advised = true` so non-resident shutdown unconditionally calls
            // vts_unadvise() even if Windows 11 24H2 returns partial E_UNEXPECTED (0x8000FFFF).
            advised = true;
            let hr = vts_advise(vts_init, watcher_init);
            (*engine).record_hresult(hr);
            AcquireSRWLockShared(&mut (*engine).lock);
            if !(*engine).shared_view.is_null() && (*engine).host_kind == HOST_EXPLORER {
                (*(*engine).shared_view).diag_advise_hr.store(hr, Ordering::Release);
            }
            ReleaseSRWLockShared(&mut (*engine).lock);
            if hr >= 0 || (*engine).locked_target_count() > 0 {
                (*engine).write_host_state(TAP_STATE_WATCHING);
            }
        }
        if !watcher_init.is_null() { com_release(watcher_init); }
        if !vts_init.is_null() { com_release(vts_init); }

        let is_start = (*engine).host_kind == HOST_START_MENU;
        let is_settings = (*engine).host_kind == HOST_SYSTEM_SETTINGS;
        let mut start_refresh = StartRefresh::default();
        let mut shell_wake = false;
        let mut last_seq = 0u32;
        let mut last_settings = BackdropSettings::default_native();
        let mut host_proc: *mut c_void = null_mut();
        let mut watched_host_pid = 0u32;
        let mut last_heartbeat = 0u32;
        let mut last_heartbeat_at = GetTickCount64();

        'session: loop {
            while (*engine).shutting_down.load(Ordering::Acquire) == 0
                && (is_resident_explorer || ACTIVE_GENERATION.load(Ordering::Acquire) == (*engine).generation)
            {
                (*engine).open_shared_ipc();

                if !(*engine).shared_view.is_null() {
                    let s = &*(*engine).shared_view;
                    let hpid = s.host_pid.load(Ordering::Acquire);
                    if hpid != 0 && hpid != watched_host_pid {
                        if !host_proc.is_null() {
                            CloseHandle(host_proc);
                        }
                        host_proc = OpenProcess(SYNCHRONIZE, 0, hpid);
                        watched_host_pid = hpid;
                        last_heartbeat = s.host_heartbeat.load(Ordering::Acquire);
                        last_heartbeat_at = GetTickCount64();
                    }

                    // All exits share the restoration pass below.
                    if s.shutdown.load(Ordering::Acquire) != 0 { break; }

                    let seq = s.command_seq.load(Ordering::Acquire);
                    let pending_apply = (*engine).pending_apply.swap(0, Ordering::AcqRel) != 0;
                    if is_start {
                        let changed = seq != last_seq;
                        let settings = if changed || pending_apply { (*engine).read_shared_settings() } else { last_settings };
                        let layout = (*engine).start_layout_dirty.swap(0, Ordering::AcqRel) != 0 || pending_apply;
                        let refresh = changed && (last_seq == 0 || settings == last_settings || !settings.same_start(&last_settings));
                        let apply = start_refresh.poll(GetTickCount64(), settings.shell_start_enabled,
                            s.start_refresh.load(Ordering::Acquire), refresh, layout) || (pending_apply && settings.shell_start_enabled);
                        if apply || (!settings.shell_start_enabled && last_settings.shell_start_enabled) {
                            TapEngine::dispatch_apply_all(engine, settings, 300);
                            (*engine).locked_target_count();
                        }
                        last_settings = settings;
                        last_seq = seq;
                    } else if seq != last_seq || pending_apply {
                        let settings = (*engine).read_shared_settings();
                        if is_settings {
                            let _ = (*engine).init_settings_dispatcher();
                        }
                        // Only wake this host's XAML dispatcher when settings affecting it changed,
                        // a new target arrived asynchronously, or on explicit reapplication.
                        let should_dispatch = match (*engine).host_kind {
                            HOST_FOLDERS => false,
                            HOST_EXPLORER => pending_apply || last_seq == 0 || settings == last_settings || !settings.same_taskbar(&last_settings),
                            HOST_SYSTEM_SETTINGS => pending_apply || last_seq == 0 || settings == last_settings || !settings.same_settings(&last_settings),
                            _ => false,
                        };
                        if should_dispatch {
                            TapEngine::dispatch_apply_all(engine, settings, 300);
                        }
                        last_settings = settings;
                        if (*engine).is_real_explorer_exe && !(*engine).explorer_mgr.is_null() {
                            let n_cab = (*(*engine).explorer_mgr).sync_cabinets(settings, shell_wake);
                            (*engine).publish_folders(n_cab);
                        }
                        last_seq = seq;
                        if (*engine).host_kind == HOST_EXPLORER {
                            s.applied_seq.store(seq, Ordering::Release);
                        }
                        if (*engine).locked_target_count() > 0 {
                            (*engine).write_host_state(TAP_STATE_APPLIED);
                        }
                    } else if (*engine).is_real_explorer_exe && last_settings.shell_explorer_enabled
                        && !(*engine).explorer_mgr.is_null()
                    {
                        // A new folder can wake us without changing the settings sequence.
                        let count = (*(*engine).explorer_mgr).sync_cabinets(last_settings, shell_wake);
                        (*engine).publish_folders(count);
                    }
                }

                let mut handles: [*mut c_void; 4] = [null_mut(); 4];
                let mut count = 0u32;
                let mut proc_stop_idx = 99u32;
                let mut host_idx = 99u32;

                if !(*engine).stop_event.is_null() {
                    handles[count as usize] = (*engine).stop_event;
                    count += 1;
                }
                if !proc_stop.is_null() {
                    proc_stop_idx = count;
                    handles[count as usize] = proc_stop;
                    count += 1;
                }
                if !(*engine).update_event.is_null() {
                    handles[count as usize] = (*engine).update_event;
                    count += 1;
                }
                if !host_proc.is_null() {
                    host_idx = count;
                    handles[count as usize] = host_proc;
                    count += 1;
                }

                if count == 0 {
                    Sleep(150);
                    continue;
                }

                // Sleep indefinitely in Explorer when no periodic cabinet polling or pending watch is needed;
                // SystemSettings uses lightweight periodic VisualTreeHelper sync (350ms) so newly navigated
                // pages and recreated SplitView PaneRoots are styled without AdviseVisualTreeChange.
                let wait_ms = if is_settings && last_settings.shell_settings_enabled {
                    350
                } else if !host_proc.is_null() {
                    if (*engine).is_real_explorer_exe && last_settings.shell_explorer_enabled {
                        750
                    } else if !is_start && (*engine).read_host_state() == TAP_STATE_WATCHING {
                        500
                    } else {
                        0xFFFFFFFF
                    }
                } else {
                    1000
                };

                let wait_ms = if is_start {
                    start_refresh.wait(GetTickCount64(), wait_ms)
                } else if (*engine).is_real_explorer_exe && !(*engine).explorer_mgr.is_null() {
                    let next = (*(*engine).explorer_mgr).next_refresh;
                    if next == 0 { wait_ms } else { next.saturating_sub(GetTickCount64()).min(wait_ms as u64) as u32 }
                } else {
                    wait_ms
                };
                let wait = WaitForMultipleObjects(count, handles.as_ptr(), 0, wait_ms);
                if wait == WAIT_OBJECT_0 && !(*engine).stop_event.is_null() {
                    break;
                }
                if proc_stop_idx < 4 && wait == WAIT_OBJECT_0 + proc_stop_idx {
                    break;
                }
                if host_idx < 4 && wait == WAIT_OBJECT_0 + host_idx {
                    CloseHandle(host_proc);
                    host_proc = null_mut();
                    break;
                }
                shell_wake = wait != WAIT_TIMEOUT;
                if wait == WAIT_TIMEOUT {
                    if !(*engine).shared_view.is_null() {
                        let s = &*(*engine).shared_view;

                        // AppContainer crash auto-restore when OpenProcess(SYNCHRONIZE) isn't permitted
                        if host_proc.is_null() && watched_host_pid != 0 {
                            let hb = s.host_heartbeat.load(Ordering::Acquire);
                            let now = GetTickCount64();
                            if hb != 0 {
                                if hb == last_heartbeat {
                                    if now.saturating_sub(last_heartbeat_at) >= 7000 {
                                        break; // Host process died without setting shutdown
                                    }
                                } else {
                                    last_heartbeat = hb;
                                    last_heartbeat_at = now;
                                }
                            }
                        }

                        let settings = (*engine).read_shared_settings();
                        let seq = s.command_seq.load(Ordering::Acquire);
                        if is_settings && seq == last_seq && settings.shell_settings_enabled {
                            if (*engine).init_settings_dispatcher() {
                                TapEngine::dispatch_apply_all(engine, settings, 250);
                                if (*engine).locked_target_count() > 0 {
                                    (*engine).write_host_state(TAP_STATE_APPLIED);
                                }
                            }
                        } else if !is_start && seq == last_seq
                            && (*engine).host_xaml_enabled(settings)
                            && (*engine).read_host_state() == TAP_STATE_WATCHING
                            && (*engine).locked_target_count() > 0
                        {
                            TapEngine::dispatch_apply_all(engine, settings, 250);
                            (*engine).write_host_state(TAP_STATE_APPLIED);
                        }
                    }
                }
            }

            if !owns_proc_mtx {
                break 'session;
            }

            // Restore native appearance before entering standby or shutting down.
            (*engine).standby.store(1, Ordering::Release);
            let is_current_gen = is_resident_explorer || ACTIVE_GENERATION.load(Ordering::Acquire) == (*engine).generation;
            if !is_resident_explorer {
                (*engine).shutting_down.store(1, Ordering::Release);
                if is_current_gen {
                    (*engine).write_host_state(TAP_STATE_SHUTTING_DOWN);
                }
            }

            let native = BackdropSettings::default_native();
            TapEngine::dispatch_apply_all(engine, native, 1500);

            if (*engine).is_real_explorer_exe && !(*engine).explorer_mgr.is_null() {
                (*(*engine).explorer_mgr).restore_all_cabinets(true);
                if is_current_gen {
                    (*engine).publish_folders(0);
                }
            }

            if is_current_gen {
                (*engine).write_host_pid_and_state(0, TAP_STATE_NONE);
            }

            if !host_proc.is_null() {
                CloseHandle(host_proc);
                host_proc = null_mut();
            }
            watched_host_pid = 0;
            last_seq = 0;
            last_settings = BackdropSettings::default_native();
            shell_wake = false;

            if is_resident_explorer && (*engine).shutting_down.load(Ordering::Acquire) == 0 && !wake_event.is_null() {
                // Release all kernel handles to the exited Taskbar Studio session and sleep
                // at 0% CPU until a future launch signals Local\TS.TapWake.<pid>.
                (*engine).close_shared_ipc();
                loop {
                    let mut wait_handles: [*mut c_void; 2] = [wake_event, null_mut()];
                    let mut wcnt = 1u32;
                    if !(*engine).stop_event.is_null() {
                        wait_handles[1] = (*engine).stop_event;
                        wcnt = 2;
                    }
                    let w = WaitForMultipleObjects(wcnt, wait_handles.as_ptr(), 0, 0xFFFFFFFF);
                    if w != WAIT_OBJECT_0 || (*engine).shutting_down.load(Ordering::Acquire) != 0 {
                        break 'session;
                    }

                    let mut resumed = false;
                    for _ in 0..20 {
                        if (*engine).shutting_down.load(Ordering::Acquire) != 0 {
                            break 'session;
                        }
                        (*engine).open_shared_ipc();
                        AcquireSRWLockShared(&mut (*engine).lock);
                        let active_ipc = !(*engine).shared_view.is_null()
                            && (*(*engine).shared_view).shutdown.load(Ordering::Acquire) == 0
                            && (*(*engine).shared_view).host_pid.load(Ordering::Acquire) != 0;
                        ReleaseSRWLockShared(&mut (*engine).lock);
                        if active_ipc {
                            resumed = true;
                            break;
                        }
                        (*engine).close_shared_ipc();
                        Sleep(25);
                    }
                    if resumed {
                        (*engine).standby.store(0, Ordering::Release);
                        let target_cnt = (*engine).locked_target_count();
                        (*engine).write_host_pid_and_state(
                            self_pid,
                            if target_cnt > 0 { TAP_STATE_APPLIED } else { TAP_STATE_WATCHING },
                        );
                        (*engine).pending_apply.store(1, Ordering::Release);
                        continue 'session;
                    }
                }
            }

            break 'session;
        }

        // Final teardown sequence (non-resident hosts, or if explorer.exe stopped us).
        (*engine).shutting_down.store(1, Ordering::Release);
        AcquireSRWLockExclusive(&mut (*engine).lock);
        let vts_end = (*engine).vts; (*engine).vts = null_mut();
        let watcher_end = (*engine).watcher; (*engine).watcher = null_mut();
        let diag_end = (*engine).xaml_diag; (*engine).xaml_diag = null_mut();
        let sdisp_end = (*engine).settings_dispatcher; (*engine).settings_dispatcher = null_mut();
        let site_end = (*engine).site; (*engine).site = null_mut();
        if !(*engine).nodes.is_null() {
            (*(*engine).nodes).clear();
        }
        if is_resident_explorer || ACTIVE_GENERATION.load(Ordering::Acquire) == (*engine).generation {
            (*engine).update_target_counts();
        }
        ReleaseSRWLockExclusive(&mut (*engine).lock);

        if advised && !vts_end.is_null() && !watcher_end.is_null() {
            let _ = vts_unadvise(vts_end, watcher_end as *mut c_void);
        }
        if !watcher_end.is_null() { com_release(watcher_end as *mut c_void); }
        if !vts_end.is_null() { com_release(vts_end); }
        if !diag_end.is_null() { com_release(diag_end); }
        if !sdisp_end.is_null() { com_release(sdisp_end); }
        if !site_end.is_null() { com_release(site_end); }

        if !wake_event.is_null() { CloseHandle(wake_event); }
        if owns_proc_mtx && !proc_mtx.is_null() {
            ReleaseMutex(proc_mtx);
        }
        if !proc_mtx.is_null() { CloseHandle(proc_mtx); }
        if !proc_stop.is_null() { CloseHandle(proc_stop); }

        if !host_proc.is_null() {
            CloseHandle(host_proc);
        }

        if co_hr >= 0 {
            if let Some(co_uninit) = (*engine).api.co_uninit {
                co_uninit();
            }
        }

        TapEngine::release(engine);

        // Wait briefly for any in-flight UI callback/watcher/hook to drain before unloading.
        // Never unmap the DLL if Explorer still holds an active COM callback or hook frame.
        for _ in 0..50 {
            if ACTIVE_CALLBACKS.load(Ordering::Acquire) == 0 && IN_HOOK_CALLS.load(Ordering::Acquire) == 0 {
                break;
            }
            Sleep(5);
        }
        let remaining_workers = ACTIVE_WORKERS.fetch_sub(1, Ordering::AcqRel).saturating_sub(1);
        let safe_to_unload = !module_pin.is_null()
            && remaining_workers == 0
            && ACTIVE_CALLBACKS.load(Ordering::Acquire) == 0
            && IN_HOOK_CALLS.load(Ordering::Acquire) == 0
            && ACTIVE_OBJECTS.load(Ordering::Acquire) == 0;
        if safe_to_unload {
            FreeLibraryAndExitThread(module_pin, 0);
        }
        0
    }
}

// ============================================================================
// COM Object 1: DispatchCallback (DispatchedHandler + IAgileObject)
// ============================================================================

#[repr(C)]
struct DispatchedHandlerVtbl {
    query_interface: unsafe extern "system" fn(*mut DispatchCallback, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut DispatchCallback) -> u32,
    release: unsafe extern "system" fn(*mut DispatchCallback) -> u32,
    invoke: unsafe extern "system" fn(*mut DispatchCallback) -> i32,
}

#[repr(C)]
struct DispatchCallback {
    vtbl: *const DispatchedHandlerVtbl,
    ref_count: AtomicU32,
    engine: *mut TapEngine,
    dispatcher: *mut c_void,
    settings: BackdropSettings,
    done_event: *mut c_void,
}

static DISPATCH_CALLBACK_VTBL: DispatchedHandlerVtbl = DispatchedHandlerVtbl {
    query_interface: dc_qi,
    add_ref: dc_add_ref,
    release: dc_release,
    invoke: dc_invoke,
};

impl DispatchCallback {
    unsafe fn create(
        engine: *mut TapEngine,
        dispatcher: *mut c_void,
        settings: BackdropSettings,
        with_event: bool,
    ) -> *mut Self {
        let obj = alloc_zeroed::<Self>();
        if obj.is_null() { return null_mut(); }
        (*obj).vtbl = &DISPATCH_CALLBACK_VTBL;
        (*obj).ref_count = AtomicU32::new(1);
        ACTIVE_CALLBACKS.fetch_add(1, Ordering::AcqRel);
        TapEngine::add_ref(engine);
        (*obj).engine = engine;
        com_add_ref(dispatcher);
        (*obj).dispatcher = dispatcher;
        (*obj).settings = settings;
        (*obj).done_event = if with_event { CreateEventW(null_mut(), 1, 0, null()) } else { null_mut() };
        obj
    }
}

unsafe extern "system" fn dc_qi(this: *mut DispatchCallback, riid: *const GUID, ppv: *mut *mut c_void) -> i32 {
    if ppv.is_null() || riid.is_null() { return E_POINTER; }
    let iid = &*riid;
    if *iid == IID_IUNKNOWN || *iid == IID_DISPATCHEDHANDLER || *iid == IID_IAGILEOBJECT {
        dc_add_ref(this);
        *ppv = this as *mut c_void;
        return S_OK;
    }
    *ppv = null_mut();
    E_NOINTERFACE
}

unsafe extern "system" fn dc_add_ref(this: *mut DispatchCallback) -> u32 {
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn dc_release(this: *mut DispatchCallback) -> u32 {
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        if !(*this).done_event.is_null() { CloseHandle((*this).done_event); }
        if !(*this).dispatcher.is_null() { com_release((*this).dispatcher); }
        if !(*this).engine.is_null() { TapEngine::release((*this).engine); }
        free_mem(this);
        ACTIVE_CALLBACKS.fetch_sub(1, Ordering::AcqRel);
        return 0;
    }
    prev - 1
}

unsafe extern "system" fn dc_invoke(this: *mut DispatchCallback) -> i32 {
    if !(*this).engine.is_null() {
        (*(*this).engine).apply_all_on_this_dispatcher((*this).dispatcher, (*this).settings);
    }
    if !(*this).done_event.is_null() {
        SetEvent((*this).done_event);
    }
    S_OK
}

// ============================================================================
// COM Object 2: VisualTreeWatcher (IVisualTreeServiceCallback2 + IAgileObject)
// ============================================================================

#[repr(C)]
struct VisualTreeServiceCallback2Vtbl {
    query_interface: unsafe extern "system" fn(*mut VisualTreeWatcher, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut VisualTreeWatcher) -> u32,
    release: unsafe extern "system" fn(*mut VisualTreeWatcher) -> u32,
    on_visual_tree_change: unsafe extern "system" fn(
        *mut VisualTreeWatcher,
        *const ParentChildRelation,
        *const VisualElement,
        u32,
    ) -> i32,
    on_element_state_changed: unsafe extern "system" fn(
        *mut VisualTreeWatcher,
        u64,
        u32,
        *const u16,
    ) -> i32,
}

#[repr(C)]
struct VisualTreeWatcher {
    vtbl: *const VisualTreeServiceCallback2Vtbl,
    ref_count: AtomicU32,
    engine: *mut TapEngine,
}

static WATCHER_VTBL: VisualTreeServiceCallback2Vtbl = VisualTreeServiceCallback2Vtbl {
    query_interface: vtw_qi,
    add_ref: vtw_add_ref,
    release: vtw_release,
    on_visual_tree_change: vtw_on_change,
    on_element_state_changed: vtw_on_state_changed,
};

impl VisualTreeWatcher {
    unsafe fn create(engine: *mut TapEngine) -> *mut Self {
        let obj = alloc_zeroed::<Self>();
        if obj.is_null() { return null_mut(); }
        (*obj).vtbl = &WATCHER_VTBL;
        (*obj).ref_count = AtomicU32::new(1);
        ACTIVE_CALLBACKS.fetch_add(1, Ordering::AcqRel);
        if !engine.is_null() { TapEngine::add_ref(engine); }
        (*obj).engine = engine;
        obj
    }
}

unsafe extern "system" fn vtw_qi(this: *mut VisualTreeWatcher, riid: *const GUID, ppv: *mut *mut c_void) -> i32 {
    if ppv.is_null() || riid.is_null() { return E_POINTER; }
    let iid = &*riid;
    if *iid == IID_IUNKNOWN
        || *iid == IID_IVISUALTREESERVICECALLBACK
        || *iid == IID_IVISUALTREESERVICECALLBACK2
        || *iid == IID_IAGILEOBJECT
    {
        vtw_add_ref(this);
        *ppv = this as *mut c_void;
        return S_OK;
    }
    *ppv = null_mut();
    E_NOINTERFACE
}

unsafe extern "system" fn vtw_add_ref(this: *mut VisualTreeWatcher) -> u32 {
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn vtw_release(this: *mut VisualTreeWatcher) -> u32 {
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let eng = (*this).engine;
        (*this).engine = null_mut();
        if !eng.is_null() { TapEngine::release(eng); }
        free_mem(this);
        ACTIVE_CALLBACKS.fetch_sub(1, Ordering::AcqRel);
        return 0;
    }
    prev - 1
}

unsafe extern "system" fn vtw_on_change(
    this: *mut VisualTreeWatcher,
    relation: *const ParentChildRelation,
    element: *const VisualElement,
    mutation: u32,
) -> i32 {
    if !(*this).engine.is_null() && !relation.is_null() && !element.is_null() {
        (*(*this).engine).on_visual_tree_change(&*relation, &*element, mutation);
    }
    S_OK
}

unsafe extern "system" fn vtw_on_state_changed(
    _this: *mut VisualTreeWatcher,
    _element: u64,
    _state: u32,
    _context: *const u16,
) -> i32 {
    S_OK
}

// ============================================================================
// COM Object 3: TapSite (IObjectWithSite + IAgileObject)
// ============================================================================

#[repr(C)]
struct ObjectWithSiteVtbl {
    query_interface: unsafe extern "system" fn(*mut TapSite, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut TapSite) -> u32,
    release: unsafe extern "system" fn(*mut TapSite) -> u32,
    set_site: unsafe extern "system" fn(*mut TapSite, *mut c_void) -> i32,
    get_site: unsafe extern "system" fn(*mut TapSite, *const GUID, *mut *mut c_void) -> i32,
}

#[repr(C)]
struct TapSite {
    vtbl: *const ObjectWithSiteVtbl,
    ref_count: AtomicU32,
    lock: SRWLOCK,
    site: *mut c_void,
    engine: *mut TapEngine,
}

static TAP_SITE_VTBL: ObjectWithSiteVtbl = ObjectWithSiteVtbl {
    query_interface: site_qi,
    add_ref: site_add_ref,
    release: site_release,
    set_site: site_set_site,
    get_site: site_get_site,
};

static ACTIVE_OBJECTS: AtomicU32 = AtomicU32::new(0);

impl TapSite {
    unsafe fn create() -> *mut Self {
        let obj = alloc_zeroed::<Self>();
        if obj.is_null() { return null_mut(); }
        (*obj).vtbl = &TAP_SITE_VTBL;
        (*obj).ref_count = AtomicU32::new(1);
        ACTIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
        obj
    }
}

unsafe extern "system" fn site_qi(this: *mut TapSite, riid: *const GUID, ppv: *mut *mut c_void) -> i32 {
    if ppv.is_null() || riid.is_null() { return E_POINTER; }
    let iid = &*riid;
    if *iid == IID_IUNKNOWN || *iid == IID_IOBJECTWITHSITE || *iid == IID_IAGILEOBJECT {
        site_add_ref(this);
        *ppv = this as *mut c_void;
        return S_OK;
    }
    *ppv = null_mut();
    E_NOINTERFACE
}

unsafe extern "system" fn site_add_ref(this: *mut TapSite) -> u32 {
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn site_release(this: *mut TapSite) -> u32 {
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        AcquireSRWLockExclusive(&mut (*this).lock);
        let old_site = (*this).site;
        let old_engine = (*this).engine;
        (*this).site = null_mut();
        (*this).engine = null_mut();
        ReleaseSRWLockExclusive(&mut (*this).lock);
        if !old_engine.is_null() { TapEngine::release(old_engine); }
        if !old_site.is_null() { com_release(old_site); }
        free_mem(this);
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::Relaxed);
        return 0;
    }
    prev - 1
}

unsafe extern "system" fn site_set_site(this: *mut TapSite, punk_site: *mut c_void) -> i32 {
    AcquireSRWLockExclusive(&mut (*this).lock);
    let old_site = (*this).site;
    let old_engine = (*this).engine;
    (*this).site = null_mut();
    (*this).engine = null_mut();
    ReleaseSRWLockExclusive(&mut (*this).lock);

    if punk_site.is_null() {
        if !old_engine.is_null() {
            (*old_engine).request_stop();
            TapEngine::release(old_engine);
        }
        if !old_site.is_null() { com_release(old_site); }
        return S_OK;
    }

    if !old_engine.is_null() {
        (*old_engine).request_stop();
        TapEngine::release(old_engine);
    }
    if !old_site.is_null() {
        com_release(old_site);
    }

    // If a resident Explorer tap is already attached in this process, wake it instead of
    // spawning a second engine or calling AdviseVisualTreeChange a second time.
    let (detected_host, is_real_exp) = detect_process_host();
    if detected_host == HOST_EXPLORER && is_real_exp {
        let mut wake_name = [0u16; 64];
        let existing_wake = OpenEventW(
            EVENT_MODIFY_STATE,
            0,
            format_pid_object_name(b"Local\\TS.TapWake.", GetCurrentProcessId(), &mut wake_name),
        );
        if !existing_wake.is_null() {
            SetEvent(existing_wake);
            CloseHandle(existing_wake);
            return S_OK;
        }
    }

    let gen = ACTIVE_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let engine = TapEngine::create(punk_site, gen);
    if engine.is_null() {
        return E_OUTOFMEMORY;
    }

    if !TapEngine::start_worker(engine) {
        TapEngine::release(engine);
        return E_FAIL;
    }

    // For SystemSettings, do NOT retain punk_site on TapSite so XamlDiagnostics::Launch
    // drops XamlDiagnostics to refcount 0 on return, running ~XamlDiagnostics() and clearing
    // RuntimeEnabledFeatureDetector::SetFeatureOverride(5, false). The worker thread retains
    // its own TapEngine refcount and DLL module pin independently.
    if detected_host != HOST_SYSTEM_SETTINGS {
        com_add_ref(punk_site);
        AcquireSRWLockExclusive(&mut (*this).lock);
        (*this).site = punk_site;
        (*this).engine = engine;
        ReleaseSRWLockExclusive(&mut (*this).lock);
    } else {
        TapEngine::release(engine);
    }

    S_OK
}

unsafe extern "system" fn site_get_site(this: *mut TapSite, riid: *const GUID, ppv: *mut *mut c_void) -> i32 {
    if ppv.is_null() || riid.is_null() { return E_POINTER; }
    *ppv = null_mut();
    AcquireSRWLockExclusive(&mut (*this).lock);
    let s = (*this).site;
    if !s.is_null() { com_add_ref(s); }
    ReleaseSRWLockExclusive(&mut (*this).lock);
    if s.is_null() { return E_FAIL; }
    let out = com_query_interface(s, &*riid);
    com_release(s);
    if out.is_null() { return E_NOINTERFACE; }
    *ppv = out;
    S_OK
}

// ============================================================================
// COM Object 4: TapClassFactory (IClassFactory)
// ============================================================================

#[repr(C)]
struct ClassFactoryVtbl {
    query_interface: unsafe extern "system" fn(*mut TapClassFactory, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut TapClassFactory) -> u32,
    release: unsafe extern "system" fn(*mut TapClassFactory) -> u32,
    create_instance: unsafe extern "system" fn(*mut TapClassFactory, *mut c_void, *const GUID, *mut *mut c_void) -> i32,
    lock_server: unsafe extern "system" fn(*mut TapClassFactory, i32) -> i32,
}

#[repr(C)]
struct TapClassFactory {
    vtbl: *const ClassFactoryVtbl,
}

static CLASS_FACTORY_VTBL: ClassFactoryVtbl = ClassFactoryVtbl {
    query_interface: cf_qi,
    add_ref: cf_add_ref,
    release: cf_release,
    create_instance: cf_create_instance,
    lock_server: cf_lock_server,
};

static mut CLASS_FACTORY_INSTANCE: TapClassFactory = TapClassFactory {
    vtbl: &CLASS_FACTORY_VTBL,
};

unsafe extern "system" fn cf_qi(this: *mut TapClassFactory, riid: *const GUID, ppv: *mut *mut c_void) -> i32 {
    if ppv.is_null() || riid.is_null() { return E_POINTER; }
    let iid = &*riid;
    if *iid == IID_IUNKNOWN || *iid == IID_ICLASSFACTORY || *iid == IID_IAGILEOBJECT {
        *ppv = this as *mut c_void;
        return S_OK;
    }
    *ppv = null_mut();
    E_NOINTERFACE
}

unsafe extern "system" fn cf_add_ref(_this: *mut TapClassFactory) -> u32 { 2 }
unsafe extern "system" fn cf_release(_this: *mut TapClassFactory) -> u32 { 1 }

unsafe extern "system" fn cf_create_instance(
    _this: *mut TapClassFactory,
    outer: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> i32 {
    if ppv.is_null() || riid.is_null() { return E_POINTER; }
    *ppv = null_mut();
    if !outer.is_null() { return CLASS_E_NOAGGREGATION; }

    let site = TapSite::create();
    if site.is_null() { return E_OUTOFMEMORY; }
    let hr = site_qi(site, riid, ppv);
    site_release(site);
    hr
}

unsafe extern "system" fn cf_lock_server(_this: *mut TapClassFactory, lock: i32) -> i32 {
    if lock != 0 {
        ACTIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
    } else {
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::Relaxed);
    }
    S_OK
}

// ============================================================================
// DLL Entrypoints
// ============================================================================

#[no_mangle]
pub extern "system" fn DllMain(module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == 1 {
        unsafe { DisableThreadLibraryCalls(module); }
    }
    1
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> i32 {
    if ppv.is_null() || rclsid.is_null() || riid.is_null() {
        return E_POINTER;
    }
    *ppv = null_mut();
    if *rclsid != CLSID_TASKBAR_BACKDROP_TAP {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    cf_qi(&raw mut CLASS_FACTORY_INSTANCE, riid, ppv)
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> i32 {
    if ACTIVE_OBJECTS.load(Ordering::Acquire) == 0
        && ACTIVE_CALLBACKS.load(Ordering::Acquire) == 0
        && IN_HOOK_CALLS.load(Ordering::Acquire) == 0
        && ACTIVE_WORKERS.load(Ordering::Acquire) == 0
    {
        S_OK
    } else {
        S_FALSE
    }
}
