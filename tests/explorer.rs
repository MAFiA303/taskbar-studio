use super::*;

#[test]
fn only_neutral_pane_fills_match_the_current_theme() {
    assert!(pane_color(0x202020, false));
    assert!(pane_color(0xFEFEFC, true));
    assert!(!pane_color(0xFFFFFF, false));
    assert!(!pane_color(0x202020, true));
    for color in [0, 0x303030, 0x444444, 0xEFEFEF, 0x282018, 0x0078D4] {
        assert!(!pane_color(color, false) && !pane_color(color, true));
    }
}

#[test]
fn marker_fills_survive_lost_alpha_and_theme_switches() {
    for light in [true, false] {
        for bg in [0, 0x80401808] {
            let mut row = [
                MARKER_DARK,
                MARKER_LIGHT,
                MARKER_DARK & 0xFFFFFF,
                MARKER_LIGHT & 0xFFFFFF,
            ];
            finish_row(&mut row, bg, light);
            assert_eq!(row, [bg; 4]);
        }
    }
}

#[test]
fn glyphs_and_icons_keep_their_color_and_existing_alpha() {
    let mut row = [
        0, 0x131313, 0x202020, 0xFFFFFF, 0x0067C0, 0x70503010, 0xFF202020,
    ];
    finish_row(&mut row, 0, false);
    assert_eq!(
        row,
        [0xFF000000, 0xFF131313, 0xFF202020, 0xFFFFFFFF, 0xFF0067C0, 0x70503010, 0xFF202020]
    );
}

#[test]
fn only_unbroken_background_runs_become_glass() {
    for (light, color) in [(true, 0xFFFFFF), (false, 0x202020)] {
        let mut row = [color; 32];
        row[15] = 0x424242;
        finish_row(&mut row, 0x80401808, light);
        assert_eq!(row[..15], [0xFF000000 | color; 15]);
        assert_eq!(row[15], 0xFF424242);
        assert_eq!(row[16..], [0x80401808; 16]);

        let mut highlight = [0x383838; 32];
        finish_row(&mut highlight, 0, light);
        assert_eq!(highlight, [0xFF383838; 32]);
    }
}

#[test]
fn paint_limits_include_stride_and_reject_overflow() {
    assert!(valid_paint(1, 1, 1));
    assert!(valid_paint(4095, 4096, 4096));
    assert!(!valid_paint(4095, 4096, 4097));
    assert!(!valid_paint(4, 1, 3));
    assert!(!valid_paint(1, 1, -1));
    assert!(!valid_paint(0, 1, 1));
    assert!(!valid_paint(1, 0, 1));
    assert!(!valid_paint(1, usize::MAX, 2));
}

#[test]
fn shared_sliders_keep_the_managed_layout_and_legacy_defaults() {
    use core::mem::offset_of;
    assert_eq!(offset_of!(SharedBackdropState, shell_transparency), 104);
    assert_eq!(offset_of!(SharedBackdropState, shell_tint_argb), 108);
    assert_eq!(offset_of!(SharedBackdropState, explorer_light), 164);
    assert_eq!(offset_of!(SharedBackdropState, explorer_transparency), 168);
    assert_eq!(offset_of!(SharedBackdropState, reserved_search), 172);
    assert_eq!(offset_of!(SharedBackdropState, reserved_suggestions), 176);
    assert_eq!(offset_of!(SharedBackdropState, taskbar_owner), 180);
    assert_eq!(offset_of!(SharedBackdropState, folder_pid), 184);
    assert_eq!(offset_of!(SharedBackdropState, folder_state), 188);
    assert_eq!(offset_of!(SharedBackdropState, folder_windows), 192);
    assert_eq!(offset_of!(SharedBackdropState, start_pinned_panels), 196);
    assert_eq!(offset_of!(SharedBackdropState, start_folder_panels), 200);
    assert_eq!(offset_of!(SharedBackdropState, explorer_tint_argb), 204);
    assert_eq!(offset_of!(SharedBackdropState, start_pinned_tint_argb), 208);
    assert_eq!(offset_of!(SharedBackdropState, start_folder_tint_argb), 212);
    assert_eq!(offset_of!(SharedBackdropState, start_pinned_transparency), 216);
    assert_eq!(offset_of!(SharedBackdropState, start_folder_transparency), 220);
    assert_eq!(offset_of!(SharedBackdropState, settings_tint_argb), 224);
    assert_eq!(offset_of!(SharedBackdropState, settings_transparency), 228);
    assert_eq!(offset_of!(SharedBackdropState, start_refresh), 232);
    assert_eq!(offset_of!(SharedBackdropState, start_confirmed), 236);
    assert_eq!(offset_of!(SharedBackdropState, start_main_level), 240);
    assert_eq!(offset_of!(SharedBackdropState, start_checks), 252);
    assert_eq!(size_of::<SharedBackdropState>(), 256);

    // Local storage only. No shell connection or background worker.
    let mut shared: SharedBackdropState = unsafe { zeroed() };
    let mut engine: TapEngine = unsafe { zeroed() };
    engine.shared_view = core::ptr::addr_of_mut!(shared);
    shared.shell_transparency.store(45, Ordering::Release);
    shared.shell_tint_argb.store(0xFF803010, Ordering::Release);
    let legacy = unsafe { engine.read_shared_settings() };
    assert_eq!(legacy.explorer_transparency, 45);
    assert_eq!(legacy.settings_transparency, 45);
    assert_eq!(legacy.start_pinned_transparency, 0);
    assert_eq!(legacy.start_folder_transparency, 0);
    assert_eq!(legacy.target_tint(HOST_SYSTEM_SETTINGS, TARGET_KIND_SHELL_BACKDROP), 0xFF803010);

    shared.explorer_transparency.store(1, Ordering::Release);
    shared.explorer_tint_argb.store(0xFF1F8B4C, Ordering::Release);
    shared.settings_transparency.store(64, Ordering::Release);
    shared.settings_tint_argb.store(0xFF0078D4, Ordering::Release);
    shared.start_pinned_transparency.store(36, Ordering::Release);
    shared.start_pinned_tint_argb.store(0xFF131216, Ordering::Release);
    shared.start_folder_transparency.store(21, Ordering::Release);
    shared.start_folder_tint_argb.store(0xFFDF2B68, Ordering::Release);
    shared.reserved_search.store(101, Ordering::Release);
    shared.reserved_suggestions.store(58, Ordering::Release);
    let sliders = unsafe { engine.read_shared_settings() };
    assert_eq!(sliders.explorer_transparency, 0);
    assert_eq!(sliders.explorer_tint_argb, 0xFF1F8B4C);
    assert_eq!(sliders.settings_transparency, 63);
    assert_eq!(sliders.target_transparency(HOST_SYSTEM_SETTINGS, TARGET_KIND_SHELL_BACKDROP), 63);
    assert_eq!(sliders.target_tint(HOST_SYSTEM_SETTINGS, TARGET_KIND_SHELL_BACKDROP), 0xFF0078D4);
    assert_eq!(sliders.target_transparency(HOST_START_MENU, TARGET_KIND_START_PINNED), 35);
    assert_eq!(sliders.target_tint(HOST_START_MENU, TARGET_KIND_START_PINNED), 0xFF131216);
    assert_eq!(sliders.target_transparency(HOST_START_MENU, TARGET_KIND_START_FOLDER), 20);
    assert_eq!(sliders.target_tint(HOST_START_MENU, TARGET_KIND_START_FOLDER), 0xFFDF2B68);
    assert_eq!(sliders.target_transparency(HOST_START_MENU, TARGET_KIND_START_SEARCH), 45);
    assert_eq!(sliders.target_transparency(HOST_START_MENU, TARGET_KIND_START_SUGGESTIONS), 45);
    assert_eq!(sliders.shell_transparency, 45);
    shared
        .explorer_transparency
        .store(u32::MAX, Ordering::Release);
    shared
        .settings_transparency
        .store(u32::MAX, Ordering::Release);
    let clamped = unsafe { engine.read_shared_settings() };
    assert_eq!(clamped.explorer_transparency, 100);
    assert_eq!(clamped.settings_transparency, 100);
}

