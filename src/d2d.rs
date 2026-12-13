#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use crate::win32::{
    utf16, GetProcAddress, LoadLibraryW, GUID, HDC, HRESULT, RECT,
};

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ColorF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorF {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
    }

    pub const fn rgb(hex: u32) -> Self {
        Self::rgba(((hex >> 16) & 255) as u8, ((hex >> 8) & 255) as u8, (hex & 255) as u8, 255)
    }

    pub const fn argb(hex: u32) -> Self {
        Self::rgba(
            ((hex >> 16) & 255) as u8,
            ((hex >> 8) & 255) as u8,
            (hex & 255) as u8,
            ((hex >> 24) & 255) as u8,
        )
    }

    pub fn glass(rgb: i32, transparency: i32) -> Self {
        let a = (((100 - transparency.clamp(0, 100)) * 255 + 50) / 100).clamp(0, 255) as u8;
        Self::rgba(((rgb >> 16) & 255) as u8, ((rgb >> 8) & 255) as u8, (rgb & 255) as u8, a)
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { left: x, top: y, right: x + w, bottom: y + h }
    }
    pub fn width(&self) -> f32 { self.right - self.left }
    pub fn height(&self) -> f32 { self.bottom - self.top }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RoundedRectF {
    rect: RectF,
    rx: f32,
    ry: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct Point2F { x: f32, y: f32 }

#[repr(C)]
#[derive(Copy, Clone)]
struct EllipseF { point: Point2F, rx: f32, ry: f32 }

#[repr(C)]
#[derive(Copy, Clone)]
struct Matrix3x2F { m11: f32, m12: f32, m21: f32, m22: f32, m31: f32, m32: f32 }

#[repr(C)]
struct PixelFormat { format: u32, alpha_mode: u32 }

#[repr(C)]
struct RenderTargetProps {
    rt_type: u32,
    pixel_format: PixelFormat,
    dpi_x: f32,
    dpi_y: f32,
    usage: u32,
    min_level: u32,
}

#[repr(C)]
struct GradientStop { position: f32, color: ColorF }

#[repr(C)]
struct LinearGradientBrushProps { start: Point2F, end: Point2F }

#[repr(C)]
struct StrokeStyleProps {
    start_cap: u32,
    end_cap: u32,
    dash_cap: u32,
    line_join: u32,
    miter_limit: f32,
    dash_style: u32,
    dash_offset: f32,
}

#[repr(C)]
struct FactoryOptions { debug_level: u32 }

const IID_ID2D1FACTORY: GUID = GUID {
    data1: 0x06152247, data2: 0x6f50, data3: 0x465a,
    data4: [0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07],
};
const IID_IDWRITEFACTORY: GUID = GUID {
    data1: 0xb859ee5a, data2: 0xd838, data3: 0x4b5b,
    data4: [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48],
};

type D2D1CreateFactoryFn = unsafe extern "system" fn(u32, *const GUID, *const FactoryOptions, *mut *mut c_void) -> HRESULT;
type DWriteCreateFactoryFn = unsafe extern "system" fn(u32, *const GUID, *mut *mut c_void) -> HRESULT;

unsafe fn vslot<T: Copy>(obj: *mut c_void, slot: usize) -> T {
    let vtbl = *(obj as *const *const *const c_void);
    let fp = *vtbl.add(slot);
    std::mem::transmute_copy(&fp)
}

unsafe fn release(ptr: &mut *mut c_void) {
    let p = *ptr;
    *ptr = null_mut();
    if !p.is_null() {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 = vslot(p, 2);
        f(p);
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AlignH { Left, Center, Right }

pub struct D2dContext {
    factory: *mut c_void,
    dwrite: *mut c_void,
    rt: *mut c_void,
    brush: *mut c_void,
    round_stroke: *mut c_void,
    dpi: f32,
    fonts: Vec<(String, f32, u32, *mut c_void)>, // (family, size, weight, IDWriteTextFormat*)
}

impl D2dContext {
    pub fn new() -> Option<Self> {
        unsafe {
            let d2d_mod = LoadLibraryW(utf16("d2d1.dll").as_ptr());
            let dw_mod = LoadLibraryW(utf16("dwrite.dll").as_ptr());
            if d2d_mod.is_null() || dw_mod.is_null() { return None; }
            let p_d2d = GetProcAddress(d2d_mod, b"D2D1CreateFactory\0".as_ptr());
            let p_dw = GetProcAddress(dw_mod, b"DWriteCreateFactory\0".as_ptr());
            if p_d2d.is_null() || p_dw.is_null() { return None; }
            let create_d2d: D2D1CreateFactoryFn = std::mem::transmute(p_d2d);
            let create_dw: DWriteCreateFactoryFn = std::mem::transmute(p_dw);

            let mut factory = null_mut();
            let opts = FactoryOptions { debug_level: 0 };
            if create_d2d(0, &IID_ID2D1FACTORY, &opts, &mut factory) < 0 || factory.is_null() {
                return None;
            }
            let mut dwrite = null_mut();
            if create_dw(0, &IID_IDWRITEFACTORY, &mut dwrite) < 0 || dwrite.is_null() {
                release(&mut factory);
                return None;
            }

            // ID2D1Factory::CreateDCRenderTarget (vtable slot 16)
            // Software render target = crisp Direct2D + DirectWrite with zero GPU shader driver RAM bloat!
            let props = RenderTargetProps {
                rt_type: 1, // D2D1_RENDER_TARGET_TYPE_SOFTWARE
                pixel_format: PixelFormat { format: 87, alpha_mode: 1 }, // B8G8R8A8_UNORM, PREMULTIPLIED
                dpi_x: 96.0,
                dpi_y: 96.0,
                usage: 0,
                min_level: 0,
            };
            type CreateDcRtFn = unsafe extern "system" fn(*mut c_void, *const RenderTargetProps, *mut *mut c_void) -> HRESULT;
            let create_rt: CreateDcRtFn = vslot(factory, 16);
            let mut rt = null_mut();
            if create_rt(factory, &props, &mut rt) < 0 || rt.is_null() {
                release(&mut dwrite);
                release(&mut factory);
                return None;
            }

            // ID2D1RenderTarget::CreateSolidColorBrush (slot 8)
            type CreateBrushFn = unsafe extern "system" fn(*mut c_void, *const ColorF, *const c_void, *mut *mut c_void) -> HRESULT;
            let create_brush: CreateBrushFn = vslot(rt, 8);
            let mut brush = null_mut();
            let white = ColorF::rgb(0xFFFFFF);
            if create_brush(rt, &white, null(), &mut brush) < 0 || brush.is_null() {
                release(&mut rt);
                release(&mut dwrite);
                release(&mut factory);
                return None;
            }

            // ID2D1Factory::CreateStrokeStyle (slot 11) for round caps + round joins
            type CreateStrokeFn = unsafe extern "system" fn(*mut c_void, *const StrokeStyleProps, *const f32, u32, *mut *mut c_void) -> HRESULT;
            let create_stroke: CreateStrokeFn = vslot(factory, 11);
            let sprops = StrokeStyleProps {
                start_cap: 2, end_cap: 2, dash_cap: 2, line_join: 2, miter_limit: 10.0, dash_style: 0, dash_offset: 0.0,
            };
            let mut round_stroke = null_mut();
            let _ = create_stroke(factory, &sprops, null(), 0, &mut round_stroke);

            Some(Self {
                factory,
                dwrite,
                rt,
                brush,
                round_stroke,
                dpi: 96.0,
                fonts: Vec::new(),
            })
        }
    }

    pub fn begin_draw(&mut self, hdc: HDC, width_px: i32, height_px: i32, dpi: f32) -> bool {
        unsafe {
            self.dpi = dpi.max(96.0);
            let rc = RECT { left: 0, top: 0, right: width_px, bottom: height_px };
            // ID2D1DCRenderTarget::BindDC (slot 57)
            type BindDcFn = unsafe extern "system" fn(*mut c_void, HDC, *const RECT) -> HRESULT;
            let bind_dc: BindDcFn = vslot(self.rt, 57);
            if bind_dc(self.rt, hdc, &rc) < 0 { return false; }

            // ID2D1RenderTarget::SetDpi (slot 51)
            type SetDpiFn = unsafe extern "system" fn(*mut c_void, f32, f32);
            let set_dpi: SetDpiFn = vslot(self.rt, 51);
            set_dpi(self.rt, self.dpi, self.dpi);

            // ID2D1RenderTarget::SetTextAntialiasMode (slot 34): 1 = CLEARTYPE
            type SetTextAaFn = unsafe extern "system" fn(*mut c_void, u32);
            let set_taa: SetTextAaFn = vslot(self.rt, 34);
            set_taa(self.rt, 1);

            // ID2D1RenderTarget::BeginDraw (slot 48)
            type BeginDrawFn = unsafe extern "system" fn(*mut c_void);
            let begin: BeginDrawFn = vslot(self.rt, 48);
            begin(self.rt);
            true
        }
    }

    pub fn end_draw(&mut self) -> bool {
        unsafe {
            // ID2D1RenderTarget::EndDraw (slot 49)
            type EndDrawFn = unsafe extern "system" fn(*mut c_void, *mut u64, *mut u64) -> HRESULT;
            let end: EndDrawFn = vslot(self.rt, 49);
            end(self.rt, null_mut(), null_mut()) >= 0
        }
    }

    fn set_color(&self, c: ColorF) {
        unsafe {
            // ID2D1SolidColorBrush::SetColor (slot 8)
            type SetColorFn = unsafe extern "system" fn(*mut c_void, *const ColorF);
            let f: SetColorFn = vslot(self.brush, 8);
            f(self.brush, &c);
        }
    }

    pub fn clear(&self, c: ColorF) {
        unsafe {
            // ID2D1RenderTarget::Clear (slot 47)
            type ClearFn = unsafe extern "system" fn(*mut c_void, *const ColorF);
            let f: ClearFn = vslot(self.rt, 47);
            f(self.rt, &c);
        }
    }

    pub fn push_clip(&self, r: RectF) {
        unsafe {
            // ID2D1RenderTarget::PushAxisAlignedClip (slot 45)
            type PushClipFn = unsafe extern "system" fn(*mut c_void, *const RectF, u32);
            let f: PushClipFn = vslot(self.rt, 45);
            f(self.rt, &r, 0); // PER_PRIMITIVE
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            // ID2D1RenderTarget::PopAxisAlignedClip (slot 46)
            type PopClipFn = unsafe extern "system" fn(*mut c_void);
            let f: PopClipFn = vslot(self.rt, 46);
            f(self.rt);
        }
    }

    pub fn fill_rect(&self, r: RectF, c: ColorF) {
        self.set_color(c);
        unsafe {
            // ID2D1RenderTarget::FillRectangle (slot 17)
            type FillRectFn = unsafe extern "system" fn(*mut c_void, *const RectF, *mut c_void);
            let f: FillRectFn = vslot(self.rt, 17);
            f(self.rt, &r, self.brush);
        }
    }

    pub fn fill_rounded_rect(&self, r: RectF, radius: f32, c: ColorF) {
        self.set_color(c);
        let rr = RoundedRectF { rect: r, rx: radius, ry: radius };
        unsafe {
            // ID2D1RenderTarget::FillRoundedRectangle (slot 19)
            type FillRrFn = unsafe extern "system" fn(*mut c_void, *const RoundedRectF, *mut c_void);
            let f: FillRrFn = vslot(self.rt, 19);
            f(self.rt, &rr, self.brush);
        }
    }

    pub fn stroke_rounded_rect(&self, r: RectF, radius: f32, width: f32, c: ColorF) {
        self.set_color(c);
        let half = width * 0.5;
        let inset = RectF { left: r.left + half, top: r.top + half, right: r.right - half, bottom: r.bottom - half };
        let rr = RoundedRectF { rect: inset, rx: (radius - half).max(0.0), ry: (radius - half).max(0.0) };
        unsafe {
            // ID2D1RenderTarget::DrawRoundedRectangle (slot 18)
            type DrawRrFn = unsafe extern "system" fn(*mut c_void, *const RoundedRectF, *mut c_void, f32, *mut c_void);
            let f: DrawRrFn = vslot(self.rt, 18);
            f(self.rt, &rr, self.brush, width, null_mut());
        }
    }

    pub fn fill_rounded_gradient_3(&self, r: RectF, radius: f32, c0: ColorF, c1: ColorF, off1: f32, c2: ColorF) {
        unsafe {
            let stops = [
                GradientStop { position: 0.0, color: c0 },
                GradientStop { position: off1, color: c1 },
                GradientStop { position: 1.0, color: c2 },
            ];
            // ID2D1RenderTarget::CreateGradientStopCollection (slot 9)
            type CreateStopsFn = unsafe extern "system" fn(*mut c_void, *const GradientStop, u32, u32, u32, *mut *mut c_void) -> HRESULT;
            let create_stops: CreateStopsFn = vslot(self.rt, 9);
            let mut stop_col = null_mut();
            if create_stops(self.rt, stops.as_ptr(), 3, 0, 0, &mut stop_col) < 0 || stop_col.is_null() {
                self.fill_rounded_rect(r, radius, c1);
                return;
            }
            // ID2D1RenderTarget::CreateLinearGradientBrush (slot 10)
            type CreateGradFn = unsafe extern "system" fn(*mut c_void, *const LinearGradientBrushProps, *const c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
            let create_grad: CreateGradFn = vslot(self.rt, 10);
            let props = LinearGradientBrushProps {
                start: Point2F { x: r.left, y: r.bottom },
                end: Point2F { x: r.right, y: r.top },
            };
            let mut gbrush = null_mut();
            if create_grad(self.rt, &props, null(), stop_col, &mut gbrush) >= 0 && !gbrush.is_null() {
                let rr = RoundedRectF { rect: r, rx: radius, ry: radius };
                type FillRrFn = unsafe extern "system" fn(*mut c_void, *const RoundedRectF, *mut c_void);
                let fill_rr: FillRrFn = vslot(self.rt, 19);
                fill_rr(self.rt, &rr, gbrush);
                release(&mut gbrush);
            }
            release(&mut stop_col);
        }
    }

    pub fn draw_line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: ColorF) {
        self.set_color(c);
        unsafe {
            // ID2D1RenderTarget::DrawLine (slot 15)
            type DrawLineFn = unsafe extern "system" fn(*mut c_void, Point2F, Point2F, *mut c_void, f32, *mut c_void);
            let f: DrawLineFn = vslot(self.rt, 15);
            f(self.rt, Point2F { x: x0, y: y0 }, Point2F { x: x1, y: y1 }, self.brush, width, self.round_stroke);
        }
    }

    pub fn draw_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, width: f32, c: ColorF) {
        self.set_color(c);
        unsafe {
            // ID2D1RenderTarget::DrawEllipse (slot 20)
            type DrawElFn = unsafe extern "system" fn(*mut c_void, *const EllipseF, *mut c_void, f32, *mut c_void);
            let f: DrawElFn = vslot(self.rt, 20);
            let el = EllipseF { point: Point2F { x: cx, y: cy }, rx, ry };
            f(self.rt, &el, self.brush, width, self.round_stroke);
        }
    }

    pub fn draw_checkmark(&self, x: f32, y: f32, w: f32, h: f32, stroke: f32, c: ColorF) {
        let p0 = (x + w * 0.18, y + h * 0.52);
        let p1 = (x + w * 0.42, y + h * 0.76);
        let p2 = (x + w * 0.84, y + h * 0.24);
        self.draw_line(p0.0, p0.1, p1.0, p1.1, stroke, c);
        self.draw_line(p1.0, p1.1, p2.0, p2.1, stroke, c);
    }

    // Vector chain-link / detached-link icon matching Studio.xaml's Chain & Detached SVG paths.
    pub fn draw_chain_icon(&self, cx: f32, cy: f32, size: f32, linked: bool, stroke: f32, c: ColorF) {
        let s = size / 20.0;
        let ox = cx - size * 0.5;
        let oy = cy - size * 0.5;
        if linked {
            // Two pill halves + center bridge
            let l_rect = RectF::new(ox + 2.0 * s, oy + 6.0 * s, 7.0 * s, 8.0 * s);
            let r_rect = RectF::new(ox + 11.0 * s, oy + 6.0 * s, 7.0 * s, 8.0 * s);
            self.stroke_rounded_rect(l_rect, 4.0 * s, stroke, c);
            self.stroke_rounded_rect(r_rect, 4.0 * s, stroke, c);
            self.draw_line(ox + 7.0 * s, oy + 10.0 * s, ox + 13.0 * s, oy + 10.0 * s, stroke, c);
        } else {
            // Broken left & right halves + top/bottom spark ticks
            let l_rect = RectF::new(ox + 2.0 * s, oy + 6.0 * s, 6.0 * s, 8.0 * s);
            let r_rect = RectF::new(ox + 12.0 * s, oy + 6.0 * s, 6.0 * s, 8.0 * s);
            self.stroke_rounded_rect(l_rect, 4.0 * s, stroke, c);
            self.stroke_rounded_rect(r_rect, 4.0 * s, stroke, c);
            self.draw_line(ox + 8.0 * s, oy + 2.5 * s, ox + 9.2 * s, oy + 5.5 * s, stroke, c);
            self.draw_line(ox + 12.0 * s, oy + 2.5 * s, ox + 10.8 * s, oy + 5.5 * s, stroke, c);
            self.draw_line(ox + 8.0 * s, oy + 17.5 * s, ox + 9.2 * s, oy + 14.5 * s, stroke, c);
            self.draw_line(ox + 12.0 * s, oy + 17.5 * s, ox + 10.8 * s, oy + 14.5 * s, stroke, c);
        }
    }

    fn get_text_format(&mut self, family: &str, size: f32, semibold: bool) -> *mut c_void {
        let weight = if semibold { 600u32 } else { 400u32 };
        for (f, sz, w, ptr) in &self.fonts {
            if f == family && (*sz - size).abs() < 0.01 && *w == weight {
                return *ptr;
            }
        }
        unsafe {
            let fam_w = utf16(family);
            let loc_w = utf16("en-US");
            // IDWriteFactory::CreateTextFormat (slot 15)
            type CreateFmtFn = unsafe extern "system" fn(
                *mut c_void, *const u16, *mut c_void, u32, u32, u32, f32, *const u16, *mut *mut c_void,
            ) -> HRESULT;
            let f: CreateFmtFn = vslot(self.dwrite, 15);
            let mut fmt = null_mut();
            if f(self.dwrite, fam_w.as_ptr(), null_mut(), weight, 0, 5, size, loc_w.as_ptr(), &mut fmt) >= 0
                && !fmt.is_null()
            {
                self.fonts.push((family.to_string(), size, weight, fmt));
                fmt
            } else {
                null_mut()
            }
        }
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        r: RectF,
        size: f32,
        semibold: bool,
        mono: bool,
        align: AlignH,
        vcenter: bool,
        wrap: bool,
        c: ColorF,
    ) {
        if text.is_empty() { return; }
        let fam = if mono { "Consolas" } else { "Segoe UI" };
        let fmt = self.get_text_format(fam, size, semibold);
        if fmt.is_null() { return; }
        self.set_color(c);
        unsafe {
            // IDWriteTextFormat::SetTextAlignment (slot 3): 0=Leading, 1=Trailing, 2=Center
            type SetAlignFn = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
            let set_h: SetAlignFn = vslot(fmt, 3);
            let h_val = match align { AlignH::Left => 0, AlignH::Right => 1, AlignH::Center => 2 };
            set_h(fmt, h_val);

            // SetParagraphAlignment (slot 4): 0=Near, 2=Center
            let set_v: SetAlignFn = vslot(fmt, 4);
            set_v(fmt, if vcenter { 2 } else { 0 });

            // SetWordWrapping (slot 5): 0=Wrap, 1=NoWrap
            let set_wrap: SetAlignFn = vslot(fmt, 5);
            set_wrap(fmt, if wrap { 0 } else { 1 });

            let w: Vec<u16> = text.encode_utf16().collect();
            // ID2D1RenderTarget::DrawText (slot 27)
            type DrawTextFn = unsafe extern "system" fn(
                *mut c_void, *const u16, u32, *mut c_void, *const RectF, *mut c_void, u32, u32,
            );
            let draw: DrawTextFn = vslot(self.rt, 27);
            draw(self.rt, w.as_ptr(), w.len() as u32, fmt, &r, self.brush, 0x0000_0002, 0); // CLIP
        }
    }
}

impl Drop for D2dContext {
    fn drop(&mut self) {
        unsafe {
            for (_, _, _, mut f) in self.fonts.drain(..) {
                release(&mut f);
            }
            release(&mut self.round_stroke);
            release(&mut self.brush);
            release(&mut self.rt);
            release(&mut self.dwrite);
            release(&mut self.factory);
        }
    }
}

// Pure-Rust minimal PNG encoder (uncompressed zlib blocks + CRC32 + Adler32) for headless visual test previews!
#[cfg(test)]
pub fn write_bgra_png(path: &std::path::Path, bgra: &[u8], width: u32, height: u32) -> std::io::Result<()> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if (c & 1) != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter type 0
        let row = &bgra[y * width as usize * 4..(y + 1) * width as usize * 4];
        for px in row.chunks_exact(4) {
            raw.push(px[2]); // R
            raw.push(px[1]); // G
            raw.push(px[0]); // B
            raw.push(px[3]); // A
        }
    }

    // Wrap raw scanlines in stored zlib stream
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_last = pos + chunk_len == raw.len();
        zlib.push(if is_last { 1 } else { 0 });
        zlib.extend_from_slice(&(chunk_len as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(chunk_len as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png)
}
