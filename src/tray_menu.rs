use std::cell::Cell;
#[cfg(test)]
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

#[cfg(test)]
use crate::win32::{CreateCompatibleDC, CreateDIBSection, DeleteDC, BITMAPINFOHEADER};
use crate::win32::{
    dwm_set_attr_i32, find_window, get_dpi_for_window, utf16, BeginPaint, CreateFontW, CreatePen,
    CreateSolidBrush, CreateWindowExW, DefWindowProcW, DeleteObject, DestroyWindow,
    DispatchMessageW, DrawTextW, EndPaint, ExtCreatePen, FillRect, GetDC, GetMessageW,
    GetModuleHandleW, GetMonitorInfoW, GetStockObject, GetSystemMetrics, GetTextExtentPoint32W,
    InvalidateRect, LoadCursorW, MonitorFromPoint, Polyline, PostMessageW, PostQuitMessage,
    Rectangle, RegisterClassExW, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetFocus,
    SetForegroundWindow, SetTextColor, ShowWindow, TrackMouseEvent, TranslateMessage, UpdateWindow,
    DWORD, HFONT, HWND, LOGBRUSH, LPARAM, LRESULT, MONITORINFO, MSG, PAINTSTRUCT, POINT, RECT,
    SIZE, TRACKMOUSEEVENT, UINT, WNDCLASSEXW, WPARAM,
};

const WINDOW_CLASS: &str = "TaskbarStudio.TrayMenu";
const COLOR_BG: DWORD = 0x000D_0A0B;         // #0B0A0D
const COLOR_BORDER: DWORD = 0x0040_3438;     // #383440
const COLOR_HOVER: DWORD = 0x0030_1B21;      // #211B30
const COLOR_HOVER_EDGE: DWORD = 0x0088_5162; // #625188
const COLOR_TEXT: DWORD = 0x00F2_EEF2;       // #F2EEF2
const COLOR_DISABLED: DWORD = 0x0075_686D;   // #6D6875
const COLOR_CHECK: DWORD = 0x00E6_6B8D;      // #8D6BE6
const COLOR_SEP: DWORD = 0x0029_2124;        // #242129

#[derive(Clone, Debug)]
pub struct TrayMenuItem {
    pub id: i32,
    pub text: &'static str,
    pub checked: bool,
    pub enabled: bool,
    pub is_separator: bool,
}

impl TrayMenuItem {
    pub const fn action(id: i32, text: &'static str, checked: bool, enabled: bool) -> Self {
        Self { id, text, checked, enabled, is_separator: false }
    }

    pub const fn separator() -> Self {
        Self { id: 0, text: "", checked: false, enabled: false, is_separator: true }
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct TrayMenuLayout {
    pub width: i32,
    pub height: i32,
    pub pad_x: i32,
    pub pad_y: i32,
    pub row_height: i32,
    pub sep_height: i32,
    pub check_width: i32,
    pub item_tops: Vec<i32>,
    pub item_heights: Vec<i32>,
}

impl TrayMenuLayout {
    pub fn hit_test(&self, x: i32, y: i32, items: &[TrayMenuItem]) -> i32 {
        if x < 0 || x >= self.width || y < 0 || y >= self.height { return -1; }
        for (i, item) in items.iter().enumerate() {
            if item.is_separator { continue; }
            let top = self.item_tops[i];
            if y >= top && y < top + self.item_heights[i] {
                return i as i32;
            }
        }
        -1
    }

    pub fn anchor_rect(
        pointer_x: i32,
        pointer_y: i32,
        width: i32,
        height: i32,
        mon_left: i32,
        mon_top: i32,
        mon_right: i32,
        mon_bottom: i32,
        gap: i32,
    ) -> (i32, i32) {
        let mut x = pointer_x;
        if x + width > mon_right - gap { x = pointer_x - width; }
        if x + width > mon_right - gap { x = mon_right - gap - width; }
        if x < mon_left + gap { x = mon_left + gap; }

        let mut y = pointer_y - height - gap;
        if y < mon_top + gap { y = pointer_y + gap; }
        if y + height > mon_bottom - gap { y = mon_bottom - gap - height; }
        if y < mon_top + gap { y = mon_top + gap; }
        (x, y)
    }
}

thread_local! {
    static CLASS_REGISTERED: Cell<bool> = const { Cell::new(false) };
    static ACTIVE_MENU: Cell<*mut MenuState<'static>> = const { Cell::new(null_mut()) };
}

struct MenuState<'a> {
    items: &'a [TrayMenuItem],
    dpi: i32,
    layout: TrayMenuLayout,
    hwnd: HWND,
    font: HFONT,
    hovered_index: i32,
    tracking_mouse: bool,
    closed: bool,
    selected_id: i32,
}

impl<'a> MenuState<'a> {
    fn scale(&self, px: i32) -> i32 { (px * self.dpi + 48) / 96 }