#[test]
fn independent_regions_support_per_surface_colors_and_transparencies() {
    let mut s = BackdropSettings::default_native();
    s.taskbar_transparency = 9;
    s.taskbar_tint_argb = 0xFF112233;
    s.shell_tint_argb = 0xFF803010;
    s.shell_transparency = 50;
    s.explorer_transparency = 73;
    s.explorer_tint_argb = 0xFF206040;
    s.settings_transparency = 25;
    s.settings_tint_argb = 0xFF405090;
    let explorer = ExplorerStyle::from_settings(s);
    assert_eq!(
        (explorer.tint, explorer.transparency),
        (0xFF206040, 73)
    );
    assert_eq!(s.target_transparency(HOST_EXPLORER, TARGET_KIND_FILL), 9);
    assert_eq!(s.target_tint(HOST_EXPLORER, TARGET_KIND_FILL), 0xFF112233);
    assert_eq!(s.target_mode(TARGET_KIND_FILL, 0), MODE_TINTED);
    for (host, kind, rgb, alpha) in [
        (HOST_START_MENU, TARGET_KIND_SHELL_BACKDROP, (0x80, 0x30, 0x10), 128),
        (HOST_START_MENU, TARGET_KIND_SHELL_CLEAR, (0x80, 0x30, 0x10), 0),
        (HOST_START_MENU, TARGET_KIND_START_SEARCH, (0x80, 0x30, 0x10), 128),
        (HOST_START_MENU, TARGET_KIND_START_SUGGESTIONS, (0x80, 0x30, 0x10), 128),
        (HOST_SYSTEM_SETTINGS, TARGET_KIND_SHELL_BACKDROP, (0x40, 0x50, 0x90), 191),
        (HOST_SYSTEM_SETTINGS, TARGET_KIND_SHELL_CLEAR, (0x40, 0x50, 0x90), 0),
    ] {
        let percent = s.target_transparency(host, kind);
        let color = WinColor::tint(s.target_tint(host, kind), percent);
        assert_eq!((color.r, color.g, color.b, color.a), (rgb.0, rgb.1, rgb.2, alpha));
    }
    for percent in 0..=100 {
        s.start_folder_transparency = percent;
        s.start_folder_tint_argb = 0xFF103000 + percent;
        assert_eq!(s.target_transparency(HOST_START_MENU, TARGET_KIND_START_FOLDER), percent);
        assert_eq!(s.target_tint(HOST_START_MENU, TARGET_KIND_START_FOLDER), 0xFF103000 + percent);
        assert!(ExplorerStyle::from_settings(s) == explorer);
    }
    s.shell_transparency = 100;
    assert!(ExplorerStyle::from_settings(s) == explorer);
    assert_eq!(
        s.target_transparency(HOST_SYSTEM_SETTINGS, TARGET_KIND_SHELL_BACKDROP),
        25
    );
    assert!(s.same_settings(&s));
    let mut other = s;
    other.explorer_transparency = 12;
    assert!(s.same_start(&other) && s.same_settings(&other) && s.same_taskbar(&other));
}

#[test]
fn only_the_main_panel_applies_acrylic_and_clear_endpoints_have_zero_alpha() {
    let s = BackdropSettings::default_native();
    for percent in 0..=100 {
        let color = WinColor::tint(0xFF123456, percent);
        assert_eq!(u32::from(color.a), ((100 - percent) * 255 + 50) / 100);
        assert_eq!(
            s.target_mode(TARGET_KIND_START_SEARCH, percent),
            MODE_TINTED
        );
        assert_eq!(
            s.target_mode(TARGET_KIND_START_SUGGESTIONS, percent),
            MODE_TINTED
        );
        let mode = s.target_mode(TARGET_KIND_SHELL_BACKDROP, percent);
        assert_eq!(mode == MODE_FROSTED, percent > 0 && percent < 100);
    }
}

#[test]
fn late_ancestors_cannot_turn_other_button_borders_into_search() {
    let mut nodes: NodeMap = unsafe { zeroed() };
    nodes.insert(1, 0, FLAG_START_MAIN_MENU);
    nodes.insert(3, 2, 0);
    assert_eq!(
        nodes.start_target_matches(TARGET_KIND_START_SEARCH, 3),
        None
    );
    nodes.insert(2, 1, 0);
    assert_eq!(
        nodes.start_target_matches(TARGET_KIND_START_SEARCH, 3),
        Some(false)
    );
    assert_eq!(
        nodes.start_target_matches(TARGET_KIND_START_SUGGESTIONS, 3),
        Some(true)
    );
    nodes.insert(5, 4, 0);
    assert_eq!(
        nodes.start_target_matches(TARGET_KIND_START_SEARCH, 5),
        None
    );
    nodes.insert(4, 1, FLAG_START_SEARCH_BTN);
    assert_eq!(
        nodes.start_target_matches(TARGET_KIND_START_SEARCH, 5),
        Some(true)
    );
    nodes.insert(6, 0, FLAG_START_SEARCH_BTN);
    assert_eq!(
        nodes.start_target_matches(TARGET_KIND_START_SUGGESTIONS, 6),
        Some(false)
    );
}

#[test]
fn explorer_uses_the_shell_tint_and_full_slider_range() {
    let mut settings = BackdropSettings::default_native();
    for color in [0xFF120F16, 0xFF131216, 0xFF8B68E6, 0xFFED5736] {
        settings.shell_tint_argb = color;
        for percent in 0..=100 {
            settings.explorer_transparency = percent;
            let style = ExplorerStyle::from_settings(settings);
            assert_eq!(style.tint, color);
            assert_eq!(style.transparency, percent);
            assert_eq!(style.alpha(), ((100 - percent) * 255 + 50) / 100);
        }
    }
    for percent in [100, u32::MAX] {
        settings.explorer_transparency = percent;
        let clear = ExplorerStyle::from_settings(settings);
        assert!(!clear.frosted);
        assert_eq!(clear.alpha(), 0);
        assert_eq!(clear.pane_pixel(true), 0);
        assert_eq!(clear.pane_pixel(false), 0);
    }
}

#[test]
fn explorer_glass_keeps_caption_tint_and_shades_only_dark_panes() {
    let mut settings = BackdropSettings::default_native();
    settings.shell_tint_argb = 0xFF803010;
    let opaque = ExplorerStyle::from_settings(settings);
    assert_eq!(opaque.pane_pixel(false), 0xFF401808);
    assert_eq!(opaque.pane_pixel(true), 0);
    settings.explorer_transparency = 50;
    let glass = ExplorerStyle::from_settings(settings);
    assert_eq!(glass.alpha(), 128);
    assert_eq!(glass.pane_pixel(false), 0xC0200C04);
    assert_eq!(glass.pane_pixel(true), 0);
    assert_eq!(glass.accent_abgr(), 0xC005102B);
    settings.shell_mode = MODE_TINTED;
    let tinted = ExplorerStyle::from_settings(settings);
    assert_eq!(tinted.accent_abgr(), 0xC005102B);
    assert_eq!(tinted.pane_pixel(true), 0);
    settings.explorer_light = true;
    let light = ExplorerStyle::from_settings(settings);
    assert_eq!(light.pane_pixel(true), 0);
    assert_eq!(light.pane_pixel(false), 0x80401808);
}

