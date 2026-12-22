use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::autohide::TaskbarPosition;
use crate::win32::{
    clear_window_gdi_surface, find_window, find_window_ex, get_dpi_for_window, get_window_pid,
    utf16, window_bounds, CoCreateInstance, CoInitializeEx, CoUninitialize, CombineRgn, CreateRectRgn,
    CreateRoundRectRgn, DeleteObject, EqualRgn, GetWindowRgn, PostMessageW, ScreenRect,
    SetWindowRgn, SysAllocStringLen, SysFreeString, SysStringLen, GUID, HRESULT, HRGN, HWND,
};

#[derive(Clone, Debug)]
pub struct TaskbarLayout {
    pub window: HWND,
    pub process_id: u32,
    pub bounds: ScreenRect,
    pub sections: Option<Vec<ScreenRect>>,
    pub scale: f64,
    pub unavailable_reason: Option<&'static str>,
}
unsafe impl Send for TaskbarLayout {}

impl TaskbarLayout {
    fn measure(uia: &mut native_uia::UiaState) -> Self {
        let window = find_window(Some("Shell_TrayWnd"), None);
        let mut layout = Self {
            window,
            process_id: 0,
            bounds: ScreenRect::EMPTY,
            sections: None,
            scale: 1.0,
            unavailable_reason: None,
        };
        if window.is_null() {
            layout.unavailable_reason = Some("Waiting for the Windows taskbar.");
            return layout;
        }
        layout.process_id = get_window_pid(window);
        layout.bounds = window_bounds(window);
        layout.scale = get_dpi_for_window(window).max(96) as f64 / 96.0;
        if layout.bounds.is_empty() || layout.bounds.width <= layout.bounds.height * 2.0 {
            layout.unavailable_reason = Some("Compact mode needs a horizontal primary taskbar.");
            return layout;
        }

        let tray = window_bounds(find_window_ex(window, null_mut(), Some("TrayNotifyWnd"), None));
        let mut found_tray = Self::is_control_on_bar(tray, layout.bounds);
        let mut found_app = false;
        let mut sections = Vec::with_capacity(16);

        if !native_uia::try_read_repeater_children(uia, window, layout.bounds, &mut sections, &mut found_app, &mut found_tray) {
            layout.unavailable_reason = Some("Windows hasn't exposed the taskbar buttons yet. The full bar is visible.");
            return layout;
        }
        if !found_app || !found_tray {
            layout.unavailable_reason = Some("Waiting for Windows to report the app buttons and tray. The full bar is visible.");
            return layout;
        }
        if Self::is_control_on_bar(tray, layout.bounds) {
            sections.push(tray);
        }
        layout.sections = Some(Self::fit_sections(&mut sections, layout.bounds, (14.0 * layout.scale).round()));
        layout
    }

    pub fn fits(&self, position: &TaskbarPosition) -> bool {
        position.window == self.window
            && position.scale == self.scale
            && position.bar.left == self.bounds.left
            && position.bar.width == self.bounds.width
            && position.bar.height == self.bounds.height
    }

    pub fn has_section_at(&self, position: &TaskbarPosition, screen_x: f64) -> bool {
        if !self.fits(position) { return false; }
        let Some(ref secs) = self.sections else { return false; };
        let x = screen_x - position.bar.left;
        secs.iter().any(|s| x >= s.left && x < s.right())
    }

    pub fn is_control_on_bar(item: ScreenRect, bar: ScreenRect) -> bool {
        !item.is_empty() && !bar.is_empty()
            && item.width >= 2.0 && item.height >= 2.0
            && item.width < bar.width * 0.7
            && item.intersects(bar)
    }