    fn create_font(&mut self) {
        let h = -((19 * self.dpi + 72) / 144);
        let face = utf16("Segoe UI");
        self.font = unsafe { CreateFontW(h, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    }

    fn destroy_font(&mut self) {
        if !self.font.is_null() {
            unsafe { DeleteObject(self.font); }
            self.font = null_mut();
        }
    }

    fn compute_layout(&self) -> TrayMenuLayout {
        let pad_x = self.scale(6);
        let pad_y = self.scale(6);
        let row_h = self.scale(32);
        let sep_h = self.scale(9);
        let check_w = self.scale(26);
        let right_pad = self.scale(18);
        let min_w = self.scale(188);

        let mut max_text_w = 0;
        let dc = unsafe { GetDC(null_mut()) };
        let old_font = if !dc.is_null() && !self.font.is_null() {
            unsafe { SelectObject(dc, self.font) }
        } else {
            null_mut()
        };
        for item in self.items {
            if item.is_separator || item.text.is_empty() { continue; }
            let w = utf16(item.text);
            let mut sz = SIZE::default();
            if !dc.is_null() && unsafe { GetTextExtentPoint32W(dc, w.as_ptr(), (w.len() - 1) as i32, &mut sz) } != 0 {
                if sz.cx > max_text_w { max_text_w = sz.cx; }
            }
        }
        if !old_font.is_null() { unsafe { SelectObject(dc, old_font); } }
        if !dc.is_null() { unsafe { ReleaseDC(null_mut(), dc); } }

        let width = min_w.max(pad_x * 2 + check_w + max_text_w + right_pad);
        let mut item_tops = Vec::with_capacity(self.items.len());
        let mut item_heights = Vec::with_capacity(self.items.len());
        let mut y = pad_y;
        for item in self.items {
            let h = if item.is_separator { sep_h } else { row_h };
            item_tops.push(y);
            item_heights.push(h);
            y += h;
        }
        TrayMenuLayout {
            width,
            height: y + pad_y,
            pad_x,
            pad_y,
            row_height: row_h,
            sep_height: sep_h,
            check_width: check_w,
            item_tops,
            item_heights,
        }
    }

    fn move_selection(&mut self, delta: i32) {
        let count = self.items.len() as i32;
        if count == 0 { return; }
        let start = if self.hovered_index < 0 { if delta > 0 { -1 } else { count } } else { self.hovered_index };
        for step in 1..=count {
            let idx = (start + delta * step + count * 2) % count;
            let it = &self.items[idx as usize];
            if !it.is_separator && it.enabled {
                self.hovered_index = idx;
                return;
            }
        }
    }

    fn paint(&self, dc: crate::win32::HDC, draw_outer_border: bool) {
        unsafe {
            let bg_brush = CreateSolidBrush(COLOR_BG);
            let hover_brush = CreateSolidBrush(COLOR_HOVER);
            let hover_pen = CreatePen(0, 1, COLOR_HOVER_EDGE);
            let sep_brush = CreateSolidBrush(COLOR_SEP);
            let lb = LOGBRUSH { lbStyle: 0, lbColor: COLOR_CHECK, lbHatch: 0 };
            let check_pen = ExtCreatePen(0x0001_0000, self.scale(2).max(2) as DWORD, &lb, 0, null());
            let old_font = if !self.font.is_null() { SelectObject(dc, self.font) } else { null_mut() };
            let old_bk = SetBkMode(dc, 1);

            let full = RECT { left: 0, top: 0, right: self.layout.width, bottom: self.layout.height };
            FillRect(dc, &full, bg_brush);

            if draw_outer_border {
                let border_pen = CreatePen(0, 1, COLOR_BORDER);
                let prev_p = SelectObject(dc, border_pen);
                let prev_b = SelectObject(dc, GetStockObject(5)); // NULL_BRUSH
                Rectangle(dc, 0, 0, self.layout.width, self.layout.height);
                SelectObject(dc, prev_b);
                SelectObject(dc, prev_p);
                DeleteObject(border_pen);
            }

            let corner = self.scale(6);
            let row_inset = self.scale(5);

            for (i, item) in self.items.iter().enumerate() {
                let top = self.layout.item_tops[i];
                let h = self.layout.item_heights[i];

                if item.is_separator {
                    let ly = top + h / 2;
                    let sep_rc = RECT {
                        left: self.layout.pad_x + self.scale(6),
                        top: ly,
                        right: self.layout.width - self.layout.pad_x - self.scale(6),
                        bottom: ly + self.scale(1).max(1),
                    };
                    FillRect(dc, &sep_rc, sep_brush);
                    continue;
                }

                if i as i32 == self.hovered_index && item.enabled {
                    let prev_b = SelectObject(dc, hover_brush);
                    let prev_p = SelectObject(dc, hover_pen);
                    RoundRect(dc, row_inset, top + self.scale(1), self.layout.width - row_inset, top + h - self.scale(1), corner, corner);
                    SelectObject(dc, prev_p);
                    SelectObject(dc, prev_b);
                }

                if item.checked {
                    let cx = self.layout.pad_x + self.scale(8);
                    let cy = top + h / 2;
                    let pts = [
                        POINT { x: cx, y: cy },
                        POINT { x: cx + self.scale(3), y: cy + self.scale(3) },
                        POINT { x: cx + self.scale(9), y: cy - self.scale(4) },
                    ];
                    let prev_p = SelectObject(dc, check_pen);
                    Polyline(dc, pts.as_ptr(), 3);
                    SelectObject(dc, prev_p);
                }

                SetTextColor(dc, if item.enabled { COLOR_TEXT } else { COLOR_DISABLED });
                let mut text_rc = RECT {
                    left: self.layout.pad_x + self.layout.check_width,
                    top,
                    right: self.layout.width - self.layout.pad_x - self.scale(8),
                    bottom: top + h,
                };
                let w = utf16(item.text);
                DrawTextW(dc, w.as_ptr(), (w.len() - 1) as i32, &mut text_rc, 0x0000_0004 | 0x0000_0020 | 0x0000_0800);
            }

            SetBkMode(dc, old_bk);
            if !old_font.is_null() { SelectObject(dc, old_font); }
            DeleteObject(bg_brush);
            DeleteObject(hover_brush);
            DeleteObject(hover_pen);
            DeleteObject(sep_brush);
            DeleteObject(check_pen);
        }
    }

    unsafe fn close_menu(&mut self, window: HWND) {
        if !self.closed {
            self.closed = true;
            if !window.is_null() {
                // Wake GetMessageW even when closure came from a non-queued message (WM_ACTIVATE/WM_KILLFOCUS).
                PostMessageW(window, 0, 0, 0);
            }
        }
    }

    unsafe fn wnd_proc(&mut self, window: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            0x0014 => 1, // WM_ERASEBKGND
            0x000F => {
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(window, &mut ps);
                if !dc.is_null() {
                    self.paint(dc, false);
                    EndPaint(window, &ps);
                }
                0
            }
            0x0200 => {
                if !self.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as DWORD,
                        dwFlags: 0x0000_0002, // TME_LEAVE
                        hwndTrack: window,
                        dwHoverTime: 0,
                    };
                    self.tracking_mouse = TrackMouseEvent(&mut tme) != 0;
                }
                let mx = (lp & 0xFFFF) as i16 as i32;
                let my = ((lp >> 16) & 0xFFFF) as i16 as i32;
                let mut next = self.layout.hit_test(mx, my, self.items);
                if next >= 0 && !self.items[next as usize].enabled { next = -1; }
                if next != self.hovered_index {
                    self.hovered_index = next;
                    InvalidateRect(window, null(), 0);
                }
                0
            }
            0x02A3 => {
                self.tracking_mouse = false;
                if self.hovered_index != -1 {
                    self.hovered_index = -1;
                    InvalidateRect(window, null(), 0);
                }
                0
            }
            0x0202 => {
                let mx = (lp & 0xFFFF) as i16 as i32;
                let my = ((lp >> 16) & 0xFFFF) as i16 as i32;
                let hit = self.layout.hit_test(mx, my, self.items);
                if hit >= 0 && self.items[hit as usize].enabled {
                    self.selected_id = self.items[hit as usize].id;
                    self.close_menu(window);
                }
                0
            }
            0x0100 => {
                let vk = wp as i32;
                if vk == 0x1B { self.close_menu(window); return 0; }
                if vk == 0x26 || vk == 0x28 {
                    self.move_selection(if vk == 0x28 { 1 } else { -1 });
                    InvalidateRect(window, null(), 0);
                    return 0;
                }
                if (vk == 0x0D || vk == 0x20) && self.hovered_index >= 0 && self.items[self.hovered_index as usize].enabled {
                    self.selected_id = self.items[self.hovered_index as usize].id;
                    self.close_menu(window);
                }
                0
            }
            0x0006 => {
                if (wp & 0xFFFF) == 0 { self.close_menu(window); }
                0
            }
            0x0008 | 0x001F => {
                self.close_menu(window);
                0
            }
            _ => DefWindowProcW(window, msg, wp, lp),
        }
    }
}

