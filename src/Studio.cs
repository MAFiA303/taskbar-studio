using System;
using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Win32;

namespace TaskbarStudio
{
    internal sealed class Studio
    {
        private static readonly GlassSurface[] AllSurfaces = {
            GlassSurface.Taskbar, GlassSurface.Explorer, GlassSurface.Start,
            GlassSurface.StartPinned, GlassSurface.StartFolders, GlassSurface.Settings
        };

        private readonly Window window;
        private readonly ThemeStore theme;
        private readonly TextBox hex, surfaceHex;
        private readonly TextBlock status;
        private readonly TextBlock repairStatus;
        private readonly Button repairAutoHide, exitApp;
        private readonly TabControl tabs;
        private bool taskbarAvailable;
        private GlassSurface linked;
        private GlassSurface linkedColors = GlassSurface.All;
        private readonly int[] surfaceColors = new int[7];
        private readonly int[] paletteColors = new int[MafiumBrand.Colors.Length];
        private readonly CheckBox themeStartMenu, themeFileExplorer, themeWindowsSettings;
        private readonly Slider startTransparency, startPinnedTransparency, startFoldersTransparency;
        private readonly Slider explorerTransparency, settingsTransparency, generalTransparency;
        private readonly Popup generalColorPopup, surfaceColorPopup;
        private readonly Slider surfaceRed, surfaceGreen, surfaceBlue;
        private GlassSurface editingColorSurface;
        private Slider pendingSlider;
        private StudioCommand pendingCommand;
        private readonly DispatcherTimer shellTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(33) };
        private bool updatingShell;
        private bool updatingSurfacePicker;
        private long lastPolledShellState = long.MinValue;
        private long lastPolledColorState = long.MinValue;
        private int lastColorVersion = -1;
        private readonly CheckBox autoHide, compact, overlayTaskbar, startup;
        private readonly Slider red, green, blue, radius, taskbarTransparency;
        private readonly CheckBox splitShortcuts;
        private readonly Slider splitWidth;
        private readonly TextBlock splitRatio, splitStatus;
        private readonly DispatcherTimer stateTimer;
        private bool updatingPicker;
        private bool updatingState;
        private bool updatingSplit;
        private RepairResult repairResult;
        private int lastPolledState = int.MinValue;
        private long lastPolledBackdropState = long.MinValue;
        private int lastPolledSplitState = int.MinValue;

        private static Brush CreateFrozenBrush(Color color)
        {
            var brush = new SolidColorBrush(color);
            brush.Freeze();
            return brush;
        }

        private static Color ToWpf(RgbColor color)
        {
            return Color.FromRgb(color.R, color.G, color.B);
        }

