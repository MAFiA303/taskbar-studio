use super::*;

fn classify(ty: &str, name: &str) -> (u8, u8) {
    let ty: Vec<u16> = ty.encode_utf16().chain([0]).collect();
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut element: VisualElement = unsafe { zeroed() };
    element.elem_type = ty.as_ptr();
    element.name = name.as_ptr();
    unsafe { start_element(&element) }
}

#[test]
fn only_the_pinned_list_root_receives_a_solid_fill() {
    let mut nodes: NodeMap = unsafe { zeroed() };
    let (main, _) = classify("StartDocked.StartBlendedFlexFrame", "MainMenu");
    let (pins, _) = classify("StartMenu.PinnedList", "StartMenuPinnedList");
    let (root, kind) = classify("Windows.UI.Xaml.Controls.Grid", "Root");
    assert_eq!(kind, TARGET_KIND_START_PINNED);
    nodes.insert(1, 0, main);
    assert_eq!(nodes.start_target_matches(kind, 1), Some(false));
    assert_eq!(nodes.start_target_matches(kind, 2), None);
    nodes.insert(2, 1, pins);
    nodes.insert(3, 2, root);
    assert_eq!(nodes.start_target_matches(kind, 2), Some(true));
    assert_eq!(nodes.start_target_matches(kind, 3), Some(false));
    let (tile, _) = classify("StartMenu.PinnedListTile", "");
    nodes.insert(4, 3, tile);
    assert_eq!(nodes.start_target_matches(kind, 4), Some(false));
    assert_eq!(
        classify("Windows.UI.Xaml.Controls.GridView", "PinnedList"),
        (0, 0)
    );
}

#[test]
fn folder_fill_is_limited_to_the_popup_frame_on_both_start_layouts() {
    let (grid, _) = classify("Windows.UI.Xaml.Controls.Grid", "Root");
    let (_, kind) = classify("Windows.UI.Xaml.Controls.Border", "");
    assert_eq!(kind, TARGET_KIND_START_FOLDER);
    for ty in ["StartMenu.ExpandedFolderList", "StartMenu.FolderModal"] {
        let mut nodes: NodeMap = unsafe { zeroed() };
        let (folder, _) = classify(ty, "");
        nodes.insert(2, 1, grid);
        assert_eq!(nodes.start_target_matches(kind, 2), None);
        nodes.insert(1, 0, folder);
        assert_eq!(nodes.start_target_matches(kind, 2), Some(true));
        assert_eq!(nodes.start_target_matches(kind, 1), Some(false));
        nodes.insert(3, 2, grid);
        assert_eq!(nodes.start_target_matches(kind, 3), Some(false));
        nodes.remove(1);
        nodes.insert(1, 0, FLAG_START_MAIN_MENU);
        assert_eq!(nodes.start_target_matches(kind, 2), Some(false));
    }
}

#[test]
fn pinned_and_folder_contrast_survives_the_full_start_slider_range() {
    let mut settings = BackdropSettings::default_native();
    settings.shell_tint_argb = 0xFFB3154D;
    for percent in 0..=100 {
        settings.shell_transparency = percent;
        assert_eq!(settings.target_tint(HOST_START_MENU, TARGET_KIND_SHELL_BACKDROP), 0xFFB3154D);
        assert_eq!(
            settings.target_transparency(HOST_START_MENU, TARGET_KIND_SHELL_BACKDROP),
            percent
        );
        for kind in [TARGET_KIND_START_PINNED, TARGET_KIND_START_FOLDER] {
            let transparency = settings.target_transparency(HOST_START_MENU, kind);
            assert_eq!(transparency, 0);
            assert_eq!(settings.target_mode(kind, transparency), MODE_TINTED);
            assert_eq!(settings.target_tint(HOST_START_MENU, kind), 0xFF3E1628);
            assert_eq!(
                WinColor::tint(settings.target_tint(HOST_START_MENU, kind), transparency).a,
                255
            );
        }
    }
    settings.shell_tint_argb = 0xFFFFFFFF;
    let bright = WinColor::tint(settings.target_tint(HOST_START_MENU, TARGET_KIND_START_PINNED), 0);
    assert!(bright.r <= 85 && bright.g <= 85 && bright.b <= 85);

    // Explicit overrides on pinned apps and open folders take full RGB + transparency independently.
    settings.start_pinned_tint_argb = 0xFF123456;
    settings.start_pinned_transparency = 40;
    settings.start_folder_tint_argb = 0xFF000000;
    settings.start_folder_transparency = 75;
    assert_eq!(settings.target_tint(HOST_START_MENU, TARGET_KIND_START_PINNED), 0xFF123456);
    assert_eq!(settings.target_transparency(HOST_START_MENU, TARGET_KIND_START_PINNED), 40);
    assert_eq!(settings.target_tint(HOST_START_MENU, TARGET_KIND_START_FOLDER), 0xFF000000);
    assert_eq!(settings.target_transparency(HOST_START_MENU, TARGET_KIND_START_FOLDER), 75);
}

#[test]
fn diagnostics_count_only_active_start_panels_with_applied_brushes() {
    let mut shared: SharedBackdropState = unsafe { zeroed() };
    let mut engine: TapEngine = unsafe { zeroed() };
    engine.shared_view = &mut shared;
    engine.host_kind = HOST_START_MENU;
    for (i, kind) in [
        TARGET_KIND_START_PINNED,
        TARGET_KIND_START_FOLDER,
        TARGET_KIND_SHELL_BACKDROP,
    ]
    .into_iter()
    .enumerate()
    {
        engine.targets[i].kind = kind;
        engine.targets[i].active = true;
        engine.targets[i].fill_overridden = i != 1;
    }
    assert_eq!(unsafe { engine.update_target_counts() }, 3);
    assert_eq!(shared.start_pinned_panels.load(Ordering::Acquire), 1);
    assert_eq!(shared.start_folder_panels.load(Ordering::Acquire), 0);
    engine.targets[0].active = false;
    engine.targets[1].fill_overridden = true;
    assert_eq!(unsafe { engine.update_target_counts() }, 2);
    assert_eq!(shared.start_pinned_panels.load(Ordering::Acquire), 0);
    assert_eq!(shared.start_folder_panels.load(Ordering::Acquire), 1);
}
