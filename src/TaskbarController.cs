using System;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace TaskbarStudio
{
    internal sealed class Win32Timer
    {
        [DllImport("user32.dll")]
        private static extern UIntPtr SetTimer(IntPtr window, UIntPtr id, uint elapsedMs, IntPtr callback);

        [DllImport("user32.dll")]
        private static extern bool KillTimer(IntPtr window, UIntPtr id);

        private readonly UIntPtr timerId;
        private IntPtr hostWindow;
        private uint intervalMs;
        private bool enabled;

        internal Win32Timer(int id, uint defaultIntervalMs)
        {
            timerId = new UIntPtr((uint)id);
            intervalMs = defaultIntervalMs;
        }

        internal void Bind(IntPtr window)
        {
            hostWindow = window;
            if (enabled && hostWindow != IntPtr.Zero)
                SetTimer(hostWindow, timerId, intervalMs, IntPtr.Zero);
        }

        internal bool IsEnabled
        {
            get { return enabled; }
            set
            {
                if (enabled == value) return;
                enabled = value;
                if (hostWindow == IntPtr.Zero) return;
                if (enabled) SetTimer(hostWindow, timerId, intervalMs, IntPtr.Zero);
                else KillTimer(hostWindow, timerId);
            }
        }

        internal uint IntervalMs
        {
            get { return intervalMs; }
            set
            {
                if (intervalMs == value) return;
                intervalMs = value;
                if (enabled && hostWindow != IntPtr.Zero)
                    SetTimer(hostWindow, timerId, intervalMs, IntPtr.Zero);
            }
        }

        internal void Start()
        {
            enabled = true;
            if (hostWindow != IntPtr.Zero)
                SetTimer(hostWindow, timerId, intervalMs, IntPtr.Zero);
        }

        internal void Stop()
        {
            if (!enabled) return;
            enabled = false;
            if (hostWindow != IntPtr.Zero)
                KillTimer(hostWindow, timerId);
        }
    }

    [Flags]
    internal enum GlassSurface
    {
        Taskbar = 1,
        Explorer = 2,
        Start = 4,
        StartPinned = 8,
        StartFolders = 16,
        Settings = 32,
        TopLevel = Taskbar | Explorer | Start | Settings,
        All = Taskbar | Explorer | Start | StartPinned | StartFolders | Settings
    }

    // Keep the effective percentages in sync even while a surface is disabled.
    // A newly detached slider starts exactly where its parent slider left it.
    internal sealed class GlassLevels
    {
        internal int General = 45, Taskbar = 45, Explorer = 45, Start = 45, StartPinned = 0, StartFolders = 0, Settings = 45;
        internal GlassSurface Linked = GlassSurface.TopLevel;

        private static int Percent(int value) { return Math.Max(0, Math.Min(100, value)); }

        private static bool IsSingleSurface(GlassSurface surface)
        {
            int bits = (int)surface;
            return bits > 0 && (bits & (int)GlassSurface.All) == bits && (bits & (bits - 1)) == 0;
        }

        internal void Load(string xml)
        {
            int legacy = Percent(LocalFiles.ReadInt(xml, "shellTransparency", 45));
            Start = Percent(LocalFiles.ReadInt(xml, "startTransparency", legacy));
            Explorer = Percent(LocalFiles.ReadInt(xml, "explorerTransparency", legacy));
            Taskbar = Percent(LocalFiles.ReadInt(xml, "transparency", 0));
            string raw;
            bool hasSettings = LocalFiles.TryReadAttribute(xml, "settingsTransparency", out raw);
            Settings = hasSettings ? Percent(LocalFiles.ReadInt(xml, "settingsTransparency", Start)) : Start;
            StartPinned = Percent(LocalFiles.ReadInt(xml, "startPinnedTransparency", 0));
            StartFolders = Percent(LocalFiles.ReadInt(xml, "startFoldersTransparency", 0));
            General = Percent(LocalFiles.ReadInt(xml, "generalTransparency", Taskbar == Explorer ? Explorer : Start));
            GlassSurface inherited = (Taskbar == General ? GlassSurface.Taskbar : 0)
                | (Explorer == General ? GlassSurface.Explorer : 0)
                | (Start == General ? GlassSurface.Start : 0)
                | (Settings == General ? GlassSurface.Settings : 0);
            bool hasLinked = LocalFiles.TryReadAttribute(xml, "linkedTransparency", out raw);
            Linked = (GlassSurface)LocalFiles.ReadInt(xml, "linkedTransparency", (int)inherited) & GlassSurface.All;
            if (hasLinked && !hasSettings && (Linked & GlassSurface.Start) != 0)
                Linked |= GlassSurface.Settings;
            FollowGeneral();
        }

        private void FollowGeneral()
        {
            if ((Linked & GlassSurface.Taskbar) != 0) Taskbar = General;
            if ((Linked & GlassSurface.Explorer) != 0) Explorer = General;
            if ((Linked & GlassSurface.Start) != 0) Start = General;
            if ((Linked & GlassSurface.Settings) != 0) Settings = General;
            if ((Linked & GlassSurface.StartPinned) != 0) StartPinned = Start;
            if ((Linked & GlassSurface.StartFolders) != 0) StartFolders = Start;
        }

        internal void Set(StudioCommand command, int value)
        {
            switch (command)
            {
                case StudioCommand.SetGeneralTransparency:
                    General = Percent(value);
                    FollowGeneral();
                    break;
                case StudioCommand.SetTransparencyLink:
                    GlassSurface surface = (GlassSurface)(value & 255);
                    if (!IsSingleSurface(surface)) return;
                    if ((value & 256) != 0) Linked |= surface;
                    else Linked &= ~surface;
                    FollowGeneral();
                    break;
                case StudioCommand.SetTransparency:
                    if ((Linked & GlassSurface.Taskbar) == 0) Taskbar = Percent(value);
                    break;
                case StudioCommand.SetExplorerTransparency:
                    if ((Linked & GlassSurface.Explorer) == 0) Explorer = Percent(value);
                    break;
                case StudioCommand.SetStartTransparency:
                    if ((Linked & GlassSurface.Start) == 0)
                    {
                        Start = Percent(value);
                        FollowGeneral();
                    }
                    break;
                case StudioCommand.SetStartPinnedTransparency:
                    if ((Linked & GlassSurface.StartPinned) == 0) StartPinned = Percent(value);
                    break;
                case StudioCommand.SetStartFoldersTransparency:
                    if ((Linked & GlassSurface.StartFolders) == 0) StartFolders = Percent(value);
                    break;
                case StudioCommand.SetSettingsTransparency:
                    if ((Linked & GlassSurface.Settings) == 0) Settings = Percent(value);
                    break;
            }
        }
    }

    internal sealed class SurfaceColors
    {
        internal int General = 0x8B68E6;
        internal int Taskbar = 0x8B68E6, Explorer = 0x8B68E6, Start = 0x8B68E6;
        internal int StartPinned, StartFolders, Settings = 0x8B68E6;
        internal GlassSurface Linked = GlassSurface.All;

        internal SurfaceColors() { FollowLinks(General); }

        internal static int DefaultStartPanelRgb(int startRgb)
        {
            int r = (((startRgb >> 16) & 255) + 3 * 0x17 + 2) / 4;
            int g = (((startRgb >> 8) & 255) + 3 * 0x16 + 2) / 4;
            int b = ((startRgb & 255) + 3 * 0x1B + 2) / 4;
            return (r << 16) | (g << 8) | b;
        }

        internal static bool IsSingleSurface(GlassSurface surface)
        {
            int bits = (int)surface;
            return bits > 0 && (bits & (int)GlassSurface.All) == bits && (bits & (bits - 1)) == 0;
        }

        internal static GlassSurface SurfaceFromSlot(int slot)
        {
            switch (slot)
            {
                case 1: return GlassSurface.Taskbar;
                case 2: return GlassSurface.Explorer;
                case 3: return GlassSurface.Start;
                case 4: return GlassSurface.StartPinned;
                case 5: return GlassSurface.StartFolders;
                case 6: return GlassSurface.Settings;
                default: return 0;
            }
        }

        internal static int SlotFromSurface(GlassSurface surface)
        {
            switch (surface)
            {
                case GlassSurface.Taskbar: return 1;
                case GlassSurface.Explorer: return 2;
                case GlassSurface.Start: return 3;
                case GlassSurface.StartPinned: return 4;
                case GlassSurface.StartFolders: return 5;
                case GlassSurface.Settings: return 6;
                default: return 0;
            }
        }

        internal int GetBySlot(int slot)
        {
            switch (slot)
            {
                case 0: return General;
                case 1: return Taskbar;
                case 2: return Explorer;
                case 3: return Start;
                case 4: return StartPinned;
                case 5: return StartFolders;
                case 6: return Settings;
                default: return General;
            }
        }

        internal bool FollowLinks(int generalRgb)
        {
            int g = generalRgb & 0xFFFFFF;
            int oldG = General, oldT = Taskbar, oldE = Explorer, oldS = Start, oldP = StartPinned, oldF = StartFolders, oldW = Settings;
            General = g;
            if ((Linked & GlassSurface.Taskbar) != 0) Taskbar = g;
            if ((Linked & GlassSurface.Explorer) != 0) Explorer = g;
            if ((Linked & GlassSurface.Start) != 0) Start = g;
            if ((Linked & GlassSurface.Settings) != 0) Settings = g;
            int panel = DefaultStartPanelRgb(Start);
            if ((Linked & GlassSurface.StartPinned) != 0) StartPinned = panel;
            if ((Linked & GlassSurface.StartFolders) != 0) StartFolders = panel;
            return oldG != General || oldT != Taskbar || oldE != Explorer || oldS != Start
                || oldP != StartPinned || oldF != StartFolders || oldW != Settings;
        }

        internal bool SetLink(GlassSurface surface, bool follow)
        {
            if (!IsSingleSurface(surface)) return false;
            GlassSurface next = follow ? (Linked | surface) : (Linked & ~surface);
            if (next == Linked) return false;
            Linked = next;
            FollowLinks(General);
            return true;
        }

        internal bool SetCustom(GlassSurface surface, int rgb)
        {
            if (!IsSingleSurface(surface)) return false;
            int value = rgb & 0xFFFFFF;
            GlassSurface prevLinked = Linked;
            int prevValue = GetBySlot(SlotFromSurface(surface));
            Linked &= ~surface;
            switch (surface)
            {
                case GlassSurface.Taskbar: Taskbar = value; break;
                case GlassSurface.Explorer: Explorer = value; break;
                case GlassSurface.Start: Start = value; break;
                case GlassSurface.StartPinned: StartPinned = value; break;
                case GlassSurface.StartFolders: StartFolders = value; break;
                case GlassSurface.Settings: Settings = value; break;
            }
            bool cascaded = FollowLinks(General);
            return prevLinked != Linked || prevValue != value || cascaded;
        }

        internal int[] InUseColors()
        {
            int count = 1;
            GlassSurface custom = GlassSurface.All & ~Linked;
            for (int bit = 1; bit <= 32; bit <<= 1)
                if (((int)custom & bit) != 0) count++;
            var list = new int[count];
            int idx = 0;
            list[idx++] = General;
            if ((Linked & GlassSurface.Taskbar) == 0) list[idx++] = Taskbar;
            if ((Linked & GlassSurface.Explorer) == 0) list[idx++] = Explorer;
            if ((Linked & GlassSurface.Start) == 0) list[idx++] = Start;
            if ((Linked & GlassSurface.StartPinned) == 0) list[idx++] = StartPinned;
            if ((Linked & GlassSurface.StartFolders) == 0) list[idx++] = StartFolders;
            if ((Linked & GlassSurface.Settings) == 0) list[idx++] = Settings;
            return list;
        }

        internal void Load(string xml, int generalRgb)
        {
            General = generalRgb & 0xFFFFFF;
            Linked = (GlassSurface)LocalFiles.ReadInt(xml, "linkedColors", (int)GlassSurface.All) & GlassSurface.All;
            Taskbar = ReadHex(xml, "taskbarColor", General);
            Explorer = ReadHex(xml, "explorerColor", General);
            Start = ReadHex(xml, "startColor", General);
            int panel = DefaultStartPanelRgb(Start);
            StartPinned = ReadHex(xml, "startPinnedColor", panel);
            StartFolders = ReadHex(xml, "startFoldersColor", panel);
            Settings = ReadHex(xml, "settingsColor", General);
            FollowLinks(General);
        }

        private static int ReadHex(string xml, string name, int fallback)
        {
            string raw;
            int value;
            if (LocalFiles.TryReadAttribute(xml, name, out raw) && raw.Length == 6
                && int.TryParse(raw, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out value))
                return value & 0xFFFFFF;
            return fallback & 0xFFFFFF;
        }
    }

    internal sealed class TaskbarController : IDisposable
    {
        internal const int CompactTimerId = 1;
        internal const int RevealTimerId = 2;
        internal const int BackdropTimerId = 3;
        internal const int SaveTimerId = 5;
        internal const int OverlayTimerId = 6;
        private const int StartVisibilityTimerId = 7;

        private readonly string settingsPath;
        private readonly ThemeStore theme = new ThemeStore(Registry.CurrentUser, Path.Combine(LocalFiles.Folder, "theme-backup.xml"));
        private readonly CompactTaskbar taskbar = new CompactTaskbar();
        private readonly TaskbarAutoHide recovery = new TaskbarAutoHide();
        private readonly TaskbarBackdrop backdrop = new TaskbarBackdrop();
        private readonly TaskbarOverlay overlay = new TaskbarOverlay();
        private readonly Win32Timer compactTimer = new Win32Timer(CompactTimerId, 550);
        private readonly Win32Timer revealTimer = new Win32Timer(RevealTimerId, 80);
        private readonly Win32Timer backdropTimer = new Win32Timer(BackdropTimerId, 1500);
        private readonly Win32Timer saveTimer = new Win32Timer(SaveTimerId, 300);
        private readonly Win32Timer overlayTimer = new Win32Timer(OverlayTimerId, 250);
        private readonly Win32Timer startVisibilityTimer = new Win32Timer(StartVisibilityTimerId, 200);
        private readonly Func<TaskbarLayout> measureLayoutDelegate = TaskbarLayout.Measure;
        private TaskbarLayout measuredLayout;
        private bool measuring;
        private int compactSteadyTicks;
        private int repairGeneration;
        private bool resettingAutoHide;
        private bool restoreAutoHideAfterOverlay;
        private bool wasVisible;
        internal int AccentRgb { get; private set; }
        private int previousNonClearTransparency;

        internal bool Compact { get; private set; }
        internal bool OverlayTaskbar { get; private set; }
        internal bool AutoHide { get; private set; }
        internal bool TaskbarAvailable { get; private set; }
        internal bool LayoutUnavailable { get; private set; }
        internal bool TransparencyUnavailable { get { return NeedsBackdrop && backdrop.Status == BackdropStatus.Unavailable; } }
        internal bool SettingsSaveFailed { get; private set; }
        internal int Radius { get; private set; }
        private readonly GlassLevels levels = new GlassLevels();
        private readonly SurfaceColors colors = new SurfaceColors();
        internal readonly SwatchPalette Swatches = new SwatchPalette();
        internal int ColorVersion { get; private set; }
        internal int Transparency { get { return levels.Taskbar; } }
        internal int GeneralTransparency { get { return levels.General; } }
        internal GlassSurface LinkedTransparency { get { return levels.Linked; } }
        internal GlassSurface LinkedColors { get { return colors.Linked; } }
        private bool restoreGeneralAfterClear;
        internal bool ThemeStartMenu { get; private set; }
        internal bool ThemeFileExplorer { get; private set; }
        internal bool ExplorerLight { get; private set; }
        internal bool ExplorerHighContrast { get; private set; }
        internal int ExplorerWindowCount { get { return ThemeFileExplorer ? backdrop.ExplorerWindowCount : 0; } }
        internal bool ThemeWindowsSettings { get; private set; }
        internal int StartTransparency { get { return levels.Start; } }
        internal int StartPinnedTransparency { get { return levels.StartPinned; } }
        internal int StartFoldersTransparency { get { return levels.StartFolders; } }
        internal int SettingsTransparency { get { return levels.Settings; } }
        internal int ExplorerTransparency { get { return levels.Explorer; } }
        internal BackdropStatus BackdropStatus { get { return NeedsBackdrop ? backdrop.Status : BackdropStatus.Inactive; } }
        internal int BackdropTrackedFills { get { return backdrop.TrackedFills; } }
        internal bool SplitEnabled { get; private set; }
        internal int SplitLeftWidth { get; private set; }
        internal RepairResult Repair { get; private set; }
        internal bool RepairInProgress { get { return Repair == RepairResult.Checking || Repair == RepairResult.Restarting; } }
        private bool HasCustomTaskbarColor { get { return (colors.Linked & GlassSurface.Taskbar) == 0; } }
        private bool NeedsBackdrop { get { return Transparency > 0 || HasCustomTaskbarColor; } }
        private bool NeedsAnyShellTheme { get { return ThemeStartMenu || ThemeFileExplorer || ThemeWindowsSettings; } }

        internal TaskbarController() : this(Path.Combine(LocalFiles.Folder, "studio-settings.xml")) { }

        internal TaskbarController(string path)
        {
            settingsPath = path;
            Radius = 12;
            AccentRgb = 0x8B68E6;
            ColorVersion = 1;
            SplitEnabled = true;
            SplitLeftWidth = WindowSplit.DefaultLeftWidth;
            try
            {
                if (File.Exists(settingsPath))
                {
                    string xml = File.ReadAllText(settingsPath, Encoding.UTF8);
                    Compact = LocalFiles.ReadBool(xml, "compact", false);
                    OverlayTaskbar = LocalFiles.ReadBool(xml, "overlayTaskbar", false);
                    Radius = Math.Max(0, Math.Min(22, LocalFiles.ReadInt(xml, "cornerRadius", 12)));
                    levels.Load(xml);
                    colors.Load(xml, AccentRgb);
                    string savedPalette;
                    if (LocalFiles.TryReadAttribute(xml, "palette", out savedPalette))
                        Swatches.Load(savedPalette);
                    ThemeStartMenu = LocalFiles.ReadBool(xml, "themeStartMenu", false);
                    ThemeFileExplorer = LocalFiles.ReadBool(xml, "themeFileExplorer", false);
                    ThemeWindowsSettings = LocalFiles.ReadBool(xml, "themeWindowsSettings", false);
                    SplitEnabled = LocalFiles.ReadBool(xml, "splitEnabled", true);
                    SplitLeftWidth = ClampSplitWidth(LocalFiles.ReadInt(xml, "splitLeftWidth", WindowSplit.DefaultLeftWidth));
                }
            }
            catch (IOException) { }
            catch (FormatException) { }
            catch (UnauthorizedAccessException) { SettingsSaveFailed = true; }
        }

        internal void Start(IntPtr hostWindow)
        {
            compactTimer.Bind(hostWindow);
            revealTimer.Bind(hostWindow);
            backdropTimer.Bind(hostWindow);
            saveTimer.Bind(hostWindow);
            overlayTimer.Bind(hostWindow);
            startVisibilityTimer.Bind(hostWindow);

            // Clean up any legacy WS_EX_LAYERED alpha left by older versions so icons are 100% crisp.
            TaskbarOpacity.Restore();
            RefreshTintColor();
            SynchronizeAutoHide();
            if (OverlayTaskbar) SuspendAutoHideForOverlay();
            compactTimer.IsEnabled = Compact;
            if (Compact) RefreshCompact();
            RefreshBackdrop(true);
            // Give existing folders an early pass once the recovery helper has started.
            if (ThemeFileExplorer) backdropTimer.IntervalMs = 200;
            overlayTimer.IsEnabled = OverlayTaskbar;
            if (OverlayTaskbar) RefreshOverlay();
        }

        internal void OnTimer(int timerId)
        {
            switch (timerId)
            {
                case CompactTimerId: RefreshCompact(); break;
                case RevealTimerId: WatchReveal(); break;
                case BackdropTimerId:
                    backdropTimer.IntervalMs = 1500;
                    RefreshBackdrop(false);
                    break;
                case SaveTimerId: SavePendingSettings(); break;
                case OverlayTimerId: RefreshOverlay(); break;
                case StartVisibilityTimerId: if (ThemeStartMenu) backdrop.CheckStartVisibility(); break;
            }
        }

        internal void SetOverlayTaskbar(bool enabled)
        {
            if (enabled == OverlayTaskbar) return;
            if (enabled) SuspendAutoHideForOverlay();
            OverlayTaskbar = enabled;
            overlayTimer.IsEnabled = enabled;
            if (enabled) RefreshOverlay();
            else
            {
                try { overlay.Restore(); }
                finally { RestoreAutoHideAfterOverlay(); }
            }
            KickCompactRefresh();
            ScheduleSave();
        }

        private void SuspendAutoHideForOverlay()
        {
            SynchronizeAutoHide();
            if (!TaskbarAvailable || !AutoHide) return;
            Native.SetTaskbarAutoHide(false);
            restoreAutoHideAfterOverlay = true;
            recovery.EndRecovery(false);
            AutoHide = false;
            revealTimer.Stop();
            Repair = RepairResult.Idle;
        }

        private void RestoreAutoHideAfterOverlay()
        {
            if (!restoreAutoHideAfterOverlay) return;
            try { Native.SetTaskbarAutoHide(true); }
            catch (InvalidOperationException) { return; }
            restoreAutoHideAfterOverlay = false;
            SynchronizeAutoHide();
        }

        private void RefreshOverlay()
        {
            overlay.Apply(OverlayTaskbar, backdrop.NativeTaskbarEffectsActive);
        }

        internal void SetCompact(bool enabled)
        {
            if (Compact == enabled) return;
            Compact = enabled;
            compactTimer.IsEnabled = enabled;
            if (enabled)
                RefreshCompact();
            else
            {
                taskbar.Restore();
                TaskbarLayout.ReleaseSession();
                measuredLayout = null;
                LayoutUnavailable = false;
                Native.TrimProcessMemory();
            }
            ScheduleSave();
        }

        internal void SetRadius(int radius)
        {
            int next = Math.Max(0, Math.Min(22, radius));
            if (Radius == next) return;
            Radius = next;
            if (Compact && measuredLayout != null) ApplyLayout(TaskbarPosition.Read());
            ScheduleSave();
        }

        internal void ToggleClearTaskbar()
        {
            if (Transparency == 100 && restoreGeneralAfterClear)
            {
                SetShellTransparency(StudioCommand.SetTransparencyLink, 256 | (int)GlassSurface.Taskbar);
                return;
            }
            bool linked = (levels.Linked & GlassSurface.Taskbar) != 0;
            if (linked) levels.Linked &= ~GlassSurface.Taskbar;
            bool clear = Transparency < 100;
            if (clear) previousNonClearTransparency = Transparency;
            SetShellTransparency(StudioCommand.SetTransparency, clear ? 100 : previousNonClearTransparency);
            restoreGeneralAfterClear = clear && linked;
        }

        internal void SetThemeStartMenu(bool enabled)
        {
            if (ThemeStartMenu == enabled) return;
            ThemeStartMenu = enabled;
            RefreshBackdrop(true);
            ScheduleSave();
        }

        internal void SetThemeFileExplorer(bool enabled)
        {
            if (ThemeFileExplorer == enabled) return;
            ThemeFileExplorer = enabled;
            RefreshBackdrop(true);
            ScheduleSave();
        }

        internal void SetThemeWindowsSettings(bool enabled)
        {
            if (ThemeWindowsSettings == enabled) return;
            ThemeWindowsSettings = enabled;
            RefreshBackdrop(true);
            ScheduleSave();
        }

        internal void SetShellTransparency(StudioCommand command, int value)
        {
            int bar = Transparency, start = StartTransparency, explorer = ExplorerTransparency;
            int pinned = StartPinnedTransparency, folders = StartFoldersTransparency, settings = SettingsTransparency;
            int general = GeneralTransparency;
            GlassSurface links = levels.Linked;
            bool hadBackdrop = NeedsBackdrop;
            levels.Set(command, value);
            bool startLink = command == StudioCommand.SetTransparencyLink
                && (((GlassSurface)value & (GlassSurface.Start | GlassSurface.StartPinned | GlassSurface.StartFolders)) != 0);
            if (command == StudioCommand.SetTransparency || (links & GlassSurface.Taskbar) != (levels.Linked & GlassSurface.Taskbar))
                restoreGeneralAfterClear = false;
            if (Transparency != bar)
            {
                if (Transparency < 100) previousNonClearTransparency = Transparency;
                RefreshBackdrop(!hadBackdrop || bar == 0);
            }
            else if (start != StartTransparency || explorer != ExplorerTransparency
                || pinned != StartPinnedTransparency || folders != StartFoldersTransparency
                || settings != SettingsTransparency)
            {
                if (NeedsAnyShellTheme && !backdrop.TryUpdateShellAppearance(ShellConfig())) RefreshBackdrop(false);
            }
            else if (links == levels.Linked && general == GeneralTransparency) return;
            if (startLink && ThemeStartMenu) backdrop.RequestStartRefresh();
            ScheduleSave();
        }

        internal void SetColorLink(int packed)
        {
            GlassSurface surface = (GlassSurface)(packed & 255);
            bool follow = (packed & 256) != 0;
            bool hadBackdrop = NeedsBackdrop;
            if (!colors.SetLink(surface, follow)) return;
            BumpColorVersion();
            if (surface == GlassSurface.Taskbar)
                RefreshBackdrop(!hadBackdrop);
            else if (NeedsAnyShellTheme && !backdrop.TryUpdateShellAppearance(ShellConfig()))
                RefreshBackdrop(false);
            ScheduleSave();
        }

        internal void SetSurfaceColor(int packed)
        {
            int slot = (packed >> 24) & 0x7F;
            int rgb = packed & 0xFFFFFF;
            if (slot == 0)
            {
                AccentRgb = rgb;
                colors.FollowLinks(rgb);
                Swatches.Remember(rgb, colors.InUseColors());
                BumpColorVersion();
                if (NeedsBackdrop || NeedsAnyShellTheme) RefreshBackdrop(true);
                ScheduleSave();
                return;
            }
            GlassSurface surface = SurfaceColors.SurfaceFromSlot(slot);
            if (surface == 0) return;
            bool hadBackdrop = NeedsBackdrop;
            bool changed = colors.SetCustom(surface, rgb);
            bool paletteChanged = Swatches.Remember(rgb, colors.InUseColors());
            if (!changed && !paletteChanged) return;
            BumpColorVersion();
            if (surface == GlassSurface.Taskbar)
                RefreshBackdrop(!hadBackdrop);
            else if (changed && NeedsAnyShellTheme && !backdrop.TryUpdateShellAppearance(ShellConfig()))
                RefreshBackdrop(false);
            ScheduleSave();
        }

        internal int ReadColorSlot(int slot)
        {
            if (slot >= 0 && slot <= 6) return colors.GetBySlot(slot);
            if (slot >= 10 && slot < 10 + Swatches.Count) return Swatches[slot - 10];
            return AccentRgb;
        }

        private void BumpColorVersion()
        {
            ColorVersion++;
            if (ColorVersion <= 0) ColorVersion = 1;
        }

        internal void OnThemeChanged()
        {
            overlay.InvalidateAutoHideCache();
            if (RefreshTintColor()) BumpColorVersion();
            if (NeedsBackdrop || NeedsAnyShellTheme) RefreshBackdrop(true);
            if (OverlayTaskbar) RefreshOverlay();
            KickCompactRefresh();
        }

        internal void OnResume()
        {
            OnThemeChanged();
            if (ThemeStartMenu) backdrop.RequestStartRefresh();
        }

        internal void OnShellWindowShown(IntPtr window)
        {
            if (ThemeFileExplorer && !ExplorerHighContrast) backdrop.OnShellWindowShown(window);
        }

        internal void OnTaskbarCreated()
        {
            if (!OverlayTaskbar) RestoreAutoHideAfterOverlay();
            TaskbarOpacity.Restore();
            TaskbarLayout.ReleaseSession();
            backdrop.OnTaskbarCreated();
            if (Compact) RefreshCompact();
            RefreshBackdrop(true);
            if (OverlayTaskbar) RefreshOverlay();
        }

        internal void SetSplitWidth(int percent)
        {
            SplitLeftWidth = ClampSplitWidth(percent);
            ScheduleSave();
        }

        internal void SetSplitEnabled(bool enabled)
        {
            SplitEnabled = enabled;
            ScheduleSave();
        }

        private static int ClampSplitWidth(int width)
        {
            return Math.Max(WindowSplit.MinimumLeftWidth, Math.Min(WindowSplit.MaximumLeftWidth, width));
        }

        private void ScheduleSave()
        {
            saveTimer.Stop();
            saveTimer.Start();
        }

        private bool RefreshTintColor()
        {
            ExplorerHighContrast = Native.HighContrastEnabled();
            int nextAccent = 0x8B68E6;
            try
            {
                ExplorerLight = theme.ReadAppsLightTheme();
                RgbColor accent = theme.ReadAccent();
                nextAccent = (accent.R << 16) | (accent.G << 8) | accent.B;
            }
            catch { }
            bool changed = nextAccent != AccentRgb;
            AccentRgb = nextAccent;
            changed |= colors.FollowLinks(AccentRgb);
            return changed;
        }

        private ShellThemeConfig ShellConfig()
        {
            return new ShellThemeConfig
            {
                StartMenu = ThemeStartMenu,
                FileExplorer = ThemeFileExplorer && !ExplorerHighContrast,
                ExplorerLight = ExplorerLight,
                WindowsSettings = ThemeWindowsSettings,
                StartTransparency = StartTransparency,
                ExplorerTransparency = ExplorerTransparency,
                StartPinnedTransparency = StartPinnedTransparency,
                StartFoldersTransparency = StartFoldersTransparency,
                SettingsTransparency = SettingsTransparency,
                StartCustomColor = true,
                StartColorRgb = colors.Start,
                ExplorerCustomColor = true,
                ExplorerColorRgb = colors.Explorer,
                StartPinnedCustomColor = (colors.Linked & GlassSurface.StartPinned) == 0,
                StartPinnedColorRgb = colors.StartPinned,
                StartFoldersCustomColor = (colors.Linked & GlassSurface.StartFolders) == 0,
                StartFoldersColorRgb = colors.StartFolders,
                SettingsCustomColor = true,
                SettingsColorRgb = colors.Settings
            };
        }

        private void RefreshBackdrop(bool force)
        {
            bool needs = NeedsBackdrop;
            bool needsShell = NeedsAnyShellTheme;
            ShellThemeConfig shell = ShellConfig();
            backdrop.Apply(needs, BackdropMode.Frosted, Transparency, false, colors.Taskbar, shell, force);
            backdrop.RefreshStatus();

            startVisibilityTimer.IsEnabled = ThemeStartMenu;
            backdropTimer.IsEnabled = needs || needsShell || backdrop.Status == BackdropStatus.Connecting || backdrop.Status == BackdropStatus.Unavailable;
        }

        private void SavePendingSettings()
        {
            saveTimer.Stop();
            try { Save(); }
            catch (IOException) { SettingsSaveFailed = true; }
            catch (UnauthorizedAccessException) { SettingsSaveFailed = true; }
        }

        internal void SetAutoHide(bool enabled)
        {
            if (enabled && OverlayTaskbar)
            {
                OverlayTaskbar = false;
                overlayTimer.Stop();
                overlay.Restore();
                ScheduleSave();
            }
            recovery.EndRecovery(false);
            Native.SetTaskbarAutoHide(enabled);
            overlay.InvalidateAutoHideCache();
            restoreAutoHideAfterOverlay = false;
            AutoHide = enabled;
            revealTimer.IsEnabled = enabled;
            Repair = RepairResult.Idle;
            KickCompactRefresh();
        }

        // Explorer resets Shell_TrayWnd's HRGN asynchronously on ABM_SETSTATE, SPI_SETWORKAREA, and theme changes.
        private void KickCompactRefresh()
        {
            if (!Compact) return;
            taskbar.InvalidateCache();
            compactSteadyTicks = 0;
            compactTimer.IntervalMs = 250;
            compactTimer.IsEnabled = true;
            RefreshCompact();
        }

        internal async void RepairAutoHide(bool restartConfirmed)
        {
            if (RepairInProgress) return;
            SynchronizeAutoHide();
            if (!TaskbarAvailable || !AutoHide) return;
            if (restartConfirmed && Repair != RepairResult.NeedsRestart) return;

            Repair = restartConfirmed ? RepairResult.Restarting : RepairResult.Checking;
            repairGeneration++;
            compactTimer.Stop();
            revealTimer.Stop();
            backdropTimer.Stop();
            startVisibilityTimer.Stop();
            try
            {
                recovery.EndRecovery(true);
                if (await AutoHideRepair.WaitUntilHidden(1200))
                    Repair = RepairResult.Hidden;
                else if (AutoHideRepair.TaskbarInUse())
                    Repair = RepairResult.TaskbarInUse;
                else if (restartConfirmed)
                    Repair = await AutoHideRepair.RestartExplorer();
                else
                {
                    try
                    {
                        resettingAutoHide = true;
                        Native.SetTaskbarAutoHide(false);
                        await Task.Delay(250);
                    }
                    finally
                    {
                        resettingAutoHide = false;
                        Native.SetTaskbarAutoHide(true);
                    }

                    if (await AutoHideRepair.WaitUntilHidden(2500))
                        Repair = RepairResult.Hidden;
                    else
                        Repair = AutoHideRepair.TaskbarInUse() ? RepairResult.TaskbarInUse : RepairResult.NeedsRestart;
                }
            }
            catch (InvalidOperationException) { Repair = RepairResult.Failed; }
            catch (System.ComponentModel.Win32Exception) { Repair = RepairResult.Failed; }
            catch (ArgumentException) { Repair = RepairResult.Failed; }
            finally
            {
                wasVisible = false;
                SynchronizeAutoHide();
                compactTimer.IsEnabled = Compact;
                if (Compact) RefreshCompact();
                backdrop.OnTaskbarCreated();
                RefreshBackdrop(true);
            }
        }

        internal void SynchronizeAutoHide()
        {
            if (RepairInProgress || recovery.HoldingVisible) return;
            try
            {
                AutoHide = Native.IsTaskbarAutoHidden();
                TaskbarAvailable = true;
                revealTimer.IsEnabled = AutoHide;
            }
            catch (InvalidOperationException)
            {
                TaskbarAvailable = false;
                revealTimer.Stop();
            }
        }

        private async void RefreshCompact()
        {
            if (measuring) return;
            measuring = true;
            int generation = repairGeneration;
            try
            {
                TaskbarPosition position = TaskbarPosition.Read();
                if (position != null && AutoHide && !position.IsFullyVisible)
                {
                    compactSteadyTicks = 0;
                    compactTimer.IntervalMs = 950;
                    ApplyLayout(position);
                    return;
                }

                TaskbarLayout layout = await Task.Run(measureLayoutDelegate);
                if (!compactTimer.IsEnabled || generation != repairGeneration) return;
                position = TaskbarPosition.Read();
                if (position != null && AutoHide && !position.IsFullyVisible)
                {
                    ApplyLayout(position);
                    return;
                }
                // Keep the last usable shape if Explorer briefly stops exposing its buttons.
                if (layout.Sections != null) measuredLayout = layout;
                bool regionChanged;
                LayoutUnavailable = !ApplyLayout(position, out regionChanged);
                if (LayoutUnavailable)
                {
                    compactSteadyTicks = 0;
                    compactTimer.IntervalMs = 550;
                    taskbar.Restore();
                    measuredLayout = null;
                }
                else if (regionChanged)
                {
                    compactSteadyTicks = 0;
                    compactTimer.IntervalMs = 450;
                }
                else
                {
                    if (compactSteadyTicks < 3) compactSteadyTicks++;
                    if (compactSteadyTicks >= 3) compactTimer.IntervalMs = 900;
                }
            }
            catch (Exception)
            {
                if (!compactTimer.IsEnabled || generation != repairGeneration) return;
                LayoutUnavailable = true;
                try { taskbar.Restore(); }
                catch (System.ComponentModel.Win32Exception) { }
                measuredLayout = null;
            }
            finally { measuring = false; }
        }

        private bool ApplyLayout(TaskbarPosition position)
        {
            bool changed;
            return ApplyLayout(position, out changed);
        }

        private bool ApplyLayout(TaskbarPosition position, out bool regionChanged)
        {
            regionChanged = false;
            if (measuredLayout == null || !measuredLayout.Fits(position)) return false;
            regionChanged = taskbar.Apply(measuredLayout, position, Radius);
            return true;
        }

        private void WatchReveal()
        {
            TaskbarPosition position = TaskbarPosition.Read();
            if (position == null) return;
            if (compactTimer.IsEnabled && position.IsFullyVisible && !wasVisible) RefreshCompact();
            if (NeedsBackdrop && position.IsFullyVisible && !wasVisible) RefreshBackdrop(false);
            wasVisible = position.IsFullyVisible;
            try { recovery.Update(position, Compact, measuredLayout); }
            catch (InvalidOperationException) { }
        }

        private void Save()
        {
            string xml = string.Format(CultureInfo.InvariantCulture,
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n" +
                "<StudioSettings compact=\"{0}\" overlayTaskbar=\"{1}\" cornerRadius=\"{2}\" transparency=\"{3}\" " +
                "themeStartMenu=\"{4}\" themeFileExplorer=\"{5}\" themeWindowsSettings=\"{6}\" " +
                "startTransparency=\"{7}\" explorerTransparency=\"{8}\" startPinnedTransparency=\"{9}\" " +
                "startFoldersTransparency=\"{10}\" settingsTransparency=\"{11}\" generalTransparency=\"{12}\" " +
                "linkedTransparency=\"{13}\" linkedColors=\"{14}\" taskbarColor=\"{15:X6}\" explorerColor=\"{16:X6}\" " +
                "startColor=\"{17:X6}\" startPinnedColor=\"{18:X6}\" startFoldersColor=\"{19:X6}\" " +
                "settingsColor=\"{20:X6}\" palette=\"{21}\" splitEnabled=\"{22}\" splitLeftWidth=\"{23}\" />",
                Compact ? "true" : "false", OverlayTaskbar ? "true" : "false", Radius, Transparency,
                ThemeStartMenu ? "true" : "false", ThemeFileExplorer ? "true" : "false",
                ThemeWindowsSettings ? "true" : "false", StartTransparency, ExplorerTransparency,
                StartPinnedTransparency, StartFoldersTransparency, SettingsTransparency,
                GeneralTransparency, (int)LinkedTransparency, (int)LinkedColors,
                colors.Taskbar, colors.Explorer, colors.Start, colors.StartPinned,
                colors.StartFolders, colors.Settings, Swatches.Serialize(),
                SplitEnabled ? "true" : "false", SplitLeftWidth);
            LocalFiles.SaveText(xml, settingsPath);
            SettingsSaveFailed = false;
        }

        public void Dispose()
        {
            compactTimer.Stop();
            revealTimer.Stop();
            backdropTimer.Stop();
            startVisibilityTimer.Stop();
            overlayTimer.Stop();
            if (saveTimer.IsEnabled) SavePendingSettings();
            OverlayTaskbar = false;
            try
            {
                try { overlay.Restore(); }
                finally { RestoreAutoHideAfterOverlay(); }
            }
            finally
            {
                try { backdrop.Dispose(); }
                finally
                {
                    try { TaskbarOpacity.Restore(); }
                    finally
                    {
                        try { taskbar.Restore(); }
                        finally
                        {
                            TaskbarLayout.ReleaseSession();
                            if (resettingAutoHide) Native.SetTaskbarAutoHide(true);
                            recovery.EndRecovery(true);
                        }
                    }
                }
            }
        }
    }
}