#[test]
fn dark_pane_shade_reaches_clear_without_recoloring_text() {
    let mut style = ExplorerStyle::from_settings(BackdropSettings::default_native());
    style.tint = 0xFFB3154D;
    style.border = 0x7AB3154D;
    let mut previous = 255;
    for percent in 0..=100 {
        style.transparency = percent;
        let pixel = style.pane_pixel(true);
        assert_eq!(pixel, 0);
        let actual = style.accent_abgr();
        assert!(actual >> 24 <= previous);
        previous = actual >> 24;
        let premultiplied = style.pane_pixel(false);
        for shift in [0, 8, 16] {
            let blended = (((actual >> shift) & 255) * previous + 127) / 255;
            assert!(blended.abs_diff((premultiplied >> (16 - shift)) & 255) <= 1);
        }
        let mut row = [MARKER_DARK, MARKER_DARK & 0xFFFFFF, 0x00FFFFFF, 0xFF383838];
        finish_row(&mut row, pixel, false);
        assert_eq!(row, [pixel, pixel, 0xFFFFFFFF, 0xFF383838]);
        if percent == 53 {
            assert_eq!(style.border_colorref(), 0x004D15B3);
            assert_eq!(actual, 0xB81B073E);
        }
    }
    assert_eq!(previous, 0);
}

#[cfg(windows)]
#[test]
fn direct_pane_copy_preserves_alpha_in_an_offscreen_gdi_bitmap() {
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(source: *mut c_void) -> *mut c_void;
        fn CreateDIBSection(dc: *mut c_void, info: *const BitmapInfoHeader, usage: u32,
            bits: *mut *mut u32, section: *mut c_void, offset: u32) -> *mut c_void;
        fn SelectObject(dc: *mut c_void, obj: *mut c_void) -> *mut c_void;
        fn StretchDIBits(dc: *mut c_void, x: i32, y: i32, w: i32, h: i32, sx: i32,
            sy: i32, sw: i32, sh: i32, bits: *const u32, info: *const BitmapInfoHeader,
            usage: u32, op: u32) -> i32;
        fn GdiFlush() -> i32;
        fn DeleteObject(obj: *mut c_void) -> i32;
        fn DeleteDC(dc: *mut c_void) -> i32;
    }

    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        assert!(!dc.is_null());
        let info = BitmapInfoHeader { width: 4, height: -3, size_image: 48, ..PANE_BITMAP };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, null_mut(), 0);
        assert!(!bmp.is_null() && !bits.is_null());
        let old = SelectObject(dc, bmp);
        assert!(!old.is_null());
        core::slice::from_raw_parts_mut(bits, 12).fill(0xFFFFFFFF);
        let region = NativeRect { left: 1, top: 1, right: 4, bottom: 3 };
        let copied = copy_pane_pixel(StretchDIBits, dc, &region, 0x78000000);
        GdiFlush();
        let pixels = *bits.cast::<[u32; 12]>();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        assert!(copied);
        assert_eq!(pixels[..5], [0xFFFFFFFF; 5]);
        assert_eq!(pixels[5..8], [0x78000000; 3]);
        assert_eq!(pixels[8], 0xFFFFFFFF);
        assert_eq!(pixels[9..], [0x78000000; 3]);
    }
}

#[test]
fn border_blends_over_tint_in_colorref_order_or_hides() {
    let mut style = ExplorerStyle::from_settings(BackdropSettings::default_native());
    style.tint = 0xFF000000;
    style.border = 0xFF123456;
    assert_eq!(style.border_colorref(), 0x00563412);
    style.border = 0x80FF0000;
    assert_eq!(style.border_colorref(), 0x00000080);
    style.border = 0x00FFFFFF;
    assert_eq!(style.border_colorref(), 0xFFFFFFFE);
}

// The fake HWND points at a local call log. Only these callbacks ever use it.
#[derive(Default)]
struct Frame {
    attributes: Vec<(u32, u32)>,
    margins: Vec<[i32; 4]>,
    accent: Vec<(i32, u32)>,
    redraws: Vec<u32>,
}

unsafe extern "system" fn set_attr(hwnd: *mut c_void, id: u32, data: *const c_void, _: u32) -> i32 {
    (*hwnd.cast::<Frame>())
        .attributes
        .push((id, *data.cast::<u32>()));
    S_OK
}
unsafe extern "system" fn extend(hwnd: *mut c_void, margins: *const DwmMargins) -> i32 {
    let m = *margins;
    (*hwnd.cast::<Frame>())
        .margins
        .push([m.left, m.top, m.right, m.bottom]);
    S_OK
}
unsafe extern "system" fn accent(hwnd: *mut c_void, data: *mut WinCompAttrData) -> i32 {
    let policy = *(*data).data.cast::<AccentPolicy>();
    (*hwnd.cast::<Frame>()).accent.push((policy.accent_state, policy.gradient_color));
    1
}
unsafe extern "system" fn redraw(
    hwnd: *mut c_void,
    _: *const NativeRect,
    _: *mut c_void,
    flags: u32,
) -> i32 {
    (*hwnd.cast::<Frame>()).redraws.push(flags);
    1
}
unsafe extern "system" fn own_pid(_: *mut c_void, pid: *mut u32) -> u32 {
    *pid = std::process::id();
    1
}
unsafe extern "system" fn cabinet_class(_: *mut c_void, name: *mut u16, capacity: i32) -> i32 {
    if capacity < 14 {
        return 0;
    }
    for (i, ch) in "CabinetWClass\0".encode_utf16().enumerate() {
        *name.add(i) = ch;
    }
    13
}

#[test]
fn explorer_first_open_recovers_after_windows_repaints_without_switching_apps() {
    let mut frame = Frame::default();
    let hwnd = core::ptr::addr_of_mut!(frame).cast();
    let mut manager: ExplorerThemeManager = unsafe { zeroed() };
    manager.dwm_set_attr = Some(set_attr);
    manager.dwm_extend = Some(extend);
    manager.redraw_window = Some(redraw);
    manager.set_wca = Some(accent);
    manager.get_wtpid = Some(own_pid);
    manager.get_class_name = Some(cabinet_class);
    let mut settings = BackdropSettings::default_native();
    settings.explorer_tint_argb = 0xFF803010;
    settings.explorer_transparency = 50;
    let style = ExplorerStyle::from_settings(settings);

    unsafe {
        assert_eq!(manager.sync_visible_cabinets(&[hwnd], style, 1000, null_mut()), 1);
        assert_eq!(frame.accent, [(4, 0xC005102B)]);

        assert!(frame.margins.is_empty(), "the title bar covers the glass pane until Explorer loses focus");

        // Explorer paints its system accent over the new frame during startup.
        // No activation or settings change follows.
        frame = Frame::default();
        manager.sync_visible_cabinets(&[hwnd], style, 1200, null_mut());
        assert_eq!(frame.accent, [(4, 0xC005102B)], "first open still needs an app switch");
        assert!(frame.attributes.contains(&(35, 0x00103080)));
        assert!(frame.attributes.contains(&(38, 1)));
        assert!(frame.margins.is_empty(), "a retry must preserve Explorer's native frame too");
        assert_eq!(frame.redraws, [0x485]);

        // Use the latest color for the last pass, then stop touching the frame.
        settings.explorer_tint_argb = 0xFF102030;
        let changed = ExplorerStyle::from_settings(settings);
        manager.sync_visible_cabinets(&[hwnd], changed, 1300, null_mut());
        frame = Frame::default();
        manager.sync_visible_cabinets(&[hwnd], changed, 2000, null_mut());
        assert!(frame.attributes.contains(&(35, 0x00302010)));
        manager.sync_visible_cabinets(&[hwnd], changed, 2750, null_mut());
        manager.sync_visible_cabinets(&[hwnd], changed, 3500, null_mut());
        assert_eq!(frame.redraws, [0x485]);
        assert_eq!(frame.accent.len(), 1);
        assert_eq!(manager.next_refresh, 0);

        frame = Frame::default();
        manager.sync_visible_cabinets(&[hwnd], changed, 4000, hwnd);
        assert_eq!(frame.attributes, [(35, 0x00302010)]);
        assert!(frame.margins.is_empty() && frame.redraws.is_empty() && frame.accent.is_empty());
        assert_eq!(manager.next_refresh, 0);

        manager.sync_visible_cabinets(&[], changed, 4100, null_mut());
        manager.sync_visible_cabinets(&[hwnd], changed, 4200, null_mut());
        assert_eq!(frame.redraws, [0x485], "a reused hidden window is a new opening");
        assert_eq!(manager.next_refresh, 4340);
        manager.restore_all_cabinets(false);
        assert_eq!(manager.next_refresh, 0);
        assert!(frame.attributes.ends_with(&[(35, 0xFFFFFFFF)]));
    }
}

