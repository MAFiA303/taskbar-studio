using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace TaskbarStudio
{
    internal static class ManagedTests
    {
        private const BindingFlags Instance = BindingFlags.NonPublic | BindingFlags.Instance;
        private static readonly Type Backdrop = typeof(TaskbarBackdrop);
        private static readonly MethodInfo WriteSettings = Backdrop.GetMethod("WriteSettings", Instance);

        [STAThread]
        private static int Main(string[] args)
        {
            try
            {
                Check(TaskbarBackdrop.CountFolderWindows(0, 1) == 1 && TaskbarBackdrop.CountFolderWindows(2, 3) == 5
                    && TaskbarBackdrop.CountFolderWindows(32, 32) == 61 && TaskbarBackdrop.CountFolderWindows(-1, 4) == 4,
                    "Separate folder hosts must contribute to the count without corrupting the adjacent status flags.");
                TestPalette();
                TestTrayMenu(args.Length == 0 ? null : args[0]);
                TestCompactPreservedAfterExternalReset();
                TestExplorerCaption();
                TestPublication();
                TestSettings();
                TestShellControls(args.Length == 0 ? null : args[0]);
                Console.WriteLine("Managed palette, black tray menu, Explorer caption, backdrop publication, settings migration and 5-tab WPF shell tests passed.");
                return 0;
            }
            catch (Exception error)
            {
                Console.Error.WriteLine(error);
                return 1;
            }
        }

        private static void Check(bool condition, string description)
        {
            if (!condition) throw new InvalidOperationException(description);
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr CreateWindowExW(uint exStyle, string className, string title, uint style,
            int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr param);

        [DllImport("user32.dll")]
        private static extern bool DestroyWindow(IntPtr hwnd);

        private static void TestExplorerCaption()
        {
            const int purple = 0x421430, owner = 17;
            Check(TaskbarBackdrop.ExplorerCaptionColor(unchecked((int)0xFF301442)) == purple
                && TaskbarBackdrop.ExplorerCaptionColor(unchecked((int)0xFFB3154D)) == 0x4D15B3
                && TaskbarBackdrop.ExplorerCaptionColor(unchecked((int)0xFF000000)) == 0,
                "The Explorer caption must use its own RGB value in COLORREF order, including black.");

            IntPtr window = CreateWindowExW(0x00000080, "STATIC", "", 0, 0, 0, 320, 100,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            Check(window != IntPtr.Zero, "A caption test window must be created.");
            const string applied = "TaskbarStudio.BackdropRestore.CaptionApplied";
            const string marker = "TaskbarStudio.BackdropRestore.CaptionOwner";
            const string original = "TaskbarStudio.BackdropRestore.CaptionOriginal";
            try
            {
                // Windows 11 can accept DWMWA_CAPTION_COLOR but reject readback.
                if (!Native.TrySetCaptionColor(window, -1)) return;
                TaskbarBackdrop.SetOwnedCaption(window, owner, purple);
                Check(TaskbarBackdrop.OwnsCaption(window, owner) && !TaskbarBackdrop.OwnsCaption(window, owner + 1)
                    && Native.GetProp(window, applied) == new IntPtr(purple + 1),
                    "A changed caption needs an accurate color and recovery owner.");
                IntPtr saved = Native.GetProp(window, original);
                TaskbarBackdrop.SetOwnedCaption(window, owner, 0);
                TaskbarBackdrop.SetOwnedCaption(window, owner + 1, 0x4D15B3);
                Check(TaskbarBackdrop.RestoreCaption(window, owner + 1)
                    && Native.GetProp(window, marker) == new IntPtr(owner)
                    && Native.GetProp(window, original) == saved && Native.GetProp(window, applied) == new IntPtr(1),
                    "Focus, color changes and foreign cleanup must preserve the first restore record.");
                // Simulate Windows replacing the caption after a successful initial write.
                Native.TrySetCaptionColor(window, -1);
                TaskbarBackdrop.SetOwnedCaption(window, owner, purple);
                Check(Native.GetProp(window, applied) == new IntPtr(purple + 1)
                    && Native.GetProp(window, original) == saved, "The delayed pass must retain the original caption.");
                Check(TaskbarBackdrop.RestoreCaption(window, owner)
                    && !TaskbarBackdrop.OwnsCaption(window, owner) && !TaskbarBackdrop.OwnsCaption(window, 0)
                    && Native.GetProp(window, marker) == IntPtr.Zero
                    && Native.GetProp(window, original) == IntPtr.Zero && Native.GetProp(window, applied) == IntPtr.Zero
                    && TaskbarBackdrop.RestoreCaption(window, owner),
                    "Disabling glass and repeated cleanup must release the caption once.");
            }
            finally { DestroyWindow(window); }
        }

        // Regression for reported bug (2026-12-13):
        // "when i chose those options, the mene no longer remember that it was compact"
        // Toggling Auto-hide or Extend under taskbar causes Explorer to reset Shell_TrayWnd's HRGN
        // to a full-width SIMPLEREGION (0,0,W,H). TaskbarShape must detect external region resets even
        // when the measured sections, radius, and bar width are unchanged, and re-apply the compact shape.
        private static void TestCompactPreservedAfterExternalReset()
        {
            IntPtr dummy = CreateWindowExW(0x00000080, "STATIC", "", 0, 0, 0, 3440, 48,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            Check(dummy != IntPtr.Zero, "Test host window must be created.");
            var shape = new CompactTaskbar();
            try
            {
                uint pid;
                Native.GetWindowThreadProcessId(dummy, out pid);
                var bar = new ScreenRect(0, 1392, 3440, 48);
                var layout = new TaskbarLayout
                {
                    Window = dummy,
                    ProcessId = pid,
                    Bounds = bar,
                    Scale = 1.0,
                    Sections = new[]
                    {
                        new ScreenRect(1200, 0, 900, 48),
                        new ScreenRect(3100, 0, 340, 48)
                    }
                };
                var position = new TaskbarPosition
                {
                    Window = dummy,
                    Bar = bar,
                    Screen = new ScreenRect(0, 0, 3440, 1440),
                    Scale = 1.0
                };

                Check(shape.Apply(layout, position, 22), "Initial compact shape must apply.");
                // Simulate Windows Explorer resetting Shell_TrayWnd's region during ABM_SETSTATE / SPI_SETWORKAREA.
                IntPtr fullBar = Native.CreateRectRgn(0, 0, 3440, 48);
                Check(Native.SetWindowRgn(dummy, fullBar, false) != 0, "Simulate Explorer full-bar HRGN reset.");

                // Re-applying with identical layout/radius must detect the external reset and re-apply compact!
                Check(shape.Apply(layout, position, 22),
                    "Reported regression: compact taskbar must re-apply after Explorer resets Shell_TrayWnd's HRGN (Auto-hide / Extend under taskbar).");

                IntPtr probe = Native.CreateRectRgn(0, 0, 0, 0);
                try
                {
                    int rgnType = Native.GetWindowRgn(dummy, probe);
                    Check(rgnType == 3, "Compact multi-section taskbar must restore COMPLEXREGION (3), got " + rgnType);
                }
                finally { Native.DeleteObject(probe); }

                // Also test Explorer removing the window region completely (SetWindowRgn NULL).
                Check(Native.SetWindowRgn(dummy, IntPtr.Zero, false) != 0, "Simulate Explorer clearing HRGN to NULL.");
                Check(shape.Apply(layout, position, 22),
                    "Compact taskbar must re-apply when Explorer clears Shell_TrayWnd's HRGN to NULL.");

                // Steady-state re-check with intact compact region must remain a no-op (return false).
                Check(!shape.Apply(layout, position, 22),
                    "Intact compact region must stay a zero-repaint no-op on steady ticks.");
            }
            finally
            {
                shape.Restore();
                DestroyWindow(dummy);
            }
        }

        private static void TestTrayMenu(string previewPath)
        {
            TrayMenuItem[] items = BackgroundStudio.BuildTrayMenuItems(false, true, true, true);
            Check(items.Length == 4 && items[0].Id == 1 && items[0].Text == "Auto-hide taskbar" && !items[0].Checked
                && items[1].Id == 2 && items[1].Text == "Extend under taskbar" && items[1].Checked
                && items[2].IsSeparator
                && items[3].Id == 3 && items[3].Text == "Exit" && items[3].Enabled,
                "Tray menu must stay compact with Auto-hide taskbar, Extend under taskbar, separator, and Exit.");

            TrayMenuLayout layout = TrayMenu.MeasureForTest(items, 144); // 150% DPI
            Check(layout.Width >= 250 && layout.Height > 0, "Tray menu layout must scale cleanly at 150% DPI.");
            for (int i = 0; i < items.Length; i++)
            {
                int midY = layout.ItemTops[i] + layout.ItemHeights[i] / 2;
                int expected = items[i].IsSeparator ? -1 : i;
                Check(layout.HitTest(layout.Width / 2, midY, items) == expected,
                    "Tray menu hit test must match rendered row geometry for item " + i);
            }
            Check(layout.HitTest(-1, 10, items) == -1 && layout.HitTest(layout.Width, 10, items) == -1,
                "Out-of-bounds coordinates must not hit menu items.");

            int x, y;
            TrayMenuLayout.AnchorRect(1910, 1060, layout.Width, layout.Height, 0, 0, 1920, 1080, 6, out x, out y);
            Check(x >= 6 && x + layout.Width <= 1914 && y >= 6 && y + layout.Height <= 1060 - 6,
                "Tray menu near bottom-right corner must open cleanly above and inside the monitor.");

            int w, h;
            byte[] pixels = TrayMenu.RenderPreviewBgra(items, 144, 1, out w, out h);
            // Verify true black background pixel (#0B0A0D -> B=0x0D, G=0x0A, R=0x0B) inside outer margin.
            int sampleOffset = (2 * w + 2) * 4;
            Check(pixels[sampleOffset] == 0x0D && pixels[sampleOffset + 1] == 0x0A && pixels[sampleOffset + 2] == 0x0B,
                "Tray menu must render in true black Mafium theme (#0B0A0D).");

            if (previewPath != null)
            {
                string trayPng = Path.Combine(Path.GetDirectoryName(previewPath), "tray-menu-preview.png");
                BitmapSource bmp = BitmapSource.Create(w, h, 96, 96, PixelFormats.Bgra32, null, pixels, w * 4);
                var encoder = new PngBitmapEncoder();
                encoder.Frames.Add(BitmapFrame.Create(bmp));
                using (Stream output = File.Create(trayPng)) encoder.Save(output);
            }
        }

        private static void TestPalette()
        {
            var palette = new SwatchPalette();
            Check(palette.Count == 6 && palette[0] == 0xDF2B68 && palette[1] == 0x8D6BE6, "Default Mafium palette.");

            // Slot 0 (#DF2B68) is LRU, but protected because it's in use; slot 1 (#8D6BE6) must be replaced instead.
            Check(palette.Remember(0x112233, 0xDF2B68), "New color should replace the oldest free swatch.");
            Check(palette[0] == 0xDF2B68 && palette[1] == 0x112233, "Protected LRU swatch must stay untouched.");

            // Using slot 2 (#B3154D) moves it to MRU so slot 3 (#5C3AB8) becomes the next LRU eviction target.
            Check(palette.Remember(0xB3154D, 0xDF2B68), "Selecting an existing swatch promotes it to MRU.");
            Check(palette.Remember(0x445566, 0xDF2B68), "Next manual color should evict slot 3, not promoted slot 2.");
            Check(palette[2] == 0xB3154D && palette[3] == 0x445566, "MRU promotion must protect recently used swatches.");

            // When all 6 swatches are currently in use, Remember must refuse to overwrite any of them.
            var allInUse = new int[palette.Count];
            for (int i = 0; i < palette.Count; i++) allInUse[i] = palette[i];
            Check(!palette.Remember(0x778899, allInUse), "Never evict when every swatch is in use.");
            for (int i = 0; i < palette.Count; i++) Check(palette[i] == allInUse[i], "All in-use swatches preserved.");

            string saved = palette.Serialize();
            var loaded = new SwatchPalette();
            loaded.Load(saved);
            for (int i = 0; i < palette.Count; i++)
                Check(loaded[i] == palette[i], "Serialized palette must round-trip.");
            loaded.Load("corrupt");
            Check(loaded[0] == 0xDF2B68, "Corrupt palette string must fall back to defaults.");
        }

        private static void TestSettings()
        {
            string path = Path.Combine(Path.GetTempPath(), "TaskbarStudio." + Guid.NewGuid().ToString("N") + ".xml");
            try
            {
                File.WriteAllText(path, "<StudioSettings shellTransparency=\"37\" />");
                var controller = new TaskbarController(path);
                Check(controller.StartTransparency == 37 && controller.ExplorerTransparency == 37
                    && controller.SettingsTransparency == 37 && controller.GeneralTransparency == 37
                    && controller.Transparency == 0 && controller.StartPinnedTransparency == 0
                    && controller.StartFoldersTransparency == 0
                    && controller.LinkedTransparency == (GlassSurface.Explorer | GlassSurface.Start | GlassSurface.Settings),
                    "Migrate a shared shell setting cleanly including Windows Settings without changing the taskbar.");

                var levels = new GlassLevels();
                levels.Load("<StudioSettings transparency=\"50\" explorerTransparency=\"53\" startTransparency=\"53\" />");
                Check(levels.Linked == (GlassSurface.Explorer | GlassSurface.Start | GlassSurface.Settings)
                    && levels.General == 53 && levels.Settings == 53,
                    "The shared percentage should become General, preserving a different taskbar setting.");

                // Upgrading from a 4-tab settings file with linkedTransparency="4" (Start linked) should also link Settings.
                var upgraded = new GlassLevels();
                upgraded.Load("<StudioSettings transparency=\"50\" startTransparency=\"53\" explorerTransparency=\"65\" generalTransparency=\"53\" linkedTransparency=\"4\" />");
                Check(upgraded.Linked == (GlassSurface.Start | GlassSurface.Settings) && upgraded.Settings == 53,
                    "Upgrading from 4-tab settings where Start followed General should link Settings too.");

                for (int mask = 0; mask <= 63; mask++)
                {
                    var sample = new GlassLevels();
                    sample.Linked = (GlassSurface)mask;
                    sample.Set(StudioCommand.SetGeneralTransparency, 70);
                    sample.Set(StudioCommand.SetTransparency, 12);
                    sample.Set(StudioCommand.SetStartTransparency, 31);
                    sample.Set(StudioCommand.SetExplorerTransparency, 80);
                    sample.Set(StudioCommand.SetSettingsTransparency, 42);
                    sample.Set(StudioCommand.SetStartPinnedTransparency, 25);
                    sample.Set(StudioCommand.SetStartFoldersTransparency, 15);
                    int expectedStart = (mask & 4) != 0 ? 70 : 31;
                    Check(sample.Taskbar == ((mask & 1) != 0 ? 70 : 12)
                        && sample.Explorer == ((mask & 2) != 0 ? 70 : 80)
                        && sample.Start == expectedStart
                        && sample.Settings == ((mask & 32) != 0 ? 70 : 42)
                        && sample.StartPinned == ((mask & 8) != 0 ? expectedStart : 25)
                        && sample.StartFolders == ((mask & 16) != 0 ? expectedStart : 15),
                        "General and Start links must govern all six surfaces accurately.");
                    sample.Set(StudioCommand.SetTransparencyLink, 256 | (int)GlassSurface.Settings);
                    Check(sample.Settings == 70, "Relinking Settings must adopt General immediately.");
                    sample.Set(StudioCommand.SetTransparencyLink, (int)GlassSurface.Settings);
                    sample.Set(StudioCommand.SetGeneralTransparency, 19);
                    Check(sample.Settings == 70, "Unlinking Settings must preserve its value.");
                }

                // Test custom surface colors, Start sub-panel dark contrast cascade, and protected palette replacement.
                controller.SetShellTransparency(StudioCommand.SetGeneralTransparency, 62);
                controller.SetShellTransparency(StudioCommand.SetTransparencyLink, (int)GlassSurface.Start);
                controller.SetShellTransparency(StudioCommand.SetStartTransparency, -1);
                controller.SetShellTransparency(StudioCommand.SetTransparencyLink, (int)GlassSurface.Explorer);
                controller.SetShellTransparency(StudioCommand.SetExplorerTransparency, 101);
                controller.SetShellTransparency(StudioCommand.SetTransparencyLink, (int)GlassSurface.Settings);
                controller.SetShellTransparency(StudioCommand.SetSettingsTransparency, 48);
                controller.SetShellTransparency(StudioCommand.SetStartPinnedTransparency, 35);
                controller.SetShellTransparency(StudioCommand.SetStartFoldersTransparency, 20);

                // General = Vermilion (#DF2B68), Explorer = custom #1A9E78, Start Pinned = custom #123456, Settings = custom #0078D4.
                controller.SetSurfaceColor(0xDF2B68);
                controller.SetSurfaceColor((2 << 24) | 0x1A9E78);
                controller.SetSurfaceColor((4 << 24) | 0x123456);
                controller.SetSurfaceColor((6 << 24) | 0x0078D4);
                Check(controller.ReadColorSlot(0) == 0xDF2B68 && controller.ReadColorSlot(2) == 0x1A9E78
                    && controller.ReadColorSlot(4) == 0x123456 && controller.ReadColorSlot(6) == 0x0078D4
                    && controller.ReadColorSlot(5) == SurfaceColors.DefaultStartPanelRgb(0xDF2B68),
                    "Surface color overrides and linked Start panel contrast shade must match.");
                // #DF2B68 (slot 0) is in use by General, so it must remain protected in the palette while new colors fill free slots.
                Check(controller.Swatches[0] == 0xDF2B68, "General color in use must be protected from LRU eviction.");

                typeof(TaskbarController).GetMethod("Save", Instance).Invoke(controller, null);
                var saved = new TaskbarController(path);
                Check(saved.StartTransparency == 0 && saved.ExplorerTransparency == 100
                    && saved.SettingsTransparency == 48 && saved.StartPinnedTransparency == 35
                    && saved.StartFoldersTransparency == 20 && saved.LinkedTransparency == 0
                    && saved.GeneralTransparency == 62,
                    "All six surface transparencies and links must survive saving.");
                Check(saved.ReadColorSlot(2) == 0x1A9E78 && saved.ReadColorSlot(4) == 0x123456
                    && saved.ReadColorSlot(6) == 0x0078D4 && saved.Swatches[0] == 0xDF2B68,
                    "Custom colors and updated palette must survive saving.");
                Check(!File.ReadAllText(path).Contains("searchTransparency"), "Retire old region overrides.");

                File.WriteAllText(path, "<StudioSettings shellTransparency=\"73\" explorerTransparency=\"0\" />");
                var mixed = new TaskbarController(path);
                Check(mixed.StartTransparency == 73 && mixed.SettingsTransparency == 73 && mixed.ExplorerTransparency == 0
                    && mixed.GeneralTransparency == 0 && (mixed.LinkedTransparency & GlassSurface.Start) == 0
                    && (mixed.LinkedTransparency & GlassSurface.Settings) == 0,
                    "A saved zero must take precedence over the previous shared setting.");
            }
            finally { File.Delete(path); }
        }

        private static void TestShellControls(string previewPath)
        {
            RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
            Window window;
            using (Stream xaml = Assembly.GetExecutingAssembly().GetManifestResourceStream("Studio.xaml"))
                window = (Window)XamlReader.Load(xaml);

            // Bypass startup, registry reads and IPC handlers. Drive only the offscreen shell UI.
            var studio = (Studio)FormatterServices.GetUninitializedObject(typeof(Studio));
            Action<string, object> set = (name, value) => typeof(Studio).GetField(name, Instance).SetValue(studio, value);
            set("window", window);
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            set("shellTimer", timer);
            set("lastPolledShellState", long.MinValue);
            set("lastPolledColorState", long.MinValue);
            set("lastColorVersion", 1);
            set("linkedColors", GlassSurface.All);
            var surfaceColors = new[] { 0xB3154D, 0xB3154D, 0xB3154D, 0xB3154D, SurfaceColors.DefaultStartPanelRgb(0xB3154D), SurfaceColors.DefaultStartPanelRgb(0xB3154D), 0xB3154D };
            var paletteColors = new[] { 0xDF2B68, 0x8D6BE6, 0xB3154D, 0x5C3AB8, 0x131216, 0xF7F5F6 };
            set("surfaceColors", surfaceColors);
            set("paletteColors", paletteColors);

            string[] controls = {
                "ThemeStartMenu", "ThemeFileExplorer", "ThemeWindowsSettings",
                "StartTransparency", "StartPinnedTransparency", "StartFoldersTransparency",
                "ExplorerTransparency", "SettingsTransparency", "GeneralTransparency", "Tabs",
                "GeneralColorPopup", "SurfaceColorPopup", "SurfaceHex", "SurfaceRed", "SurfaceGreen", "SurfaceBlue"
            };
            foreach (string name in controls)
                set(char.ToLowerInvariant(name[0]) + name.Substring(1), window.FindName(name));

            foreach (string name in new[] { "Hex", "Red", "Green", "Blue", "Radius", "AutoHide",
                "OverlayTaskbar", "TaskbarTransparency", "RepairAutoHide", "RepairStatus", "ExitApp", "SplitWidth", "SplitRatio", "SplitStatus", "SplitShortcuts" })
                set(char.ToLowerInvariant(name[0]) + name.Substring(1), window.FindName(name));
            set("compact", window.FindName("CompactTaskbar"));
            set("startup", window.FindName("StartWithWindows"));
            ((TextBox)window.FindName("Hex")).Text = "#B3154D";
            Check(window.FindName("Transparency") == null, "Redundant global transparency checkbox must be removed.");
            Check(string.Equals(((CheckBox)window.FindName("StartWithWindows")).Content as string, "Launch at sign-in", StringComparison.Ordinal),
                "Startup toggle must live in the footer as Launch at sign-in.");
            typeof(Studio).GetMethod("BuildSwatches", Instance).Invoke(studio, null);

            MethodInfo taskbar = typeof(Studio).GetMethod("RefreshTaskbarControls", Instance);
            MethodInfo split = typeof(Studio).GetMethod("RefreshWindowSplit", Instance);
            const long bar = (0xB3154DL << 24) | 1;
            const int state = 4 | (12 << 8) | (60 << 16);
            taskbar.Invoke(studio, new object[] { state | 3, bar });
            split.Invoke(studio, new object[] { 0x300 | 33 });

            var tabs = (TabControl)window.FindName("Tabs");
            Check(tabs.Items.Count == 5, "Expect General, Taskbar, File Explorer, Start menu, and Settings tabs.");
            Check(string.Equals(System.Windows.Automation.AutomationProperties.GetName((DependencyObject)window.FindName("TaskbarTab")), "Taskbar", StringComparison.Ordinal),
                "Taskbar tab must be labeled Taskbar (not Shell) so taskbar controls are discoverable.");
            tabs.SelectedIndex = 1;
            var radiusRow = (FrameworkElement)((Slider)window.FindName("Radius")).Parent;
            var splitRow = (FrameworkElement)((FrameworkElement)((Slider)window.FindName("SplitWidth")).Parent).Parent;
            var repair = (Button)window.FindName("RepairAutoHide");
            var content = (FrameworkElement)window.Content;
            content.Measure(new Size(794, 1800));
            content.Arrange(new Rect(0, 0, 794, 1800));
            content.UpdateLayout();
            Check(radiusRow.Visibility == Visibility.Visible && repair.Visibility == Visibility.Visible
                && splitRow.Visibility == Visibility.Visible, "Controls for enabled features must be available.");
            taskbar.Invoke(studio, new object[] { state, bar });
            split.Invoke(studio, new object[] { 33 });
            content.UpdateLayout();
            Check(radiusRow.Visibility == Visibility.Collapsed && repair.Visibility == Visibility.Collapsed
                && splitRow.Visibility == Visibility.Collapsed, "Inactive taskbar and split options must be hidden.");
            split.Invoke(studio, new object[] { 0x300 | 33 });

            MethodInfo refresh = typeof(Studio).GetMethod("RefreshShellTheme", Instance);
            Check(((TextBlock)window.FindName("ShellHex")).Text == "#B3154D"
                && ((SolidColorBrush)((Border)window.FindName("ShellTint")).Background).Color == Color.FromRgb(179, 21, 77),
                "The displayed color must preserve all three applied RGB channels.");

            long defaultColorState = (0L) | (0L << 8) | ((long)GlassSurface.All << 16) | (1L << 24);
            Action<long, long> showState = (shellState, cState) => refresh.Invoke(studio, new object[] { shellState, cState });
            var status = (TextBlock)window.FindName("ShellThemeStatus");
            var start = (Slider)window.FindName("StartTransparency");
            var startPinned = (Slider)window.FindName("StartPinnedTransparency");
            var startFolders = (Slider)window.FindName("StartFoldersTransparency");
            var files = (Slider)window.FindName("ExplorerTransparency");
            var settingsSlider = (Slider)window.FindName("SettingsTransparency");
            var general = (Slider)window.FindName("GeneralTransparency");
            var taskbarLevel = (Slider)window.FindName("TaskbarTransparency");
            var explorer = (CheckBox)window.FindName("ThemeFileExplorer");

            foreach (string retired in new[] { "SearchTransparency", "SuggestionsTransparency", "HideBorder", "OpaqueWhenMaximized", "ModeTinted",
                "Transparency", "SurfaceColorEditor", "StartPinnedColorHost", "SettingsColorHost" })
                Check(window.FindName(retired) == null, "Retired controls must be absent: " + retired);

            const long values = (53L << 56) | (50L << 48) | (53L << 32) | (53L << 24) | (3L << 16) | (53L << 8);
            const long active = values | ((long)(GlassSurface.Explorer | GlassSurface.Start | GlassSurface.Settings) << 40) | 7;
            for (int flags = 0; flags < 8; flags++)
            {
                showState(values | (uint)flags, defaultColorState);
                Check((((FrameworkElement)window.FindName("StartControls")).Visibility == Visibility.Visible) == ((flags & 1) != 0), "Start controls follow Start toggle.");
                Check((((FrameworkElement)window.FindName("ExplorerControls")).Visibility == Visibility.Visible) == ((flags & 2) != 0), "Explorer controls follow Explorer toggle.");
                Check((((FrameworkElement)window.FindName("SettingsControls")).Visibility == Visibility.Visible) == ((flags & 4) != 0), "Settings controls follow Settings toggle.");
                showState(values | 7 | ((long)flags << 40), defaultColorState);
                Check(start.IsEnabled == ((flags & 4) == 0) && files.IsEnabled == ((flags & 2) == 0)
                    && taskbarLevel.IsEnabled == ((flags & 1) == 0) && general.IsEnabled,
                    "Linked sliders should be muted and read-only.");
            }
            showState(active, defaultColorState);
            Check(start.Value == 53 && files.Value == 53 && settingsSlider.Value == 53 && taskbarLevel.Value == 50 && general.Value == 53,
                "Snapshot values must map onto all five tabs.");
            Func<int, int> interrupted = slot => slot == 5 ? -1 : 0x123456;
            MethodInfo loadColors = typeof(Studio).GetMethod("LoadColorsFromHost", Instance);
            Func<int, int> complete = slot => 0x123456;
            Func<bool> current = () => true;
            Func<bool> stale = () => false;
            Check(!(bool)loadColors.Invoke(studio, new object[] { interrupted, current })
                && !(bool)loadColors.Invoke(studio, new object[] { complete, stale })
                && surfaceColors[2] == 0xB3154D && paletteColors[0] == 0xDF2B68,
                "A missed folder color read must leave the entire previous palette intact for retry.");
            var originalColors = (int[])surfaceColors.Clone();
            var originalPalette = (int[])paletteColors.Clone();
            Check((bool)loadColors.Invoke(studio, new object[] { complete, current })
                && surfaceColors[5] == 0x123456 && paletteColors[0] == 0x123456
                && ((TextBox)window.FindName("Hex")).Text == "#123456",
                "A complete retry must refresh the linked preview and all palette slots.");
            originalColors.CopyTo(surfaceColors, 0);
            originalPalette.CopyTo(paletteColors, 0);
            ((TextBox)window.FindName("Hex")).Text = "#B3154D";
            set("pendingSlider", startFolders);
            startFolders.Value = 37;
            timer.Start();
            showState(-1, -1);
            Check(timer.IsEnabled && startFolders.Value == 37,
                "A timed-out poll must not discard the last Start folder drag.");
            showState(active, -1);
            Check(startFolders.Value == 37 && !startFolders.IsEnabled,
                "A partial snapshot must not allow edits with stale panel links.");
            timer.Stop();
            set("pendingSlider", null);
            showState(active, defaultColorState);
            var startIcon = (System.Windows.Shapes.Path)window.FindName("StartIcon");
            Check(startIcon.Data == (Geometry)window.FindResource("Detached"),
                "Zero percent is still an independent Start folder or pinned setting.");
            for (int percent = 0; percent <= 100; percent++)
            {
                showState(active, defaultColorState | ((long)percent << 8));
                tabs.SelectedIndex = 3;
                tabs.SelectedIndex = 2;
                Check(startFolders.Value == percent && files.Value == 53 && start.Value == 53
                    && settingsSlider.Value == 53 && startPinned.Value == 0 && taskbarLevel.Value == 50,
                    "Start folder edits must stay isolated when switching to Explorer.");
            }
            showState(active, defaultColorState);
            showState(active | StudioMessages.ExplorerHighContrast, defaultColorState);
            Check(status.Text.Contains("contrast") && explorer.IsChecked == true
                && ((FrameworkElement)window.FindName("ExplorerControls")).Visibility == Visibility.Collapsed, "High contrast should pause Explorer.");

            set("pendingSlider", general);
            general.Value = 81;
            timer.Start();
            showState(active | StudioMessages.ShellRepairing, defaultColorState);
            Check(!timer.IsEnabled && !general.IsEnabled && !taskbarLevel.IsEnabled, "Block edits during repair.");
            showState(-1, -1);
            Check(!files.IsEnabled && !explorer.IsEnabled, "No settings host must disable shell editing.");
            showState(active, defaultColorState);
            Check(explorer.IsChecked == true && explorer.IsEnabled && status.Text.Contains("1 File Explorer"),
                "Explorer must reflect the live count.");

            // Verify 1-click inline swatches on all 6 surfaces remain enabled even while linked, and floating popups never expand layout.
            foreach (string surfaceName in new[] { "Taskbar", "Explorer", "Start", "StartPinned", "StartFolders", "Settings" })
            {
                var barPanel = (WrapPanel)window.FindName(surfaceName + "Swatches");
                var pill = (Button)window.FindName(surfaceName + "ColorEdit");
                Check(barPanel != null && barPanel.Children.Count == 6 && barPanel.IsEnabled,
                    "Inline 6-swatch row must stay enabled while linked for " + surfaceName);
                Check(pill != null && pill.IsEnabled, "Custom color pill must stay enabled while linked for " + surfaceName);
            }
            var surfacePopup = (Popup)window.FindName("SurfaceColorPopup");
            var generalPopup = (Popup)window.FindName("GeneralColorPopup");
            Check(surfacePopup.Placement == PlacementMode.Top && generalPopup.Placement == PlacementMode.Top,
                "Color popups must float above their trigger buttons instead of expanding below the viewport.");

            MethodInfo openPopup = typeof(Studio).GetMethod("OpenSurfaceColorPopup", Instance);
            openPopup.Invoke(studio, new object[] { GlassSurface.StartPinned });
            Check(surfacePopup.PlacementTarget == window.FindName("StartPinnedColorEdit")
                && ((TextBox)window.FindName("SurfaceHex")).Text == "#" + surfaceColors[4].ToString("X6"),
                "Floating color popup should anchor to Start Pinned pill with its current hex.");
            openPopup.Invoke(studio, new object[] { GlassSurface.Settings });
            Check(surfacePopup.PlacementTarget == window.FindName("SettingsColorEdit")
                && ((TextBox)window.FindName("SurfaceHex")).Text == "#" + surfaceColors[6].ToString("X6"),
                "Floating color popup should re-anchor cleanly to Windows Settings pill.");
            typeof(Studio).GetMethod("CloseSurfaceColorPopup", Instance).Invoke(studio, null);

            // Preview all 5 tabs at both MinWidth (620) and default Width (810).
            long customShell = (42L << 56) | (50L << 48) | ((long)GlassSurface.Start << 40) | (53L << 32) | (65L << 24) | (3L << 16) | (53L << 8) | 7L;
            long customColor = (35L) | (20L << 8) | ((long)(GlassSurface.Taskbar | GlassSurface.Start) << 16) | (1L << 24);
            surfaceColors[2] = 0x1F8B4C;
            surfaceColors[4] = 0x131216;
            surfaceColors[5] = 0xDF2B68;
            surfaceColors[6] = 0x5C3AB8;
            showState(customShell, customColor);
            var panel = (FrameworkElement)window.FindName("SettingsContent");
            foreach (int w in new[] { 604, 794 })
            for (int i = 4; i >= 0; i--)
            {
                tabs.SelectedIndex = i;
                typeof(Studio).GetMethod("UpdatePreview", Instance).Invoke(studio, null);
                content.Measure(new Size(w, 1200));
                content.Arrange(new Rect(0, 0, w, 1200));
                content.UpdateLayout();
                var slider = new[] { general, taskbarLevel, files, start, settingsSlider }[i];
                Check(slider.ActualWidth >= 150 && slider.ActualHeight > 0 && slider.IsEnabled == (i != 3),
                    "Missing or incorrect slider layout in tab " + i);
                Check(((FrameworkElement)window.FindName("PreviewExplorer")).Visibility == (i == 2 ? Visibility.Visible : Visibility.Collapsed),
                    "Explorer preview should follow tab 2.");
                Check(((FrameworkElement)window.FindName("PreviewSettings")).Visibility == (i == 4 ? Visibility.Visible : Visibility.Collapsed),
                    "Settings preview should follow tab 4.");
                if (i == 3)
                    Check(startPinned.ActualWidth >= 150 && startFolders.ActualWidth >= 150, "Start sub-area sliders must lay out cleanly.");
                if (previewPath == null || w == 604) continue;
                string outputPath = i == 0 ? previewPath : Path.Combine(Path.GetDirectoryName(previewPath),
                    Path.GetFileNameWithoutExtension(previewPath) + "-" + i + ".png");
                Rect visualBounds = VisualTreeHelper.GetDescendantBounds(panel);
                var bounds = new Rect(18, 18, visualBounds.Width, visualBounds.Height);
                var bitmap = new RenderTargetBitmap((int)Math.Ceiling(bounds.Width + 36),
                    (int)Math.Ceiling(bounds.Height + 36), 96, 96, PixelFormats.Pbgra32);
                var preview = new DrawingVisual();
                using (var context = preview.RenderOpen())
                {
                    context.DrawRectangle(window.Background, null, new Rect(0, 0, bitmap.Width, bitmap.Height));
                    context.DrawRectangle(new VisualBrush(panel), null, bounds);
                }
                bitmap.Render(preview);
                var encoder = new PngBitmapEncoder();
                encoder.Frames.Add(BitmapFrame.Create(bitmap));
                using (Stream output = File.Create(outputPath)) encoder.Save(output);
            }
        }

        private static bool Publish(TaskbarBackdrop host, ShellThemeConfig shell, bool force = false, bool shutdown = false)
        {
            return (bool)WriteSettings.Invoke(host, new object[] {
                false, BackdropMode.Fade, 0, false, 0x6A3191, shell, shutdown, force
            });
        }

        private static void TestPublication()
        {
            // This is a private buffer. Never call Apply or Dispose, which interact with real desktop windows.
            var host = new TaskbarBackdrop();
            const int pid = 12345;
            var view = Marshal.AllocHGlobal(256);
            try
            {
                Marshal.Copy(new byte[256], 0, view, 256);
                Backdrop.GetField("view", Instance).SetValue(host, view);
                Backdrop.GetField("currentExplorerPid", Instance).SetValue(host, (uint)pid);
                Func<int, int> read = offset => Marshal.ReadInt32(view, offset);
                Action<int, int> write = (offset, value) => Marshal.WriteInt32(view, offset, value);
                var shell = new ShellThemeConfig {
                    StartMenu = true, FileExplorer = true, WindowsSettings = true,
                    StartTransparency = 42, ExplorerTransparency = 56,
                    StartPinnedTransparency = 30, StartFoldersTransparency = 15, SettingsTransparency = 48,
                    StartCustomColor = true, StartColorRgb = 0x6A3191,
                    ExplorerCustomColor = true, ExplorerColorRgb = 0x1F8B4C,
                    StartPinnedCustomColor = true, StartPinnedColorRgb = 0x000000,
                    StartFoldersCustomColor = false, StartFoldersColorRgb = 0x223344,
                    SettingsCustomColor = true, SettingsColorRgb = 0x0078D4
                };

                Check(Publish(host, shell), "First publication must wake listeners.");
                int sequence = read(16);
                Check(sequence > 0 && read(124) == 1 && read(32) == 0, "Explorer must work without taskbar glass.");
                Check(read(48) == unchecked((int)0xFF6A3191) && read(108) == unchecked((int)0xFF6A3191),
                    "Taskbar and Start background tints must be published.");
                Check(read(204) == unchecked((int)0xFF1F8B4C)
                    && read(208) == unchecked((int)0xFF000000)
                    && read(212) == 0
                    && read(216) == 31 && read(220) == 16
                    && read(224) == unchecked((int)0xFF0078D4)
                    && read(228) == 49,
                    "All per-surface colors and transparencies must map to their exact shared-memory offsets.");
                Check(read(104) == 42 && read(164) == 0 && read(168) == 57 && read(172) == 0 && read(176) == 0,
                    "Retired fields must stay zeroed.");
                IntPtr startWindow = new IntPtr(123);
                host.ObserveStartWindow(IntPtr.Zero);
                Check(read(232) == 0, "A cloaked Start window must stay idle.");
                host.ObserveStartWindow(startWindow);
                for (int tick = 0; tick < 10; tick++) host.ObserveStartWindow(startWindow);
                Check(read(232) == 1 && read(16) == sequence && read(104) == 42,
                    "Opening Start must refresh once without touching any settings or other surfaces.");
                host.ObserveStartWindow(IntPtr.Zero);
                host.ObserveStartWindow(startWindow);
                Check(read(232) == 2, "Reopening the same Start window must refresh at an unchanged percentage.");
                host.ObserveStartWindow(new IntPtr(124));
                Check(read(232) == 3, "Replacing a visible Start window must refresh the new window.");
                write(120, 0);
                host.RequestStartRefresh();
                Check(read(232) == 3, "A disabled Start surface must not receive activation refreshes.");
                write(120, 1);
                for (int tick = 0; tick < 20; tick++)
                {
                    int heartbeat = read(96);
                    Check(!Publish(host, shell) && read(16) == sequence, "Idle checks must not republish settings.");
                    Check(read(96) != heartbeat, "Idle checks must keep the heartbeat alive.");
                }

                write(12, pid);
                write(56, 1);
                write(156, 3);
                Check(host.ExplorerWindowCount == -1, "A new worker must acknowledge the command first.");
                write(20, sequence);
                Check(host.ExplorerWindowCount == 3, "Explorer must report windows without taskbar XAML.");
                write(12, pid + 1);
                Check(host.ExplorerWindowCount == -1, "Counts from another process must be ignored.");
                var status = Backdrop.GetProperty("Status", Instance);
                status.SetValue(host, BackdropStatus.Unavailable, null);
                Check(host.ExplorerWindowCount == -2, "Unavailable and waiting must be distinguishable.");
                status.SetValue(host, BackdropStatus.Inactive, null);
                write(12, pid);
                write(56, 4);
                Check(host.ExplorerWindowCount == -1, "A shutting-down worker must not report old windows.");
                write(56, 2);
                write(156, 0);
                Check(host.ExplorerWindowCount == 0, "An idle worker can report zero windows.");
                write(156, 32);
                Check(host.ExplorerWindowCount == 32, "The last supported window must be counted.");
                write(156, 33);
                Check(host.ExplorerWindowCount == -1, "Out-of-range counts must be discarded.");
                write(156, 2);

                write(184, pid + 1);
                write(188, 3);
                write(192, 1);
                Check(host.ExplorerWindowCount == 3, "A separate folder process contributes its own windows.");
                write(188, 0);
                Check(host.ExplorerWindowCount == 2, "A stopped folder process must not contribute stale windows.");

                Check(Publish(host, shell, force: true) && read(16) != sequence, "Force must republish unchanged settings.");
                Check(host.ExplorerWindowCount == -1, "A previous acknowledgement must not validate a new command.");
                shell.ExplorerLight = true;
                Check(Publish(host, shell) && read(164) == 1, "A change in Explorer app theme must be published.");
                for (int percent = 0; percent <= 100; percent++)
                {
                    shell.StartTransparency = percent;
                    Check(Publish(host, shell) && read(104) == percent, "Start must preserve the legacy percentage encoding.");
                    shell.ExplorerTransparency = percent;
                    Check(Publish(host, shell) && read(168) == percent + 1, "Explorer must reserve zero for legacy hosts.");
                    shell.StartFoldersTransparency = 100 - percent;
                    shell.StartFoldersCustomColor = true;
                    shell.StartFoldersColorRgb = 0x223300 + percent;
                    Check(Publish(host, shell) && read(220) == 101 - percent
                        && read(212) == unchecked((int)0xFF223300) + percent
                        && read(168) == percent + 1 && read(204) == unchecked((int)0xFF1F8B4C),
                        "Start folder edits must never change Explorer glass.");
                    shell.SettingsTransparency = percent;
                    Check(Publish(host, shell) && read(228) == percent + 1, "Settings must reserve zero for legacy hosts.");
                    Check(read(172) == 0 && read(176) == 0, "Old region overrides must stay disabled.");
                }
                shell.FileExplorer = false;
                Check(Publish(host, shell) && read(124) == 0, "Turning Explorer off must be published.");
                write(20, read(16));
                Check(host.ExplorerWindowCount == -1, "Disabled Explorer must ignore previously counted windows.");
                shell.FileExplorer = true;
                Check(Publish(host, shell), "Turning Explorer back on must be published.");

                // Simulate a fresh owner with an otherwise identical snapshot.
                write(8, 0);
                Check((bool)Backdrop.GetMethod("TryTakeOverIpc", Instance).Invoke(host, null), "Ownerless view must be reclaimed.");
                Check(read(20) == 0 && read(156) == 0 && Publish(host, shell),
                    "Taking ownership must clear old acknowledgements and republish.");
                Check(Publish(host, shell, shutdown: true) && read(60) == 1 && read(120) == 0 && read(124) == 0 && read(128) == 0,
                    "Shutdown must disable all shell targets.");
            }
            finally
            {
                Backdrop.GetField("view", Instance).SetValue(host, IntPtr.Zero);
                Marshal.FreeHGlobal(view);
            }
        }
    }
}