    fn fit_sections(items: &mut [ScreenRect], bar: ScreenRect, padding: f64) -> Vec<ScreenRect> {
        items.sort_by(|a, b| a.left.partial_cmp(&b.left).unwrap_or(std::cmp::Ordering::Equal));
        let mut sections: Vec<ScreenRect> = Vec::with_capacity(4);
        for item in items.iter() {
            let left = (item.left - bar.left - padding).floor().max(0.0);
            let right = (item.right() - bar.left + padding).ceil().min(bar.width);
            let region = ScreenRect::new(left, 0.0, right - left, bar.height);
            if let Some(last) = sections.last_mut() {
                if last.right() >= region.left {
                    *last = ScreenRect::union(*last, region);
                    continue;
                }
            }
            sections.push(region);
        }
        sections
    }
}

mod native_uia {
    use super::*;

    const TREE_SCOPE_CHILDREN: i32 = 2;
    const TREE_SCOPE_DESCENDANTS: i32 = 4;
    const UIA_BOUNDING_RECT_PROP: i32 = 30001;
    const UIA_AUTOMATION_ID_PROP: i32 = 30011;
    const UIA_CLASS_NAME_PROP: i32 = 30012;
    const AUTOMATION_MODE_NONE: i32 = 0;
    const AUTOMATION_MODE_FULL: i32 = 1;

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct UiaRect { left: i32, top: i32, right: i32, bottom: i32 }

    #[repr(C)]
    struct VariantBstr {
        vt: u16,
        pad: [u16; 3],
        bstr_val: *mut u16,
        pad2: usize,
    }

    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
    type ElemFromHandleFn = unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> HRESULT;
    type GetCondFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    type CreateCacheReqFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    type CreatePropCondFn = unsafe extern "system" fn(*mut c_void, i32, *const VariantBstr, *mut *mut c_void) -> HRESULT;
    type AddPropFn = unsafe extern "system" fn(*mut c_void, i32) -> HRESULT;
    type PutCondFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
    type PutIntFn = unsafe extern "system" fn(*mut c_void, i32) -> HRESULT;
    type FindFirstCacheFn = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    type FindAllCacheFn = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    type GetLenFn = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
    type GetElemFn = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT;
    type GetBstrFn = unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT;
    type GetRectFn = unsafe extern "system" fn(*mut c_void, *mut UiaRect) -> HRESULT;

    unsafe fn vslot<T: Copy>(obj: *mut c_void, slot: usize) -> T {
        let vtbl = *(obj as *const *const *const c_void);
        let fp = *vtbl.add(slot);
        std::mem::transmute_copy(&fp)
    }

    unsafe fn release(ptr: &mut *mut c_void) {
        let p = *ptr;
        *ptr = null_mut();
        if !p.is_null() {
            let f: ReleaseFn = vslot(p, 2);
            f(p);
        }
    }

    pub(super) struct UiaState {
        com_initialized: bool,
        uia: *mut c_void,
        raw_cond: *mut c_void,
        true_cond: *mut c_void,
        repeater_cond: *mut c_void,
        repeater_cache_req: *mut c_void,
        child_cache_req: *mut c_void,
        cached_repeater: *mut c_void,
        cached_taskbar_hwnd: HWND,
    }

    impl Drop for UiaState {
        fn drop(&mut self) {
            unsafe {
                self.reset();
                if self.com_initialized { CoUninitialize(); }
            }
        }
    }

    impl UiaState {
        pub(super) fn new() -> Self {
            Self {
                com_initialized: false,
                uia: null_mut(),
                raw_cond: null_mut(),
                true_cond: null_mut(),
                repeater_cond: null_mut(),
                repeater_cache_req: null_mut(),
                child_cache_req: null_mut(),
                cached_repeater: null_mut(),
                cached_taskbar_hwnd: null_mut(),
            }
        }

        unsafe fn reset(&mut self) {
            release(&mut self.cached_repeater);
            self.cached_taskbar_hwnd = null_mut();
            release(&mut self.repeater_cond);
            release(&mut self.repeater_cache_req);
            release(&mut self.child_cache_req);
            release(&mut self.true_cond);
            release(&mut self.raw_cond);
            release(&mut self.uia);
        }