#[test]
fn slider_recolors_client_without_repainting_and_disable_restores_custom_frame() {
    let mut frame = Frame::default();
    // Mirror the DLL's zero-initialized storage. Hooks and brushes stay disabled.
    let mut manager: ExplorerThemeManager = unsafe { zeroed() };
    manager.dwm_set_attr = Some(set_attr);
    manager.dwm_extend = Some(extend);
    manager.redraw_window = Some(redraw);
    manager.set_wca = Some(accent);
    manager.get_wtpid = Some(own_pid);
    manager.get_class_name = Some(cabinet_class);

    let mut c = manager.cabinets[0];
    c.hwnd = core::ptr::addr_of_mut!(frame).cast();
    c.original_backdrop = 4;
    c.original_border = 0x00112233;
    c.original_caption = 0x00445566;
    c.original_accent.gradient_color = 0xCC445566;
    let mut style = ExplorerStyle::from_settings(BackdropSettings::default_native());
    unsafe {
        manager.apply_style_to_cabinet(&mut c, style, true);
    }
    let initial = style.accent_abgr();
    style.transparency = 30;
    unsafe {
        manager.apply_style_to_cabinet(&mut c, style, false);
    }
    assert_eq!(frame.redraws, [0x485], "unchanged shade should not repaint");
    let same_shade = style.accent_abgr();
    style.transparency = 55;
    unsafe {
        manager.apply_style_to_cabinet(&mut c, style, false);
    }
    assert_eq!(frame.attributes, [(34, style.border_colorref()), (35, 0x00161213), (38, 1)]);
    assert!(frame.margins.is_empty());
    assert_eq!(frame.accent, [(4, initial), (4, same_shade), (4, style.accent_abgr())]);
    assert_eq!(frame.redraws, [0x485]);

    style.frosted = false;
    unsafe {
        manager.apply_style_to_cabinet(&mut c, style, false);
    }
    manager.cabinets[0] = c;
    unsafe {
        manager.restore_all_cabinets(false);
    }
    assert_eq!(frame.attributes[3..], [(38, 4), (34, 0x00112233), (35, 0x00445566)]);
    assert!(frame.margins.is_empty());
    assert_eq!(frame.accent[3..], [(2, style.accent_abgr()), (0, 0xCC445566)]);
    assert!(!manager.cabinets[0].active);
    unsafe {
        manager.restore_all_cabinets(false);
    }
    assert_eq!(frame.redraws.len(), 3);
}

#[test]
fn explorer_without_accent_policy_still_extends_and_restores_the_frame() {
    let mut frame = Frame::default();
    let hwnd = core::ptr::addr_of_mut!(frame).cast();
    let mut manager: ExplorerThemeManager = unsafe { zeroed() };
    manager.dwm_set_attr = Some(set_attr);
    manager.dwm_extend = Some(extend);
    manager.get_wtpid = Some(own_pid);
    manager.get_class_name = Some(cabinet_class);
    let style = ExplorerStyle::from_settings(BackdropSettings::default_native());
    unsafe {
        manager.sync_visible_cabinets(&[hwnd], style, 0, null_mut());
        assert_eq!(frame.margins, [[-1; 4]]);
        manager.restore_all_cabinets(false);
    }
    assert_eq!(frame.margins, [[-1; 4], [0; 4]]);
}

#[test]
fn separate_folder_windows_do_not_replace_taskbar_state() {
    assert_eq!(explorer_role(0, 45), HOST_EXPLORER);
    assert_eq!(explorer_role(45, 45), HOST_EXPLORER);
    assert_eq!(explorer_role(45, 89), HOST_FOLDERS);
    unsafe {
        let mut shared: SharedBackdropState = zeroed();
        let mut engine: TapEngine = zeroed();
        engine.shared_view = &mut shared;
        engine.host_kind = HOST_EXPLORER;
        engine.write_host_pid_and_state(45, TAP_STATE_APPLIED);
        engine.publish_folders(2);
        engine.host_kind = HOST_FOLDERS;
        engine.write_host_pid_and_state(89, TAP_STATE_APPLIED);
        engine.publish_folders(4);
        assert_eq!(shared.folder_windows.load(Ordering::Acquire), 4);
        assert_eq!(shared.folder_pid.load(Ordering::Acquire), 89);
        engine.publish_folders(0);
        engine.write_host_pid_and_state(0, TAP_STATE_NONE);
        assert_eq!(shared.tap_explorer_pid.load(Ordering::Acquire), 45);
        assert_eq!(shared.tap_state.load(Ordering::Acquire), TAP_STATE_APPLIED);
        assert_eq!(shared.explorer_themed_windows.load(Ordering::Acquire), 2);
    }
}

#[test]
fn shutdown_releases_only_the_owning_dispatchers_targets_once() {
    #[repr(C)]
    struct FakeDispatcher {
        vtable: *const *const c_void,
        releases: u32,
    }
    unsafe extern "system" fn release(ptr: *mut c_void) -> u32 {
        (*ptr.cast::<FakeDispatcher>()).releases += 1;
        1
    }
    let methods = [null(), null(), release as *const c_void];
    let mut first = FakeDispatcher { vtable: methods.as_ptr(), releases: 0 };
    let mut second = FakeDispatcher { vtable: methods.as_ptr(), releases: 0 };
    let a = core::ptr::addr_of_mut!(first).cast::<c_void>();
    let b = core::ptr::addr_of_mut!(second).cast::<c_void>();
    let mut engine: TapEngine = unsafe { zeroed() };
    for (i, disp) in [a, b, a].into_iter().enumerate() {
        engine.targets[i].active = true;
        engine.targets[i].dispatcher = disp;
    }
    unsafe {
        engine.release_targets(a);
        engine.release_targets(a);
        assert_eq!(first.releases, 2);
        assert_eq!(second.releases, 0);
        assert!(engine.targets[1].active);
        engine.release_targets(b);
        assert_eq!(second.releases, 1);
        assert!(engine.targets.iter().all(|target| !target.active));
    }
}

#[test]
fn paint_slots_reclaim_stale_entries_and_avoid_leaks() {
    unsafe {
        // Clear any leftover slots before testing.
        for slot in PAINT_SLOTS.iter() {
            slot.state.store(0, Ordering::Release);
            slot.hbp.store(0, Ordering::Relaxed);
            slot.hdc.store(0, Ordering::Relaxed);
        }
        for i in 1..=MAX_PAINT_SLOTS {
            assert!(paint_slot_register(0x1000 + i, 0x2000 + i, 64, 32, 100));
        }
        // Full table rejects fresh inserts while all slots are young.
        assert!(!paint_slot_register(0x9999, 0x8888, 64, 32, 200));
        assert!(is_tracked_paint_dc(0x2001 as *mut c_void));

        // Once older than PAINT_SLOT_STALE_MS, an orphaned slot is cleanly reclaimed.
        assert!(paint_slot_register(0x9999, 0x8888, 128, 48, 100 + PAINT_SLOT_STALE_MS));
        assert!(is_tracked_paint_dc(0x8888 as *mut c_void));
        assert_eq!(paint_slot_take(0x9999), Some((128, 48)));
        assert!(!is_tracked_paint_dc(0x8888 as *mut c_void));

        for i in 1..=MAX_PAINT_SLOTS {
            let _ = paint_slot_take(0x1000 + i);
        }
    }
}

