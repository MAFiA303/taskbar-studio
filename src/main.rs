#![cfg_attr(not(test), windows_subsystem = "windows")]

mod autohide;
mod backdrop;
mod background;
mod cleaner;
mod compact;
mod controller;
mod d2d;
mod overlay;
mod palette;
mod recovery;
mod split;
mod startup;
mod studio_ui;
mod theme;
mod tray_menu;
mod win32;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = if args.len() > 1 && args[1] == "--attach-tap" {
        backdrop::run_attach_cli(&args[1..])
    } else if args.len() > 1 && args[1] == recovery::ARGUMENT {
        recovery::BackdropRecovery::run(&args[1..])
    } else if args.len() > 1 && args[1] == cleaner::SERVICE_OP_ARG {
        cleaner::run_service_op_cli(&args[1..])
    } else if args.iter().any(|a| a == "--settings") {
        studio_ui::run_settings()
    } else {
        let minimized = args.iter().any(|a| a == startup::MINIMIZED_ARG);
        background::run(minimized)
    };
    if code != 0 {
        std::process::exit(code);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::ptr::null_mut;

    use crate::autohide::TaskbarPosition;
    use crate::backdrop::{BackdropMode, BackdropStatus, ShellThemeConfig, TaskbarBackdrop};
    use crate::background::{build_tray_menu_items, EXPLORER_HIGH_CONTRAST, SHELL_REPAIRING};
    use crate::compact::{CompactTaskbar, TaskbarLayout};
    use crate::controller::TaskbarController;
    use crate::d2d::{write_bgra_png, RectF};
    use crate::palette::{
        GlassLevels, StudioCommand, SurfaceColors, SwatchPalette, ALL_SURFACES, SURFACE_EXPLORER,
        SURFACE_SETTINGS, SURFACE_START, SURFACE_START_FOLDERS, SURFACE_START_PINNED,
        SURFACE_TASKBAR,
    };
    use crate::studio_ui::{render_offscreen_bgra, HitId, PopupMode, SliderId, StudioState};
    use crate::tray_menu::{self, TrayMenuLayout};
    use crate::win32::{
        get_window_pid, utf16, CreateRectRgn, CreateWindowExW, DeleteObject, DestroyWindow,
        GetWindowRgn, ScreenRect, SetWindowRgn,
    };

    #[test]
    fn folder_window_count_saturates_cleanly() {
        assert_eq!(TaskbarBackdrop::count_folder_windows(0, 1), 1);
        assert_eq!(TaskbarBackdrop::count_folder_windows(2, 3), 5);
        assert_eq!(TaskbarBackdrop::count_folder_windows(32, 32), 61);
        assert_eq!(TaskbarBackdrop::count_folder_windows(-1, 4), 4);
    }

    #[test]
    fn swatch_palette_lru_and_protection() {
        let mut p = SwatchPalette::new();
        assert_eq!(p.count(), 6);
        assert_eq!(p.get(0), 0xDF2B68);
        assert_eq!(p.get(1), 0x8D6BE6);

        // Slot 0 protected -> slot 1 replaced
        assert!(p.remember(0x112233, &[0xDF2B68]));
        assert_eq!(p.get(0), 0xDF2B68);
        assert_eq!(p.get(1), 0x112233);

        // Using slot 2 promotes it to MRU so slot 3 becomes next LRU eviction
        assert!(p.remember(0xB3154D, &[0xDF2B68]));
        assert!(p.remember(0x445566, &[0xDF2B68]));
        assert_eq!(p.get(2), 0xB3154D);
        assert_eq!(p.get(3), 0x445566);

        // All 6 in use -> never evict
        let all = *p.colors();
        assert!(!p.remember(0x778899, &all));
        assert_eq!(*p.colors(), all);

        let saved = p.serialize();
        let mut loaded = SwatchPalette::new();
        loaded.load(&saved);
        assert_eq!(*loaded.colors(), *p.colors());
        loaded.load("corrupt");
        assert_eq!(loaded.get(0), 0xDF2B68);
    }

    #[test]
    fn tray_menu_compact_black_layout_and_hit_test() {
        let items = build_tray_menu_items(false, true, true, true, false);
        assert_eq!(items.len(), 6);
        assert_eq!(items[0].text, "Auto-hide taskbar");
        assert!(!items[0].checked);
        assert_eq!(items[1].text, "Extend under taskbar");
        assert!(items[1].checked);
        assert!(items[2].is_separator);
        assert_eq!(items[3].text, "Pause background apps");
        assert!(items[4].is_separator);
        assert_eq!(items[5].text, "Exit");

        let with_restore = build_tray_menu_items(false, true, true, true, true);
        assert_eq!(with_restore.len(), 7);
        assert_eq!(with_restore[4].text, "Restore paused apps");

        let layout = tray_menu::measure_for_test(&items, 144);
        assert!(layout.width >= 250 && layout.height > 0);
        for (i, it) in items.iter().enumerate() {
            let mid_y = layout.item_tops[i] + layout.item_heights[i] / 2;
            let expected = if it.is_separator { -1 } else { i as i32 };
            assert_eq!(layout.hit_test(layout.width / 2, mid_y, &items), expected);
        }
        assert_eq!(layout.hit_test(-1, 10, &items), -1);
        assert_eq!(layout.hit_test(layout.width, 10, &items), -1);

        let (x, y) = TrayMenuLayout::anchor_rect(1910, 1060, layout.width, layout.height, 0, 0, 1920, 1080, 6);
        assert!(x >= 6 && x + layout.width <= 1914 && y >= 6 && y + layout.height <= 1054);

        let (pixels, w, h) = tray_menu::render_preview_bgra(&with_restore, 144, 3);
        let sample = ((2 * w + 2) * 4) as usize;
        assert_eq!((pixels[sample], pixels[sample + 1], pixels[sample + 2]), (0x0D, 0x0A, 0x0B));

        if let Ok(dir) = std::env::var("TASKBAR_STUDIO_PREVIEW_DIR") {
            let _ = write_bgra_png(&PathBuf::from(dir).join("rust-tray-menu.png"), &pixels, w as u32, h as u32);
        }
    }

    // Regression for reported bug (2026-12-13): compact taskbar must re-apply after Explorer resets HRGN!
    #[test]
    fn compact_taskbar_reapplies_after_external_hrgn_reset() {
        let cls = utf16("STATIC");
        let empty = utf16("");
        let dummy = unsafe {
            CreateWindowExW(0x0000_0080, cls.as_ptr(), empty.as_ptr(), 0, 0, 0, 3440, 48, null_mut(), null_mut(), null_mut(), null_mut())
        };
        assert!(!dummy.is_null());
        let mut shape = CompactTaskbar::new();
        let pid = get_window_pid(dummy);
        let bar = ScreenRect::new(0.0, 1392.0, 3440.0, 48.0);
        let layout = TaskbarLayout {
            window: dummy,
            process_id: pid,
            bounds: bar,
            scale: 1.0,
            sections: Some(vec![
                ScreenRect::new(1200.0, 0.0, 900.0, 48.0),
                ScreenRect::new(3100.0, 0.0, 340.0, 48.0),
            ]),
            unavailable_reason: None,
        };
        let pos = TaskbarPosition {
            window: dummy,
            bar,
            screen: ScreenRect::new(0.0, 0.0, 3440.0, 1440.0),
            scale: 1.0,
        };

        assert!(shape.apply(&layout, &pos, 22));
        // Simulate Explorer full-bar SIMPLEREGION reset (Auto-hide / Extend under taskbar)
        let full = unsafe { CreateRectRgn(0, 0, 3440, 48) };
        assert_ne!(unsafe { SetWindowRgn(dummy, full, 0) }, 0);
        assert!(shape.apply(&layout, &pos, 22), "Must detect full-bar HRGN reset and re-apply compact.");

        let probe = unsafe { CreateRectRgn(0, 0, 0, 0) };
        let rtype = unsafe { GetWindowRgn(dummy, probe) };
        unsafe { DeleteObject(probe); }
        assert_eq!(rtype, 3, "Must restore COMPLEXREGION (3).");

        // Simulate Explorer NULL HRGN clear
        assert_ne!(unsafe { SetWindowRgn(dummy, null_mut(), 0) }, 0);
        assert!(shape.apply(&layout, &pos, 22), "Must detect NULL HRGN reset and re-apply compact.");

        // Steady tick with intact compact region stays a zero-repaint no-op
        assert!(!shape.apply(&layout, &pos, 22));

        shape.restore();
        unsafe { DestroyWindow(dummy); }
    }

    #[test]
    fn settings_migration_and_roundtrip() {
        let path = std::env::temp_dir().join(format!("TaskbarStudio.RustTest.{}.xml", unsafe { crate::win32::GetCurrentProcessId() }));
        std::fs::write(&path, "<StudioSettings shellTransparency=\"37\" />").unwrap();
        {
            let mut c = TaskbarController::new(path.clone());
            assert_eq!(c.start_transparency(), 37);
            assert_eq!(c.explorer_transparency(), 37);
            assert_eq!(c.settings_transparency(), 37);
            assert_eq!(c.general_transparency(), 37);
            assert_eq!(c.transparency(), 0);
            assert_eq!(c.linked_transparency(), SURFACE_EXPLORER | SURFACE_START | SURFACE_SETTINGS);

            let mut lv = GlassLevels::default();
            lv.load("<StudioSettings transparency=\"50\" explorerTransparency=\"53\" startTransparency=\"53\" />");
            assert_eq!(lv.linked, SURFACE_EXPLORER | SURFACE_START | SURFACE_SETTINGS);
            assert_eq!(lv.general, 53);
            assert_eq!(lv.settings, 53);

            let mut upg = GlassLevels::default();
            upg.load("<StudioSettings transparency=\"50\" startTransparency=\"53\" explorerTransparency=\"65\" generalTransparency=\"53\" linkedTransparency=\"4\" />");
            assert_eq!(upg.linked, SURFACE_START | SURFACE_SETTINGS);

            for mask in 0..=63 {
                let mut s = GlassLevels::default();
                s.linked = mask;
                s.set(StudioCommand::SetGeneralTransparency, 70);
                s.set(StudioCommand::SetTransparency, 12);
                s.set(StudioCommand::SetStartTransparency, 31);
                s.set(StudioCommand::SetExplorerTransparency, 80);
                s.set(StudioCommand::SetSettingsTransparency, 42);
                s.set(StudioCommand::SetStartPinnedTransparency, 25);
                s.set(StudioCommand::SetStartFoldersTransparency, 15);
                let exp_start = if (mask & 4) != 0 { 70 } else { 31 };
                assert_eq!(s.taskbar, if (mask & 1) != 0 { 70 } else { 12 });
                assert_eq!(s.explorer, if (mask & 2) != 0 { 70 } else { 80 });
                assert_eq!(s.start, exp_start);
                assert_eq!(s.settings, if (mask & 32) != 0 { 70 } else { 42 });
                assert_eq!(s.start_pinned, if (mask & 8) != 0 { exp_start } else { 25 });
                assert_eq!(s.start_folders, if (mask & 16) != 0 { exp_start } else { 15 });
                s.set(StudioCommand::SetTransparencyLink, 256 | SURFACE_SETTINGS);
                assert_eq!(s.settings, 70);
                s.set(StudioCommand::SetTransparencyLink, SURFACE_SETTINGS);
                s.set(StudioCommand::SetGeneralTransparency, 19);
                assert_eq!(s.settings, 70);
            }

            c.set_shell_transparency(StudioCommand::SetGeneralTransparency, 62);
            c.set_shell_transparency(StudioCommand::SetTransparencyLink, SURFACE_START);
            c.set_shell_transparency(StudioCommand::SetStartTransparency, -1);
            c.set_shell_transparency(StudioCommand::SetTransparencyLink, SURFACE_EXPLORER);
            c.set_shell_transparency(StudioCommand::SetExplorerTransparency, 101);
            c.set_shell_transparency(StudioCommand::SetTransparencyLink, SURFACE_SETTINGS);
            c.set_shell_transparency(StudioCommand::SetSettingsTransparency, 48);
            c.set_shell_transparency(StudioCommand::SetStartPinnedTransparency, 35);
            c.set_shell_transparency(StudioCommand::SetStartFoldersTransparency, 20);

            c.set_surface_color(0xDF2B68);
            c.set_surface_color((2 << 24) | 0x1A9E78);
            c.set_surface_color((4 << 24) | 0x123456);
            c.set_surface_color((6 << 24) | 0x0078D4);
            assert_eq!(c.read_color_slot(0), 0xDF2B68);
            assert_eq!(c.read_color_slot(2), 0x1A9E78);
            assert_eq!(c.read_color_slot(4), 0x123456);
            assert_eq!(c.read_color_slot(6), 0x0078D4);
            assert_eq!(c.read_color_slot(5), SurfaceColors::default_start_panel_rgb(0xDF2B68));
            assert_eq!(c.swatches.get(0), 0xDF2B68);

            c.save().unwrap();
            let saved = TaskbarController::new(path.clone());
            assert_eq!(saved.start_transparency(), 0);
            assert_eq!(saved.explorer_transparency(), 100);
            assert_eq!(saved.settings_transparency(), 48);
            assert_eq!(saved.start_pinned_transparency(), 35);
            assert_eq!(saved.start_folders_transparency(), 20);
            assert_eq!(saved.linked_transparency(), 0);
            assert_eq!(saved.general_transparency(), 62);
            assert_eq!(saved.read_color_slot(2), 0x1A9E78);
            assert_eq!(saved.read_color_slot(4), 0x123456);
            assert_eq!(saved.read_color_slot(6), 0x0078D4);
            assert_eq!(saved.swatches.get(0), 0xDF2B68);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn shared_memory_publication_offsets_and_counts() {
        let mut buf = [0u8; 256];
        let mut host = TaskbarBackdrop::new();
        let pid = 12345u32;
        host.attach_test_view(buf.as_mut_ptr(), pid);

        let read_i = |b: &[u8; 256], off: usize| -> i32 {
            i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
        };
        let write_i = |b: &mut [u8; 256], off: usize, v: i32| {
            b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };

        let mut shell = ShellThemeConfig {
            start_menu: true, file_explorer: true, windows_settings: true,
            start_transparency: 42, explorer_transparency: 56,
            start_pinned_transparency: 30, start_folders_transparency: 15, settings_transparency: 48,
            start_custom_color: true, start_color_rgb: 0x6A3191,
            explorer_custom_color: true, explorer_color_rgb: 0x1F8B4C,
            start_pinned_custom_color: true, start_pinned_color_rgb: 0x000000,
            start_folders_custom_color: false, start_folders_color_rgb: 0x223344,
            settings_custom_color: true, settings_color_rgb: 0x0078D4,
            explorer_light: false,
        };

        assert!(host.write_settings(false, BackdropMode::Fade, 0, false, 0x6A3191, shell, false, false));
        let seq = read_i(&buf, 16);
        assert!(seq > 0 && read_i(&buf, 124) == 1 && read_i(&buf, 32) == 0);
        assert_eq!(read_i(&buf, 48), 0xFF6A_3191u32 as i32);
        assert_eq!(read_i(&buf, 108), 0xFF6A_3191u32 as i32);
        assert_eq!(read_i(&buf, 204), 0xFF1F_8B4Cu32 as i32);
        assert_eq!(read_i(&buf, 208), 0xFF00_0000u32 as i32);
        assert_eq!(read_i(&buf, 212), 0);
        assert_eq!(read_i(&buf, 216), 31);
        assert_eq!(read_i(&buf, 220), 16);
        assert_eq!(read_i(&buf, 224), 0xFF00_78D4u32 as i32);
        assert_eq!(read_i(&buf, 228), 49);
        assert_eq!(read_i(&buf, 104), 42);
        assert_eq!(read_i(&buf, 168), 57);

        for _ in 0..10 {
            let hb = read_i(&buf, 96);
            assert!(!host.write_settings(false, BackdropMode::Fade, 0, false, 0x6A3191, shell, false, false));
            assert_eq!(read_i(&buf, 16), seq);
            assert_ne!(read_i(&buf, 96), hb);
        }

        write_i(&mut buf, 12, pid as i32);
        write_i(&mut buf, 56, 1);
        write_i(&mut buf, 156, 3);
        assert_eq!(host.explorer_window_count(), -1);
        write_i(&mut buf, 20, seq);
        assert_eq!(host.explorer_window_count(), 3);
        write_i(&mut buf, 184, (pid + 1) as i32);
        write_i(&mut buf, 188, 3);
        write_i(&mut buf, 192, 1);
        assert_eq!(host.explorer_window_count(), 4);
        write_i(&mut buf, 188, 0);
        assert_eq!(host.explorer_window_count(), 3);

        host.set_status(BackdropStatus::Unavailable);
        write_i(&mut buf, 12, (pid + 1) as i32);
        assert_eq!(host.explorer_window_count(), -2);
        host.set_status(BackdropStatus::Inactive);

        shell.explorer_light = true;
        assert!(host.write_settings(false, BackdropMode::Fade, 0, false, 0x6A3191, shell, false, false));
        assert_eq!(read_i(&buf, 164), 1);

        write_i(&mut buf, 8, 0);
        assert!(host.try_take_over_ipc());
        assert_eq!(read_i(&buf, 20), 0);
        assert!(host.write_settings(false, BackdropMode::Fade, 0, false, 0x6A3191, shell, true, false));
        assert_eq!(read_i(&buf, 60), 1);
        assert_eq!(read_i(&buf, 120), 0);
        assert_eq!(read_i(&buf, 124), 0);
        assert_eq!(read_i(&buf, 128), 0);

        host.detach_test_view();
    }

    #[test]
    fn settings_window_does_not_allocate_a_second_full_size_bitmap() {
        let source = include_str!("studio_ui.rs");
        let live = source.split_once("struct SettingsWindow {").unwrap().1
            .split_once("pub fn render_offscreen_bgra").unwrap().0;
        assert!(live.contains("BeginPaint("));
        assert!(!live.contains("CreateDIBSection("), "Direct2D already buffers the entire frame");
        assert!(!live.contains("BitBlt("), "avoid a second full-frame copy per repaint");
    }

    #[test]
    fn direct2d_five_tab_shell_ui_and_popups() {
        let mut st = StudioState::new(false);
        st.connected = true;
        st.taskbar_available = true;
        st.hex_text = "#B3154D".into();
        st.surface_colors = [0xB3154D, 0xB3154D, 0x1F8B4C, 0xB3154D, 0x131216, 0xDF2B68, 0x5C3AB8];
        st.palette_colors = [0xDF2B68, 0x8D6BE6, 0xB3154D, 0x5C3AB8, 0x131216, 0xF7F5F6];

        let custom_shell: i64 = (42i64 << 56) | (50i64 << 48) | ((SURFACE_START as i64) << 40)
            | (53i64 << 32) | (65i64 << 24) | (3i64 << 16) | (53i64 << 8) | 7i64;
        let custom_color: i64 = 35i64 | (20i64 << 8) | (((SURFACE_TASKBAR | SURFACE_START) as i64) << 16) | (1i64 << 24);
        st.apply_taskbar_snapshot(4 | (12 << 8) | (50 << 16), (0xB3154Di64 << 24) | 1);
        st.apply_split_snapshot(0x300 | 33);
        st.apply_shell_snapshot(custom_shell, custom_color);

        // Verify all 5 tabs render cleanly with inline 6 swatches always enabled!
        let preview_dir = std::env::var("TASKBAR_STUDIO_PREVIEW_DIR").ok().map(PathBuf::from);
        for tab in 0..5 {
            st.tab = tab;
            let pixels = render_offscreen_bgra(&mut st, 816, 824).expect("Direct2D software render must succeed");
            // Verify dark background pixel
            assert_eq!((pixels[0], pixels[1], pixels[2]), (0x0D, 0x0A, 0x0B));
            assert!(st.find_hit(HitId::Tab(1)).is_some(), "Taskbar tab must exist.");
            let expected_slider = match tab {
                0 => SliderId::GeneralTrans,
                1 => SliderId::TaskbarTrans,
                2 => SliderId::ExplorerTrans,
                3 => SliderId::StartTrans,
                _ => SliderId::SettingsTrans,
            };
            let s_rc = st.find_hit(HitId::Slider(expected_slider)).expect("Tab slider must lay out.");
            assert!(s_rc.width() >= 150.0);
            assert_eq!(st.is_hit_enabled(HitId::Slider(expected_slider)), tab != 3);

            // Check 1-click inline 6 swatches on every surface tab (even linked surfaces!)
            let tab_surfaces: &[i32] = match tab {
                1 => &[SURFACE_TASKBAR],
                2 => &[SURFACE_EXPLORER],
                3 => &[SURFACE_START, SURFACE_START_PINNED, SURFACE_START_FOLDERS],
                4 => &[SURFACE_SETTINGS],
                _ => &[],
            };
            for &surf in tab_surfaces {
                for si in 0..6 {
                    assert!(st.is_hit_enabled(HitId::SurfaceSwatch(surf, si)), "Inline swatch must stay clickable while linked.");
                }
                assert!(st.is_hit_enabled(HitId::SurfaceColorPill(surf)));
            }

            if let Some(ref dir) = preview_dir {
                let _ = write_bgra_png(&dir.join(format!("rust-ui-tab-{}.png", tab)), &pixels, 816, 824);
            }
        }

        // Also verify Taskbar tab with Compact + Extend under taskbar + Corner radius active
        st.tab = 1;
        st.compact = true;
        st.overlay_taskbar = true;
        st.radius = 22;
        let compact_pixels = render_offscreen_bgra(&mut st, 816, 824).unwrap();
        assert!(st.find_hit(HitId::Slider(SliderId::Radius)).is_some(), "Corner radius slider must appear when Compact is checked.");
        if let Some(ref dir) = preview_dir {
            let _ = write_bgra_png(&dir.join("rust-ui-tab-1-compact.png"), &compact_pixels, 816, 824);
        }

        // Verify floating SurfaceColorPopup floats ABOVE trigger pill without overflowing viewport!
        st.tab = 3;
        let _ = render_offscreen_bgra(&mut st, 816, 824);
        let pill = st.find_hit(HitId::SurfaceColorPill(SURFACE_START_FOLDERS)).unwrap();
        st.surface_hex_text = "#DF2B68".into();
        st.popup = PopupMode::Surface(SURFACE_START_FOLDERS, pill);
        let popup_pixels = render_offscreen_bgra(&mut st, 816, 824).unwrap();
        let pop_box: RectF = st.find_hit(HitId::PopupBox).expect("Floating popup must render");
        assert!(pop_box.bottom <= pill.top, "Floating popup must open ABOVE the trigger pill.");
        assert!(pop_box.top >= 16.0 && pop_box.bottom <= 824.0);
        if let Some(ref dir) = preview_dir {
            let _ = write_bgra_png(&dir.join("rust-ui-popup.png"), &popup_pixels, 816, 824);
        }

        // Verify high contrast hides Explorer controls and repairing disables editing
        st.popup = PopupMode::None;
        st.tab = 2;
        st.apply_shell_snapshot(custom_shell | EXPLORER_HIGH_CONTRAST, custom_color);
        let _ = render_offscreen_bgra(&mut st, 816, 824);
        assert!(st.find_hit(HitId::Slider(SliderId::ExplorerTrans)).is_none());

        st.apply_shell_snapshot(custom_shell | SHELL_REPAIRING, custom_color);
        st.tab = 0;
        let _ = render_offscreen_bgra(&mut st, 816, 824);
        assert!(!st.is_hit_enabled(HitId::Slider(SliderId::GeneralTrans)));

        // Verify 6th tab (Processes) renders cleanly with running Safe, Caution, and Paused rows!
        use crate::cleaner::{AppTarget, SafetyTier};
        st.tab = 5;
        st.cleaner_loaded = true;
        st.cleaner_status = "Ready — 5 background suites selected.".into();
        st.cleaner_targets = vec![
            AppTarget {
                id: "google_play_games".into(), name: "Google Play Games".into(),
                hint: "Emulator service".into(), safety: SafetyTier::Safe, selected: true,
                running_services: vec!["GooglePlayGamesServices".into()], paused_services: vec![],
                running_pids: vec![], memory_mb: 54, proc_count: 1,
            },
            AppTarget {
                id: "razer".into(), name: "Razer".into(),
                hint: "RGB & macros pause".into(), safety: SafetyTier::Safe, selected: true,
                running_services: vec!["Razer1".into(), "Razer2".into(), "Razer3".into(), "Razer4".into()],
                paused_services: vec![], running_pids: vec![], memory_mb: 51, proc_count: 4,
            },
            AppTarget {
                id: "xbox".into(), name: "Xbox & Gaming".into(),
                hint: "Xbox / Game Pass".into(), safety: SafetyTier::Safe, selected: true,
                running_services: vec!["XboxService".into(), "GamingServices".into()],
                paused_services: vec![], running_pids: vec![101], memory_mb: 24, proc_count: 3,
            },
            AppTarget {
                id: "spotify".into(), name: "Spotify".into(),
                hint: "Tray & GameBar".into(), safety: SafetyTier::Safe, selected: true,
                running_services: vec![], paused_services: vec![], running_pids: vec![201, 202],
                memory_mb: 12, proc_count: 2,
            },
            AppTarget {
                id: "tailscale".into(), name: "Tailscale".into(),
                hint: "Disconnects VPN".into(), safety: SafetyTier::Caution, selected: false,
                running_services: vec!["Tailscale".into()], paused_services: vec![],
                running_pids: vec![], memory_mb: 18, proc_count: 1,
            },
            AppTarget {
                id: "pace".into(), name: "PACE / iLok".into(),
                hint: "Audio licenses".into(), safety: SafetyTier::Caution, selected: false,
                running_services: vec!["PaceLicenseDServices".into()], paused_services: vec![],
                running_pids: vec![], memory_mb: 8, proc_count: 1,
            },
            AppTarget {
                id: "claude".into(), name: "Claude".into(),
                hint: "Cowork VM / tray".into(), safety: SafetyTier::Safe, selected: true,
                running_services: vec![], paused_services: vec!["CoworkVMService".into()],
                running_pids: vec![], memory_mb: 0, proc_count: 0,
            },
        ];
        let proc_pixels = render_offscreen_bgra(&mut st, 816, 824).unwrap();
        assert!(st.find_hit(HitId::Tab(5)).is_some());
        assert!(st.is_hit_enabled(HitId::CleanerPauseBtn));
        assert!(st.is_hit_enabled(HitId::CleanerRestoreBtn));
        assert!(st.is_hit_enabled(HitId::CleanerToggle(0)));
        assert!(!st.is_hit_enabled(HitId::CleanerToggle(6)), "Paused-only row checkbox must be disabled.");
        if let Some(ref dir) = preview_dir {
            let _ = write_bgra_png(&dir.join("rust-ui-tab-5-processes.png"), &proc_pixels, 816, 824);
        }

        let _ = ALL_SURFACES;
    }

    #[test]
    fn cleaner_protects_os_core_and_classifies_suites() {
        use crate::cleaner::{
            expand_process_tree, is_protected_process, is_protected_service, match_suite_rule,
            parse_paused_services, serialize_paused_services, service_restore_access_masks,
            service_stop_access_masks, PausedServiceRecord, SafetyTier,
        };
        for proc_name in [
            "dwm.exe", "explorer.exe", "lsass.exe", "svchost.exe", "Taskbar Studio.exe",
            "MsMpEng.exe", "audiodg.exe", "TabTip.exe", "GHelper.exe", "ShellHost.exe",
            "SearchHost.exe",
        ] {
            assert!(is_protected_process(proc_name), "Must protect {}", proc_name);
        }
        // Packaged services (WIN32_PACKAGED_PROCESS like CoworkVMService & GamingServices) deny
        // SERVICE_CHANGE_CONFIG (0x0002) even to Admins; fallback masks must omit it.
        let (stop_full, stop_fallback) = service_stop_access_masks();
        assert_ne!(stop_full & 0x0002, 0);
        assert_eq!(stop_fallback & 0x0002, 0);
        assert_ne!(stop_fallback & 0x0020, 0); // SERVICE_STOP
        let (rest_full, rest_fallback) = service_restore_access_masks();
        assert_ne!(rest_full & 0x0002, 0);
        assert_eq!(rest_fallback & 0x0002, 0);
        assert_ne!(rest_fallback & 0x0010, 0); // SERVICE_START
        assert!(is_protected_service("WinDefend", r"C:\ProgramData\Microsoft\Windows Defender\MsMpEng.exe"));
        assert!(is_protected_service("MDCoreSvc", r#""C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MpDefenderCoreService.exe""#));
        assert!(is_protected_service("LSM", ""));
        assert!(is_protected_service("NvContainerLocalSystem", r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe"));
        assert!(is_protected_service("AsusPTPService", r"C:\Windows\System32\DriverStore\AsusPTP.exe"));
        assert!(is_protected_service("RandomWinSvc", r"C:\Windows\System32\svchost.exe -k netsvcs"));

        // Optional game-mode targets must NOT be blocked and must classify into the right SafetyTier
        assert!(!is_protected_service("WSLService", r"C:\Program Files\WSL\wslservice.exe"));
        assert!(!is_protected_service("WSearch", r"C:\Windows\System32\SearchIndexer.exe"));
        assert!(!is_protected_process("NeuralDSP_Quad_CortexCpl.exe"));
        assert!(!is_protected_process("SearchIndexer.exe"));
        assert!(!is_protected_service("XboxService", r"C:\Windows\System32\XboxService.exe"));
        assert!(!is_protected_service("Razer Game Manager Service 3", r"C:\Program Files (x86)\Razer\Razer Services\GMS3\GameManagerService3.exe"));
        assert!(!is_protected_service("CoworkVMService", r"C:\Program Files\Claude\CoworkVMService.exe"));
        assert!(!is_protected_service("CodexSandboxService.OpenAI.Codex", r"C:\Program Files\OpenAI\Codex.exe"));
        assert!(!is_protected_service("Tailscale", r"C:\Program Files\Tailscale\tailscaled.exe"));
        assert!(!is_protected_service("PaceLicenseDServices", r"C:\Program Files (x86)\Common Files\PACE\LicenseServices\LDSvc.exe"));

        assert_eq!(match_suite_rule("Razer Chroma SDK Server").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("GooglePlayGamesServices-26.12.188.0").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("CoworkVMService").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("CodexSandboxService.OpenAI.Codex").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("WSLService").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("WSearch").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("SearchIndexer.exe").unwrap().safety, SafetyTier::Safe);
        assert_eq!(match_suite_rule("Tailscale").unwrap().safety, SafetyTier::Caution);
        assert_eq!(match_suite_rule("PaceLicenseDServices").unwrap().safety, SafetyTier::Caution);
        assert_eq!(match_suite_rule("NeuralDSP_Quad_CortexCpl.exe").unwrap().safety, SafetyTier::Caution);

        // Process-tree expansion must capture nested WebView2 children + grandchildren
        let tree = expand_process_tree(&[100], &[(200, 100), (300, 200), (400, 200), (999, 888)]);
        assert_eq!(tree, vec![100, 200, 300, 400]);

        let sample = vec![
            PausedServiceRecord { name: "Tailscale".into(), orig_start_type: 2, display_name: "Tailscale".into() },
            PausedServiceRecord { name: "Razer Game Manager Service 3".into(), orig_start_type: 2, display_name: "Razer Game Manager".into() },
        ];
        let encoded = serialize_paused_services(&sample);
        let decoded = parse_paused_services(&encoded);
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].name, "Tailscale");
        assert_eq!(decoded[0].orig_start_type, 2);
        assert_eq!(decoded[1].name, "Razer Game Manager Service 3");
    }

    #[test]
    fn cleaner_blocks_ldsvc_substring_bypass_and_protects_all_open_suites() {
        use crate::cleaner::is_protected_service;
        // Bug #5: short substring "ldsvc" must not let *ShieldSvc or OS svchost bypass protection.
        assert!(is_protected_service("NvShieldSvc", r"C:\Windows\System32\svchost.exe"),
            "NvShieldSvc must stay protected and never match PACE ldsvc");
        assert!(is_protected_service("DefenderShieldSvc", r"C:\ProgramData\Microsoft\Windows Defender\DefenderShieldSvc.exe"),
            "DefenderShieldSvc must stay protected");
        assert!(is_protected_service("AppFieldSvc", r"C:\Windows\System32\AppFieldSvc.exe"),
            "Windows System32 service ending in ldSvc must stay protected");

        // Bug #3: Xbox and Google Play Games launch child games too, so they must stay open while a game runs.
        let xbox_procs = [(100, 1, "XboxPcApp.exe", 10), (200, 100, "ForzaHorizon5.exe", 20)];
        assert_eq!(planned_closures(&[100], &[200], &xbox_procs), Vec::<u32>::new(),
            "Xbox app must not be closed while a game it launched is open");
        let gpg_procs = [(100, 1, "GooglePlayGames.exe", 10), (200, 100, "crosvm.exe", 20)];
        assert_eq!(planned_closures(&[100], &[200], &gpg_procs), Vec::<u32>::new(),
            "Google Play Games must not be closed while its emulator window is open");

        // Bug #6: PID reuse in ancestor_pids must not create phantom open ancestors or phantom open launchers.
        let reused_open = [(300, 1, "chrome.exe", 50), (500, 300, "Discord.exe", 10)];
        assert_eq!(planned_closures(&[500], &[300], &reused_open), vec![500],
            "Discord whose dead parent PID was reused by a newer browser must still be closable");
        let reused_launcher = [(300, 1, "steam.exe", 50), (500, 300, "game.exe", 10)];
        assert_eq!(planned_closures(&[300], &[500], &reused_launcher), vec![300],
            "Idle Steam that reused a dead parent PID of an older game must not be treated as its launcher");
    }

    #[test]
    fn save_text_atomic_survives_concurrent_writers() {
        let dir = std::env::temp_dir().join(format!(
            "TaskbarStudio.AtomicStress.{}",
            unsafe { crate::win32::GetCurrentProcessId() }
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("shared.txt");
        let handles: Vec<_> = (0..6)
            .map(|tid| {
                let p = path.clone();
                std::thread::spawn(move || {
                    for iter in 0..30 {
                        let body = format!("writer={} iter={}\n", tid, iter);
                        crate::theme::save_text_atomic(&body, &p)
                            .unwrap_or_else(|e| panic!("concurrent save_text_atomic failed (tid={tid}, iter={iter}): {e}"));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("concurrent atomic save worker panicked");
        }
        let final_content = std::fs::read_to_string(&path).unwrap();
        assert!(final_content.starts_with("writer="));
        let leftover_tmp: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover_tmp.is_empty(), "No .tmp files should remain after atomic saves");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleaner_window_cloaking_and_suite_service_helpers() {
        use crate::cleaner::{
            binary_exe_name, match_suite_rule, parse_restore_plan, parse_service_op_result,
            plan_still_idle, remove_paused_service_record, should_skip_suite_service,
            window_counts_as_open, OpenApps, ProcInfo,
        };
        use std::collections::{HashMap, HashSet};

        // Bug #1: Virtual Desktop windows & UWP ApplicationFrameWindows (DWM_CLOAKED_SHELL=2) count as open,
        // while DWM_CLOAKED_APP (1), inherited (4), tool windows, zero-rect helpers, and bare CoreWindows do not.
        assert!(window_counts_as_open(true, false, 0, 0, "Notepad", true));
        assert!(!window_counts_as_open(false, false, 0, 0, "Notepad", true));
        assert!(window_counts_as_open(true, false, 2, 0, "Chrome_WidgetWin_1", true));
        assert!(window_counts_as_open(true, true, 2, 0, "ApplicationFrameWindow", false));
        assert!(window_counts_as_open(true, false, 2, 0, "ApplicationFrameWindow", true));
        assert!(!window_counts_as_open(true, false, 2, 0, "Windows.UI.Core.CoreWindow", true));
        assert!(!window_counts_as_open(true, false, 2, 0x80, "Chrome_WidgetWin_1", true));
        assert!(!window_counts_as_open(true, false, 2, 0, "HelperWnd", false));
        assert!(!window_counts_as_open(true, false, 1, 0, "ThumbnailDeviceHelperWnd", true));
        assert!(!window_counts_as_open(true, false, 4, 0, "InheritedWnd", true));

        // Bug #5: binary_exe_name strips folder paths & args; PACE "=ldsvc" matches only exact LDSvc.
        assert_eq!(binary_exe_name(r#""C:\Program Files\PACE\LDSvc.exe" -run"#), "LDSvc.exe");
        assert_eq!(binary_exe_name(r#"C:\Users\claude\Tools\backup.exe --auto"#), "backup.exe");
        assert_eq!(binary_exe_name(r#"C:\Users\steam\My App\My Service.exe --flag"#), "My Service.exe");
        assert_eq!(match_suite_rule("LDSvc.exe").map(|r| r.id), Some("pace"));
        assert_eq!(match_suite_rule("NvShieldSvc").map(|r| r.id), None);
        assert_eq!(match_suite_rule(binary_exe_name(r#"C:\Users\claude\Tools\backup.exe"#)).map(|r| r.id), None);

        // Bug #3: Any open suite (e.g. Claude, ChatGPT, Razer) or running wsl.exe skips its services.
        let mut procs = HashMap::new();
        procs.insert(10, ProcInfo { pid: 10, parent_pid: 1, exe_name: "Claude.exe".into(), created: 10, ..Default::default() });
        procs.insert(20, ProcInfo { pid: 20, parent_pid: 1, exe_name: "wsl.exe".into(), created: 12, ..Default::default() });
        let open = OpenApps::find(&HashSet::from([10u32]), &procs);
        assert!(should_skip_suite_service("claude", &procs, &open));
        assert!(should_skip_suite_service("wsl", &procs, &open));
        assert!(!should_skip_suite_service("spotify", &procs, &open));

        // Bug #4: Newly spawned game or sibling window during WM_CLOSE grace period protects the launcher/app.
        let mut sel = HashMap::new();
        sel.insert(100, ProcInfo { pid: 100, parent_pid: 1, exe_name: "steam.exe".into(), created: 10, ..Default::default() });
        sel.insert(101, ProcInfo { pid: 101, parent_pid: 100, exe_name: "steamwebhelper.exe".into(), created: 11, ..Default::default() });
        sel.insert(200, ProcInfo { pid: 200, parent_pid: 1, exe_name: "Discord.exe".into(), created: 12, ..Default::default() });
        let mut fresh = sel.clone();
        fresh.insert(500, ProcInfo { pid: 500, parent_pid: 100, exe_name: "game.exe".into(), created: 30, ..Default::default() });
        fresh.insert(600, ProcInfo { pid: 600, parent_pid: 1, exe_name: "Discord.exe".into(), created: 31, ..Default::default() });
        let still = plan_still_idle(&[100, 101, 200], &sel, &fresh, &HashSet::from([500u32, 600u32]));
        assert!(still.is_empty(), "Newly spawned game (500) and sibling Discord (600) must spare steam & Discord");

        // Bug #7b/7e/2: strict result parsing, LIFO restore order, and incremental record removal.
        assert_eq!(parse_service_op_result("ok=2 fail=1\n"), Some((2, 1)));
        assert_eq!(parse_service_op_result(""), None);
        assert_eq!(parse_service_op_result("ok=2\n"), None);
        let plan_body = "ChildSvc|2|Child\nParentSvc|2|Parent\n";
        let ordered = parse_restore_plan(plan_body);
        assert_eq!(ordered.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["ParentSvc", "ChildSvc"]);

        let tmp_dir = std::env::temp_dir().join(format!(
            "TaskbarStudio.PausedInc.{}",
            unsafe { crate::win32::GetCurrentProcessId() }
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let paused_file = tmp_dir.join("paused-services.txt");
        crate::theme::save_text_atomic("SvcA|2|A\nSvcB|2|B\n", &paused_file).unwrap();
        assert!(remove_paused_service_record(&paused_file, "svca"));
        assert_eq!(std::fs::read_to_string(&paused_file).unwrap(), "SvcB|2|B\n");
        assert!(remove_paused_service_record(&paused_file, "SvcB"));
        assert!(!paused_file.exists(), "Removing the last paused service record deletes the file");
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn cleaner_source_pins_batch1_invariants() {
        let source = include_str!("cleaner.rs");
        // Bug #1: collect_open_window_pids must not blanket-reject DWM_CLOAKED_SHELL virtual desktop windows.
        let collect_fn = source.split_once("pub fn collect_open_window_pids(").unwrap().1
            .split_once("fn process_created(").unwrap().0;
        assert!(!collect_fn.contains("!is_window_cloaked("),
            "collect_open_window_pids must inspect cloaked reason rather than rejecting all cloaked windows");

        // Bug #3: scan_targets_from must skip running services for ANY suite with an open window, not only GAME_LAUNCHERS.
        let scan_fn = source.split_once("fn scan_targets_from(").unwrap().1
            .split_once("// 2. Add non-service").unwrap().0;
        assert!(!scan_fn.contains("GAME_LAUNCHERS.contains(&id.as_str()) && open.has_suite_open"),
            "Running services for any open suite (Claude, ChatGPT, Xbox, Razer, etc.) must be skipped");

        // Bug #7d: QueryServiceConfigW failure must default orig_start to 0, never SERVICE_AUTO_START.
        let stop_fn = source.split_once("fn stop_single_service(").unwrap().1
            .split_once("fn restore_single_service(").unwrap().0;
        assert!(!stop_fn.contains("let mut orig_start = if can_change_config { SERVICE_AUTO_START } else { 0 };"),
            "QueryServiceConfigW failure must not default orig_start to SERVICE_AUTO_START");

        // Bug #7a/7c: restore_single_service must handle ERROR_SERVICE_DOES_NOT_EXIST and check ChangeServiceConfigW result.
        let restore_fn = source.split_once("fn restore_single_service(").unwrap().1
            .split_once("pub fn run_service_op_cli(").unwrap().0;
        assert!(restore_fn.contains("1060"), "restore_single_service must detect ERROR_SERVICE_DOES_NOT_EXIST (1060)");
        assert!(restore_fn.contains("ChangeServiceConfigW(") && restore_fn.contains("!= 0"),
            "restore_single_service must check ChangeServiceConfigW return value");
    }

    /// (pid, parent pid, exe name, start time)
    type FakeProc = (u32, u32, &'static str, u64);

    fn planned_closures(roots: &[u32], windows: &[u32], procs: &[FakeProc]) -> Vec<u32> {
        use crate::cleaner::{plan_closures, OpenApps, ProcInfo};
        let procs: std::collections::HashMap<u32, ProcInfo> = procs
            .iter()
            .map(|&(pid, parent_pid, exe, created)| {
                (pid, ProcInfo { pid, parent_pid, exe_name: exe.into(), created, ..Default::default() })
            })
            .collect();
        let open = OpenApps::find(&windows.iter().copied().collect(), &procs);
        let mut plan = plan_closures(roots, &procs, &open);
        plan.sort_unstable();
        plan
    }

    #[test]
    fn pause_leaves_apps_launched_by_a_tray_app_whole() {
        // Discord sits in the tray. It opened the browser (window on 200) and a shell job.
        let procs = [
            (100, 1, "Discord.exe", 10), (101, 100, "Discord.exe", 11),
            (200, 100, "chrome.exe", 20), (201, 200, "chrome.exe", 21), (202, 200, "crashpad.exe", 22),
            (300, 100, "powershell.exe", 30), (301, 300, "node.exe", 31),
        ];
        assert_eq!(planned_closures(&[100], &[200], &procs), vec![100, 101]);
        // Exe names are compared without regard to case, so the protected list can't be bypassed.
        let shouting = [(100, 1, "Discord.exe", 10), (300, 100, "POWERSHELL.EXE", 30), (301, 300, "node.exe", 31)];
        assert_eq!(planned_closures(&[100], &[], &shouting), vec![100]);
    }

    #[test]
    fn pause_leaves_a_game_client_alone_while_its_game_or_window_is_open() {
        let procs = [
            (100, 1, "steam.exe", 10), (101, 100, "steamwebhelper.exe", 11),
            (200, 100, "game.exe", 20), (201, 200, "gamehelper.exe", 21),
        ];
        assert_eq!(planned_closures(&[100, 101], &[200], &procs), Vec::<u32>::new(), "A game is running.");
        assert_eq!(planned_closures(&[100, 101], &[101], &procs), Vec::<u32>::new(), "The client window is open.");
        assert_eq!(planned_closures(&[100], &[], &procs[..2]), vec![100, 101], "Idle in the tray.");
    }

    #[test]
    fn pause_rechecks_every_process_right_before_closing() {
        let procs = [(100, 1, "Discord.exe", 10), (101, 100, "Discord.exe", 11), (400, 1, "Spotify.exe", 12)];
        assert_eq!(planned_closures(&[100, 101, 400], &[100], &procs), vec![400], "Discord was opened after the scan.");
        assert_eq!(planned_closures(&[400, 999], &[], &procs), vec![400], "Process 999 has already exited.");
        // 500 started before its supposed parent, so Windows gave Discord a reused process ID.
        let reused = [(100, 1, "Discord.exe", 50), (500, 100, "editor.exe", 5), (501, 500, "editorhelper.exe", 6)];
        assert_eq!(planned_closures(&[100], &[], &reused), vec![100]);
    }

    #[test]
    fn pause_keeps_process_identity_and_leaves_open_windows_alone() {
        let source = include_str!("cleaner.rs");
        let callback = source.split_once("fn post_close_cb(").unwrap().1
            .split_once("EnumWindows(post_close_cb").unwrap().0;
        assert!(callback.contains("IsWindowVisible(hwnd) == 0"));
        let closing = source.split_once("fn close_user_pids_gracefully(").unwrap().1
            .split_once("enum ServiceOpError").unwrap().0;
        assert!(!closing.contains("enumerate_processes()"),
            "the close step must use the process identities from target selection");
        for entry in ["pause_shown", "pause_saved_selection"] {
            let body = source.split_once(&format!("fn {entry}(")).unwrap().1
                .split_once("\n}").unwrap().0;
            assert!(body.contains("scan_targets_from(&procs)"));
            assert!(body.contains("pause_selected(&targets, &procs, hwnd_owner)"));
        }
    }

    #[test]
    fn pause_uses_a_fresh_scan_but_only_the_rows_the_user_ticked() {
        use crate::cleaner::{apply_shown_selection, AppTarget, SafetyTier};
        let row = |id: &str, selected: bool, pids: &[u32]| AppTarget {
            id: id.into(),
            name: id.into(),
            hint: String::new(),
            safety: SafetyTier::Safe,
            selected,
            running_services: Vec::new(),
            paused_services: Vec::new(),
            running_pids: pids.to_vec(),
            memory_mb: 1,
            proc_count: 1,
        };
        let shown = [row("discord", true, &[100]), row("spotify", false, &[200]), row("epic", true, &[])];
        let fresh = vec![
            row("discord", true, &[150]), row("spotify", true, &[200]),
            row("epic", true, &[300]), row("steam", true, &[400]),
        ];
        let picked: Vec<(String, Vec<u32>)> = apply_shown_selection(&shown, fresh)
            .into_iter()
            .filter(|t| t.selected)
            .map(|t| (t.id, t.running_pids))
            .collect();
        assert_eq!(picked, vec![("discord".to_string(), vec![150])]);
    }

    #[test]
    fn minimized_windows_count_as_open() {
        use crate::cleaner::collect_open_window_pids;
        // WS_VISIBLE | WS_MINIMIZE, with WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE to stay out of the way.
        let window = unsafe {
            CreateWindowExW(
                0x0800_0080, utf16("STATIC").as_ptr(), utf16("Minimized test").as_ptr(), 0x3000_0000,
                0, 0, 100, 100, null_mut(), null_mut(), null_mut(), null_mut(),
            )
        };
        assert!(!window.is_null());
        let open = collect_open_window_pids();
        unsafe { DestroyWindow(window); }
        assert!(open.contains(&unsafe { crate::win32::GetCurrentProcessId() }));
    }

    #[test]
    fn paused_service_records_survive_interruptions() {
        use crate::cleaner::{parse_paused_services, record_pause, PausedServiceRecord};
        let rec = |name: &str, start: u32| PausedServiceRecord {
            name: name.into(), orig_start_type: start, display_name: name.into(),
        };
        let mut list = Vec::new();
        assert!(record_pause(&mut list, rec("Tailscale", 2)));
        // Paused again while still on Manual: Automatic must stay the value to restore.
        assert!(!record_pause(&mut list, rec("TAILSCALE", 0)));
        assert_eq!((list.len(), list[0].orig_start_type), (1, 2));
        assert!(record_pause(&mut list, rec("WSearch", 0)));
        assert!(record_pause(&mut list, rec("WSearch", 2)));
        assert_eq!((list.len(), list[1].orig_start_type), (2, 2));

        // The record has to be on disk before the service changes, which needs a real service to
        // observe, so pin the order in the source.
        let source = include_str!("cleaner.rs");
        let start = source.find("fn stop_single_service(").unwrap();
        let body = &source[start..start + source[start..].find("fn restore_single_service(").unwrap()];
        let saved = body.find("!save(paused_out)").expect("must save the record");
        assert!(saved < body.find("ChangeServiceConfigW(").unwrap());
        assert!(saved < body.find("ControlService(").unwrap());

        // Saving again replaces the file and leaves no temporary file behind.
        let path = std::env::temp_dir()
            .join(format!("TaskbarStudio.PausedTest.{}.txt", unsafe { crate::win32::GetCurrentProcessId() }));
        crate::theme::save_text_atomic("Old|2|Old\n", &path).unwrap();
        crate::theme::save_text_atomic("New|2|New\n", &path).unwrap();
        let saved = parse_paused_services(&std::fs::read_to_string(&path).unwrap());
        let _ = std::fs::remove_file(&path);
        assert_eq!((saved.len(), saved[0].name.as_str()), (1, "New"));
        assert!(!PathBuf::from(format!("{}.tmp", path.display())).exists());
    }

    #[test]
    fn cleaner_live_scan_never_includes_os_core() {
        use crate::cleaner::{is_protected_process, scan_targets};
        let targets = scan_targets();
        for t in &targets {
            assert!(!is_protected_process(&t.name), "Live scan must never return protected process {}", t.name);
            for s in &t.running_services {
                assert!(
                    !s.eq_ignore_ascii_case("WinDefend")
                        && !s.eq_ignore_ascii_case("MDCoreSvc")
                        && !s.eq_ignore_ascii_case("LSM")
                        && !s.eq_ignore_ascii_case("RpcSs"),
                    "Live scan must never return protected service {}",
                    s
                );
            }
        }
    }

    #[test]
    fn background_spawn_flags_suppress_cursor_feedback_and_quote_args() {
        use crate::win32::{
            build_background_startup_info, quote_windows_arg, spawn_background_process,
            STARTF_FORCEOFFFEEDBACK, STARTF_USESHOWWINDOW,
        };
        let si = build_background_startup_info();
        assert_ne!(si.dwFlags & STARTF_FORCEOFFFEEDBACK, 0, "Must suppress IDC_APPSTARTING busy cursor.");
        assert_ne!(si.dwFlags & STARTF_USESHOWWINDOW, 0);
        assert_eq!(si.wShowWindow, 0);

        assert_eq!(quote_windows_arg("--attach-tap"), "--attach-tap");
        assert_eq!(quote_windows_arg(r"C:\Program Files\Taskbar Studio.exe"), r#""C:\Program Files\Taskbar Studio.exe""#);
        assert_eq!(quote_windows_arg(r#"a"b\"#), r#""a\"b\\""#);

        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let cmd_exe = format!(r"{}\System32\cmd.exe", sys_root);
        let child = spawn_background_process(&cmd_exe, &["/C", "exit", "42"])
            .expect("spawn_background_process must launch a hidden background helper");
        assert_eq!(child.wait_timeout(5000), Some(42));
    }

    #[test]
    fn attach_retry_backoff_grows_exponentially_and_caps() {
        use crate::backdrop::attach_retry_delay_ms;
        assert_eq!(attach_retry_delay_ms(1, 3000, 60_000), 3000);
        assert_eq!(attach_retry_delay_ms(2, 3000, 60_000), 6000);
        assert_eq!(attach_retry_delay_ms(3, 3000, 60_000), 12_000);
        assert_eq!(attach_retry_delay_ms(4, 3000, 60_000), 24_000);
        assert_eq!(attach_retry_delay_ms(5, 3000, 60_000), 48_000);
        assert_eq!(attach_retry_delay_ms(6, 3000, 60_000), 60_000);
        assert_eq!(attach_retry_delay_ms(50, 3000, 60_000), 60_000);
    }

    #[test]
    fn fullscreen_detection_distinguishes_games_from_maximized_apps() {
        use crate::win32::{is_window_covering_monitor, RECT};
        let mon = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let full = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let oversize = RECT { left: -8, top: -8, right: 2568, bottom: 1608 };
        let partial = RECT { left: 0, top: 0, right: 1280, bottom: 1600 };
        // Borderless fullscreen game or F11 video (not zoomed, covers monitor) -> true
        assert!(is_window_covering_monitor(full, mon, false));
        assert!(is_window_covering_monitor(oversize, mon, false));
        // Maximized desktop app (IsZoomed == true) -> false so it extends behind transparent taskbar
        assert!(!is_window_covering_monitor(full, mon, true));
        assert!(!is_window_covering_monitor(oversize, mon, true));
        // Normal half-screen or windowed app -> false
        assert!(!is_window_covering_monitor(partial, mon, false));
    }

    #[test]
    fn resident_explorer_wake_signals_existing_event() {
        use crate::backdrop::try_wake_resident_explorer_tap;
        use crate::win32::{utf16, CloseHandle, CreateEventW, WaitForSingleObject};
        let fake_pid = 0x7FFF_1234u32;
        assert!(!try_wake_resident_explorer_tap(fake_pid));
        let ev_name = utf16(&format!(r"Local\TS.TapWake.{}", fake_pid));
        let ev = unsafe { CreateEventW(std::ptr::null(), 0, 0, ev_name.as_ptr()) };
        assert!(!ev.is_null());
        assert!(try_wake_resident_explorer_tap(fake_pid));
        let wait = unsafe { WaitForSingleObject(ev, 0) };
        unsafe { CloseHandle(ev); }
        assert_eq!(wait, 0, "try_wake_resident_explorer_tap must signal Local\\TS.TapWake.<pid>");
    }

    #[test]
    fn studio_ui_clips_body_hits_reclamps_scroll_and_fits_narrow_layout() {
        use crate::cleaner::{AppTarget, SafetyTier};
        use crate::studio_ui::{CheckId, HitId, StudioState};

        let make_row = |i: usize| AppTarget {
            id: format!("app_{i}"),
            name: format!("Background App {i}"),
            hint: "Background tray".into(),
            safety: SafetyTier::Safe,
            selected: true,
            running_services: vec![],
            paused_services: vec![],
            running_pids: vec![1000 + i as u32],
            memory_mb: 25,
            proc_count: 1,
        };

        // Bug #8: Scrollable body hits must be clipped so they never shadow Footer or Header.
        let mut st = StudioState::new(false);
        st.connected = true;
        st.taskbar_available = true;
        st.tab = 5;
        st.cleaner_loaded = true;
        st.cleaner_targets = (0..20).map(make_row).collect();
        let _ = render_offscreen_bgra(&mut st, 816, 600).unwrap();

        let exit_rc = st.find_hit(HitId::ExitAppBtn).expect("ExitAppBtn must exist");
        assert_eq!(
            st.hit_test_id((exit_rc.left + exit_rc.right) * 0.5, (exit_rc.top + exit_rc.bottom) * 0.5),
            Some(HitId::ExitAppBtn),
            "Scrolled Processes rows must never shadow Footer ExitAppBtn"
        );
        let startup_rc = st.find_hit(HitId::Check(CheckId::LaunchAtSignIn)).expect("LaunchAtSignIn must exist");
        assert_eq!(
            st.hit_test_id((startup_rc.left + startup_rc.right) * 0.5, (startup_rc.top + startup_rc.bottom) * 0.5),
            Some(HitId::Check(CheckId::LaunchAtSignIn)),
            "Scrolled Processes rows must never shadow Footer LaunchAtSignIn"
        );

        st.scroll_y = 200.0;
        let _ = render_offscreen_bgra(&mut st, 816, 600).unwrap();
        assert_eq!(
            st.hit_test_id(200.0, 30.0),
            None,
            "Scrolled-above body widgets must not remain clickable inside the Header"
        );

        // Bug #9: Shrinking content while scrolled down must clamp and repaint in the same frame.
        st.scroll_y = 400.0;
        st.cleaner_targets = (0..2).map(make_row).collect();
        let _ = render_offscreen_bgra(&mut st, 816, 600).unwrap();
        assert_eq!(st.scroll_y, 0.0, "scroll_y must clamp to 0 when list shrinks");
        let tab0 = st.find_hit(HitId::Tab(0)).expect("Tab 0 must be visible on the first frame after shrink");
        assert!(tab0.top >= 60.0, "Tab 0 must be drawn inside the visible viewport, got top={}", tab0.top);

        // Bug #11: Narrow MinWidth (640x500 DIP window -> 624x500 client area) must not overflow or overlap.
        let card_inner_right = 624.0 - 22.0 - 18.0;
        st.tab = 1;
        st.scroll_y = 0.0;
        let _ = render_offscreen_bgra(&mut st, 624, 500).unwrap();
        // Scroll to bottom of the 500px-tall viewport so the wrapped Auto-hide row is visible inside body_clip.
        st.scroll_y = st.max_scroll_y;
        let _ = render_offscreen_bgra(&mut st, 624, 500).unwrap();
        let auto_hide = st.find_hit(HitId::Check(CheckId::AutoHide)).expect("AutoHide checkbox must exist");
        assert!(
            auto_hide.right <= card_inner_right + 1.0,
            "Auto-hide checkbox right ({}) must stay inside narrow card ({})",
            auto_hide.right, card_inner_right
        );

        st.tab = 5;
        st.scroll_y = 0.0;
        let _ = render_offscreen_bgra(&mut st, 624, 500).unwrap();
        let refresh = st.find_hit(HitId::CleanerRefreshBtn).expect("Refresh button must exist");
        let safe = st.find_hit(HitId::CleanerSelectSafeBtn).expect("Safe only button must exist");
        let clear = st.find_hit(HitId::CleanerClearBtn).expect("Clear button must exist");
        assert!(
            refresh.right < safe.left || refresh.bottom <= safe.top,
            "Refresh ({:?}) and Safe only ({:?}) must not overlap at MinWidth",
            refresh, safe
        );
        assert!(clear.right <= card_inner_right + 1.0, "Clear button must stay inside narrow card");
    }

    #[test]
    fn tray_menu_preserves_wm_quit_and_wakes_on_deactivate() {
        use crate::tray_menu::{show, TrayMenuItem};
        use crate::win32::{PeekMessageW, PostQuitMessage, MSG};

        let items = vec![
            TrayMenuItem::action(1, "Auto-hide taskbar", false, true),
            TrayMenuItem::action(3, "Exit", false, true),
        ];

        // Run on a dedicated thread so PostQuitMessage stays isolated from other tests.
        let (reposted, exit_code) = std::thread::spawn(move || unsafe {
            PostQuitMessage(77);
            let _ = show(null_mut(), 100, 100, &items);
            let mut msg = MSG::default();
            let got = PeekMessageW(&mut msg, null_mut(), 0x0012, 0x0012, 1) != 0;
            (got, msg.wParam as i32)
        }).join().unwrap();
        assert!(reposted, "tray_menu::show must re-post WM_QUIT so the host loop exits cleanly");
        assert_eq!(exit_code, 77);

        let src = include_str!("tray_menu.rs");
        assert!(
            src.contains("PostMessageW("),
            "tray_menu must wake GetMessageW with PostMessageW when closed by non-queued WM_ACTIVATE/WM_KILLFOCUS"
        );
    }

    #[test]
    fn studio_ui_background_and_theme_batch2_invariants() {
        let ui_src = include_str!("studio_ui.rs");
        let bg_src = include_str!("background.rs");
        let theme_src = include_str!("theme.rs");

        // Bug #10: SIZE_MINIMIZED must not kill Settings mid-cleaner op, and run_settings must join worker.
        let wm_size = ui_src.split_once("0x0005 => {").unwrap().1.split_once("0x0024 => {").unwrap().0;
        assert!(wm_size.contains("should_destroy_on_minimize") || wm_size.contains("cleaner_busy"),
            "WM_SIZE(SIZE_MINIMIZED) must guard against destroying Settings while cleaner is busy");
        assert!(ui_src.contains("join_cleaner_worker"), "run_settings must join cleaner worker before exit");

        // Bug #11: WM_DPICHANGED must resize/move using the suggested RECT.
        let wm_dpi = ui_src.split_once("0x02E0 => {").unwrap().1.split_once("0x0113 => {").unwrap().0;
        assert!(wm_dpi.contains("SetWindowPos("), "WM_DPICHANGED must apply the suggested RECT via SetWindowPos");

        // Bug #12: Handle WM_CAPTURECHANGED (0x0215) and WM_CANCELMODE (0x001F).
        assert!(ui_src.contains("0x0215") && ui_src.contains("0x001F"),
            "SettingsWindow must cancel slider drag on WM_CAPTURECHANGED and WM_CANCELMODE");

        // Bug #14: No nested modal loops inside wnd_proc (&mut aliasing UB).
        let bg_handle = bg_src.split_once("unsafe fn handle_message(").unwrap().1
            .split_once("unsafe extern \"system\" fn host_wnd_proc").unwrap().0;
        assert!(!bg_handle.contains("open_tray_menu(") && !bg_handle.contains("tray_menu::show("),
            "host_wnd_proc must defer tray_menu::show outside DispatchMessageW to avoid &mut aliasing UB");
        let ui_mousedown = ui_src.split_once("fn handle_mouse_down(").unwrap().1
            .split_once("fn toggle_checkbox(").unwrap().0;
        assert!(!ui_mousedown.contains("MessageBoxW("),
            "settings_wnd_proc must defer MessageBoxW outside DispatchMessageW to avoid &mut aliasing UB");

        // Bug #14b: apply_shell_snapshot must delegate to atomic sync_color_slots_with instead of
        // advancing last_color_version before all 13 ReadColorSlot calls succeed.
        let shell_snap = ui_src.split_once("pub fn apply_shell_snapshot(").unwrap().1
            .split_once("pub fn sync_color_slots_with").unwrap().0;
        assert!(!shell_snap.contains("self.last_color_version = ver;"),
            "apply_shell_snapshot must only advance last_color_version after all 13 color slot reads succeed");
        assert!(shell_snap.contains("self.sync_color_slots_with("));

        // Bug #15: ThemeStore::apply must preserve original backup across repeated applies & check ERROR_FILE_NOT_FOUND.
        let apply_fn = theme_src.split_once("pub fn apply(").unwrap().1.split_once("pub fn undo(").unwrap().0;
        assert!(!apply_fn.contains("self.save_backup(&previous)?;"),
            "ThemeStore::apply must not unconditionally overwrite an existing theme-backup.xml");
        let reg_read = theme_src.split_once("fn reg_read_value(").unwrap().1.split_once("fn reg_write_value(").unwrap().0;
        assert!(reg_read.contains("reg_error_is_missing("),
            "reg_read_value must distinguish ERROR_FILE_NOT_FOUND from access/read errors");
    }

    #[test]
    fn studio_ui_color_sync_slider_cancel_and_theme_backup_behavior() {
        use crate::studio_ui::{HitId, SliderId, StudioState};
        use crate::theme::{reg_error_is_missing, ThemeStore};

        // Bug #10: Minimize must not destroy Settings while cleaner is busy.
        let mut st = StudioState::new(false);
        assert!(st.should_destroy_on_minimize());
        st.cleaner_busy = true;
        assert!(!st.should_destroy_on_minimize());

        // Bug #14b: Partial ReadColorSlot timeout (< 0) must not advance color version or clobber colors.
        let initial_surf = st.surface_colors;
        let initial_pal = st.palette_colors;
        let ok = st.sync_color_slots_with(5, |slot| if slot == 12 { -1 } else { 0x112233 + slot });
        assert!(!ok, "Partial IPC timeout must fail atomic color slot sync");
        assert_eq!(st.surface_colors, initial_surf);
        assert_eq!(st.palette_colors, initial_pal);
        let ok2 = st.sync_color_slots_with(5, |slot| 0x223300 + slot);
        assert!(ok2);
        assert_eq!(st.surface_colors[0], 0x223300);
        assert_eq!(st.palette_colors[5], 0x223300 + 15);

        // Bug #12: cancel_slider_drag clears active drag cleanly when capture is lost.
        st.connected = true;
        st.tab = 0;
        let _ = render_offscreen_bgra(&mut st, 816, 760).unwrap();
        assert!(st.find_hit(HitId::Slider(SliderId::GeneralTrans)).is_some());
        assert!(!st.cancel_slider_drag(null_mut()), "No drag active initially");

        // Bug #15: ThemeStore preserves original Windows theme backup across repeated applies
        // and cleans up a newly-created backup on first-apply failure.
        let tmp_dir = std::env::temp_dir().join(format!(
            "TaskbarStudio.ThemeBackupTest.{}",
            unsafe { crate::win32::GetCurrentProcessId() }
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let backup = tmp_dir.join("theme-backup.xml");
        let _ = std::fs::remove_file(&backup);
        let store = ThemeStore::new(backup.clone());

        assert!(store.apply_simulated_for_test(0x111111, 0x222222, true).is_err());
        assert!(!store.has_backup(), "Failed first apply must not leave an orphan backup file");

        assert!(store.apply_simulated_for_test(0x111111, 0x222222, false).is_ok());
        assert!(store.has_backup());
        assert_eq!(store.backup_accent_for_test().unwrap(), 0x111111);

        // Second apply (and even a failed third apply) must keep original 0x111111 intact!
        assert!(store.apply_simulated_for_test(0x222222, 0x333333, false).is_ok());
        assert_eq!(store.backup_accent_for_test().unwrap(), 0x111111);
        assert!(store.apply_simulated_for_test(0x333333, 0x444444, true).is_err());
        assert!(store.has_backup(), "Failed subsequent apply must preserve existing original backup");
        assert_eq!(store.backup_accent_for_test().unwrap(), 0x111111);

        assert!(reg_error_is_missing(2)); // ERROR_FILE_NOT_FOUND
        assert!(reg_error_is_missing(3)); // ERROR_PATH_NOT_FOUND
        assert!(!reg_error_is_missing(5)); // ERROR_ACCESS_DENIED
        assert!(!reg_error_is_missing(234)); // ERROR_MORE_DATA
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn compact_taskbar_adopts_existing_equal_region_and_restores_cleanly() {
        let cls = utf16("STATIC");
        let empty = utf16("");
        let dummy = unsafe {
            CreateWindowExW(0x0000_0080, cls.as_ptr(), empty.as_ptr(), 0, 0, 0, 1920, 48, null_mut(), null_mut(), null_mut(), null_mut())
        };
        assert!(!dummy.is_null());
        let pid = get_window_pid(dummy);
        let bar = ScreenRect::new(0.0, 1032.0, 1920.0, 48.0);
        let layout = TaskbarLayout {
            window: dummy,
            process_id: pid,
            bounds: bar,
            scale: 1.0,
            sections: Some(vec![
                ScreenRect::new(600.0, 0.0, 720.0, 48.0),
                ScreenRect::new(1650.0, 0.0, 270.0, 48.0),
            ]),
            unavailable_reason: None,
        };
        let pos = TaskbarPosition {
            window: dummy,
            bar,
            screen: ScreenRect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
        };

        // Simulate a previous instance leaving a compact HRGN on the taskbar before crashing (without Drop/restore).
        let mut prev = CompactTaskbar::new();
        assert!(prev.apply(&layout, &pos, 16));
        std::mem::forget(prev);

        // Fresh instance sees EqualRgn match on first apply — it MUST adopt the window so is_intact & restore work!
        let mut fresh = CompactTaskbar::new();
        assert!(!fresh.apply(&layout, &pos, 16));
        assert!(fresh.is_intact(dummy), "Fresh CompactTaskbar must adopt styled_window on EqualRgn fast path");
        fresh.restore();

        let probe = unsafe { CreateRectRgn(0, 0, 0, 0) };
        let rtype = unsafe { GetWindowRgn(dummy, probe) };
        unsafe { DeleteObject(probe); }
        unsafe { DestroyWindow(dummy); }
        assert_eq!(rtype, 0, "restore() after adopting EqualRgn must clear the window HRGN back to unclipped (ERROR=0)");
    }

    #[test]
    fn overlay_background_and_controller_batch3_invariants() {
        let overlay_src = include_str!("overlay.rs");
        let bg_src = include_str!("background.rs");
        let ctrl_src = include_str!("controller.rs");

        // Bug #18: restore_work_area must not bail out unconditionally when monitor bounds changed.
        let restore_fn = overlay_src.split_once("fn restore_work_area(").unwrap().1
            .split_once("fn extend_snapped_and_maximized_windows(").unwrap().0;
        assert!(
            !restore_fn.contains("|| change.monitor != info.rcMonitor { return; }"),
            "restore_work_area must recover work area from current taskbar bounds when resolution/DPI changed"
        );

        // Bug #19: WM_ENDSESSION must run synchronous cleanup before returning, and WM_CLOSE must exit cleanly.
        let wm_close = bg_src.split_once("0x0010 =>").unwrap().1.split_once("0x0016 =>").unwrap().0;
        assert!(wm_close.contains("request_exit"), "WM_CLOSE must request a clean exit instead of ignoring shutdown");
        let wm_endsession = bg_src.split_once("0x0016 =>").unwrap().1.split_once("_ => DefWindowProcW").unwrap().0;
        assert!(
            wm_endsession.contains("cleanup_once") || wm_endsession.contains("dispose"),
            "WM_ENDSESSION must run synchronous cleanup before returning"
        );

        // Bug #20: start_repair_auto_hide must keep backdrop_timer alive so AppContainer heartbeats don't expire.
        let repair_fn = ctrl_src.split_once("pub fn start_repair_auto_hide(").unwrap().1
            .split_once("pub fn finish_repair_auto_hide(").unwrap().0;
        assert!(
            !repair_fn.contains("self.backdrop_timer.stop();"),
            "start_repair_auto_hide must not stop backdrop_timer while Start/Settings taps rely on host_heartbeat"
        );
    }
}