        unsafe fn ensure_init(&mut self) -> bool {
            if !self.uia.is_null() && !self.repeater_cond.is_null()
                && !self.repeater_cache_req.is_null() && !self.child_cache_req.is_null()
            {
                return true;
            }
            self.reset();
            if !self.com_initialized {
                if CoInitializeEx(null_mut(), 0) < 0 { return false; } // COINIT_MULTITHREADED
                self.com_initialized = true;
            }

            let clsid8 = GUID { data1: 0xe22ad333, data2: 0xb25f, data3: 0x460c, data4: [0x83, 0xd0, 0x05, 0x81, 0x10, 0x73, 0x95, 0xc9] };
            let clsid7 = GUID { data1: 0xff48dba4, data2: 0x60ef, data3: 0x4201, data4: [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e] };
            let iid = GUID { data1: 0x30cbe57d, data2: 0xd9d0, data3: 0x452a, data4: [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee] };

            if (CoCreateInstance(&clsid8, null_mut(), 1, &iid, &mut self.uia) < 0 || self.uia.is_null())
                && (CoCreateInstance(&clsid7, null_mut(), 1, &iid, &mut self.uia) < 0 || self.uia.is_null())
            {
                return false;
            }

            let get_raw: GetCondFn = vslot(self.uia, 17);
            if get_raw(self.uia, &mut self.raw_cond) < 0 || self.raw_cond.is_null() { self.reset(); return false; }
            let get_true: GetCondFn = vslot(self.uia, 21);
            if get_true(self.uia, &mut self.true_cond) < 0 || self.true_cond.is_null() { self.reset(); return false; }

            let create_req: CreateCacheReqFn = vslot(self.uia, 20);
            if create_req(self.uia, &mut self.repeater_cache_req) < 0 || self.repeater_cache_req.is_null() { self.reset(); return false; }
            let put_cond: PutCondFn = vslot(self.repeater_cache_req, 9);
            let put_mode: PutIntFn = vslot(self.repeater_cache_req, 11);
            put_cond(self.repeater_cache_req, self.raw_cond);
            put_mode(self.repeater_cache_req, AUTOMATION_MODE_FULL);

            if create_req(self.uia, &mut self.child_cache_req) < 0 || self.child_cache_req.is_null() { self.reset(); return false; }
            let add_prop: AddPropFn = vslot(self.child_cache_req, 3);
            add_prop(self.child_cache_req, UIA_BOUNDING_RECT_PROP);
            add_prop(self.child_cache_req, UIA_AUTOMATION_ID_PROP);
            add_prop(self.child_cache_req, UIA_CLASS_NAME_PROP);
            let put_cond2: PutCondFn = vslot(self.child_cache_req, 9);
            let put_mode2: PutIntFn = vslot(self.child_cache_req, 11);
            put_cond2(self.child_cache_req, self.raw_cond);
            put_mode2(self.child_cache_req, AUTOMATION_MODE_NONE);

            let name_w = utf16("TaskbarFrameRepeater");
            let bstr = SysAllocStringLen(name_w.as_ptr(), (name_w.len() - 1) as u32);
            let var = VariantBstr { vt: 8, pad: [0; 3], bstr_val: bstr, pad2: 0 };
            let create_prop_cond: CreatePropCondFn = vslot(self.uia, 23);
            let hr = create_prop_cond(self.uia, UIA_AUTOMATION_ID_PROP, &var, &mut self.repeater_cond);
            SysFreeString(bstr);
            if hr < 0 || self.repeater_cond.is_null() { self.reset(); return false; }
            true
        }