        private static Color RgbToWpf(int rgb)
        {
            return Color.FromRgb((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
        }

        private static int WpfToRgb(RgbColor color)
        {
            return (color.R << 16) | (color.G << 8) | color.B;
        }

        private static string HexOf(int rgb)
        {
            return "#" + (rgb & 0xFFFFFF).ToString("X6");
        }

        internal static void RunSettings()
        {
            try
            {
                // Avoid loading the ~150 MB Direct3D9 GPU shader compiler driver stack for a static settings dialog.
                RenderOptions.ProcessRenderMode = RenderMode.SoftwareOnly;
                var app = new Application { ShutdownMode = ShutdownMode.OnMainWindowClose };
                var studio = new Studio();
                app.Run(studio.window);
            }
            catch (Exception error)
            {
                MessageBox.Show(error.GetBaseException().Message, "Taskbar Studio", MessageBoxButton.OK, MessageBoxImage.Error);
            }
        }

        private Studio()
        {
            using (Stream layout = Assembly.GetExecutingAssembly().GetManifestResourceStream("Studio.xaml"))
                window = (Window)XamlReader.Load(layout);

            theme = new ThemeStore(Registry.CurrentUser, Path.Combine(LocalFiles.Folder, "theme-backup.xml"));
            hex = Find<TextBox>("Hex");
            surfaceHex = Find<TextBox>("SurfaceHex");
            status = Find<TextBlock>("Status");
            repairStatus = Find<TextBlock>("RepairStatus");
            repairAutoHide = Find<Button>("RepairAutoHide");
            exitApp = Find<Button>("ExitApp");
            tabs = Find<TabControl>("Tabs");
            autoHide = Find<CheckBox>("AutoHide");
            compact = Find<CheckBox>("CompactTaskbar");
            overlayTaskbar = Find<CheckBox>("OverlayTaskbar");
            startup = Find<CheckBox>("StartWithWindows");
            red = Find<Slider>("Red");
            green = Find<Slider>("Green");
            blue = Find<Slider>("Blue");
            surfaceRed = Find<Slider>("SurfaceRed");
            surfaceGreen = Find<Slider>("SurfaceGreen");
            surfaceBlue = Find<Slider>("SurfaceBlue");
            generalColorPopup = Find<Popup>("GeneralColorPopup");
            surfaceColorPopup = Find<Popup>("SurfaceColorPopup");
            radius = Find<Slider>("Radius");
            taskbarTransparency = Find<Slider>("TaskbarTransparency");
            splitShortcuts = Find<CheckBox>("SplitShortcuts");
            splitWidth = Find<Slider>("SplitWidth");
            splitRatio = Find<TextBlock>("SplitRatio");
            splitStatus = Find<TextBlock>("SplitStatus");
            themeStartMenu = Find<CheckBox>("ThemeStartMenu");
            themeFileExplorer = Find<CheckBox>("ThemeFileExplorer");
            themeWindowsSettings = Find<CheckBox>("ThemeWindowsSettings");
            startTransparency = Find<Slider>("StartTransparency");
            startPinnedTransparency = Find<Slider>("StartPinnedTransparency");
            startFoldersTransparency = Find<Slider>("StartFoldersTransparency");
            explorerTransparency = Find<Slider>("ExplorerTransparency");
            settingsTransparency = Find<Slider>("SettingsTransparency");
            generalTransparency = Find<Slider>("GeneralTransparency");
            stateTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(500) };
            stateTimer.Tick += delegate { RefreshControls(); };
            shellTimer.Tick += delegate { FlushShellSlider(); };

            var initialPalette = new SwatchPalette();
            for (int i = 0; i < paletteColors.Length; i++) paletteColors[i] = initialPalette[i];
            int defaultAccent = WpfToRgb(Palette.DefaultAccent);
            for (int i = 0; i < surfaceColors.Length; i++) surfaceColors[i] = defaultAccent;
            surfaceColors[4] = surfaceColors[5] = SurfaceColors.DefaultStartPanelRgb(defaultAccent);

            Find<Label>("HexLabel").Target = hex;
            Find<Label>("SurfaceHexLabel").Target = surfaceHex;
            Find<Label>("RedLabel").Target = red;
            Find<Label>("GreenLabel").Target = green;
            Find<Label>("BlueLabel").Target = blue;
            Find<Label>("RadiusLabel").Target = radius;
            Find<Label>("SplitWidthLabel").Target = splitWidth;
            BuildSwatches();
            using (Stream icon = MafiumBrand.OpenIcon())
            {
                var decoder = new IconBitmapDecoder(icon, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
                window.Icon = decoder.Frames[decoder.Frames.Count - 1];
                Find<Image>("BrandMark").Source = window.Icon;
            }
            ReadTheme();
            Run(() => startup.IsChecked = StartupRegistration.IsEnabled());
            RefreshControls();
            UpdatePreview();

            hex.TextChanged += delegate { UpdatePreview(); };
            red.ValueChanged += delegate { UpdateFromPicker(); };
            green.ValueChanged += delegate { UpdateFromPicker(); };
            blue.ValueChanged += delegate { UpdateFromPicker(); };
            Find<Button>("PickColor").Click += delegate { ToggleGeneralPicker(); };
            Find<Button>("GeneralRgbClose").Click += delegate { generalColorPopup.IsOpen = false; };
            Find<Button>("Apply").Click += delegate { Run(ApplyTheme); };
            Find<Button>("Undo").Click += delegate { Run(UndoTheme); };

            surfaceHex.TextChanged += delegate { UpdateSurfaceEditorPreview(); };
            surfaceRed.ValueChanged += delegate { UpdateSurfaceFromPicker(); };
            surfaceGreen.ValueChanged += delegate { UpdateSurfaceFromPicker(); };
            surfaceBlue.ValueChanged += delegate { UpdateSurfaceFromPicker(); };
            Find<Button>("SurfaceApply").Click += delegate { ApplySurfaceColorFromPopup(); };
            Find<Button>("SurfaceClose").Click += delegate { CloseSurfaceColorPopup(); };
            surfaceColorPopup.Closed += delegate { editingColorSurface = 0; UpdatePreview(); };

            RoutedEventHandler compactChanged = delegate {
                if (!updatingState) Send(StudioCommand.SetCompact, compact.IsChecked == true ? 1 : 0);
            };
            compact.Checked += compactChanged;
            compact.Unchecked += compactChanged;
            RoutedEventHandler overlayChanged = delegate {
                if (!updatingState) Send(StudioCommand.SetOverlayTaskbar, overlayTaskbar.IsChecked == true ? 1 : 0);
            };
            overlayTaskbar.Checked += overlayChanged;
            overlayTaskbar.Unchecked += overlayChanged;
            radius.ValueChanged += delegate { if (!updatingState) Send(StudioCommand.SetRadius, (int)radius.Value); };
            tabs.SelectionChanged += delegate {
                CloseSurfaceColorPopup();
                if (generalColorPopup != null) generalColorPopup.IsOpen = false;
                UpdatePreview();
            };

            BindShellSlider(generalTransparency, StudioCommand.SetGeneralTransparency);
            BindShellSlider(taskbarTransparency, StudioCommand.SetTransparency);
            BindShellSlider(explorerTransparency, StudioCommand.SetExplorerTransparency);
            BindShellSlider(startTransparency, StudioCommand.SetStartTransparency);
            BindShellSlider(startPinnedTransparency, StudioCommand.SetStartPinnedTransparency);
            BindShellSlider(startFoldersTransparency, StudioCommand.SetStartFoldersTransparency);
            BindShellSlider(settingsTransparency, StudioCommand.SetSettingsTransparency);

            foreach (GlassSurface surface in AllSurfaces)
            {
                BindLink(surface);
                BindColorOverride(surface);
            }

            startup.Click += delegate { Run(ChangeStartup); };
            exitApp.Click += delegate { if (Send(StudioCommand.Exit)) window.Close(); };
            repairAutoHide.Click += delegate { RequestAutoHideRepair(); };
            RoutedEventHandler autoHideChanged = delegate {
                if (updatingState) return;
                repairAutoHide.Visibility = autoHide.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
                Send(StudioCommand.SetAutoHide, autoHide.IsChecked == true ? 1 : 0);
            };
            autoHide.Checked += autoHideChanged;
            autoHide.Unchecked += autoHideChanged;
            splitShortcuts.Click += delegate {
                if (!updatingSplit) Send(StudioCommand.SetSplitEnabled, splitShortcuts.IsChecked == true ? 1 : 0);
            };
            splitWidth.ValueChanged += delegate {
                UpdateSplitRatio();
                if (!updatingSplit) Send(StudioCommand.SetSplitWidth, (int)splitWidth.Value);
            };
            BindShellToggle(themeStartMenu, StudioCommand.SetThemeStartMenu);
            BindShellToggle(themeFileExplorer, StudioCommand.SetThemeFileExplorer);
            BindShellToggle(themeWindowsSettings, StudioCommand.SetThemeWindowsSettings);

            window.MaxHeight = Math.Max(window.MinHeight, SystemParameters.WorkArea.Height);
            window.Height = Math.Min(window.Height, window.MaxHeight);
            window.SourceInitialized += delegate {
                IntPtr handle = new WindowInteropHelper(window).Handle;
                Native.EnableDarkCaption(handle);
                HwndSource.FromHwnd(handle).AddHook(ReceiveMessage);
            };
            window.Loaded += delegate { stateTimer.Start(); Send(StudioCommand.SettingsReady); };
            window.ContentRendered += delegate { Native.TrimProcessMemory(); };
            window.StateChanged += delegate {
                if (window.WindowState == WindowState.Minimized)
                    window.Dispatcher.BeginInvoke(DispatcherPriority.Normal, new Action(window.Close));
            };
            window.Closed += delegate { stateTimer.Stop(); FlushShellSlider(); };
        }

        private T Find<T>(string name) where T : FrameworkElement { return (T)window.FindName(name); }

        private Brush BrushFor(string key) { return (Brush)window.FindResource(key); }

        private static string SurfaceTitle(GlassSurface surface)
        {
            switch (surface)
            {
                case GlassSurface.Taskbar: return "Taskbar";
                case GlassSurface.Explorer: return "File Explorer";
                case GlassSurface.Start: return "Start background";
                case GlassSurface.StartPinned: return "Start: Pinned apps";
                case GlassSurface.StartFolders: return "Start: Open folders";
                case GlassSurface.Settings: return "Windows Settings";
                default: return "Windows accent";
            }
        }

        private static bool FollowsStart(GlassSurface surface)
        {
            return surface == GlassSurface.StartPinned || surface == GlassSurface.StartFolders;
        }

        private IntPtr ReceiveMessage(IntPtr handle, int message, IntPtr wParam, IntPtr lParam, ref bool handled)
        {
            if (message == StudioMessages.PreviewColor)
            {
                int rgb = wParam.ToInt32() & 0xFFFFFF;
                tabs.SelectedIndex = 0;
                hex.Text = HexOf(rgb);
                Find<StackPanel>("AccentSection").BringIntoView();
                handled = true;
            }
            return IntPtr.Zero;
        }

        private bool Send(StudioCommand command, int value = 0)
        {
            bool sent = StudioMessages.Post(command, value);
            if (!sent) SetStatus("The background app is unavailable.", true);
            return sent;
        }

        private void RefreshControls()
        {
            // Stop polling after the first timeout instead of blocking WPF repeatedly.
            int state = StudioMessages.ReadState();
            long backdrop = state < 0 ? -1 : StudioMessages.ReadState64(StudioCommand.ReadBackdropState);
            int split = backdrop < 0 ? -1 : StudioMessages.ReadState(StudioCommand.ReadSplitState);
            long shell = split < 0 ? -1 : StudioMessages.ReadState64(StudioCommand.ReadShellThemeState);
            long colorState = shell < 0 ? -1 : StudioMessages.ReadState64(StudioCommand.ReadColorState);
            RefreshTaskbarControls(state, backdrop);
            RefreshWindowSplit(split);
            RefreshShellTheme(shell, colorState);
        }

        private void RefreshTaskbarControls(int state, long backdropState)
        {
            if (state == lastPolledState && backdropState == lastPolledBackdropState
                && !radius.IsMouseCaptureWithin && !taskbarTransparency.IsMouseCaptureWithin)
                return;
            lastPolledState = state;
            lastPolledBackdropState = backdropState;

            bool connected = state >= 0;
            if (connected) repairResult = (RepairResult)(state >> 24);
            bool repairing = repairResult == RepairResult.Checking || repairResult == RepairResult.Restarting;
            bool available = connected && (state & 4) != 0;
            bool backdropEnabled = available && !repairing;

            compact.IsEnabled = connected && !repairing;
            overlayTaskbar.IsEnabled = backdropEnabled;
            radius.IsEnabled = compact.IsEnabled;
            if (taskbarAvailable != backdropEnabled)
            {
                taskbarAvailable = backdropEnabled;
                lastPolledShellState = long.MinValue;
            }
            autoHide.IsEnabled = backdropEnabled;
            repairAutoHide.IsEnabled = autoHide.IsEnabled && (state & 2) != 0;
            exitApp.IsEnabled = !repairing;
            if (!connected) return;

            updatingState = true;
            compact.IsChecked = (state & 1) != 0;
            autoHide.IsChecked = (state & 2) != 0;
            repairAutoHide.Visibility = repairing || autoHide.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
            if (!radius.IsMouseCaptureWithin) radius.Value = (state >> 8) & 0xFF;

            BackdropStatus bStatus = BackdropStatus.Inactive;
            if (backdropState >= 0)
            {
                surfaceColors[0] = (int)((backdropState >> 24) & 0xFFFFFF);
                RecalculateLinkedColors();
                bStatus = (BackdropStatus)((backdropState >> 6) & 0x7);
                overlayTaskbar.IsChecked = (backdropState & 0x10000) != 0;
            }
            updatingState = false;

            Find<TextBlock>("CompactStatus").Visibility = (state & 8) != 0 ? Visibility.Visible : Visibility.Collapsed;

            var statusLabel = Find<TextBlock>("TaskbarTransparencyStatus");
            if ((state & 32) != 0)
            {
                statusLabel.Text = "Taskbar Studio settings couldn’t be saved.";
                statusLabel.Foreground = BrushFor("Error");
            }
            else if (bStatus == BackdropStatus.Unavailable || (state & 16) != 0)
            {
                statusLabel.Text = "Couldn’t attach to the Windows taskbar backdrop. Close other taskbar transparency apps or try Restart Explorer.";
                statusLabel.Foreground = BrushFor("Error");
            }
            else if (bStatus == BackdropStatus.Connecting || bStatus == BackdropStatus.WaitingForTaskbar)
            {
                statusLabel.Text = "Connecting to the Windows taskbar…";
                statusLabel.Foreground = BrushFor("Muted");
            }
            else
            {
                statusLabel.Text = string.Empty;
                statusLabel.Foreground = BrushFor("Muted");
            }
            statusLabel.Visibility = statusLabel.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;

            repairAutoHide.Content = repairResult == RepairResult.NeedsRestart ? "Restart Explorer…" : "Repair auto-hide";
            repairStatus.Text = RepairMessage(repairResult);
            repairStatus.Visibility = repairResult == RepairResult.Idle ? Visibility.Collapsed : Visibility.Visible;
            UpdatePreview();
        }

        private void RefreshWindowSplit(int state)
        {
            if (state == lastPolledSplitState && !splitWidth.IsMouseCaptureWithin) return;
            lastPolledSplitState = state;
            splitShortcuts.IsEnabled = splitWidth.IsEnabled = state >= 0;
            if (state < 0) return;

            updatingSplit = true;
            splitShortcuts.IsChecked = (state & 0x100) != 0;
            if (!splitWidth.IsMouseCaptureWithin) splitWidth.Value = state & 0xFF;
            updatingSplit = false;
            UpdateSplitRatio();

            splitStatus.Text = (state & 0x400) != 0 ? "The split settings couldn’t be saved."
                : (state & 0x300) == 0x100 ? "Another app has reserved a split shortcut."
                : string.Empty;
            splitStatus.Visibility = splitStatus.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }

        private void BindShellToggle(CheckBox toggle, StudioCommand command)
        {
            toggle.Click += delegate {
                FlushShellSlider();
                bool highContrast = (lastPolledShellState & StudioMessages.ExplorerHighContrast) != 0;
                lastPolledShellState = long.MinValue; // Reconcile even if the tray rejected the edit.
                if (!Send(command, toggle.IsChecked == true ? 1 : 0))
                    toggle.IsChecked = toggle.IsChecked != true;
                UpdateShellRows(highContrast);
                UpdatePreview();
                if (toggle == themeFileExplorer) SetShellStatus(string.Empty);
            };
        }

        private void UpdateShellRows(bool highContrast)
        {
            Find<StackPanel>("ExplorerControls").Visibility = themeFileExplorer.IsChecked == true && !highContrast
                ? Visibility.Visible : Visibility.Collapsed;
            Find<StackPanel>("StartControls").Visibility = themeStartMenu.IsChecked == true
                ? Visibility.Visible : Visibility.Collapsed;
            Find<StackPanel>("SettingsControls").Visibility = themeWindowsSettings.IsChecked == true
                ? Visibility.Visible : Visibility.Collapsed;
        }

        private void BindLink(GlassSurface surface)
        {
            var button = Find<ToggleButton>(surface + "Link");
            button.Click += delegate {
                FlushShellSlider();
                bool follow = button.IsChecked == true;
                int request = (int)surface | (follow ? 256 : 0);
                if (Send(StudioCommand.SetTransparencyLink, request))
                {
                    if (follow) linked |= surface;
                    else linked &= ~surface;
                }
                lastPolledShellState = long.MinValue;
                lastPolledColorState = long.MinValue;
                ShowLinks(true);
                SyncLinkedPreview();
            };
        }

        private void BindColorOverride(GlassSurface surface)
        {
            var link = Find<ToggleButton>(surface + "ColorLink");
            link.Click += delegate {
                bool follow = link.IsChecked == true;
                int request = (int)surface | (follow ? 256 : 0);
                if (Send(StudioCommand.SetColorLink, request))
                {
                    if (follow) linkedColors |= surface;
                    else linkedColors &= ~surface;
                }
                lastPolledColorState = long.MinValue;
                if (follow)
                {
                    if (editingColorSurface == surface) CloseSurfaceColorPopup();
                    RecalculateLinkedColors();
                }
                else
                {
                    OpenSurfaceColorPopup(surface);
                }
                ShowLinks(true);
                UpdatePreview();
            };

            Find<Button>(surface + "ColorEdit").Click += delegate {
                if (editingColorSurface == surface && surfaceColorPopup.IsOpen)
                    CloseSurfaceColorPopup();
                else
                    OpenSurfaceColorPopup(surface);
            };
        }

        private void RecalculateLinkedColors()
        {
            int g = surfaceColors[0];
            if ((linkedColors & GlassSurface.Taskbar) != 0) surfaceColors[1] = g;
            if ((linkedColors & GlassSurface.Explorer) != 0) surfaceColors[2] = g;
            if ((linkedColors & GlassSurface.Start) != 0) surfaceColors[3] = g;
            if ((linkedColors & GlassSurface.Settings) != 0) surfaceColors[6] = g;
            int panel = SurfaceColors.DefaultStartPanelRgb(surfaceColors[3]);
            if ((linkedColors & GlassSurface.StartPinned) != 0) surfaceColors[4] = panel;
            if ((linkedColors & GlassSurface.StartFolders) != 0) surfaceColors[5] = panel;
        }

        private void OpenSurfaceColorPopup(GlassSurface surface)
        {
            var target = Find<Button>(surface + "ColorEdit");
            if (target == null || surfaceColorPopup == null) return;
            editingColorSurface = surface;
            Find<TextBlock>("SurfaceEditorTitle").Text = "Custom color — " + SurfaceTitle(surface);
            int current = surfaceColors[SurfaceColors.SlotFromSurface(surface)];
            surfaceHex.Text = HexOf(current);
            UpdateSurfaceEditorPreview();
            surfaceColorPopup.PlacementTarget = target;
            if (window.IsVisible) surfaceColorPopup.IsOpen = true;
        }

        private void CloseSurfaceColorPopup()
        {
            if (surfaceColorPopup != null) surfaceColorPopup.IsOpen = false;
            editingColorSurface = 0;
            UpdatePreview();
        }

        private void UpdateSurfaceFromPicker()
        {
            if (!updatingSurfacePicker)
                surfaceHex.Text = Palette.ToHex(new RgbColor((byte)surfaceRed.Value, (byte)surfaceGreen.Value, (byte)surfaceBlue.Value));
        }

        private void UpdateSurfaceEditorPreview()
        {
            RgbColor parsed;
            bool valid = Palette.TryParse(surfaceHex.Text, out parsed);
            Find<Button>("SurfaceApply").IsEnabled = valid && editingColorSurface != 0;
            surfaceHex.BorderBrush = BrushFor(valid ? "Line" : "Error");
            if (valid)
            {
                updatingSurfacePicker = true;
                surfaceRed.Value = parsed.R;
                surfaceGreen.Value = parsed.G;
                surfaceBlue.Value = parsed.B;
                updatingSurfacePicker = false;
            }
            UpdatePreview();
        }

        // Single-click swatch apply or custom-popup apply: automatically unlinks the surface color and applies immediately.
        private void CommitSurfaceColor(GlassSurface surface, int rgb, bool closePopup)
        {
            if (surface == 0) return;
            int slot = SurfaceColors.SlotFromSurface(surface);
            if (!Send(StudioCommand.SetSurfaceColor, (slot << 24) | (rgb & 0xFFFFFF))) return;
            linkedColors &= ~surface;
            surfaceColors[slot] = rgb & 0xFFFFFF;
            RecalculateLinkedColors();
            lastPolledColorState = long.MinValue;
            lastColorVersion = -1;
            if (closePopup) CloseSurfaceColorPopup();
            ShowLinks(true);
            UpdatePreview();
            SetStatus(SurfaceTitle(surface) + " color set to " + HexOf(rgb) + ".");
        }

        private void ApplySurfaceColorFromPopup()
        {
            if (editingColorSurface == 0) return;
            RgbColor parsed;
            if (!Palette.TryParse(surfaceHex.Text, out parsed)) return;
            CommitSurfaceColor(editingColorSurface, WpfToRgb(parsed), true);
        }

        private void ShowLinks(bool editing)
        {
            generalTransparency.IsEnabled = editing;
            ShowLink(GlassSurface.Taskbar, taskbarTransparency, editing && taskbarAvailable);
            ShowLink(GlassSurface.Explorer, explorerTransparency, editing);
            ShowLink(GlassSurface.Start, startTransparency, editing);
            ShowLink(GlassSurface.StartPinned, startPinnedTransparency, editing);
            ShowLink(GlassSurface.StartFolders, startFoldersTransparency, editing);
            ShowLink(GlassSurface.Settings, settingsTransparency, editing);

            UpdateTabIndicators();
            RefreshSurfaceSwatchHighlights();
        }

        private void ShowLink(GlassSurface surface, Slider slider, bool available)
        {
            bool follow = (linked & surface) != 0;
            string parentName = FollowsStart(surface) ? "Start background" : "General";
            var link = Find<ToggleButton>(surface + "Link");
            link.IsChecked = follow;
            link.IsEnabled = available;
            link.ToolTip = follow
                ? "Linked to " + parentName + ". Unlink to customize."
                : "Use " + parentName + " transparency again.";
            slider.IsEnabled = available && !follow;
            slider.Foreground = BrushFor(follow ? "Muted" : "Focus");
            Brush ink = BrushFor(follow ? "Muted" : "Custom");
            var percent = Find<TextBlock>(surface + "Percent");
            percent.Foreground = ink;
            percent.FontWeight = follow ? FontWeights.Normal : FontWeights.SemiBold;

            // Color row: swatches and custom pill stay clickable even while linked, auto-unlinking on pick!
            bool followColor = (linkedColors & surface) != 0;
            var colorLink = Find<ToggleButton>(surface + "ColorLink");
            colorLink.IsChecked = followColor;
            colorLink.IsEnabled = available;
            colorLink.ToolTip = followColor
                ? (FollowsStart(surface)
                    ? "Linked to Start background (darker contrast tint). Click any color to auto-unlink."
                    : "Linked to General color. Click any color to auto-unlink.")
                : "Use " + parentName + " color again.";
            var swatches = Find<WrapPanel>(surface + "Swatches");
            if (swatches != null) swatches.IsEnabled = available;
            var editBtn = Find<Button>(surface + "ColorEdit");
            editBtn.IsEnabled = available;
            int rgb = surfaceColors[SurfaceColors.SlotFromSurface(surface)];
            Find<Border>(surface + "ColorDot").Background = CreateFrozenBrush(RgbToWpf(rgb));
            var hexText = Find<TextBlock>(surface + "ColorHex");
            hexText.Text = HexOf(rgb);
            Brush colorInk = BrushFor(followColor ? "Muted" : "Custom");
            hexText.Foreground = colorInk;
            hexText.FontWeight = followColor ? FontWeights.Normal : FontWeights.SemiBold;
        }

        private void UpdateTabIndicators()
        {
            UpdateTabHeader("Taskbar", (linked & GlassSurface.Taskbar) != 0 && (linkedColors & GlassSurface.Taskbar) != 0, surfaceColors[1]);
            UpdateTabHeader("Explorer", (linked & GlassSurface.Explorer) != 0 && (linkedColors & GlassSurface.Explorer) != 0, surfaceColors[2]);
            bool pinnedCustomTrans = (linked & GlassSurface.StartPinned) == 0 && (int)startPinnedTransparency.Value != 0;
            bool foldersCustomTrans = (linked & GlassSurface.StartFolders) == 0 && (int)startFoldersTransparency.Value != 0;
            bool startAllLinked = (linked & GlassSurface.Start) != 0
                && !pinnedCustomTrans && !foldersCustomTrans
                && (linkedColors & (GlassSurface.Start | GlassSurface.StartPinned | GlassSurface.StartFolders))
                    == (GlassSurface.Start | GlassSurface.StartPinned | GlassSurface.StartFolders);
            UpdateTabHeader("Start", startAllLinked, surfaceColors[3]);
            UpdateTabHeader("Settings", (linked & GlassSurface.Settings) != 0 && (linkedColors & GlassSurface.Settings) != 0, surfaceColors[6]);
            Find<Border>("GeneralDot").Background = CreateFrozenBrush(RgbToWpf(surfaceColors[0]));
        }

        private void UpdateTabHeader(string prefix, bool followAll, int rgb)
        {
            Brush ink = BrushFor(followAll ? "Muted" : "Custom");
            var icon = Find<System.Windows.Shapes.Path>(prefix + "Icon");
            icon.Data = (Geometry)window.FindResource(followAll ? "Chain" : "Detached");
            icon.Stroke = ink;
            Find<TextBlock>(prefix + "Value").Foreground = ink;
            Find<Border>(prefix + "Dot").Background = CreateFrozenBrush(RgbToWpf(rgb));
        }

        private void SyncLinkedPreview()
        {
            updatingShell = true;
            if ((linked & GlassSurface.Taskbar) != 0) taskbarTransparency.Value = generalTransparency.Value;
            if ((linked & GlassSurface.Explorer) != 0) explorerTransparency.Value = generalTransparency.Value;
            if ((linked & GlassSurface.Start) != 0) startTransparency.Value = generalTransparency.Value;
            if ((linked & GlassSurface.Settings) != 0) settingsTransparency.Value = generalTransparency.Value;
            if ((linked & GlassSurface.StartPinned) != 0) startPinnedTransparency.Value = startTransparency.Value;
            if ((linked & GlassSurface.StartFolders) != 0) startFoldersTransparency.Value = startTransparency.Value;
            updatingShell = false;
            UpdatePreview();
        }

        private void BindShellSlider(Slider slider, StudioCommand command)
        {
            Find<Label>(slider.Name + "Label").Target = slider;
            slider.ValueChanged += delegate {
                if (updatingShell || updatingState) return;
                if (pendingSlider != null && pendingSlider != slider) FlushShellSlider();
                if (slider.IsMouseCaptureWithin)
                {
                    // Coalesce drag samples without delaying keyboard input or losing the last step.
                    pendingSlider = slider;
                    pendingCommand = command;
                    if (!shellTimer.IsEnabled) shellTimer.Start();
                }
                else Send(command, (int)slider.Value);
                if (slider == generalTransparency || slider == startTransparency) SyncLinkedPreview();
                else UpdatePreview();
                UpdateTabIndicators();
            };
            slider.LostMouseCapture += delegate { if (pendingSlider == slider) FlushShellSlider(); };
        }

        private void FlushShellSlider()
        {
            shellTimer.Stop();
            if (pendingSlider == null) return;
            Send(pendingCommand, (int)pendingSlider.Value);
            pendingSlider = null;
        }

        private bool SyncSlider(Slider slider, long state, int shift, int mask = 0xFF)
        {
            if (slider.IsMouseCaptureWithin || slider == pendingSlider) return false;
            int value = (int)(state >> shift) & mask;
            if (slider.Value == value) return false;
            slider.Value = value;
            return true;
        }

        private void RefreshShellTheme(long state, long colorState)
        {
            bool connected = state >= 0;
            bool editing = connected && (state & StudioMessages.ShellRepairing) == 0;
            if (!editing)
            {
                shellTimer.Stop();
                pendingSlider = null;
            }
            bool changed = false;
            if (connected)
            {
                linked = (GlassSurface)((state >> 40) & 0x3F);
                updatingShell = true;
                changed = SyncSlider(generalTransparency, state, 32);
                if (!generalTransparency.IsMouseCaptureWithin && pendingSlider != generalTransparency)
                {
                    changed |= SyncSlider(taskbarTransparency, state, 48);
                    changed |= SyncSlider(startTransparency, state, 8);
                    changed |= SyncSlider(explorerTransparency, state, 24);
                    changed |= SyncSlider(settingsTransparency, state, 56, 0x7F);
                }
                if (colorState >= 0)
                {
                    linkedColors = (GlassSurface)((colorState >> 16) & 0x3F);
                    if (!startTransparency.IsMouseCaptureWithin && pendingSlider != startTransparency
                        && !generalTransparency.IsMouseCaptureWithin && pendingSlider != generalTransparency)
                    {
                        changed |= SyncSlider(startPinnedTransparency, colorState, 0);
                        changed |= SyncSlider(startFoldersTransparency, colorState, 8);
                    }
                    int version = (int)((colorState >> 24) & 0x7FFFFFFFL);
                    if (version != lastColorVersion)
                    {
                        lastColorVersion = version;
                        LoadColorsFromHost();
                        changed = true;
                    }
                }
                updatingShell = false;
            }
            if (state == lastPolledShellState && colorState == lastPolledColorState)
            {
                if (changed) { ShowLinks(editing); UpdatePreview(); }
                return;
            }
            lastPolledShellState = state;
            lastPolledColorState = colorState;
            themeStartMenu.IsEnabled = themeFileExplorer.IsEnabled = themeWindowsSettings.IsEnabled = editing;
            ShowLinks(editing);
            if (!connected)
            {
                SetShellStatus("Waiting for the Taskbar Studio background app.", true);
                return;
            }

            bool start = (state & 1) != 0, explorer = (state & 2) != 0, settings = (state & 4) != 0;
            bool highContrast = (state & StudioMessages.ExplorerHighContrast) != 0;
            themeStartMenu.IsChecked = start;
            themeFileExplorer.IsChecked = explorer;
            themeWindowsSettings.IsChecked = settings;
            UpdateShellRows(highContrast);
            UpdatePreview();

            int count = ((int)(state >> 16) & 63) - 2;
            if (!editing) SetShellStatus("Shell settings are paused while Taskbar Studio repairs auto-hide.");
            else if ((state & StudioMessages.ShellSaveFailed) != 0) SetShellStatus("Taskbar Studio couldn’t save your settings.", true);
            else if (!explorer) SetShellStatus(string.Empty);
            else if (highContrast) SetShellStatus("File Explorer glass is paused while a Windows contrast theme is active.");
            else if (count == -2) SetShellStatus("Couldn’t apply glass to File Explorer. Taskbar Studio will retry.", true);
            else if (count == -1) SetShellStatus("Applying glass to File Explorer…");
            else if (count == 0) SetShellStatus("Waiting for a supported File Explorer window.");
            else SetShellStatus(count == 1 ? "Glass is active in 1 File Explorer window."
                : "Glass is active in " + count + " File Explorer windows.");
        }

        private void LoadColorsFromHost()
        {
            for (int i = 0; i < surfaceColors.Length; i++)
            {
                int v = StudioMessages.ReadState(StudioCommand.ReadColorSlot, i);
                if (v >= 0) surfaceColors[i] = v & 0xFFFFFF;
            }
            bool paletteChanged = false;
            for (int i = 0; i < paletteColors.Length; i++)
            {
                int v = StudioMessages.ReadState(StudioCommand.ReadColorSlot, 10 + i);
                if (v >= 0 && paletteColors[i] != (v & 0xFFFFFF))
                {
                    paletteColors[i] = v & 0xFFFFFF;
                    paletteChanged = true;
                }
            }
            if (paletteChanged) RefreshSwatchButtons();
        }

        private void SetShellStatus(string message, bool error = false)
        {
            TextBlock label = Find<TextBlock>("ShellThemeStatus");
            label.Foreground = BrushFor(error ? "Error" : "Muted");
            label.Visibility = message.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
            if (label.Text == message) return;
            label.Text = message;
            AutomationPeer peer = UIElementAutomationPeer.FromElement(label);
            if (peer != null) peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }

        private void UpdateSplitRatio()
        {
            int left = (int)splitWidth.Value;
            splitRatio.Text = string.Format("{0}% / {1}%", left, 100 - left);
        }

        private void RequestAutoHideRepair()
        {
            bool restart = repairResult == RepairResult.NeedsRestart;
            if (restart && MessageBox.Show(window,
                "Restarting Windows Explorer briefly reloads the desktop and taskbar. Finish any file transfers and close File Explorer windows first.",
                "Restart Windows Explorer?", MessageBoxButton.OKCancel, MessageBoxImage.Warning, MessageBoxResult.Cancel) != MessageBoxResult.OK) return;
            if (Send(StudioCommand.RepairAutoHide, restart ? 1 : 0)) repairAutoHide.IsEnabled = false;
        }

        private static string RepairMessage(RepairResult result)
        {
            switch (result)
            {
                case RepairResult.Checking: return "Checking whether Windows can hide the taskbar.";
                case RepairResult.Hidden: return "Auto-hide is working. The taskbar hid successfully.";
                case RepairResult.NeedsRestart: return "The taskbar stayed visible after resetting auto-hide. You can restart Explorer to clear the stuck state.";
                case RepairResult.Restarting: return "Waiting for Windows Explorer to reload the taskbar.";
                case RepairResult.Restarted: return "Windows Explorer restarted and the taskbar hid successfully.";
                case RepairResult.ExplorerBusy: return "Finish any file transfers and close File Explorer windows, then try again.";
                case RepairResult.StillVisible: return "Windows Explorer restarted. The taskbar is still visible.";
                case RepairResult.TaskbarInUse: return "Move the pointer away from the taskbar and close any taskbar menus, then try again.";
                case RepairResult.Failed: return "Windows couldn’t complete the auto-hide repair.";
                default: return string.Empty;
            }
        }

        private static string BrandNameFor(string hexValue)
        {
            foreach (var swatch in MafiumBrand.Colors)
                if (string.Equals(swatch.Item2, hexValue, StringComparison.OrdinalIgnoreCase))
                    return swatch.Item1;
            return "Saved color";
        }

        private void BuildSwatches()
        {
            var generalPanel = Find<WrapPanel>("Swatches");
            if (generalPanel != null)
            {
                generalPanel.Children.Clear();
                for (int i = 0; i < paletteColors.Length; i++)
                {
                    int index = i;
                    var button = new Button {
                        Width = 31, Height = 28, Margin = new Thickness(0, 0, 6, 4), Padding = new Thickness(0)
                    };
                    button.Click += delegate { hex.Text = HexOf(paletteColors[index]); };
                    generalPanel.Children.Add(button);
                }
            }

            foreach (GlassSurface surface in AllSurfaces)
            {
                var panel = Find<WrapPanel>(surface + "Swatches");
                if (panel == null) continue;
                panel.Children.Clear();
                GlassSurface captured = surface;
                for (int i = 0; i < paletteColors.Length; i++)
                {
                    int index = i;
                    var button = new Button {
                        Width = 24, Height = 24, Margin = new Thickness(0, 0, 6, 0), Padding = new Thickness(0)
                    };
                    button.Click += delegate { CommitSurfaceColor(captured, paletteColors[index], false); };
                    panel.Children.Add(button);
                }
            }
            RefreshSwatchButtons();
        }

        private void RefreshSwatchButtons()
        {
            var generalPanel = Find<WrapPanel>("Swatches");
            if (generalPanel != null)
                UpdateSwatchBar(generalPanel, -1, false);
            RefreshSurfaceSwatchHighlights();
        }

        private void RefreshSurfaceSwatchHighlights()
        {
            foreach (GlassSurface surface in AllSurfaces)
            {
                var panel = Find<WrapPanel>(surface + "Swatches");
                if (panel == null) continue;
                bool isCustom = (linkedColors & surface) == 0;
                int activeRgb = isCustom ? surfaceColors[SurfaceColors.SlotFromSurface(surface)] : -1;
                UpdateSwatchBar(panel, activeRgb, true);
            }
        }

        private void UpdateSwatchBar(WrapPanel panel, int selectedRgb, bool instantApply)
        {
            for (int i = 0; i < paletteColors.Length && i < panel.Children.Count; i++)
            {
                var button = panel.Children[i] as Button;
                if (button == null) continue;
                int rgb = paletteColors[i];
                var color = new RgbColor((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
                string hexStr = HexOf(rgb);
                string name = BrandNameFor(hexStr) + " " + hexStr;
                bool active = selectedRgb >= 0 && rgb == selectedRgb;
                button.Background = CreateFrozenBrush(ToWpf(color));
                button.BorderBrush = active ? BrushFor("Ink")
                    : CreateFrozenBrush(ToWpf(Palette.Mix(color, RgbColor.White, .18)));
                button.BorderThickness = new Thickness(active ? 2 : 1);
                button.ToolTip = instantApply ? name + " — click to apply" : name;
                System.Windows.Automation.AutomationProperties.SetName(button, name);
            }
        }

        private void ChangeStartup()
        {
            try { StartupRegistration.SetEnabled(startup.IsChecked == true); }
            finally { startup.IsChecked = StartupRegistration.IsEnabled(); }
            SetStatus(startup.IsChecked == true ? "Taskbar Studio will launch in the notification area when you sign in." : "Launch at sign-in is off.");
        }

        private void ToggleGeneralPicker()
        {
            if (generalColorPopup == null) return;
            bool show = !generalColorPopup.IsOpen;
            RgbColor accent;
            if (show && !Palette.TryParse(hex.Text, out accent)) hex.Text = Palette.ToHex(theme.ReadAccent());
            if (window.IsVisible) generalColorPopup.IsOpen = show;
        }

        private void UpdateFromPicker()
        {
            if (!updatingPicker) hex.Text = Palette.ToHex(new RgbColor((byte)red.Value, (byte)green.Value, (byte)blue.Value));
        }

        private void ReadTheme()
        {
            RgbColor accent = theme.ReadAccent();
            surfaceColors[0] = WpfToRgb(accent);
            RecalculateLinkedColors();
            hex.Text = Palette.ToHex(accent);
            Find<Button>("Undo").IsEnabled = theme.HasBackup;
            UpdatePreview();
        }

        private void ApplyTheme()
        {
            RgbColor accent;
            if (!Palette.TryParse(hex.Text, out accent)) return;
            theme.Apply(accent);
            ThemeStore.RefreshDesktop();
            int rgb = WpfToRgb(accent);
            Send(StudioCommand.SetSurfaceColor, rgb); // slot 0 = General
            surfaceColors[0] = rgb;
            RecalculateLinkedColors();
            lastColorVersion = -1;
            lastPolledColorState = long.MinValue;
            if (generalColorPopup != null) generalColorPopup.IsOpen = false;
            ReadTheme();
            ShowLinks(true);
            SetStatus("Color saved. New colors are added to your palette automatically.");
        }

        private void UndoTheme()
        {
            theme.Undo();
            ThemeStore.RefreshDesktop();
            Send(StudioCommand.RefreshBackdropTint);
            lastColorVersion = -1;
            lastPolledColorState = long.MinValue;
            ReadTheme();
            ShowLinks(true);
            SetStatus("Previous Windows colors restored. Sign out and back in if the old tint is still visible.");
        }

        private int PreviewColorFor(GlassSurface surface, int generalPreview, int surfaceDraft, bool hasSurfaceDraft)
        {
            if (hasSurfaceDraft && editingColorSurface == surface) return surfaceDraft;
            int slot = SurfaceColors.SlotFromSurface(surface);
            if ((linkedColors & surface) == 0) return surfaceColors[slot];
            if (FollowsStart(surface))
                return SurfaceColors.DefaultStartPanelRgb(PreviewColorFor(GlassSurface.Start, generalPreview, surfaceDraft, hasSurfaceDraft));
            return generalPreview;
        }

        private void UpdatePreview()
        {
            RgbColor accent;
            bool valid = Palette.TryParse(hex.Text, out accent);
            Find<Button>("Apply").IsEnabled = valid;
            hex.BorderBrush = BrushFor(valid ? "Line" : "Error");
            hex.ToolTip = valid ? "Six-digit RGB hex color" : "Enter a six-digit hex color, such as #DF2B68.";

            int generalPreview = valid ? WpfToRgb(accent) : surfaceColors[0];
            if (valid)
            {
                updatingPicker = true;
                red.Value = accent.R;
                green.Value = accent.G;
                blue.Value = accent.B;
                updatingPicker = false;
            }

            RgbColor draft = default(RgbColor);
            bool hasSurfaceDraft = editingColorSurface != 0
                && Palette.TryParse(surfaceHex.Text, out draft);
            int surfaceDraftRgb = hasSurfaceDraft ? WpfToRgb(draft) : 0;

            int barRgb = PreviewColorFor(GlassSurface.Taskbar, generalPreview, surfaceDraftRgb, hasSurfaceDraft);
            int expRgb = PreviewColorFor(GlassSurface.Explorer, generalPreview, surfaceDraftRgb, hasSurfaceDraft);
            int startRgb = PreviewColorFor(GlassSurface.Start, generalPreview, surfaceDraftRgb, hasSurfaceDraft);
            int pinnedRgb = PreviewColorFor(GlassSurface.StartPinned, generalPreview, surfaceDraftRgb, hasSurfaceDraft);
            int foldersRgb = PreviewColorFor(GlassSurface.StartFolders, generalPreview, surfaceDraftRgb, hasSurfaceDraft);
            int settingsRgb = PreviewColorFor(GlassSurface.Settings, generalPreview, surfaceDraftRgb, hasSurfaceDraft);

            Find<TextBlock>("GeneralValue").Text = generalTransparency.Value + "%";
            Find<TextBlock>("TaskbarValue").Text = taskbarTransparency.Value + "%";
            bool explorer = themeFileExplorer.IsChecked == true;
            bool start = themeStartMenu.IsChecked == true;
            bool settings = themeWindowsSettings.IsChecked == true;
            Find<TextBlock>("ExplorerValue").Text = explorer ? explorerTransparency.Value + "%" : "Off";
            Find<TextBlock>("StartValue").Text = start ? startTransparency.Value + "%" : "Off";
            Find<TextBlock>("SettingsValue").Text = settings ? settingsTransparency.Value + "%" : "Off";

            int tabIndex = tabs.SelectedIndex;
            int badgeRgb = surfaceColors[0];
            string badgeTitle = "Windows accent";
            if (tabIndex == 1) { badgeRgb = surfaceColors[1]; badgeTitle = "Taskbar"; }
            else if (tabIndex == 2) { badgeRgb = surfaceColors[2]; badgeTitle = "File Explorer"; }
            else if (tabIndex == 3) { badgeRgb = surfaceColors[3]; badgeTitle = "Start menu"; }
            else if (tabIndex == 4) { badgeRgb = surfaceColors[6]; badgeTitle = "Windows Settings"; }
            Find<TextBlock>("PreviewTargetLabel").Text = badgeTitle;
            Find<Border>("ShellTint").Background = CreateFrozenBrush(RgbToWpf(badgeRgb));
            Find<TextBlock>("ShellHex").Text = HexOf(badgeRgb);

            bool generalDirty = valid && generalPreview != surfaceColors[0];
            bool surfaceDirty = hasSurfaceDraft && surfaceDraftRgb != surfaceColors[SurfaceColors.SlotFromSurface(editingColorSurface)];
            Find<TextBlock>("PreviewCaption").Visibility = generalDirty || surfaceDirty ? Visibility.Visible : Visibility.Collapsed;

            bool filesTab = tabIndex == 2;
            bool settingsTab = tabIndex == 4;
            Find<Grid>("PreviewExplorer").Visibility = filesTab ? Visibility.Visible : Visibility.Collapsed;
            Find<Grid>("PreviewSettings").Visibility = settingsTab ? Visibility.Visible : Visibility.Collapsed;
            Find<Grid>("PreviewStartGroup").Visibility = !filesTab && !settingsTab ? Visibility.Visible : Visibility.Collapsed;

            Color neutral = Color.FromRgb(32, 31, 36);
            Color expColor = RgbToWpf(expRgb);
            Find<Border>("PreviewExplorerFrame").Background = CreateFrozenBrush(explorer
                ? GlassColor(expColor, explorerTransparency.Value) : neutral);
            byte shade = (byte)Math.Min(128, ((100 - (int)explorerTransparency.Value) * 255 + 50) / 100);
            Find<Border>("PreviewPanes").Background = CreateFrozenBrush(explorer
                ? Color.FromArgb(shade, 0, 0, 0) : neutral);

            Color settingsColor = RgbToWpf(settingsRgb);
            Find<Border>("PreviewSettingsFrame").Background = CreateFrozenBrush(settings
                ? GlassColor(settingsColor, settingsTransparency.Value) : neutral);

            Color startColor = RgbToWpf(startRgb);
            Find<Border>("PreviewMenu").Background = CreateFrozenBrush(start
                ? GlassColor(startColor, startTransparency.Value) : neutral);
            Find<Border>("PreviewPinned").Background = CreateFrozenBrush(start
                ? GlassColor(RgbToWpf(pinnedRgb), startPinnedTransparency.Value) : neutral);
            Find<Border>("PreviewFolder").Background = CreateFrozenBrush(start
                ? GlassColor(RgbToWpf(foldersRgb), startFoldersTransparency.Value) : Color.FromRgb(40, 38, 45));
            Find<Border>("PreviewFolder").Visibility = tabIndex == 3 ? Visibility.Visible : Visibility.Collapsed;

            bool customBarColor = (linkedColors & GlassSurface.Taskbar) == 0 || (hasSurfaceDraft && editingColorSurface == GlassSurface.Taskbar);
            Color bar = taskbarTransparency.Value == 0 && !customBarColor
                ? neutral
                : GlassColor(RgbToWpf(barRgb), taskbarTransparency.Value);
            Find<Border>("PreviewBarFill").Background = CreateFrozenBrush(bar);
            Find<Border>("PreviewBarStroke").Opacity = bar.A / 255.0;
            double luminance = .2126 * bar.ScR + .7152 * bar.ScG + .0722 * bar.ScB;
            Find<System.Windows.Shapes.Path>("PreviewLogo").Fill = luminance * bar.A / 255 > .179
                ? Brushes.Black : Brushes.White;
        }

        private static Color GlassColor(Color color, double transparency)
        {
            color.A = (byte)(((100 - (int)transparency) * 255 + 50) / 100);
            return color;
        }

        private void Run(Action action)
        {
            try { action(); }
            catch (Exception error) { SetStatus(error.GetBaseException().Message, true); }
        }

        private void SetStatus(string message, bool error = false)
        {
            status.Text = message;
            status.Foreground = BrushFor(error ? "Error" : "Muted");
            AutomationPeer peer = UIElementAutomationPeer.FromElement(status);
            if (peer != null) peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }
    }
}
