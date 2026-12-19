use super::*;

#[test]
fn large_visual_trees_keep_all_nodes_without_rebuilding_the_table() {
    // Each host gets a table. Keep the full 8,192 handles in 136 KiB.
    assert_eq!(MAX_NODES, 8192);
    assert!(size_of::<NodeMap>() <= 136 * 1024, "node table uses {} bytes", size_of::<NodeMap>());
    let mut nodes: NodeMap = unsafe { zeroed() };
    for i in 1..=8192 {
        nodes.insert(i, i - 1, 1);
    }
    nodes.insert(6146, 0, 4);
    assert_eq!(nodes.get(6146), Some((6145, 5)));
    nodes.insert(8193, 1, 1);
    assert_eq!(nodes.get(8193), None);
    for i in (1..=8192).step_by(3) {
        nodes.remove(i);
        assert_eq!(nodes.get(i), None);
    }
    for i in 1..=8192 {
        if i % 3 == 1 {
            nodes.insert(i, u64::MAX, 0xff);
        }
    }
    for i in 1..=8192 {
        let expected = if i % 3 == 1 { (u64::MAX, 0xff) }
            else if i == 6146 { (6145, 5) } else { (i - 1, 1) };
        assert_eq!(nodes.get(i), Some(expected), "lost node {i}");
    }
}

#[test]
fn deleting_a_visual_from_a_wrapped_cluster_preserves_its_neighbors() {
    let mut nodes: NodeMap = unsafe { zeroed() };
    let keys: Vec<u64> = (1..).filter(|&i| NodeMap::hash(i) == 8191).take(4).collect();
    for &i in &keys { nodes.insert(i, i + 42, 7); }
    nodes.remove(keys[1]);
    nodes.remove(keys[0]);
    nodes.remove(keys[0]);
    assert_eq!(nodes.get(keys[1]), None);
    for &i in &keys[2..] { assert_eq!(nodes.get(i), Some((i + 42, 7))); }
    nodes.clear();
    assert_eq!(nodes.get(keys[3]), None);
}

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

#[test]
fn start_reopens_at_the_same_value_without_an_idle_timer() {
    let mut plan = StartRefresh::default();
    assert!(plan.poll(0, true, 1, true, false));
    assert_eq!(plan.wait(10, u32::MAX), 155);
    assert!(!plan.poll(100, true, 1, false, false));
    assert!(plan.poll(165, true, 1, false, false));
    assert!(plan.poll(765, true, 1, false, false));
    assert_eq!(plan.wait(950, u32::MAX), u32::MAX);
    // No change to color or opacity. A new activation still refreshes the brush.
    assert!(plan.poll(1000, true, 2, false, false));
    assert!(!plan.poll(1040, true, 2, false, true));
    assert_eq!(plan.wait(1040, 1000), 165);
    assert!(plan.poll(1205, true, 2, false, false));
    assert!(!plan.poll(1206, false, 2, true, false));
    assert_eq!(plan.wait(1400, u32::MAX), u32::MAX);
}

#[test]
fn start_waits_for_the_main_brush_and_overlay_even_if_other_panels_are_ready() {
    let mut s: SharedBackdropState = unsafe { zeroed() };
    let mut engine: TapEngine = unsafe { zeroed() };
    engine.shared_view = &mut s;
    engine.host_kind = HOST_START_MENU;
    s.enable_start_menu.store(1, Ordering::Release);
    s.shell_transparency.store(53, Ordering::Release);
    s.start_refresh.store(5, Ordering::Release);
    for (i, kind) in [TARGET_KIND_START_PINNED, TARGET_KIND_START_FOLDER, TARGET_KIND_SHELL_BACKDROP, TARGET_KIND_SHELL_CLEAR].into_iter().enumerate() {
        let t = &mut engine.targets[i];
        t.kind = kind;
        t.active = true;
        t.start_refresh = 5;
        t.applied_transparency = [20,0,53,100][i];
        t.fill_overridden = true;
        t.verified = i < 2;
    }
    unsafe { engine.locked_target_count(); }
    assert_eq!(s.start_tap_state.load(Ordering::Acquire), TAP_STATE_WATCHING);
    assert_eq!(s.start_pinned_level.load(Ordering::Acquire), 21);
    assert_eq!(s.start_folder_level.load(Ordering::Acquire), 1);
    assert_eq!(s.start_main_level.load(Ordering::Acquire), 0);
    engine.targets[2].verified = true;
    unsafe { engine.locked_target_count(); }
    assert_eq!(s.start_tap_state.load(Ordering::Acquire), TAP_STATE_WATCHING);
    engine.targets[3].verified = true;
    unsafe { engine.locked_target_count(); }
    assert_eq!(s.start_tap_state.load(Ordering::Acquire), TAP_STATE_APPLIED);
    assert_eq!(s.start_confirmed.load(Ordering::Acquire), 5);
    assert_eq!(s.start_main_level.load(Ordering::Acquire), 54);
    s.start_refresh.store(6, Ordering::Release);
    unsafe { engine.locked_target_count(); }
    assert_eq!(s.start_tap_state.load(Ordering::Acquire), TAP_STATE_WATCHING);
    engine.targets[2].start_refresh = 6;
    engine.targets[3].start_refresh = 6;
    unsafe { engine.locked_target_count(); }
    assert_eq!(s.start_confirmed.load(Ordering::Acquire), 6);
    engine.targets[2].active = false;
    unsafe { engine.locked_target_count(); }
    assert_eq!(s.start_tap_state.load(Ordering::Acquire), TAP_STATE_WATCHING);
}