        unsafe fn find_repeater(&self, taskbar_hwnd: HWND) -> *mut c_void {
            let elem_from_hwnd: ElemFromHandleFn = vslot(self.uia, 6);
            let mut root = null_mut();
            let mut repeater = null_mut();
            if elem_from_hwnd(self.uia, taskbar_hwnd, &mut root) >= 0 && !root.is_null() {
                let find_first: FindFirstCacheFn = vslot(root, 7);
                let _ = find_first(root, TREE_SCOPE_DESCENDANTS, self.repeater_cond, self.repeater_cache_req, &mut repeater);
                release(&mut root);
            }
            if repeater.is_null() {
                let bridge = find_window_ex(taskbar_hwnd, null_mut(), Some("Windows.UI.Composition.DesktopWindowContentBridge"), None);
                let mut bridge_root = null_mut();
                if !bridge.is_null() && elem_from_hwnd(self.uia, bridge, &mut bridge_root) >= 0 && !bridge_root.is_null() {
                    let find_first: FindFirstCacheFn = vslot(bridge_root, 7);
                    let _ = find_first(bridge_root, TREE_SCOPE_DESCENDANTS, self.repeater_cond, self.repeater_cache_req, &mut repeater);
                    release(&mut bridge_root);
                }
            }
            repeater
        }

        unsafe fn read_bstr(getter: GetBstrFn, elem: *mut c_void) -> String {
            let mut bstr = null_mut();
            if getter(elem, &mut bstr) < 0 || bstr.is_null() { return String::new(); }
            let len = SysStringLen(bstr) as usize;
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(bstr, len));
            SysFreeString(bstr);
            s
        }
    }

    pub(super) fn try_read_repeater_children(
        st: &mut UiaState,
        taskbar_hwnd: HWND,
        bar_bounds: ScreenRect,
        sections: &mut Vec<ScreenRect>,
        found_app: &mut bool,
        found_tray: &mut bool,
    ) -> bool {
        unsafe {
            if !st.ensure_init() { return false; }

            if !st.cached_repeater.is_null() && st.cached_taskbar_hwnd != taskbar_hwnd {
                release(&mut st.cached_repeater);
                st.cached_taskbar_hwnd = null_mut();
            }

            let mut arr = null_mut();
            if !st.cached_repeater.is_null() {
                let find_all: FindAllCacheFn = vslot(st.cached_repeater, 8);
                if find_all(st.cached_repeater, TREE_SCOPE_CHILDREN, st.true_cond, st.child_cache_req, &mut arr) < 0 || arr.is_null() {
                    release(&mut st.cached_repeater);
                    st.cached_taskbar_hwnd = null_mut();
                }
            }

            if arr.is_null() {
                st.cached_repeater = st.find_repeater(taskbar_hwnd);
                if st.cached_repeater.is_null() { return false; }
                st.cached_taskbar_hwnd = taskbar_hwnd;
                let find_all: FindAllCacheFn = vslot(st.cached_repeater, 8);
                if find_all(st.cached_repeater, TREE_SCOPE_CHILDREN, st.true_cond, st.child_cache_req, &mut arr) < 0 || arr.is_null() {
                    release(&mut st.cached_repeater);
                    st.cached_taskbar_hwnd = null_mut();
                    return false;
                }
            }

            let get_len: GetLenFn = vslot(arr, 3);
            let get_elem: GetElemFn = vslot(arr, 4);
            let mut len = 0i32;
            if get_len(arr, &mut len) < 0 || len <= 0 {
                release(&mut arr);
                release(&mut st.cached_repeater);
                st.cached_taskbar_hwnd = null_mut();
                return false;
            }

            for i in 0..len {
                let mut child = null_mut();
                if get_elem(arr, i, &mut child) < 0 || child.is_null() { continue; }
                let get_aid: GetBstrFn = vslot(child, 61);
                let get_cls: GetBstrFn = vslot(child, 62);
                let get_rect: GetRectFn = vslot(child, 75);
                let mut rc = UiaRect::default();
                if get_rect(child, &mut rc) >= 0 && rc.right > rc.left && rc.bottom > rc.top {
                    let rect = ScreenRect::new(rc.left as f64, rc.top as f64, (rc.right - rc.left) as f64, (rc.bottom - rc.top) as f64);
                    if TaskbarLayout::is_control_on_bar(rect, bar_bounds) {
                        if !*found_app {
                            let aid = UiaState::read_bstr(get_aid, child);
                            if aid == "StartButton" || aid.starts_with("Appid:") {
                                *found_app = true;
                            }
                        }
                        if !*found_tray {
                            let cls = UiaState::read_bstr(get_cls, child);
                            if cls.starts_with("SystemTray.") {
                                *found_tray = true;
                            }
                        }
                        sections.push(rect);
                    }
                }
                release(&mut child);
            }
            release(&mut arr);
            true
        }
    }
}