#[test]
fn process_object_name_formatting_handles_all_pids() {
    let mut buf = [0u16; 64];
    for (pid, expected) in [(0u32, "Local\\TS.TapMtx.0"), (42, "Local\\TS.TapMtx.42"), (u32::MAX, "Local\\TS.TapMtx.4294967295")] {
        let ptr = format_pid_object_name(b"Local\\TS.TapMtx.", pid, &mut buf);
        let len = unsafe { wstr_len(ptr) };
        let got = String::from_utf16_lossy(&buf[..len]);
        assert_eq!(got, expected);
    }
}

#[test]
fn visual_tree_watcher_retains_and_releases_engine_ref_count() {
    unsafe {
        let mut engine: TapEngine = zeroed();
        engine.ref_count = AtomicU32::new(2);
        let before_cb = ACTIVE_CALLBACKS.load(Ordering::Acquire);
        let watcher = VisualTreeWatcher::create(&mut engine as *mut TapEngine);
        assert!(!watcher.is_null());
        assert_eq!(engine.ref_count.load(Ordering::Acquire), 3);
        assert_eq!(ACTIVE_CALLBACKS.load(Ordering::Acquire), before_cb + 1);
        com_release(watcher as *mut c_void);
        assert_eq!(engine.ref_count.load(Ordering::Acquire), 2);
        assert_eq!(ACTIVE_CALLBACKS.load(Ordering::Acquire), before_cb);
    }
}