unsafe extern "system" fn static_wnd_proc(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = ACTIVE_MENU.with(|c| c.get());
    if !ptr.is_null() {
        let st = &mut *ptr;
        if st.hwnd.is_null() || st.hwnd == hwnd {
            return st.wnd_proc(hwnd, msg, wp, lp);
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub fn show(owner: HWND, pointer_x: i32, pointer_y: i32, items: &[TrayMenuItem]) -> i32 {
    let existing = ACTIVE_MENU.with(|c| c.get());
    if !existing.is_null() {
        unsafe {
            let hwnd = (*existing).hwnd;
            (*existing).close_menu(hwnd);
        }
        return 0;
    }
    if items.is_empty() { return 0; }

    let tb = find_window(Some("Shell_TrayWnd"), None);
    let dpi = if !tb.is_null() { get_dpi_for_window(tb).max(96) as i32 } else { 96 };

    let mut st = MenuState {
        items,
        dpi,
        layout: TrayMenuLayout {
            width: 0, height: 0, pad_x: 0, pad_y: 0, row_height: 0, sep_height: 0,
            check_width: 0, item_tops: Vec::new(), item_heights: Vec::new(),
        },
        hwnd: null_mut(),
        font: null_mut(),
        hovered_index: -1,
        tracking_mouse: false,
        closed: false,
        selected_id: 0,
    };

    let cls_w = utf16(WINDOW_CLASS);
    let module = unsafe { GetModuleHandleW(null()) };
    if !CLASS_REGISTERED.with(|c| c.get()) {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as UINT,
            style: 0x0002_0000, // CS_DROPSHADOW
            lpfnWndProc: Some(static_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: module,
            hIcon: null_mut(),
            hCursor: unsafe { LoadCursorW(null_mut(), 32512usize as *const u16) },
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls_w.as_ptr(),
            hIconSm: null_mut(),
        };
        if unsafe { RegisterClassExW(&wc) } != 0 {
            CLASS_REGISTERED.with(|c| c.set(true));
        }
    }

    st.create_font();
    st.layout = st.compute_layout();

    let (mut ml, mut mt, mut mr, mut mb) = unsafe { (0, 0, GetSystemMetrics(0), GetSystemMetrics(1)) };
    let mon = unsafe { MonitorFromPoint(POINT { x: pointer_x, y: pointer_y }, 2) };
    if !mon.is_null() {
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as DWORD,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) } != 0 {
            ml = mi.rcMonitor.left;
            mt = mi.rcMonitor.top;
            mr = mi.rcMonitor.right;
            mb = mi.rcMonitor.bottom;
        }
    }

    let (x, y) = TrayMenuLayout::anchor_rect(
        pointer_x, pointer_y, st.layout.width, st.layout.height, ml, mt, mr, mb, st.scale(6),
    );

    ACTIVE_MENU.with(|c| c.set(&mut st as *mut MenuState as *mut MenuState<'static>));
    let empty_w = utf16("");
    st.hwnd = unsafe {
        CreateWindowExW(
            0x0000_0008 | 0x0000_0080, // TOPMOST | TOOLWINDOW
            cls_w.as_ptr(),
            empty_w.as_ptr(),
            0x8000_0000, // WS_POPUP
            x, y, st.layout.width, st.layout.height,
            owner, null_mut(), module, null_mut(),
        )
    };

    if !st.hwnd.is_null() {
        dwm_set_attr_i32(st.hwnd, 20, 1);
        dwm_set_attr_i32(st.hwnd, 33, 2); // DWMWCP_ROUND
        dwm_set_attr_i32(st.hwnd, 34, COLOR_BORDER as i32);
        unsafe {
            if !owner.is_null() { SetForegroundWindow(owner); }
            ShowWindow(st.hwnd, 5);
            SetForegroundWindow(st.hwnd);
            SetFocus(st.hwnd);
            UpdateWindow(st.hwnd);
        }
        let mut msg = MSG::default();
        while !st.closed {
            let gm = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
            if gm == 0 {
                // GetMessageW returns 0 on WM_QUIT; re-post so the outer host loop exits cleanly.
                unsafe { PostQuitMessage(msg.wParam as i32); }
                break;
            }
            if gm < 0 {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        unsafe { DestroyWindow(st.hwnd); }
        st.hwnd = null_mut();
    }

    ACTIVE_MENU.with(|c| c.set(null_mut()));
    st.destroy_font();
    st.selected_id
}

#[cfg(test)]
pub fn measure_for_test(items: &[TrayMenuItem], dpi: i32) -> TrayMenuLayout {
    let mut st = MenuState {
        items,
        dpi,
        layout: TrayMenuLayout {
            width: 0, height: 0, pad_x: 0, pad_y: 0, row_height: 0, sep_height: 0,
            check_width: 0, item_tops: Vec::new(), item_heights: Vec::new(),
        },
        hwnd: null_mut(),
        font: null_mut(),
        hovered_index: -1,
        tracking_mouse: false,
        closed: false,
        selected_id: 0,
    };
    st.create_font();
    let l = st.compute_layout();
    st.destroy_font();
    l
}

#[cfg(test)]
pub fn render_preview_bgra(items: &[TrayMenuItem], dpi: i32, hover_index: i32) -> (Vec<u8>, i32, i32) {
    let mut st = MenuState {
        items,
        dpi,
        layout: TrayMenuLayout {
            width: 0, height: 0, pad_x: 0, pad_y: 0, row_height: 0, sep_height: 0,
            check_width: 0, item_tops: Vec::new(), item_heights: Vec::new(),
        },
        hwnd: null_mut(),
        font: null_mut(),
        hovered_index: hover_index,
        tracking_mouse: false,
        closed: false,
        selected_id: 0,
    };
    st.create_font();
    st.layout = st.compute_layout();
    let w = st.layout.width;
    let h = st.layout.height;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen_dc = GetDC(null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as DWORD,
            biWidth: w,
            biHeight: -h,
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
        let dib = CreateDIBSection(mem_dc, &bmi, 0, &mut bits, null_mut(), 0);
        let old = SelectObject(mem_dc, dib);
        st.paint(mem_dc, true);
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bits as *const u8, pixels.as_mut_ptr(), pixels.len());
            for px in pixels.chunks_exact_mut(4) { px[3] = 255; }
        }
        SelectObject(mem_dc, old);
        DeleteObject(dib);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);
    }
    st.destroy_font();
    (pixels, w, h)
}