pub struct CompactTaskbar {
    styled_window: HWND,
    styled_process: u32,
    original_region: HRGN,
    applied_region: HRGN,
    probe_region: HRGN,
    applied_sections: Option<Vec<ScreenRect>>,
    applied_radius: i32,
    applied_bar_width: f64,
}

const REGION_ERROR: i32 = 0;
const REGION_UNION: i32 = 2;
const REGION_COPY: i32 = 5;

impl CompactTaskbar {
    pub fn new() -> Self {
        Self {
            styled_window: null_mut(),
            styled_process: 0,
            original_region: null_mut(),
            applied_region: null_mut(),
            probe_region: null_mut(),
            applied_sections: None,
            applied_radius: -1,
            applied_bar_width: 0.0,
        }
    }

    pub fn invalidate_cache(&mut self) {
        self.applied_sections = None;
        self.applied_radius = -1;
        self.applied_bar_width = 0.0;
    }

    pub fn is_intact(&mut self, window: HWND) -> bool {
        !window.is_null() && window == self.styled_window && self.is_applied_region_intact(window)
    }

    fn is_applied_region_intact(&mut self, window: HWND) -> bool {
        if self.applied_region.is_null() { return false; }
        if self.probe_region.is_null() {
            self.probe_region = unsafe { CreateRectRgn(0, 0, 0, 0) };
            if self.probe_region.is_null() { return false; }
        }
        unsafe {
            GetWindowRgn(window, self.probe_region) != REGION_ERROR
                && EqualRgn(self.probe_region, self.applied_region) != 0
        }
    }

    fn save_applied_region(&mut self, source: HRGN) {
        if self.applied_region.is_null() {
            self.applied_region = unsafe { CreateRectRgn(0, 0, 0, 0) };
        }
        if !self.applied_region.is_null() {
            if unsafe { CombineRgn(self.applied_region, source, null_mut(), REGION_COPY) } == REGION_ERROR {
                unsafe { DeleteObject(self.applied_region); }
                self.applied_region = null_mut();
            }
        }
    }