#[test]
fn apply_to_target_never_holds_engine_lock_during_com_release() {
    // A fake COM brush whose Release() tries to acquire engine.lock exclusively —
    // would immediately self-deadlock if apply_to_target_on_ui_thread called com_release under self.lock.
    #[repr(C)]
    struct LockProbingObj {
        vtable: *const *const c_void,
        engine: *mut TapEngine,
        releases: AtomicU32,
        lock_acquired_in_release: AtomicU32,
    }
    unsafe extern "system" fn probe_qi(ptr: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> i32 {
        let g = *iid;
        if g == IID_IUIELEMENT || g == IID_ISHAPE || g == IID_IINSPECTABLE {
            *out = ptr;
            S_OK
        } else {
            *out = null_mut();
            E_NOINTERFACE
        }
    }
    unsafe extern "system" fn probe_add_ref(_: *mut c_void) -> u32 { 2 }
    unsafe extern "system" fn probe_release(ptr: *mut c_void) -> u32 {
        let obj = &*(ptr as *const LockProbingObj);
        obj.releases.fetch_add(1, Ordering::AcqRel);
        if !obj.engine.is_null() {
            AcquireSRWLockExclusive(&mut (*obj.engine).lock);
            ReleaseSRWLockExclusive(&mut (*obj.engine).lock);
            obj.lock_acquired_in_release.fetch_add(1, Ordering::AcqRel);
        }
        1
    }
    unsafe extern "system" fn probe_resolve(ptr: *mut c_void, _: *const GUID, out: *mut *mut c_void) -> i32 {
        *out = ptr;
        S_OK
    }
    unsafe extern "system" fn probe_put_brush(_: *mut c_void, _: *mut c_void) -> i32 { S_OK }
    unsafe extern "system" fn probe_get_brush(_: *mut c_void, out: *mut *mut c_void) -> i32 {
        *out = null_mut();
        S_OK
    }
    unsafe extern "system" fn probe_put_opacity(_: *mut c_void, _: f64) -> i32 { S_OK }
    unsafe extern "system" fn probe_get_opacity(_: *mut c_void, out: *mut f64) -> i32 {
        *out = 1.0;
        S_OK
    }

    let mut vtbl: [*const c_void; 16] = [null(); 16];
    vtbl[0] = probe_qi as *const c_void;
    vtbl[1] = probe_add_ref as *const c_void;
    vtbl[2] = probe_release as *const c_void;
    vtbl[3] = probe_resolve as *const c_void;
    vtbl[6] = probe_get_brush as *const c_void;
    vtbl[7] = probe_put_brush as *const c_void;
    vtbl[9] = probe_get_opacity as *const c_void;
    vtbl[10] = probe_put_opacity as *const c_void;

    unsafe {
        let mut engine: TapEngine = zeroed();
        let mut fake_ui = LockProbingObj {
            vtable: vtbl.as_ptr(),
            engine: &mut engine,
            releases: AtomicU32::new(0),
            lock_acquired_in_release: AtomicU32::new(0),
        };
        let mut fake_old_brush = LockProbingObj {
            vtable: vtbl.as_ptr(),
            engine: &mut engine,
            releases: AtomicU32::new(0),
            lock_acquired_in_release: AtomicU32::new(0),
        };
        let mut fake_orig_fill = LockProbingObj {
            vtable: vtbl.as_ptr(),
            engine: &mut engine,
            releases: AtomicU32::new(0),
            lock_acquired_in_release: AtomicU32::new(0),
        };
        engine.targets[0] = TrackedTarget {
            active: true,
            handle: 77,
            kind: TARGET_KIND_FILL,
            brush_iface_kind: BRUSH_IFACE_SHAPE,
            weak_ref: (&mut fake_ui as *mut LockProbingObj).cast(),
            original_fill: (&mut fake_orig_fill as *mut LockProbingObj).cast(),
            applied_brush: (&mut fake_old_brush as *mut LockProbingObj).cast(),
            had_local_fill: true,
            fill_overridden: true,
            ..TrackedTarget::empty()
        };
        // Restoring to disabled clears applied_brush and releases fake_old_brush.
        engine.apply_to_target_on_ui_thread(77, BackdropSettings::default_native());
        assert!(fake_old_brush.releases.load(Ordering::Acquire) >= 1);
        assert_eq!(
            fake_old_brush.lock_acquired_in_release.load(Ordering::Acquire),
            fake_old_brush.releases.load(Ordering::Acquire),
            "com_release ran while engine.lock was held!"
        );
    }
}

#[test]
fn taskbar_transparency_survives_a_missing_fill_brush_and_restores_on_exit() {
    // Some backgrounds can be faded as UIElements even without an IShape fill.
    #[repr(C)]
    struct Element {
        vtable: *const *const c_void,
        opacity: f64,
    }
    unsafe extern "system" fn query(this: *mut c_void, _: *const GUID, out: *mut *mut c_void) -> i32 {
        *out = this;
        S_OK
    }
    unsafe extern "system" fn reference(_: *mut c_void) -> u32 { 1 }
    unsafe extern "system" fn get(this: *mut c_void, out: *mut f64) -> i32 {
        *out = (*(this as *mut Element)).opacity;
        S_OK
    }
    unsafe extern "system" fn put(this: *mut c_void, value: f64) -> i32 {
        (*(this as *mut Element)).opacity = value;
        S_OK
    }
    let mut vtable: [*const c_void; 11] = [null(); 11];
    vtable[0] = query as *const c_void;
    vtable[1] = reference as *const c_void;
    vtable[2] = reference as *const c_void;
    vtable[3] = query as *const c_void;
    vtable[9] = get as *const c_void;
    vtable[10] = put as *const c_void;
    let mut element = Element { vtable: vtable.as_ptr(), opacity: 1.0 };
    unsafe {
        let mut engine: TapEngine = zeroed();
        engine.host_kind = HOST_EXPLORER;
        engine.targets[0] = TrackedTarget {
            active: true, handle: 7, kind: TARGET_KIND_FILL,
            brush_iface_kind: BRUSH_IFACE_NONE,
            weak_ref: (&mut element as *mut Element).cast(),
            ..TrackedTarget::empty()
        };
        let mut s = BackdropSettings::default_native();
        s.taskbar_enabled = true;
        for mode in [MODE_FROSTED, MODE_TINTED, MODE_FADE] {
            s.taskbar_mode = mode;
            for (percent, expected) in [(45, 0.55), (100, 0.0), (0, 1.0), (75, 0.25)] {
                s.taskbar_transparency = percent;
                engine.apply_to_target_on_ui_thread(7, s);
                assert_eq!(element.opacity, expected, "solid taskbar at {percent}% in mode {mode}");
            }
            engine.apply_to_target_on_ui_thread(7, BackdropSettings::default_native());
            assert_eq!(element.opacity, 1.0);
        }
    }
}

#[test]
fn standby_restore_preserves_targets_and_wake_name_formats_pid() {
    let mut buf = [0u16; 64];
    unsafe {
        let ptr = format_pid_object_name(b"Local\\TS.TapWake.", 11128, &mut buf);
        let mut len = 0usize;
        while *ptr.add(len) != 0 { len += 1; }
        let s = String::from_utf16_lossy(&buf[..len]);
        assert_eq!(s, "Local\\TS.TapWake.11128");
    }

    unsafe {
        let mut engine: TapEngine = zeroed();
        engine.host_kind = HOST_EXPLORER;
        engine.standby = AtomicU32::new(1);
        // While in standby, read_shared_settings always returns native defaults even if shared_view is null.
        let s = engine.read_shared_settings();
        assert!(!s.taskbar_enabled);
        assert!(!s.shell_explorer_enabled);
        // close_shared_ipc on an already-null IPC must be a safe no-op.
        engine.close_shared_ipc();
        assert!(engine.shared_view.is_null());
        assert!(engine.shared_mapping.is_null());
        assert!(engine.update_event.is_null());
    }
}

#[test]
fn dll_can_unload_now_blocks_while_callbacks_hooks_or_workers_active() {
    unsafe {
        let orig_obj = ACTIVE_OBJECTS.swap(0, Ordering::AcqRel);
        let orig_cb = ACTIVE_CALLBACKS.swap(0, Ordering::AcqRel);
        let orig_hook = IN_HOOK_CALLS.swap(0, Ordering::AcqRel);
        let orig_workers = ACTIVE_WORKERS.swap(0, Ordering::AcqRel);

        let idle_res = DllCanUnloadNow();

        ACTIVE_CALLBACKS.store(1, Ordering::Release);
        let cb_res = DllCanUnloadNow();
        ACTIVE_CALLBACKS.store(0, Ordering::Release);

        IN_HOOK_CALLS.store(1, Ordering::Release);
        let hook_res = DllCanUnloadNow();
        IN_HOOK_CALLS.store(0, Ordering::Release);

        ACTIVE_WORKERS.store(1, Ordering::Release);
        let worker_res = DllCanUnloadNow();
        ACTIVE_WORKERS.store(0, Ordering::Release);

        ACTIVE_OBJECTS.store(orig_obj, Ordering::Release);
        ACTIVE_CALLBACKS.store(orig_cb, Ordering::Release);
        IN_HOOK_CALLS.store(orig_hook, Ordering::Release);
        ACTIVE_WORKERS.store(orig_workers, Ordering::Release);

        assert_eq!(idle_res, S_OK, "DllCanUnloadNow must return S_OK when completely idle");
        assert_eq!(cb_res, S_FALSE, "DllCanUnloadNow must return S_FALSE while ACTIVE_CALLBACKS > 0");
        assert_eq!(hook_res, S_FALSE, "DllCanUnloadNow must return S_FALSE while IN_HOOK_CALLS > 0");
        assert_eq!(worker_res, S_FALSE, "DllCanUnloadNow must return S_FALSE while ACTIVE_WORKERS > 0");
    }

    let src = include_str!("../src/tap/backdrop_tap.rs");
    let start_fn = src.split_once("unsafe fn start_worker(").unwrap().1
        .split_once("unsafe fn apply_to_target_on_ui_thread").unwrap().0;
    assert!(
        start_fn.contains("GetModuleHandleExW("),
        "start_worker must pin the module synchronously before CreateThread"
    );
    assert!(
        src.contains("unsafe fn mark_start_layout_locked(") && !src.contains("unsafe fn mark_start_layout(&self)"),
        "mark_start_layout must only read self.update_event while engine.lock is held"
    );
}

#[test]
fn promote_matched_target_holds_no_strong_ref_to_xaml_elements_and_retires_dead_targets() {
    // Regression test for SystemSettings.exe 0xc000027b (E_INVALIDARG) crash when navigating
    // to Personalization -> Background / changing wallpaper:
    // Holding strong COM refs (ui_element/dep_obj/brush_iface) to PaneRoot inside SplitView's
    // ControlTemplate pinned the detached template tree alive during CFrameworkElement::ApplyTemplate,
    // leaving PaneContentGrid associated with the old Border so the new template's TemplateBinding
    // failed with E_INVALIDARG.
    const TEST_IID_IINSPECTABLE: GUID = GUID {
        data1: 0xAF86E2E0, data2: 0xB12D, data3: 0x4C6A,
        data4: [0x9C, 0x5A, 0xD7, 0xAA, 0x65, 0x10, 0x1E, 0x90],
    };
    const TEST_IID_IWEAKREFERENCESOURCE: GUID = GUID {
        data1: 0x00000038, data2: 0x0000, data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    #[repr(C)]
    struct ComFace {
        vtable: *const *const c_void,
        owner: *mut FakeElement,
    }
    #[repr(C)]
    struct FakeWeak {
        vtable: *const *const c_void,
        owner: *mut FakeElement,
        weak_refs: AtomicU32,
    }
    struct FakeElement {
        insp: ComFace,
        ui: ComFace,
        dep: ComFace,
        panel: ComFace,
        weak_src: ComFace,
        weak: FakeWeak,
        strong_refs: AtomicU32,
        get_bg_calls: AtomicU32,
        put_bg_calls: AtomicU32,
    }
    #[repr(C)]
    struct FakeDiag {
        vtable: *const *const c_void,
        elem: *mut FakeElement,
    }

    unsafe extern "system" fn elem_qi(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> i32 {
        let face = &*(this as *const ComFace);
        let elem = &mut *face.owner;
        let g = *iid;
        let ptr: *mut c_void = if g == IID_IUNKNOWN || g == TEST_IID_IINSPECTABLE {
            (&mut elem.insp as *mut ComFace).cast()
        } else if g == IID_IUIELEMENT {
            (&mut elem.ui as *mut ComFace).cast()
        } else if g == IID_IDEPENDENCYOBJECT {
            (&mut elem.dep as *mut ComFace).cast()
        } else if g == IID_IPANEL {
            (&mut elem.panel as *mut ComFace).cast()
        } else if g == TEST_IID_IWEAKREFERENCESOURCE {
            (&mut elem.weak_src as *mut ComFace).cast()
        } else {
            *out = null_mut();
            return E_NOINTERFACE;
        };
        elem.strong_refs.fetch_add(1, Ordering::AcqRel);
        *out = ptr;
        S_OK
    }
    unsafe extern "system" fn elem_add_ref(this: *mut c_void) -> u32 {
        let face = &*(this as *const ComFace);
        (*face.owner).strong_refs.fetch_add(1, Ordering::AcqRel) + 1
    }
    unsafe extern "system" fn elem_release(this: *mut c_void) -> u32 {
        let face = &*(this as *const ComFace);
        (*face.owner).strong_refs.fetch_sub(1, Ordering::AcqRel) - 1
    }
    unsafe extern "system" fn dep_get_disp(_: *mut c_void, out: *mut *mut c_void) -> i32 {
        *out = null_mut();
        S_OK
    }
    unsafe extern "system" fn panel_get_bg(this: *mut c_void, out: *mut *mut c_void) -> i32 {
        let face = &*(this as *const ComFace);
        assert!((*face.owner).strong_refs.load(Ordering::Acquire) > 0, "accessed destroyed XAML element!");
        (*face.owner).get_bg_calls.fetch_add(1, Ordering::AcqRel);
        *out = null_mut();
        S_OK
    }
    unsafe extern "system" fn panel_put_bg(this: *mut c_void, _: *mut c_void) -> i32 {
        let face = &*(this as *const ComFace);
        assert!((*face.owner).strong_refs.load(Ordering::Acquire) > 0, "mutated destroyed XAML element!");
        (*face.owner).put_bg_calls.fetch_add(1, Ordering::AcqRel);
        S_OK
    }
    unsafe extern "system" fn ui_get_op(_: *mut c_void, out: *mut f64) -> i32 { *out = 1.0; S_OK }
    unsafe extern "system" fn ui_put_op(_: *mut c_void, _: f64) -> i32 { S_OK }
    unsafe extern "system" fn weak_src_get(this: *mut c_void, out: *mut *mut c_void) -> i32 {
        let face = &*(this as *const ComFace);
        let elem = &mut *face.owner;
        elem.weak.weak_refs.fetch_add(1, Ordering::AcqRel);
        *out = (&mut elem.weak as *mut FakeWeak).cast();
        S_OK
    }
    unsafe extern "system" fn weak_add_ref(this: *mut c_void) -> u32 {
        (*(this as *const FakeWeak)).weak_refs.fetch_add(1, Ordering::AcqRel) + 1
    }
    unsafe extern "system" fn weak_release(this: *mut c_void) -> u32 {
        (*(this as *const FakeWeak)).weak_refs.fetch_sub(1, Ordering::AcqRel) - 1
    }
    unsafe extern "system" fn weak_resolve(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> i32 {
        let w = &*(this as *const FakeWeak);
        let elem = &mut *w.owner;
        if elem.strong_refs.load(Ordering::Acquire) == 0 {
            *out = null_mut();
            return S_OK;
        }
        elem_qi((&mut elem.insp as *mut ComFace).cast(), iid, out)
    }
    unsafe extern "system" fn diag_get_insp(this: *mut c_void, _: u64, out: *mut *mut c_void) -> i32 {
        let d = &*(this as *const FakeDiag);
        let elem = &mut *d.elem;
        elem.strong_refs.fetch_add(1, Ordering::AcqRel);
        *out = (&mut elem.insp as *mut ComFace).cast();
        S_OK
    }

    let mut base_vtbl: [*const c_void; 16] = [null(); 16];
    base_vtbl[0] = elem_qi as *const c_void;
    base_vtbl[1] = elem_add_ref as *const c_void;
    base_vtbl[2] = elem_release as *const c_void;

    let mut ui_vtbl = base_vtbl;
    ui_vtbl[9] = ui_get_op as *const c_void;
    ui_vtbl[10] = ui_put_op as *const c_void;

    let mut dep_vtbl = base_vtbl;
    dep_vtbl[11] = dep_get_disp as *const c_void;

    let mut panel_vtbl = base_vtbl;
    panel_vtbl[7] = panel_get_bg as *const c_void;
    panel_vtbl[8] = panel_put_bg as *const c_void;

    let mut weak_src_vtbl = base_vtbl;
    weak_src_vtbl[3] = weak_src_get as *const c_void;

    let mut weak_vtbl: [*const c_void; 4] = [null(); 4];
    weak_vtbl[1] = weak_add_ref as *const c_void;
    weak_vtbl[2] = weak_release as *const c_void;
    weak_vtbl[3] = weak_resolve as *const c_void;

    let mut diag_vtbl: [*const c_void; 8] = [null(); 8];
    diag_vtbl[6] = diag_get_insp as *const c_void;

    unsafe {
        let mut elem = Box::new(FakeElement {
            insp: ComFace { vtable: base_vtbl.as_ptr(), owner: null_mut() },
            ui: ComFace { vtable: ui_vtbl.as_ptr(), owner: null_mut() },
            dep: ComFace { vtable: dep_vtbl.as_ptr(), owner: null_mut() },
            panel: ComFace { vtable: panel_vtbl.as_ptr(), owner: null_mut() },
            weak_src: ComFace { vtable: weak_src_vtbl.as_ptr(), owner: null_mut() },
            weak: FakeWeak { vtable: weak_vtbl.as_ptr(), owner: null_mut(), weak_refs: AtomicU32::new(0) },
            strong_refs: AtomicU32::new(1), // Simulated visual tree owner holds the sole strong ref.
            get_bg_calls: AtomicU32::new(0),
            put_bg_calls: AtomicU32::new(0),
        });
        let owner_ptr: *mut FakeElement = &mut *elem;
        elem.insp.owner = owner_ptr;
        elem.ui.owner = owner_ptr;
        elem.dep.owner = owner_ptr;
        elem.panel.owner = owner_ptr;
        elem.weak_src.owner = owner_ptr;
        elem.weak.owner = owner_ptr;

        let mut diag = FakeDiag { vtable: diag_vtbl.as_ptr(), elem: owner_ptr };
        let mut engine: TapEngine = zeroed();
        engine.host_kind = HOST_SYSTEM_SETTINGS;

        let mut settings = BackdropSettings::default_native();
        settings.shell_settings_enabled = true;

        assert!(engine.promote_matched_target((&mut diag as *mut FakeDiag).cast(), 42, TARGET_KIND_SHELL_CLEAR, settings));

        // CRITICAL: TapEngine MUST NOT hold any strong COM reference to the promoted XAML element,
        // otherwise SplitView::ApplyTemplate cannot synchronously destroy the old PaneRoot.
        assert_eq!(
            elem.strong_refs.load(Ordering::Acquire),
            1,
            "promote_matched_target must hold only an IWeakReference, never strong COM refs to XAML elements"
        );
        assert!(elem.weak.weak_refs.load(Ordering::Acquire) >= 1);

        // Applying while element is alive resolves transiently and releases all strong refs before returning.
        engine.apply_to_target_on_ui_thread(42, settings);
        assert_eq!(
            elem.strong_refs.load(Ordering::Acquire),
            1,
            "apply_to_target_on_ui_thread must release all resolved strong COM refs before returning"
        );
        assert!(elem.get_bg_calls.load(Ordering::Acquire) >= 1);

        // Simulate SplitView::ApplyTemplate detaching and synchronously destroying old PaneRoot
        // BEFORE OnVisualTreeChange(Remove) arrives.
        elem.strong_refs.store(0, Ordering::Release);
        let prev_calls = elem.get_bg_calls.load(Ordering::Acquire);
        engine.apply_to_target_on_ui_thread(42, settings);
        assert_eq!(elem.get_bg_calls.load(Ordering::Acquire), prev_calls);
        assert!(!engine.targets[0].active, "dead weak-ref target must be retired automatically");
        assert_eq!(elem.weak.weak_refs.load(Ordering::Acquire), 0, "retired target must release its IWeakReference");
    }
}

#[test]
fn settings_host_skips_advise_visual_tree_and_classifies_shell_skeleton() {
    // SystemSettings MUST NOT call AdviseVisualTreeChange because Windows.UI.Xaml's
    // Diagnostics::RuntimeObjectCache pins every visual tree element strongly, causing
    // SplitView::ApplyTemplate (PaneRoot) to crash with E_INVALIDARG (0xc000027b).
    assert!(should_advise_visual_tree(HOST_EXPLORER));
    assert!(should_advise_visual_tree(HOST_START_MENU));
    assert!(!should_advise_visual_tree(HOST_FOLDERS));
    assert!(!should_advise_visual_tree(HOST_SYSTEM_SETTINGS));

    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    unsafe {
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Border").as_ptr(), w("").as_ptr(), true),
            TARGET_KIND_SHELL_BACKDROP
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Border").as_ptr(), w("").as_ptr(), false),
            0
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Border").as_ptr(), w("Named").as_ptr(), true),
            0
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Page").as_ptr(), w("").as_ptr(), false),
            TARGET_KIND_SHELL_CLEAR
        );
        assert_eq!(
            settings_element_kind(w("SystemSettings.View.PersonalizationBackgroundPage").as_ptr(), w("").as_ptr(), false),
            TARGET_KIND_SHELL_CLEAR
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Grid").as_ptr(), w("PaneRoot").as_ptr(), false),
            TARGET_KIND_SHELL_CLEAR
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Grid").as_ptr(), w("SettingsPageBackground").as_ptr(), false),
            TARGET_KIND_SHELL_CLEAR
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Grid").as_ptr(), w("SettingsPageBackground2").as_ptr(), false),
            TARGET_KIND_SHELL_CLEAR
        );
        assert_eq!(
            settings_element_kind(w("Windows.UI.Xaml.Controls.Grid").as_ptr(), w("RootGrid").as_ptr(), false),
            0
        );

        // Container skeleton types descend; leaf widgets and list items are pruned.
        for container in [
            "Windows.UI.Xaml.Controls.Frame",
            "Windows.UI.Xaml.Controls.ContentPresenter",
            "Windows.UI.Xaml.Controls.Page",
            "Windows.UI.Xaml.Controls.Grid",
            "Windows.UI.Xaml.Controls.Border",
            "Windows.UI.Xaml.Controls.SplitView",
            "Windows.UI.Xaml.Controls.NavigationView",
            "Windows.UI.Xaml.Controls.ContentControl",
            "Windows.UI.Xaml.Controls.ScrollViewer",
        ] {
            assert!(settings_should_descend(w(container).as_ptr()), "must descend into {container}");
        }
        for leaf in [
            "Windows.UI.Xaml.Controls.TextBlock",
            "Windows.UI.Xaml.Controls.Image",
            "Windows.UI.Xaml.Controls.Button",
            "Windows.UI.Xaml.Controls.ComboBox",
            "Windows.UI.Xaml.Controls.ListView",
            "Windows.UI.Xaml.Controls.NavigationViewItem",
            "Windows.UI.Xaml.Shapes.Rectangle",
            "Windows.UI.Xaml.Controls.FontIcon",
            "Windows.UI.Xaml.Controls.Primitives.ScrollBar",
        ] {
            assert!(!settings_should_descend(w(leaf).as_ptr()), "should prune leaf {leaf}");
        }
    }
}

#[test]
fn settings_host_releases_xaml_diagnostics_immediately_while_keeping_dispatcher() {
    // Regression test for SystemSettings.exe 0xc000027b (E_INVALIDARG) crash when
    // navigating to Personalization -> Background or changing wallpaper:
    // DebugTool::CreateDiagnostics sets RuntimeEnabledFeatureDetector::SetFeatureOverride(5, true)
    // and only ~XamlDiagnostics() resets it to false. Retaining any COM reference to punk_site
    // (site/xaml_diag/vts) keeps XamlDiagnostics alive forever and crashes SplitView::ApplyTemplate.
    #[repr(C)]
    struct FakeDisp {
        vtable: *const *const c_void,
        refs: AtomicU32,
    }
    #[repr(C)]
    struct FakeSite {
        vtable: *const *const c_void,
        refs: AtomicU32,
        disp: *mut FakeDisp,
    }
    unsafe extern "system" fn disp_qi(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> i32 {
        if *iid == IID_ICOREDISPATCHER || *iid == IID_IINSPECTABLE || *iid == IID_IUNKNOWN {
            (*(this as *const FakeDisp)).refs.fetch_add(1, Ordering::AcqRel);
            *out = this;
            S_OK
        } else {
            *out = null_mut();
            E_NOINTERFACE
        }
    }
    unsafe extern "system" fn disp_add(this: *mut c_void) -> u32 {
        (*(this as *const FakeDisp)).refs.fetch_add(1, Ordering::AcqRel) + 1
    }
    unsafe extern "system" fn disp_rel(this: *mut c_void) -> u32 {
        (*(this as *const FakeDisp)).refs.fetch_sub(1, Ordering::AcqRel) - 1
    }
    unsafe extern "system" fn site_qi(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> i32 {
        if *iid == IID_IXAMLDIAGNOSTICS || *iid == IID_IVISUALTREESERVICE || *iid == IID_IUNKNOWN {
            (*(this as *const FakeSite)).refs.fetch_add(1, Ordering::AcqRel);
            *out = this;
            S_OK
        } else {
            *out = null_mut();
            E_NOINTERFACE
        }
    }
    unsafe extern "system" fn site_add(this: *mut c_void) -> u32 {
        (*(this as *const FakeSite)).refs.fetch_add(1, Ordering::AcqRel) + 1
    }
    unsafe extern "system" fn site_rel(this: *mut c_void) -> u32 {
        (*(this as *const FakeSite)).refs.fetch_sub(1, Ordering::AcqRel) - 1
    }
    unsafe extern "system" fn site_get_disp(this: *mut c_void, out: *mut *mut c_void) -> i32 {
        let d = (*(this as *const FakeSite)).disp;
        (*d).refs.fetch_add(1, Ordering::AcqRel);
        *out = d.cast();
        S_OK
    }

    let disp_vtbl: [*const c_void; 4] = [
        disp_qi as *const c_void,
        disp_add as *const c_void,
        disp_rel as *const c_void,
        null(),
    ];
    let site_vtbl: [*const c_void; 4] = [
        site_qi as *const c_void,
        site_add as *const c_void,
        site_rel as *const c_void,
        site_get_disp as *const c_void,
    ];

    unsafe {
        let mut disp = FakeDisp { vtable: disp_vtbl.as_ptr(), refs: AtomicU32::new(1) };
        let mut site = FakeSite { vtable: site_vtbl.as_ptr(), refs: AtomicU32::new(1), disp: &mut disp };
        let mut engine: TapEngine = zeroed();
        engine.host_kind = HOST_SYSTEM_SETTINGS;

        engine.bind_site_for_host((&mut site as *mut FakeSite).cast());

        assert_eq!(
            site.refs.load(Ordering::Acquire),
            1,
            "SystemSettings must not retain any COM reference to XamlDiagnostics so ~XamlDiagnostics resets feature overrides"
        );
        assert!(engine.site.is_null() && engine.xaml_diag.is_null() && engine.vts.is_null());
        assert_eq!(engine.settings_dispatcher, (&mut disp as *mut FakeDisp).cast());
        assert_eq!(disp.refs.load(Ordering::Acquire), 2);

        com_release(engine.settings_dispatcher);
        assert_eq!(disp.refs.load(Ordering::Acquire), 1);
    }

    let src = include_str!("../src/tap/backdrop_tap.rs");
    let set_site_fn = src.split_once("unsafe extern \"system\" fn site_set_site(").unwrap().1
        .split_once("unsafe extern \"system\" fn site_get_site(").unwrap().0;
    assert!(
        set_site_fn.contains("detected_host != HOST_SYSTEM_SETTINGS"),
        "site_set_site must avoid retaining punk_site on TapSite for HOST_SYSTEM_SETTINGS"
    );
}