    pub fn apply(&mut self, layout: &TaskbarLayout, position: &TaskbarPosition, corner_radius: i32) -> bool {
        if !layout.fits(position) { return false; }
        let Some(ref sections) = layout.sections else { return false; };
        if !self.styled_window.is_null()
            && (self.styled_window != layout.window || self.styled_process != layout.process_id)
        {
            self.restore();
        }
        if !same_window(layout.window, layout.process_id) { return false; }

        let radius = (corner_radius as f64 * layout.scale).round() as i32;
        if self.styled_window == layout.window
            && self.applied_radius == radius
            && self.applied_bar_width == layout.bounds.width
            && self.applied_sections.as_deref() == Some(sections.as_slice())
            && self.is_applied_region_intact(layout.window)
        {
            return false;
        }

        let next = unsafe { CreateRectRgn(0, 0, 0, 0) };
        if next.is_null() { return false; }
        for sec in sections {
            if !add_section(next, *sec, layout.bounds.width, radius) {
                unsafe { DeleteObject(next); }
                return false;
            }
        }

        let current = unsafe { CreateRectRgn(0, 0, 0, 0) };
        if current.is_null() {
            unsafe { DeleteObject(next); }
            return false;
        }

        let existing_type = unsafe { GetWindowRgn(layout.window, current) };
        if existing_type != REGION_ERROR && unsafe { EqualRgn(current, next) } != 0 {
            if self.styled_window.is_null() {
                // Adopt an already-applied compact HRGN (e.g. after a crash/restart) so
                // is_intact() works and restore() cleanly unclips the taskbar later.
                self.styled_window = layout.window;
                self.styled_process = layout.process_id;
            }
            self.save_applied_region(next);
            self.applied_sections = Some(sections.clone());
            self.applied_radius = radius;
            self.applied_bar_width = layout.bounds.width;
            unsafe {
                DeleteObject(next);
                DeleteObject(current);
            }
            return false;
        }

        // Copy `next` before transferring ownership to SetWindowRgn, and only commit it
        // to `self.applied_region` after SetWindowRgn actually succeeds.
        let saved = unsafe { CreateRectRgn(0, 0, 0, 0) };
        let copied = !saved.is_null()
            && unsafe { CombineRgn(saved, next, null_mut(), REGION_COPY) } != REGION_ERROR;
        if !copied && !saved.is_null() {
            unsafe { DeleteObject(saved); }
        }
        if unsafe { SetWindowRgn(layout.window, next, 1) } == 0 {
            if copied { unsafe { DeleteObject(saved); } }
            unsafe {
                DeleteObject(next);
                DeleteObject(current);
            }
            return false;
        }
        // Window manager now owns `next`.
        if !self.applied_region.is_null() {
            unsafe { DeleteObject(self.applied_region); }
        }
        self.applied_region = if copied { saved } else { null_mut() };
        clear_window_gdi_surface(layout.window);
        self.applied_sections = Some(sections.clone());
        self.applied_radius = radius;
        self.applied_bar_width = layout.bounds.width;
        if self.styled_window.is_null() {
            self.styled_window = layout.window;
            self.styled_process = layout.process_id;
            if existing_type != REGION_ERROR {
                self.original_region = current;
                return true;
            }
        }
        unsafe { DeleteObject(current); }
        true
    }

    pub fn restore(&mut self) {
        self.invalidate_cache();
        if !self.applied_region.is_null() {
            unsafe { DeleteObject(self.applied_region); }
            self.applied_region = null_mut();
        }
        if !self.probe_region.is_null() {
            unsafe { DeleteObject(self.probe_region); }
            self.probe_region = null_mut();
        }
        if self.styled_window.is_null() { return; }
        let restored = self.styled_window;
        if same_window(self.styled_window, self.styled_process) {
            if unsafe { SetWindowRgn(self.styled_window, self.original_region, 1) } == 0
                && !self.original_region.is_null()
            {
                unsafe { DeleteObject(self.original_region); }
            }
            clear_window_gdi_surface(restored);
        } else if !self.original_region.is_null() {
            unsafe { DeleteObject(self.original_region); }
        }
        self.original_region = null_mut();
        self.styled_window = null_mut();
    }
}

impl Drop for CompactTaskbar {
    fn drop(&mut self) {
        self.restore();
    }
}

fn same_window(hwnd: HWND, process: u32) -> bool {
    process != 0 && get_window_pid(hwnd) == process
}

fn add_section(result: HRGN, section: ScreenRect, bar_width: f64, radius: i32) -> bool {
    let left = section.left as i32;
    let right = section.right() as i32;
    let height = section.height as i32;
    let corner = radius.min(((right - left) / 2).min(height / 2));
    let piece = unsafe {
        if corner == 0 {
            CreateRectRgn(left, 0, right, height)
        } else {
            CreateRoundRectRgn(left, 0, right, height, corner * 2, corner * 2)
        }
    };
    if !union_piece(result, piece) { return false; }
    if corner > 0 && right as f64 == bar_width {
        if !union_piece(result, unsafe { CreateRectRgn(right - corner, 0, right, height) }) { return false; }
    }
    if corner > 0 && left == 0 {
        if !union_piece(result, unsafe { CreateRectRgn(0, 0, corner, height) }) { return false; }
    }
    true
}

fn union_piece(result: HRGN, piece: HRGN) -> bool {
    if piece.is_null() { return false; }
    let ok = unsafe { CombineRgn(result, result, piece, REGION_UNION) } != REGION_ERROR;
    unsafe { DeleteObject(piece); }
    ok
}

#[derive(Default)]
struct MeasureState {
    pending_request: Option<(i32, usize, u32)>, // (gen, host_hwnd, done_msg)
    result: Option<(i32, TaskbarLayout)>,
    shutdown: bool,
    exited: bool,
}

/// Persistent single sleeping worker thread for UI Automation taskbar measurements.
/// Avoids creating/destroying an OS thread and re-running DLL_THREAD_ATTACH every tick.
pub struct CompactMeasurer {
    shared: Arc<(Mutex<MeasureState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl CompactMeasurer {
    pub fn new() -> Self {
        Self {
            shared: Arc::default(),
            worker: None,
        }
    }

    pub fn request(&mut self, gen: i32, host: HWND, done_msg: u32) {
        if self.worker.is_none() {
            let shared = Arc::clone(&self.shared);
            self.worker = Some(thread::spawn(move || {
                // COM initialization, automation caches and release all belong
                // to this worker, including when Compact is turned off and on.
                let mut uia = native_uia::UiaState::new();
                let (lock, cv) = &*shared;
                loop {
                    let req = {
                        let mut st = lock.lock().unwrap();
                        while st.pending_request.is_none() && !st.shutdown {
                            st = cv.wait(st).unwrap();
                        }
                        if st.shutdown { break; }
                        st.pending_request.take()
                    };
                    if let Some((req_gen, host_raw, msg)) = req {
                        let layout = TaskbarLayout::measure(&mut uia);
                        {
                            let mut st = lock.lock().unwrap();
                            if st.shutdown { break; }
                            st.result = Some((req_gen, layout));
                        }
                        if host_raw != 0 {
                            unsafe { PostMessageW(host_raw as HWND, msg, 0, 0); }
                        }
                    }
                }
                let (lock, cv) = &*shared;
                if let Ok(mut st) = lock.lock() {
                    st.exited = true;
                    cv.notify_all();
                }
            }));
        }
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.pending_request = Some((gen, host as usize, done_msg));
            cv.notify_one();
        }
    }

    pub fn take_result(&self) -> Option<(i32, TaskbarLayout)> {
        self.shared.0.lock().ok().and_then(|mut st| st.result.take())
    }

    pub fn shutdown(&mut self) {
        if let Some(handle) = self.worker.take() {
            let (lock, cv) = &*self.shared;
            let exited_in_time = if let Ok(mut st) = lock.lock() {
                st.shutdown = true;
                st.pending_request = None;
                cv.notify_one();
                // Wait briefly for clean COM teardown, but never freeze the main tray thread
                // if explorer.exe is hung mid-UIA call during shutdown or Explorer restart.
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
                while !st.exited {
                    let rem = deadline.saturating_duration_since(std::time::Instant::now());
                    if rem.is_zero() { break; }
                    match cv.wait_timeout(st, rem) {
                        Ok((guard, _)) => st = guard,
                        Err(e) => { st = e.into_inner().0; break; }
                    }
                }
                st.exited
            } else {
                false
            };
            if exited_in_time {
                let _ = handle.join();
            }
            // Discard a result posted before shutdown and start the next
            // session with a fresh queue after a repair or Explorer restart.
            self.shared = Arc::default();
        }
    }
}

impl Drop for CompactMeasurer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_worker_can_measure_again_after_shutdown() {
        let mut worker = CompactMeasurer::new();
        for generation in [1, 2] {
            worker.request(generation, null_mut(), 0);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let result = loop {
                if let Some((done, _)) = worker.take_result() { break done; }
                assert!(!worker.worker.as_ref().unwrap().is_finished(), "compact worker exited before measuring");
                assert!(std::time::Instant::now() < deadline, "compact worker did not respond");
                thread::sleep(std::time::Duration::from_millis(5));
            };
            assert_eq!(result, generation);
            worker.shutdown();
        }
    }
}
