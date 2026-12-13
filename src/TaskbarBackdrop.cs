using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace TaskbarStudio
{
    internal enum BackdropMode
    {
        Fade = 0,
        Frosted = 1,
        Tinted = 2
    }

    internal enum BackdropStatus
    {
        Inactive = 0,
        Connecting = 1,
        Active = 2,
        WaitingForTaskbar = 3,
        Unavailable = 4
    }

    internal struct ShellThemeConfig
    {
        internal bool StartMenu;
        internal bool FileExplorer;
        internal bool ExplorerLight;
        internal bool WindowsSettings;
        internal int StartTransparency;
        internal int ExplorerTransparency;
        internal int StartPinnedTransparency;
        internal int StartFoldersTransparency;
        internal int SettingsTransparency;
        internal int StartColorRgb;
        internal bool StartCustomColor;
        internal int ExplorerColorRgb;
        internal bool ExplorerCustomColor;
        internal int StartPinnedColorRgb;
        internal bool StartPinnedCustomColor;
        internal int StartFoldersColorRgb;
        internal bool StartFoldersCustomColor;
        internal int SettingsColorRgb;
        internal bool SettingsCustomColor;
    }

    internal sealed class TaskbarBackdrop : IDisposable
    {
        private const string SharedMemoryName = "Local\\TaskbarStudio.Backdrop.v2";
        private const string SharedEventExplorerName = "Local\\TaskbarStudio.Backdrop.Event.v2";
        private const string SharedEventFolderName = "Local\\TaskbarStudio.Folders.Event.v2";
        private const string SharedEventStartName = "Local\\TaskbarStudio.Start.Event.v2";
        private const string SharedEventSettingsName = "Local\\TaskbarStudio.Settings.Event.v2";
        private const string AppContainerSddl = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)(A;;GA;;;AC)";
        private const string ResourceName = "TaskbarBackdropTap.dll";
        private const uint SharedMagic = 0x54534232; // 'TSB2'
        private const uint SharedVersion = 2;
        private const int ErrorNotFoundHr = unchecked((int)0x80070490);
        private const int WcaAccentPolicy = 19;
        private const int AccentEnableTransparentGradient = 2;
        private const string AccentOwner = "TaskbarStudio.BackdropRestore.AccentOwner";
        private const string CaptionOwner = "TaskbarStudio.BackdropRestore.CaptionOwner";
        private const string CaptionApplied = "TaskbarStudio.BackdropRestore.CaptionApplied";
        private const string CaptionOriginal = "TaskbarStudio.BackdropRestore.CaptionOriginal";
        private const string RegionOwner = "TaskbarStudio.BackdropRestore.RegionOwner";
        private const string SurfaceOwner = "TaskbarStudio.BackdropRestore.SurfaceOwner";
        private static readonly string[] AccentFields = {
            "TaskbarStudio.BackdropRestore.State", "TaskbarStudio.BackdropRestore.Flags",
            "TaskbarStudio.BackdropRestore.Color", "TaskbarStudio.BackdropRestore.Animation"
        };
        private static readonly Guid TapClsid = new Guid("7C4E91A2-3B58-4D1F-9E62-8A4C5D30F127");

        [StructLayout(LayoutKind.Sequential)]
        private struct AccentPolicy
        {
            public int AccentState;
            public int AccentFlags;
            public int GradientColor;
            public int AnimationId;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct WindowCompositionAttributeData
        {
            public int Attribute;
            public IntPtr Data;
            public UIntPtr SizeOfData;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct SecurityAttributes
        {
            public int Length;
            public IntPtr SecurityDescriptor;
            public bool InheritHandle;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct ProcessEntry32
        {
            public uint Size;
            public uint Usage;
            public uint ProcessId;
            public IntPtr DefaultHeapId;
            public uint ModuleId;
            public uint Threads;
            public uint ParentProcessId;
            public int PriClassBase;
            public uint Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
            public string ExeFile;
        }

        private readonly object sync = new object();
        private static readonly Stopwatch Clock = Stopwatch.StartNew();
        private readonly BackdropRecovery recovery = new BackdropRecovery();
        private readonly StringBuilder pathScratch = new StringBuilder(300);

        private IntPtr mapping;
        private IntPtr view;
        private IntPtr updateEvent;
        private string extractedDllPath;

        private int lastEndpointIndex = 1;
        private int attachInFlight;
        private long nextAttachAttemptTick;
        private long attachCompletedTick;
        private bool probedAlternateEndpoints;
        private uint currentExplorerPid;

        private sealed class SecondaryHost
        {
            internal readonly int PidOffset;
            internal int Endpoint = 1, InFlight;
            internal long RetryAt;
            internal IntPtr UpdateEvent;
            internal SecondaryHost(int offset) { PidOffset = offset; }
        }

        private readonly SecondaryHost startHost = new SecondaryHost(132);
        private IntPtr startWindow;
        private IntPtr visibleStartWindow;

        // Windows can keep the Start window visible but cloaked, and can give
        // focus to another process while Start is open. Track the window itself.
        internal void CheckStartVisibility()
        {
            if (disposed || !settingsPublished || !OwnsSharedIpc() || ReadInt(120) == 0) return;
            uint pid = unchecked((uint)ReadInt(132));
            int state = ReadInt(136);
            if (pid == 0 || state < 1 || state > 3)
            {
                startWindow = visibleStartWindow = IntPtr.Zero;
                return;
            }

            uint owner;
            if (startWindow == IntPtr.Zero || Native.GetWindowThreadProcessId(startWindow, out owner) == 0 || owner != pid)
            {
                visibleStartWindow = IntPtr.Zero;
                startWindow = IntPtr.Zero;
                while ((startWindow = Native.FindWindowEx(IntPtr.Zero, startWindow, "Windows.UI.Core.CoreWindow", null)) != IntPtr.Zero)
                {
                    if (Native.GetWindowThreadProcessId(startWindow, out owner) != 0 && owner == pid) break;
                }
            }
            bool visible = startWindow != IntPtr.Zero && Native.IsWindowVisible(startWindow) && !Native.IsWindowCloaked(startWindow);
            ObserveStartWindow(visible ? startWindow : IntPtr.Zero);
        }

        internal void ObserveStartWindow(IntPtr visibleWindow)
        {
            if (visibleStartWindow == visibleWindow) return;
            visibleStartWindow = visibleWindow;
            if (visibleWindow != IntPtr.Zero) RequestStartRefresh();
        }

        // A layout change can require a fresh brush with exactly the same color
        // and percentage. Signal Start alone, independent of the settings sequence.
        internal void RequestStartRefresh()
        {
            if (disposed || !settingsPublished || !OwnsSharedIpc() || ReadInt(60) != 0 || ReadInt(120) == 0) return;
            WriteInt(232, unchecked(ReadInt(232) + 1));
            SignalEvent(ref startHost.UpdateEvent);
        }
        private readonly SecondaryHost settingsHost = new SecondaryHost(144);
        private readonly SecondaryHost folderHost = new SecondaryHost(184);
        private static readonly string WindowsExplorer = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");

        private volatile bool disposed;
        private int commandSequence;
        private bool settingsPublished;
        private int heartbeatCounter = 1;
        private long previousTapQuietAt;
        // Check once at startup, then only after we may have changed a window.
        private bool taskbarRestorePending = true;
        private bool settingsRestorePending = true;
        private int explorerCaption = -1;
        private bool captionRestorePending;

        internal BackdropStatus Status { get; private set; }
        internal int TrackedFills { get; private set; }
        internal int LastAttachHResult { get; private set; }
        internal bool NativeTaskbarEffectsActive { get; private set; }

        internal int ExplorerWindowCount
        {
            get
            {
                if (disposed) return -2;
                if (settingsPublished && OwnsSharedIpc() && ReadInt(124) != 0 && ReadInt(60) == 0)
                {
                    bool primary = ExplorerWorkerRunning(currentExplorerPid) && ReadInt(16) == commandSequence
                        && ReadInt(20) == commandSequence;
                    bool separate = ReadInt(188) == 3 && ReadInt(184) > 0;
                    int mainCount = primary ? ReadInt(156) : -1;
                    int folderCount = separate ? ReadInt(192) : -1;
                    if ((mainCount >= 0 && mainCount <= 32) || (folderCount >= 0 && folderCount <= 32))
                        return CountFolderWindows(mainCount, folderCount);
                }
                return Status == BackdropStatus.Unavailable ? -2 : -1;
            }
        }

        internal static int CountFolderWindows(int primary, int separate)
        {
            // The UI packs this count plus two reserved states in a six-bit field.
            return Math.Min(61, (primary >= 0 && primary <= 32 ? primary : 0)
                + (separate >= 0 && separate <= 32 ? separate : 0));
        }

        internal void Apply(
            bool enabled,
            BackdropMode mode,
            int transparency,
            bool hideBorder,
            int tintRgb,
            ShellThemeConfig shell,
            bool forceRefresh = false)
        {
            if (disposed) return;

            transparency = Math.Max(0, Math.Min(100, transparency));

            bool needsTaskbarMod = enabled;
            bool needsExplorerTap = needsTaskbarMod || shell.FileExplorer;
            bool needsAnyTap = needsExplorerTap || shell.StartMenu || shell.WindowsSettings;

            IntPtr taskbar = Native.FindWindow("Shell_TrayWnd", null);
            uint explorerPid = 0;
            if (taskbar != IntPtr.Zero)
                Native.GetWindowThreadProcessId(taskbar, out explorerPid);

            if (currentExplorerPid != explorerPid)
            {
                currentExplorerPid = explorerPid;
                lastEndpointIndex = 1;
                nextAttachAttemptTick = 0;
                attachCompletedTick = 0;
                probedAlternateEndpoints = false;
                if (explorerPid != 0 && OwnsSharedIpc() && ReadInt(12) != unchecked((int)explorerPid))
                {
                    WriteInt(12, 0);
                    WriteInt(20, 0);
                    WriteInt(24, 0);
                    WriteInt(28, 0);
                    WriteInt(56, 0);
                    WriteInt(72, 0);
                    WriteInt(76, 0);
                    WriteInt(80, 0);
                    WriteInt(84, 0);
                    WriteInt(156, 0);
                }
            }

            if (!needsAnyTap && view == IntPtr.Zero)
            {
                RestoreNativeTaskbar();
                RestoreSettingsIfNeeded();
                ReleaseExplorerCaptions();
                Status = BackdropStatus.Inactive;
                TrackedFills = 0;
                return;
            }

            if (!EnsureSharedIpc())
            {
                RestoreNativeTaskbar();
                RestoreSettingsIfNeeded();
                ReleaseExplorerCaptions();
                Status = BackdropStatus.Unavailable;
                return;
            }

            if (!TryTakeOverIpc())
            {
                RestoreNativeTaskbar();
                RestoreSettingsIfNeeded();
                ReleaseExplorerCaptions();
                Status = BackdropStatus.Connecting;
                return;
            }

            if (WriteSettings(enabled, mode, transparency, hideBorder, tintRgb, shell, shutdown: false, forceRefresh: forceRefresh))
                SignalAllEvents();

            RefreshExplorerCaptions(forceRefresh, true);
            long now = Clock.ElapsedMilliseconds;
            bool taskbarReady = TaskbarTapIsReady(explorerPid);
            if (enabled && transparency > 0 && taskbarReady && recovery.IsReady())
            {
                taskbarRestorePending = true;
                NativeTaskbarEffectsActive = ApplyNativeTaskbar(forceRefresh);
            }
            else
                RestoreNativeTaskbar();

            uint activeSettingsPid = shell.WindowsSettings ? PrepareSettingsApplicationFrames(forceRefresh) : 0;
            if (activeSettingsPid == 0 || ReadInt(144) != unchecked((int)activeSettingsPid) || ReadInt(148) != 3)
                RestoreSettingsIfNeeded();

            if (shell.StartMenu)
                EnsureSecondaryHostAttached(startHost, 0, now, forceRefresh);
            else
                startWindow = visibleStartWindow = IntPtr.Zero;
            if (shell.WindowsSettings && activeSettingsPid != 0)
                EnsureSecondaryHostAttached(settingsHost, activeSettingsPid, now, forceRefresh);
            if (shell.FileExplorer && explorerPid != 0)
                RefreshFolderHost(explorerPid, now);

            if (taskbar == IntPtr.Zero || explorerPid == 0)
            {
                Status = needsTaskbarMod ? BackdropStatus.WaitingForTaskbar : BackdropStatus.Inactive;
                TrackedFills = 0;
                return;
            }

            int tapPid = ReadInt(12);
            int tapState = ReadInt(56);
            int fills = ReadInt(24);
            TrackedFills = Math.Max(0, fills);

            bool attachedToCurrent = tapPid == unchecked((int)explorerPid) && tapState >= 2 && tapState != 4;
            if (attachedToCurrent)
            {
                if (needsTaskbarMod && fills == 0 && ReadInt(76) == 0 && !probedAlternateEndpoints
                    && attachCompletedTick != 0 && unchecked(now - attachCompletedTick) > 2000
                    && Interlocked.CompareExchange(ref attachInFlight, 0, 0) == 0)
                {
                    probedAlternateEndpoints = true;
                    StartAttachAsync(explorerPid, skipCurrentEndpoint: true);
                    return;
                }

                Status = needsTaskbarMod
                    ? (fills > 0 || tapState == 3 ? BackdropStatus.Active : BackdropStatus.Connecting)
                    : BackdropStatus.Inactive;
                return;
            }

            if (!needsExplorerTap || (!needsTaskbarMod && ExplorerWorkerRunning(explorerPid)))
            {
                Status = BackdropStatus.Inactive;
                return;
            }

            if (Interlocked.CompareExchange(ref attachInFlight, 0, 0) != 0)
            {
                if (needsTaskbarMod) Status = BackdropStatus.Connecting;
                return;
            }

            if (!forceRefresh && nextAttachAttemptTick != 0 && unchecked(now - nextAttachAttemptTick) < 0)
                return;

            StartAttachAsync(explorerPid);
        }

        internal void OnTaskbarCreated()
        {
            RestoreNativeTaskbar();
            nextAttachAttemptTick = 0;
            attachCompletedTick = 0;
            probedAlternateEndpoints = false;
            lastEndpointIndex = 1;
        }

        // A slider drag only needs to publish the new tint. Re-enumerating all
        // windows and clearing the taskbar or Settings frame can cause flashes.
        internal bool TryUpdateShellAppearance(ShellThemeConfig shell)
        {
            if (disposed || !settingsPublished || !OwnsSharedIpc() || ReadInt(60) != 0) return false;
            if (WriteSettings(ReadInt(32) != 0, (BackdropMode)ReadInt(36), ReadInt(40),
                ReadInt(44) != 0, ReadInt(48), shell, shutdown: false, forceRefresh: false))
                SignalAllEvents();
            RefreshExplorerCaptions(false, false);
            return true;
        }

        private bool TaskbarTapIsReady(uint explorerPid)
        {
            return explorerPid != 0 && ReadInt(12) == unchecked((int)explorerPid)
                && ReadInt(56) == 3 && ReadInt(24) > 0 && ReadInt(20) != 0 && ReadInt(88) >= 0;
        }

        // The Explorer window worker can acknowledge a command even if the
        // taskbar XAML watcher never progressed beyond its starting state.
        private bool ExplorerWorkerRunning(uint explorerPid)
        {
            int state = ReadInt(56);
            return explorerPid != 0 && ReadInt(12) == unchecked((int)explorerPid)
                && state >= 1 && state <= 3 && ReadInt(20) > 0;
        }

        internal void RefreshStatus()
        {
            if (disposed || !OwnsSharedIpc()) return;

            int tapPid = ReadInt(12);
            int tapState = ReadInt(56);
            int fills = ReadInt(24);
            TrackedFills = Math.Max(0, fills);

            if (currentExplorerPid != 0 && tapPid == unchecked((int)currentExplorerPid) && tapState >= 2 && tapState != 4)
            {
                if (ReadInt(32) != 0)
                    Status = fills > 0 || tapState == 3 ? BackdropStatus.Active : BackdropStatus.Connecting;
                else
                    Status = BackdropStatus.Inactive;
            }
        }

        private void BumpHeartbeat()
        {
            if (view == IntPtr.Zero) return;
            heartbeatCounter++;
            if (heartbeatCounter <= 0) heartbeatCounter = 1;
            WriteInt(96, heartbeatCounter);
        }

        private void SignalAllEvents()
        {
            SignalEvent(ref updateEvent);
            SignalEvent(ref startHost.UpdateEvent);
            SignalEvent(ref settingsHost.UpdateEvent);
            SignalEvent(ref folderHost.UpdateEvent);
        }

        private void SignalEvent(ref IntPtr handle)
        {
            lock (sync)
            {
                if (handle != IntPtr.Zero) SetEvent(handle);
            }
        }

        // The active tab strip and address bar take the system accent unless
        // Explorer has its own DWM caption color. Match the published Explorer
        // tint, including linked colors. COLORREF uses BGR, without alpha.
        internal static int ExplorerCaptionColor(int argb)
        {
            return ((argb & 255) << 16) | (argb & 0xFF00) | ((argb >> 16) & 255);
        }

        private void RefreshExplorerCaptions(bool force, bool scan)
        {
            if (ReadInt(124) == 0)
            {
                ReleaseExplorerCaptions();
                return;
            }
            int color = ExplorerCaptionColor(ReadInt(204));
            if (!scan && color == explorerCaption) return;
            explorerCaption = color;
            if (!recovery.IsReady()) return;
            captionRestorePending = true;

            // Existing windows and a fallback for missed shell notifications.
            IntPtr window = IntPtr.Zero;
            while ((window = Native.FindWindowEx(IntPtr.Zero, window, "CabinetWClass", null)) != IntPtr.Zero)
            {
                if (!Native.IsWindowVisible(window)) continue;
                if (!force && Native.GetProp(window, CaptionApplied) == new IntPtr(color + 1)
                    && OwnsCaption(window, recovery.OwnerId)) continue;
                ApplyExplorerCaption(window);
            }
        }

        internal void OnShellWindowShown(IntPtr window)
        {
            if (disposed || explorerCaption < 0 || window == IntPtr.Zero) return;
            if (Native.GetWindowClassName(window, pathScratch) != 13 || pathScratch.ToString() != "CabinetWClass") return;
            if (!recovery.IsReady()) return;
            captionRestorePending = true;
            ApplyExplorerCaption(window);
        }

        private void ApplyExplorerCaption(IntPtr window)
        {
            uint pid;
            Native.GetWindowThreadProcessId(window, out pid);
            if (pid == 0 || (pid != currentExplorerPid && !ProcessImageMatches(pid, WindowsExplorer, true))) return;
            bool first = Native.GetProp(window, CaptionOwner) == IntPtr.Zero;
            SetOwnedCaption(window, recovery.OwnerId, explorerCaption);
            if (first && OwnsCaption(window, recovery.OwnerId)) SettleExplorerCaption(window);
        }

        // Explorer can repaint its accent after the initial DWM call succeeds.
        // Reassert only during startup, including after the first glass pass.
        // Task.Delay resumes on the tray thread. Re-read the color each time.
        private async void SettleExplorerCaption(IntPtr window)
        {
            foreach (int delay in new[] { 90, 230, 650 })
            {
                await Task.Delay(delay);
                if (disposed || explorerCaption < 0 || !OwnsCaption(window, recovery.OwnerId)) return;
                SetOwnedCaption(window, recovery.OwnerId, explorerCaption);
            }
        }

        internal static bool OwnsCaption(IntPtr window, int owner)
        {
            return owner != 0 && Native.GetProp(window, CaptionOwner) == new IntPtr(owner);
        }

        internal static void SetOwnedCaption(IntPtr window, int owner, int color)
        {
            IntPtr marker = Native.GetProp(window, CaptionOwner);
            if (marker != IntPtr.Zero && marker != new IntPtr(owner)) return;
            if (marker == IntPtr.Zero)
            {
                // Store the original once so both normal exit and crash recovery
                // can restore it. Encode black separately from a missing property.
                int original = Native.ReadCaptionColor(window);
                if (!Native.SetProp(window, CaptionOriginal, new IntPtr(1L + unchecked((uint)original)))) return;
                if (!Native.SetProp(window, CaptionOwner, new IntPtr(owner)))
                {
                    Native.RemoveProp(window, CaptionOriginal);
                    return;
                }
            }
            if (Native.TrySetCaptionColor(window, color))
                Native.SetProp(window, CaptionApplied, new IntPtr(color + 1));
            else if (marker == IntPtr.Zero)
                ForgetCaption(window);
            else
                Native.RemoveProp(window, CaptionApplied); // Retry on the next normal scan.
        }

        private static void ForgetCaption(IntPtr window)
        {
            Native.RemoveProp(window, CaptionApplied);
            Native.RemoveProp(window, CaptionOriginal);
            Native.RemoveProp(window, CaptionOwner);
        }

        internal static bool RestoreCaption(IntPtr window, int owner)
        {
            if (!OwnsCaption(window, owner)) return true;
            IntPtr saved = Native.GetProp(window, CaptionOriginal);
            if (!Native.TrySetCaptionColor(window, unchecked((int)(saved.ToInt64() - 1)))) return false;
            ForgetCaption(window);
            return true;
        }

        private static bool RestoreExplorerCaptions(int owner)
        {
            bool restored = true;
            IntPtr window = IntPtr.Zero;
            while ((window = Native.FindWindowEx(IntPtr.Zero, window, "CabinetWClass", null)) != IntPtr.Zero)
                if (!RestoreCaption(window, owner)) restored = false;
            return restored;
        }

        private void ReleaseExplorerCaptions()
        {
            explorerCaption = -1;
            if (captionRestorePending && RestoreExplorerCaptions(recovery.OwnerId))
                captionRestorePending = false;
        }

        // With "Launch folder windows in a separate process", Explorer's folder
        // windows share a shell host distinct from the taskbar. Only use the Windows
        // Explorer instance that owns a visible folder on the current desktop.
        private void RefreshFolderHost(uint taskbarPid, long now)
        {
            uint previous = unchecked((uint)ReadInt(184));
            if (previous != 0)
            {
                if (IsProcessAlive(previous) && ReadInt(188) > 0) return;
                WriteInt(188, 0);
                WriteInt(192, 0);
                WriteInt(184, 0);
                folderHost.Endpoint = 1;
            }

            if (now < folderHost.RetryAt || folderHost.InFlight != 0) return;
            IntPtr folder = IntPtr.Zero;
            while ((folder = Native.FindWindowEx(IntPtr.Zero, folder, "CabinetWClass", null)) != IntPtr.Zero)
            {
                uint owner;
                Native.GetWindowThreadProcessId(folder, out owner);
                if (owner == 0 || owner == taskbarPid || !Native.IsWindowVisible(folder)) continue;
                if (!ProcessImageMatches(owner, WindowsExplorer, true)) continue;
                EnsureSecondaryHostAttached(folderHost, owner, now, false);
                break;
            }
        }

        private void EnsureSecondaryHostAttached(SecondaryHost host, uint explicitPid, long now, bool forceRefresh)
        {
            int attachedPid = ReadInt(host.PidOffset);
            int state = ReadInt(host.PidOffset + 4);
            if (attachedPid > 0 && state >= 2 && state != 4
                && (explicitPid != 0 ? attachedPid == unchecked((int)explicitPid) : IsProcessAlive((uint)attachedPid)))
                return;

            if (!forceRefresh && now < host.RetryAt) return;
            if (Interlocked.Exchange(ref host.InFlight, 1) != 0) return;
            Task.Run(() =>
            {
                try
                {
                    host.RetryAt = Clock.ElapsedMilliseconds + 2500;
                    uint targetPid = explicitPid != 0 ? explicitPid : FindProcessPidByExeName("StartMenuExperienceHost.exe");
                    if (targetPid == 0 || disposed) return;
                    string dllPath = EnsureTapDllExtracted();
                    if (string.IsNullOrEmpty(dllPath) || disposed) return;

                    int endpoint;
                    int hr = RunOutOfProcessAttach(targetPid, dllPath, Math.Max(1, host.Endpoint), 0, out endpoint);
                    if (hr >= 0 && endpoint > 0)
                    {
                        host.Endpoint = endpoint;
                        host.RetryAt = Clock.ElapsedMilliseconds + 2000;
                        SignalEvent(ref host.UpdateEvent);
                    }
                    else host.RetryAt = Clock.ElapsedMilliseconds + (host == startHost ? 3000 : 2000);
                }
                catch { }
                finally { Interlocked.Exchange(ref host.InFlight, 0); }
            });
        }

        private uint PrepareSettingsApplicationFrames(bool forceSurfaceClear)
        {
            uint foundSettingsPid = 0;
            IntPtr window = IntPtr.Zero;
            while ((window = Native.FindWindowEx(IntPtr.Zero, window, "ApplicationFrameWindow", null)) != IntPtr.Zero)
            {
                if (!Native.IsWindowVisible(window)) continue;
                IntPtr coreWin = Native.FindWindowEx(window, IntPtr.Zero, "Windows.UI.Core.CoreWindow", null);
                if (coreWin == IntPtr.Zero) continue;

                uint corePid;
                Native.GetWindowThreadProcessId(coreWin, out corePid);
                if (corePid == 0 || !ProcessImageMatches(corePid, "\\SystemSettings.exe", false))
                    continue;

                foundSettingsPid = corePid;
                if (ReadInt(144) == unchecked((int)corePid) && ReadInt(148) == 3 && recovery.IsReady())
                {
                    settingsRestorePending = true;
                    ApplyTransparentAccent(window, recovery.OwnerId);
                    ClearRecoverableSurface(window, recovery.OwnerId, forceSurfaceClear);
                }
            }
            return foundSettingsPid;
        }

        private void RestoreSettingsIfNeeded()
        {
            if (settingsRestorePending && RestoreSettingsApplicationFrames(recovery.OwnerId))
                settingsRestorePending = false;
        }

        private static bool RestoreSettingsApplicationFrames(int owner)
        {
            bool restored = true;
            IntPtr window = IntPtr.Zero;
            while ((window = Native.FindWindowEx(IntPtr.Zero, window, "ApplicationFrameWindow", null)) != IntPtr.Zero)
            {
                if (!RestoreAccent(window, owner)) restored = false;
                RestoreSurface(window, owner);
            }
            return restored;
        }

        private bool ProcessImageMatches(uint pid, string image, bool exactPath)
        {
            const uint queryLimitedInfo = 0x1000;
            IntPtr hProc = OpenProcess(queryLimitedInfo, false, pid);
            if (hProc == IntPtr.Zero) return false;
            try
            {
                pathScratch.Clear();
                uint cap = (uint)pathScratch.Capacity;
                if (QueryFullProcessImageName(hProc, 0, pathScratch, ref cap))
                {
                    string actual = pathScratch.ToString();
                    return exactPath ? actual.Equals(image, StringComparison.OrdinalIgnoreCase)
                        : actual.EndsWith(image, StringComparison.OrdinalIgnoreCase);
                }
                return false;
            }
            finally
            {
                CloseHandle(hProc);
            }
        }

        private static bool IsProcessAlive(uint pid)
        {
            const uint queryLimitedInfo = 0x1000;
            IntPtr hProc = OpenProcess(queryLimitedInfo, false, pid);
            if (hProc == IntPtr.Zero) return false;
            try
            {
                uint code;
                return GetExitCodeProcess(hProc, out code) && code == 259; // STILL_ACTIVE
            }
            finally
            {
                CloseHandle(hProc);
            }
        }

        private static uint FindProcessPidByExeName(string exeName)
        {
            const uint snapProcess = 0x00000002;
            IntPtr snap = CreateToolhelp32Snapshot(snapProcess, 0);
            if (snap == IntPtr.Zero || snap == new IntPtr(-1)) return 0;
            try
            {
                var entry = new ProcessEntry32 { Size = (uint)Marshal.SizeOf(typeof(ProcessEntry32)) };
                if (!Process32First(snap, ref entry)) return 0;
                do
                {
                    if (string.Equals(entry.ExeFile, exeName, StringComparison.OrdinalIgnoreCase))
                        return entry.ProcessId;
                }
                while (Process32Next(snap, ref entry));
                return 0;
            }
            finally
            {
                CloseHandle(snap);
            }
        }

        private void StartAttachAsync(uint explorerPid, bool skipCurrentEndpoint = false)
        {
            if (Interlocked.Exchange(ref attachInFlight, 1) != 0) return;
            if (ReadInt(32) != 0) Status = BackdropStatus.Connecting;

            Task.Run(() =>
            {
                try
                {
                    string dllPath = EnsureTapDllExtracted();
                    if (string.IsNullOrEmpty(dllPath))
                    {
                        LastAttachHResult = unchecked((int)0x80070002);
                        Status = BackdropStatus.Unavailable;
                        ScheduleRetry(3000);
                        return;
                    }

                    int skipIdx = skipCurrentEndpoint ? lastEndpointIndex : 0;
                    int attachedEndpoint;
                    int hr = RunOutOfProcessAttach(explorerPid, dllPath, Math.Max(1, lastEndpointIndex), skipIdx, out attachedEndpoint);
                    if (attachedEndpoint > 0) lastEndpointIndex = attachedEndpoint;

                    if (skipCurrentEndpoint && hr == ErrorNotFoundHr)
                    {
                        RefreshStatus();
                        return;
                    }

                    LastAttachHResult = hr;
                    if (hr >= 0)
                    {
                        attachCompletedTick = Clock.ElapsedMilliseconds;
                        for (int i = 0; i < 20 && !disposed; i++)
                        {
                            int tapState = ReadInt(56);
                            int fills = ReadInt(24);
                            TrackedFills = Math.Max(0, fills);
                            if (tapState >= 2 && (fills > 0 || ReadInt(32) == 0))
                            {
                                SignalEvent(ref updateEvent);
                                Status = ReadInt(32) != 0 ? BackdropStatus.Active : BackdropStatus.Inactive;
                                nextAttachAttemptTick = 0;
                                return;
                            }
                            Thread.Sleep(40);
                        }
                        SignalEvent(ref updateEvent);
                        int finalState = ReadInt(56);
                        int finalFills = ReadInt(24);
                        TrackedFills = Math.Max(0, finalFills);
                        Status = ReadInt(32) == 0
                            ? BackdropStatus.Inactive
                            : ((finalState >= 2 && finalFills > 0) || finalState == 3
                                ? BackdropStatus.Active
                                : BackdropStatus.Connecting);
                        ScheduleRetry(1500);
                    }
                    else
                    {
                        Status = BackdropStatus.Unavailable;
                        ScheduleRetry(3000);
                    }
                }
                catch
                {
                    Status = BackdropStatus.Unavailable;
                    ScheduleRetry(3000);
                }
                finally
                {
                    Interlocked.Exchange(ref attachInFlight, 0);
                    Native.TrimProcessMemory();
                }
            });
        }

        private int RunOutOfProcessAttach(uint targetPid, string dllPath, int startIndex, int skipIndex, out int attachedEndpoint)
        {
            attachedEndpoint = 0;
            if (disposed) return ErrorNotFoundHr;
            try
            {
                string exe = Assembly.GetExecutingAssembly().Location;
                string args = string.Format(CultureInfo.InvariantCulture,
                    "--attach-tap {0} \"{1}\" {2} {3}", targetPid, dllPath, startIndex, skipIndex);
                var info = new ProcessStartInfo(exe, args)
                {
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WindowStyle = ProcessWindowStyle.Hidden
                };
                Process attachProcess;
                lock (sync)
                {
                    if (disposed) return ErrorNotFoundHr;
                    attachProcess = Process.Start(info);
                }
                using (Process proc = attachProcess)
                {
                    if (proc != null)
                    {
                        if (!proc.WaitForExit(7000))
                        {
                            try { proc.Kill(); } catch { }
                            return unchecked((int)0x800705B4);
                        }
                        int code = proc.ExitCode;
                        if (code > 0)
                        {
                            attachedEndpoint = code;
                            return 0;
                        }
                        return code == 0 ? ErrorNotFoundHr : code;
                    }
                }
            }
            catch { }

            return disposed ? ErrorNotFoundHr : AttachVerifiedTap(targetPid, dllPath, startIndex, skipIndex, out attachedEndpoint);
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        internal static int RunAttachCli(string[] arguments)
        {
            if (arguments == null || arguments.Length < 5) return unchecked((int)0x80070057);
            uint targetPid;
            int startIdx, skipIdx;
            if (!uint.TryParse(arguments[1], NumberStyles.Integer, CultureInfo.InvariantCulture, out targetPid) || targetPid == 0)
                return unchecked((int)0x80070057);
            string dllPath = arguments[2];
            if (string.IsNullOrEmpty(dllPath) || !File.Exists(dllPath))
                return unchecked((int)0x80070002);
            if (!int.TryParse(arguments[3], NumberStyles.Integer, CultureInfo.InvariantCulture, out startIdx))
                startIdx = 1;
            if (!int.TryParse(arguments[4], NumberStyles.Integer, CultureInfo.InvariantCulture, out skipIdx))
                skipIdx = 0;

            int endpoint;
            int hr = AttachVerifiedTap(targetPid, dllPath, startIdx, skipIdx, out endpoint);

            if (hr >= 0 && endpoint > 0) return endpoint;
            return hr == ErrorNotFoundHr ? 0 : hr;
        }

        private static int AttachVerifiedTap(uint pid, string path, int startIndex, int skipIndex, out int endpoint)
        {
            endpoint = 0;
            using (FileStream dll = OpenVerifiedTap(path, ReadEmbeddedTapDll()))
            {
                if (dll == null) return unchecked((int)0x8007000D);
                return skipIndex > 0
                    ? ProbeAlternateExplorerEndpointsStatic(pid, path, skipIndex, out endpoint)
                    : AttachToExplorerStatic(pid, path, startIndex, out endpoint);
            }
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static int ProbeAlternateExplorerEndpointsStatic(uint targetPid, string dllPath, int skipIndex, out int attachedEndpoint)
        {
            attachedEndpoint = 0;
            int lastError = ErrorNotFoundHr;
            for (int i = 1; i <= 64; i++)
            {
                if (i == skipIndex) continue;
                int hr = InitializeXamlDiagnosticsEx("VisualDiagConnection" + i, targetPid, string.Empty, dllPath, TapClsid, string.Empty);
                if (hr >= 0)
                {
                    attachedEndpoint = i;
                    return hr;
                }
                if (hr != ErrorNotFoundHr) lastError = hr;
            }
            return lastError;
        }

        private void ScheduleRetry(int delayMs)
        {
            nextAttachAttemptTick = Clock.ElapsedMilliseconds + delayMs;
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static int AttachToExplorerStatic(uint targetPid, string dllPath, int startIndex, out int attachedEndpoint)
        {
            attachedEndpoint = 0;
            int start = Math.Max(1, startIndex);
            int lastError = ErrorNotFoundHr;

            for (int i = start; i <= Math.Min(start + 24, 4000); i++)
            {
                int hr = InitializeXamlDiagnosticsEx("VisualDiagConnection" + i, targetPid, string.Empty, dllPath, TapClsid, string.Empty);
                if (hr >= 0)
                {
                    attachedEndpoint = i;
                    return hr;
                }
                if (hr != ErrorNotFoundHr) lastError = hr;
            }

            if (lastError != ErrorNotFoundHr) return lastError;

            for (int i = 1; i <= 4000; i++)
            {
                if (i >= start && i <= start + 24) continue;
                int hr = InitializeXamlDiagnosticsEx("VisualDiagConnection" + i, targetPid, string.Empty, dllPath, TapClsid, string.Empty);
                if (hr >= 0)
                {
                    attachedEndpoint = i;
                    return hr;
                }
                if (hr != ErrorNotFoundHr) return hr;
            }

            return lastError;
        }

        private string EnsureTapDllExtracted()
        {
            lock (sync)
            {
                if (disposed) return null;

                byte[] payload = ReadEmbeddedTapDll();
                if (payload == null || payload.Length == 0)
                    return null;

                string hash = ComputeSha256Hex12(payload);

                Directory.CreateDirectory(LocalFiles.Folder);
                string target = Path.Combine(LocalFiles.Folder, "TaskbarBackdropTap-" + hash + ".dll");

                bool verified;
                using (FileStream dll = OpenVerifiedTap(target, payload)) verified = dll != null;
                if (!verified)
                {
                    string temp = target + ".tmp";
                    File.WriteAllBytes(temp, payload);
                    try
                    {
                        if (File.Exists(target)) File.Replace(temp, target, null);
                        else File.Move(temp, target);
                    }
                    finally
                    {
                        if (File.Exists(temp)) try { File.Delete(temp); } catch { }
                    }
                }

                if (!verified || extractedDllPath != target)
                {
                    GrantAppPackageReadAccess(target);
                    CleanupOldTapDlls(target);
                    extractedDllPath = target;
                }
                return target;
            }
        }

        private static FileStream OpenVerifiedTap(string path, byte[] expected)
        {
            if (expected == null || string.IsNullOrEmpty(path)) return null;
            FileStream dll = null;
            try
            {
                // Keep the verified bytes protected against replacement until Windows has opened the DLL.
                dll = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read);
                if (dll.Length != expected.Length) return null;
                // Direct byte-for-byte verification avoids loading System.Core.ni.dll via CryptoConfig/CNG.
                var buffer = new byte[4096];
                int offset = 0;
                while (offset < expected.Length)
                {
                    int read = dll.Read(buffer, 0, Math.Min(buffer.Length, expected.Length - offset));
                    if (read <= 0) return null;
                    for (int i = 0; i < read; i++)
                        if (buffer[i] != expected[offset + i]) return null;
                    offset += read;
                }
                if (dll.ReadByte() != -1) return null;
                FileStream verified = dll;
                dll = null;
                return verified;
            }
            catch (IOException) { return null; }
            catch (UnauthorizedAccessException) { return null; }
            finally { if (dll != null) dll.Dispose(); }
        }

        // Minimal FIPS 180-4 SHA-256 (first 12 hex chars) so the tray never loads System.Core.ni.dll (~10 MB).
        private static string ComputeSha256Hex12(byte[] data)
        {
            uint[] k = {
                0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u, 0x923f82a4u, 0xab1c5ed5u,
                0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u, 0x72be5d74u, 0x80deb1feu, 0x9bdc06a7u, 0xc19bf174u,
                0xe49b69c1u, 0xefbe4786u, 0x0fc19dc6u, 0x240ca1ccu, 0x2de92c6fu, 0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau,
                0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u, 0xc6e00bf3u, 0xd5a79147u, 0x06ca6351u, 0x14292967u,
                0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu, 0x53380d13u, 0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u,
                0xa2bfe8a1u, 0xa81a664bu, 0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u,
                0x19a4c116u, 0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
                0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u, 0x90befffau, 0xa4506cebu, 0xbef9a3f7u, 0xc67178f2u
            };
            uint h0 = 0x6a09e667u, h1 = 0xbb67ae85u, h2 = 0x3c6ef372u, h3 = 0xa54ff53au;
            uint h4 = 0x510e527fu, h5 = 0x9b05688cu, h6 = 0x1f83d9abu, h7 = 0x5be0cd19u;
            int paddedLen = ((data.Length + 9 + 63) / 64) * 64;
            var block = new byte[64];
            var w = new uint[64];
            ulong bitLen = (ulong)data.Length * 8UL;

            for (int off = 0; off < paddedLen; off += 64)
            {
                Array.Clear(block, 0, 64);
                int copy = Math.Min(64, Math.Max(0, data.Length - off));
                if (copy > 0) Buffer.BlockCopy(data, off, block, 0, copy);
                if (off <= data.Length && data.Length < off + 64) block[data.Length - off] = 0x80;
                if (off + 64 == paddedLen)
                {
                    for (int b = 0; b < 8; b++) block[56 + b] = (byte)(bitLen >> (56 - b * 8));
                }
                for (int i = 0; i < 16; i++)
                    w[i] = ((uint)block[i * 4] << 24) | ((uint)block[i * 4 + 1] << 16)
                        | ((uint)block[i * 4 + 2] << 8) | block[i * 4 + 3];
                for (int i = 16; i < 64; i++)
                {
                    uint s0 = ((w[i - 15] >> 7) | (w[i - 15] << 25)) ^ ((w[i - 15] >> 18) | (w[i - 15] << 14)) ^ (w[i - 15] >> 3);
                    uint s1 = ((w[i - 2] >> 17) | (w[i - 2] << 15)) ^ ((w[i - 2] >> 19) | (w[i - 2] << 13)) ^ (w[i - 2] >> 10);
                    w[i] = w[i - 16] + s0 + w[i - 7] + s1;
                }
                uint a = h0, b2 = h1, c = h2, d = h3, e = h4, f = h5, g = h6, h = h7;
                for (int i = 0; i < 64; i++)
                {
                    uint S1 = ((e >> 6) | (e << 26)) ^ ((e >> 11) | (e << 21)) ^ ((e >> 25) | (e << 7));
                    uint ch = (e & f) ^ ((~e) & g);
                    uint t1 = h + S1 + ch + k[i] + w[i];
                    uint S0 = ((a >> 2) | (a << 30)) ^ ((a >> 13) | (a << 19)) ^ ((a >> 22) | (a << 10));
                    uint maj = (a & b2) ^ (a & c) ^ (b2 & c);
                    uint t2 = S0 + maj;
                    h = g; g = f; f = e; e = d + t1;
                    d = c; c = b2; b2 = a; a = t1 + t2;
                }
                h0 += a; h1 += b2; h2 += c; h3 += d; h4 += e; h5 += f; h6 += g; h7 += h;
            }
            return string.Format(CultureInfo.InvariantCulture, "{0:x8}{1:x4}", h0, h1 >> 16);
        }

        private static byte[] ReadEmbeddedTapDll()
        {
            using (Stream stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(ResourceName))
            {
                if (stream == null) return null;
                var buffer = new byte[stream.Length];
                int offset = 0;
                while (offset < buffer.Length)
                {
                    int read = stream.Read(buffer, offset, buffer.Length - offset);
                    if (read <= 0) break;
                    offset += read;
                }
                return buffer;
            }
        }

        private static void GrantAppPackageReadAccess(string path)
        {
            try
            {
                var sid = new SecurityIdentifier("S-1-15-2-1"); // ALL APPLICATION PACKAGES
                FileSecurity sec = File.GetAccessControl(path);
                sec.AddAccessRule(new FileSystemAccessRule(sid, FileSystemRights.ReadAndExecute, AccessControlType.Allow));
                File.SetAccessControl(path, sec);
            }
            catch { }
        }

        private static void CleanupOldTapDlls(string currentFile)
        {
            try
            {
                foreach (string file in Directory.GetFiles(LocalFiles.Folder, "TaskbarBackdropTap-*.dll"))
                {
                    if (!string.Equals(file, currentFile, StringComparison.OrdinalIgnoreCase))
                    {
                        try { File.Delete(file); } catch { }
                    }
                }
            }
            catch { }
        }

        private bool EnsureSharedIpc()
        {
            lock (sync)
            {
                if (view != IntPtr.Zero && updateEvent != IntPtr.Zero
                    && startHost.UpdateEvent != IntPtr.Zero && settingsHost.UpdateEvent != IntPtr.Zero
                    && folderHost.UpdateEvent != IntPtr.Zero)
                    return true;

                IntPtr sd = IntPtr.Zero;
                uint sdSize;
                ConvertStringSecurityDescriptorToSecurityDescriptor(AppContainerSddl, 1, out sd, out sdSize);
                try
                {
                    var sa = new SecurityAttributes
                    {
                        Length = Marshal.SizeOf(typeof(SecurityAttributes)),
                        SecurityDescriptor = sd,
                        InheritHandle = false
                    };

                    if (mapping == IntPtr.Zero)
                    {
                        const uint pageReadWrite = 0x04;
                        mapping = sd != IntPtr.Zero
                            ? CreateFileMappingWithSa(new IntPtr(-1), ref sa, pageReadWrite, 0, 256, SharedMemoryName)
                            : CreateFileMapping(new IntPtr(-1), IntPtr.Zero, pageReadWrite, 0, 256, SharedMemoryName);
                        if (mapping == IntPtr.Zero) return false;
                    }

                    if (view == IntPtr.Zero)
                    {
                        const uint fileMapAllAccess = 0x000F001F;
                        view = MapViewOfFile(mapping, fileMapAllAccess, 0, 0, new UIntPtr(256));
                        if (view == IntPtr.Zero) return false;

                    }

                    if (updateEvent == IntPtr.Zero)
                    {
                        updateEvent = sd != IntPtr.Zero
                            ? CreateEventWithSa(ref sa, false, false, SharedEventExplorerName)
                            : CreateEvent(IntPtr.Zero, false, false, SharedEventExplorerName);
                        if (updateEvent == IntPtr.Zero) return false;
                    }

                    if (folderHost.UpdateEvent == IntPtr.Zero)
                    {
                        folderHost.UpdateEvent = CreateEvent(IntPtr.Zero, false, false, SharedEventFolderName);
                        if (folderHost.UpdateEvent == IntPtr.Zero) return false;
                    }

                    if (startHost.UpdateEvent == IntPtr.Zero)
                    {
                        startHost.UpdateEvent = sd != IntPtr.Zero
                            ? CreateEventWithSa(ref sa, false, false, SharedEventStartName)
                            : CreateEvent(IntPtr.Zero, false, false, SharedEventStartName);
                        if (startHost.UpdateEvent == IntPtr.Zero) return false;
                    }

                    if (settingsHost.UpdateEvent == IntPtr.Zero)
                    {
                        settingsHost.UpdateEvent = sd != IntPtr.Zero
                            ? CreateEventWithSa(ref sa, false, false, SharedEventSettingsName)
                            : CreateEvent(IntPtr.Zero, false, false, SharedEventSettingsName);
                        if (settingsHost.UpdateEvent == IntPtr.Zero) return false;
                    }
                }
                finally
                {
                    if (sd != IntPtr.Zero) LocalFree(sd);
                }

                return true;
            }
        }

        private bool OwnsSharedIpc()
        {
            return ReadInt(8) == recovery.OwnerId;
        }

        private bool TryTakeOverIpc()
        {
            int previousOwner = ReadInt(8);
            if (previousOwner == recovery.OwnerId) return true;
            if (previousOwner != 0)
            {
                // A prior tray process may have exited while its XAML dispatchers were still unwinding.
                if (PreviousTapMayBeRunning(12, 56) || PreviousTapMayBeRunning(132, 136)
                    || PreviousTapMayBeRunning(144, 148) || PreviousTapMayBeRunning(184, 188))
                {
                    previousTapQuietAt = 0;
                    return false;
                }
                long now = Stopwatch.GetTimestamp();
                if (previousTapQuietAt == 0) previousTapQuietAt = now;
                if (now - previousTapQuietAt < Stopwatch.Frequency / 2) return false;
                WriteInt(56, 0);
                WriteInt(136, 0);
                WriteInt(148, 0);
            }

            WriteInt(0, unchecked((int)SharedMagic));
            WriteInt(4, unchecked((int)SharedVersion));
            WriteInt(8, recovery.OwnerId);
            WriteInt(96, heartbeatCounter);
            commandSequence = Math.Max(0, Math.Max(ReadInt(16), ReadInt(20)));
            settingsPublished = false;
            WriteInt(20, 0);
            WriteInt(156, 0);
            WriteInt(184, 0);
            WriteInt(188, 0);
            WriteInt(192, 0);
            for (int offset = 232; offset <= 252; offset += 4) WriteInt(offset, 0);
            return true;
        }

        private bool PreviousTapMayBeRunning(int pidOffset, int stateOffset)
        {
            if (ReadInt(stateOffset) == 0) return false;
            int pid = ReadInt(pidOffset);
            if (pid <= 0) return true;
            return IsProcessAlive((uint)pid);
        }

        private bool AnyTapActive()
        {
            return ReadInt(56) != 0 || ReadInt(136) != 0 || ReadInt(148) != 0 || ReadInt(188) != 0;
        }

        private static int Argb(int rgb)
        {
            return unchecked((int)0xFF000000) | (rgb & 0xFFFFFF);
        }

        private bool WriteSettings(
            bool enabled,
            BackdropMode mode,
            int transparency,
            bool hideBorder,
            int tintRgb,
            ShellThemeConfig shell,
            bool shutdown,
            bool forceRefresh)
        {
            if (view == IntPtr.Zero) return false;

            int taskbarTint = Argb(tintRgb);
            int startRgb = shell.StartCustomColor ? shell.StartColorRgb : tintRgb;
            int startTint = Argb(startRgb);
            int border = 0x7A000000 | (startRgb & 0xFFFFFF);
            int explorerTint = shell.ExplorerCustomColor ? Argb(shell.ExplorerColorRgb) : taskbarTint;
            int startPinnedTint = shell.StartPinnedCustomColor ? Argb(shell.StartPinnedColorRgb) : 0;
            int startFoldersTint = shell.StartFoldersCustomColor ? Argb(shell.StartFoldersColorRgb) : 0;
            int settingsTint = shell.SettingsCustomColor ? Argb(shell.SettingsColorRgb) : taskbarTint;
            int startPinnedTrans = Math.Max(0, Math.Min(100, shell.StartPinnedTransparency));
            int startFoldersTrans = Math.Max(0, Math.Min(100, shell.StartFoldersTransparency));
            int settingsTrans = Math.Max(0, Math.Min(100, shell.SettingsTransparency));

            // Keep the host alive without waking every XAML dispatcher on idle ticks.
            // Compare the actual shared values so non-forced changes are also delivered.
            lock (sync)
            {
                if (view == IntPtr.Zero) return false;
                BumpHeartbeat();
                bool changed = forceRefresh || shutdown || !settingsPublished || ReadInt(16) != commandSequence;
                changed |= UpdateSetting(0, unchecked((int)SharedMagic));
                changed |= UpdateSetting(4, unchecked((int)SharedVersion));
                changed |= UpdateSetting(8, recovery.OwnerId);
                changed |= UpdateSetting(180, unchecked((int)currentExplorerPid));
                changed |= UpdateSetting(32, enabled ? 1 : 0);
                changed |= UpdateSetting(36, (int)mode);
                changed |= UpdateSetting(40, transparency);
                changed |= UpdateSetting(44, hideBorder ? 1 : 0);
                changed |= UpdateSetting(48, taskbarTint);
                changed |= UpdateSetting(60, shutdown ? 1 : 0);

                changed |= UpdateSetting(100, 2); // Accent glass in the original shared layout.
                changed |= UpdateSetting(104, shell.StartTransparency);
                changed |= UpdateSetting(108, startTint);
                changed |= UpdateSetting(112, border);
                changed |= UpdateSetting(116, (int)BackdropMode.Frosted);
                changed |= UpdateSetting(120, shell.StartMenu && !shutdown ? 1 : 0);
                changed |= UpdateSetting(124, shell.FileExplorer && !shutdown ? 1 : 0);
                changed |= UpdateSetting(128, shell.WindowsSettings && !shutdown ? 1 : 0);
                changed |= UpdateSetting(160, 0);
                changed |= UpdateSetting(164, shell.ExplorerLight ? 1 : 0);
                // Zero identifies older publishers. Encode real 0..100 values as 1..101.
                changed |= UpdateSetting(168, shell.ExplorerTransparency + 1);
                // Zero leaves retired region settings following the Start background on older renderers.
                changed |= UpdateSetting(172, 0);
                changed |= UpdateSetting(176, 0);
                changed |= UpdateSetting(204, explorerTint);
                changed |= UpdateSetting(208, startPinnedTint);
                changed |= UpdateSetting(212, startFoldersTint);
                changed |= UpdateSetting(216, startPinnedTrans + 1);
                changed |= UpdateSetting(220, startFoldersTrans + 1);
                changed |= UpdateSetting(224, settingsTint);
                changed |= UpdateSetting(228, settingsTrans + 1);
                if (!changed) return false;

                Thread.MemoryBarrier();
                commandSequence++;
                if (commandSequence <= 0) commandSequence = 1;
                WriteInt(16, commandSequence);
                settingsPublished = true;
                return true;
            }
        }

        // Called under sync while publishing a complete settings snapshot.
        private bool UpdateSetting(int byteOffset, int value)
        {
            if (Marshal.ReadInt32(view, byteOffset) == value) return false;
            Marshal.WriteInt32(view, byteOffset, value);
            return true;
        }

        private int ReadInt(int byteOffset)
        {
            lock (sync)
            {
                if (view == IntPtr.Zero) return 0;
                Thread.MemoryBarrier();
                return Marshal.ReadInt32(view, byteOffset);
            }
        }

        private void WriteInt(int byteOffset, int value)
        {
            lock (sync)
            {
                if (view != IntPtr.Zero) Marshal.WriteInt32(view, byteOffset, value);
            }
        }

        private bool ApplyNativeTaskbar(bool forceRefresh)
        {
            bool applied = false;
            var ownerValue = new IntPtr(recovery.OwnerId);
            foreach (IntPtr hwnd in EnumerateTaskbarWindows())
            {
                bool alreadyOwned = Native.GetProp(hwnd, SurfaceOwner) == ownerValue;
                ApplyTransparentAccent(hwnd, recovery.OwnerId);
                if (!alreadyOwned || forceRefresh)
                    ClipLegacyTaskbarChildren(hwnd, recovery.OwnerId);
                if (ClearRecoverableSurface(hwnd, recovery.OwnerId, forceRefresh)) applied = true;
            }
            return applied;
        }

        private static void ApplyTransparentAccent(IntPtr hwnd, int owner)
        {
            IntPtr marker = Native.GetProp(hwnd, AccentOwner);
            if (marker != IntPtr.Zero && marker != new IntPtr(owner)) return;
            AccentPolicy current;
            if (!TryGetAccentPolicy(hwnd, out current)) return;
            if (current.AccentState != AccentEnableTransparentGradient || current.GradientColor != 0 || current.AccentFlags != 2)
            {
                if (marker == IntPtr.Zero && !SaveAccent(hwnd, owner, current)) return;
                var clear = new AccentPolicy { AccentState = AccentEnableTransparentGradient, AccentFlags = 2 };
                TrySetAccentPolicy(hwnd, clear);
            }
        }

        private static bool ClearRecoverableSurface(IntPtr hwnd, int owner, bool forceClear)
        {
            var ownerValue = new IntPtr(owner);
            IntPtr marker = Native.GetProp(hwnd, SurfaceOwner);
            if (marker == ownerValue)
            {
                if (forceClear) Native.ClearWindowGdiSurface(hwnd);
                return true;
            }
            if (marker != IntPtr.Zero || !Native.SetProp(hwnd, SurfaceOwner, ownerValue)) return false;
            Native.ClearWindowGdiSurface(hwnd);
            return true;
        }

        private static void RestoreSurface(IntPtr hwnd, int owner)
        {
            if (Native.GetProp(hwnd, SurfaceOwner) != new IntPtr(owner)) return;
            Native.RefreshWindowSurface(hwnd);
            Native.RemoveProp(hwnd, SurfaceOwner);
        }

        internal static void RefreshOwnedTaskbarSurface(IntPtr hwnd)
        {
            if (Native.GetProp(hwnd, SurfaceOwner) != IntPtr.Zero) Native.ClearWindowGdiSurface(hwnd);
        }

        private static bool SaveAccent(IntPtr hwnd, int owner, AccentPolicy original)
        {
            int[] values = { original.AccentState, original.AccentFlags, original.GradientColor, original.AnimationId };
            for (int i = 0; i < AccentFields.Length; i++)
            {
                if (!Native.SetProp(hwnd, AccentFields[i], new IntPtr(1L + unchecked((uint)values[i]))))
                {
                    ForgetAccent(hwnd);
                    return false;
                }
            }
            if (Native.SetProp(hwnd, AccentOwner, new IntPtr(owner))) return true;
            ForgetAccent(hwnd);
            return false;
        }

        private static void ForgetAccent(IntPtr hwnd)
        {
            foreach (string field in AccentFields) Native.RemoveProp(hwnd, field);
            Native.RemoveProp(hwnd, AccentOwner);
        }

        private static bool RestoreAccent(IntPtr hwnd, int owner)
        {
            if (Native.GetProp(hwnd, AccentOwner) != new IntPtr(owner)) return true;
            var fields = new int[AccentFields.Length];
            for (int i = 0; i < fields.Length; i++)
            {
                long encoded = Native.GetProp(hwnd, AccentFields[i]).ToInt64();
                if (encoded < 1 || encoded > (long)uint.MaxValue + 1) return false;
                fields[i] = unchecked((int)(encoded - 1));
            }
            var original = new AccentPolicy { AccentState = fields[0], AccentFlags = fields[1], GradientColor = fields[2], AnimationId = fields[3] };
            if (!TrySetAccentPolicy(hwnd, original)) return false;
            Native.RefreshWindowSurface(hwnd);
            ForgetAccent(hwnd);
            return true;
        }

        private static void ClipLegacyTaskbarChildren(IntPtr bar, int owner)
        {
            var cls = new StringBuilder(128);
            EnumChildWindows(bar, (child, parameter) =>
            {
                if (Native.GetProp(child, RegionOwner) != IntPtr.Zero || Native.GetWindowClassName(child, cls) <= 0) return true;
                string name = cls.ToString();
                if (name != "ReBarWindow32" && name != "MSTaskSwWClass" && name != "MSTaskListWClass"
                    && name != "Start" && name != "TrayButton" && name != "ToolbarWindow32") return true;
                IntPtr region = Native.CreateRectRgn(0, 0, 0, 0);
                if (region == IntPtr.Zero) return true;
                // Leave existing custom regions in place. The marker only needs to represent the default region.
                if (Native.GetWindowRgn(child, region) == 0 && Native.SetProp(child, RegionOwner, new IntPtr(owner)))
                {
                    if (Native.SetWindowRgn(child, region, true) != 0) return true;
                    Native.RemoveProp(child, RegionOwner);
                }
                Native.DeleteObject(region);
                return true;
            }, IntPtr.Zero);
        }

        private void RestoreNativeTaskbar()
        {
            NativeTaskbarEffectsActive = false;
            if (taskbarRestorePending && RestoreTaskbarWindows(recovery.OwnerId))
                taskbarRestorePending = false;
        }

        private static bool RestoreTaskbarWindows(int owner)
        {
            bool restored = true;
            foreach (IntPtr hwnd in EnumerateTaskbarWindows())
            {
                EnumChildWindows(hwnd, (child, parameter) =>
                {
                    if (Native.GetProp(child, RegionOwner) == new IntPtr(owner))
                    {
                        if (Native.SetWindowRgn(child, IntPtr.Zero, true) != 0) Native.RemoveProp(child, RegionOwner);
                        else restored = false;
                    }
                    return true;
                }, IntPtr.Zero);
                if (!RestoreAccent(hwnd, owner)) restored = false;
                RestoreSurface(hwnd, owner);
            }
            return restored;
        }

        internal static bool RestoreExternalChanges(int owner)
        {
            bool restoredTaskbar = RestoreTaskbarWindows(owner);
            bool restoredCaptions = RestoreExplorerCaptions(owner);
            return RestoreSettingsApplicationFrames(owner) && restoredTaskbar && restoredCaptions;
        }

        private static List<IntPtr> EnumerateTaskbarWindows()
        {
            var list = new List<IntPtr>(4);
            IntPtr primary = Native.FindWindow("Shell_TrayWnd", null);
            if (primary != IntPtr.Zero) list.Add(primary);
            IntPtr secondary = IntPtr.Zero;
            while (true)
            {
                secondary = Native.FindWindowEx(IntPtr.Zero, secondary, "Shell_SecondaryTrayWnd", null);
                if (secondary == IntPtr.Zero) break;
                list.Add(secondary);
            }
            return list;
        }

        private static bool TryGetAccentPolicy(IntPtr hwnd, out AccentPolicy policy)
        {
            policy = default(AccentPolicy);
            int size = Marshal.SizeOf(typeof(AccentPolicy));
            IntPtr ptr = Marshal.AllocHGlobal(size);
            try
            {
                Marshal.StructureToPtr(policy, ptr, false);
                var data = new WindowCompositionAttributeData
                {
                    Attribute = WcaAccentPolicy,
                    Data = ptr,
                    SizeOfData = new UIntPtr((uint)size)
                };
                if (GetWindowCompositionAttribute(hwnd, ref data) == 0) return false;
                policy = (AccentPolicy)Marshal.PtrToStructure(ptr, typeof(AccentPolicy));
                return true;
            }
            finally { Marshal.FreeHGlobal(ptr); }
        }

        private static bool TrySetAccentPolicy(IntPtr hwnd, AccentPolicy policy)
        {
            int size = Marshal.SizeOf(typeof(AccentPolicy));
            IntPtr ptr = Marshal.AllocHGlobal(size);
            try
            {
                Marshal.StructureToPtr(policy, ptr, false);
                var data = new WindowCompositionAttributeData
                {
                    Attribute = WcaAccentPolicy,
                    Data = ptr,
                    SizeOfData = new UIntPtr((uint)size)
                };
                return SetWindowCompositionAttribute(hwnd, ref data) != 0;
            }
            finally { Marshal.FreeHGlobal(ptr); }
        }

        public void Dispose()
        {
            lock (sync)
            {
                if (disposed) return;
                disposed = true;
            }

            try
            {
                RestoreExternalChanges(recovery.OwnerId);
                if (OwnsSharedIpc())
                {
                    bool anyTapActive = AnyTapActive();
                    WriteSettings(false, BackdropMode.Fade, 0, false, 0x131216, default(ShellThemeConfig), shutdown: true, forceRefresh: true);
                    SignalAllEvents();

                    if (anyTapActive)
                    {
                        var watch = Stopwatch.StartNew();
                        while (watch.ElapsedMilliseconds < 2000)
                        {
                            if (!AnyTapActive()) break;
                            Thread.Sleep(15);
                        }
                    }
                }
            }
            catch { }
            finally
            {
                lock (sync)
                {
                    if (view != IntPtr.Zero) { UnmapViewOfFile(view); view = IntPtr.Zero; }
                    if (mapping != IntPtr.Zero) { CloseHandle(mapping); mapping = IntPtr.Zero; }
                    if (updateEvent != IntPtr.Zero) { CloseHandle(updateEvent); updateEvent = IntPtr.Zero; }
                    if (startHost.UpdateEvent != IntPtr.Zero) { CloseHandle(startHost.UpdateEvent); startHost.UpdateEvent = IntPtr.Zero; }
                    if (folderHost.UpdateEvent != IntPtr.Zero) { CloseHandle(folderHost.UpdateEvent); folderHost.UpdateEvent = IntPtr.Zero; }
                    if (settingsHost.UpdateEvent != IntPtr.Zero) { CloseHandle(settingsHost.UpdateEvent); settingsHost.UpdateEvent = IntPtr.Zero; }
                }
                Status = BackdropStatus.Inactive;
                TrackedFills = 0;
                recovery.Dispose();
            }
        }

        private delegate bool EnumChildProc(IntPtr hwnd, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern bool EnumChildWindows(IntPtr parent, EnumChildProc callback, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern int SetWindowCompositionAttribute(IntPtr hwnd, ref WindowCompositionAttributeData data);

        [DllImport("user32.dll")]
        private static extern int GetWindowCompositionAttribute(IntPtr hwnd, ref WindowCompositionAttributeData data);

        [DllImport("Windows.UI.Xaml.dll", CharSet = CharSet.Unicode, PreserveSig = true)]
        private static extern int InitializeXamlDiagnosticsEx(
            string endPointName,
            uint pid,
            string wszDllXamlDiagnostics,
            string wszTAPDllName,
            Guid tapClsid,
            string wszInitializationData);

        [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool ConvertStringSecurityDescriptorToSecurityDescriptor(
            string stringSecurityDescriptor, uint stringSdRevision, out IntPtr securityDescriptor, out uint securityDescriptorSize);

        [DllImport("kernel32.dll")]
        private static extern IntPtr LocalFree(IntPtr mem);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr CreateFileMapping(
            IntPtr file, IntPtr attributes, uint protect, uint maxSizeHigh, uint maxSizeLow, string name);

        [DllImport("kernel32.dll", EntryPoint = "CreateFileMappingW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr CreateFileMappingWithSa(
            IntPtr file, ref SecurityAttributes attributes, uint protect, uint maxSizeHigh, uint maxSizeLow, string name);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr MapViewOfFile(
            IntPtr mapping, uint desiredAccess, uint offsetHigh, uint offsetLow, UIntPtr bytesToMap);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool UnmapViewOfFile(IntPtr baseAddress);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr CreateEvent(
            IntPtr attributes, bool manualReset, bool initialState, string name);

        [DllImport("kernel32.dll", EntryPoint = "CreateEventW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr CreateEventWithSa(
            ref SecurityAttributes attributes, bool manualReset, bool initialState, string name);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool SetEvent(IntPtr handle);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool CloseHandle(IntPtr handle);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr OpenProcess(uint desiredAccess, bool inheritHandle, uint processId);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool GetExitCodeProcess(IntPtr process, out uint exitCode);

        [DllImport("kernel32.dll", EntryPoint = "QueryFullProcessImageNameW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool QueryFullProcessImageName(IntPtr process, uint flags, StringBuilder exeName, ref uint size);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint processId);

        [DllImport("kernel32.dll", EntryPoint = "Process32FirstW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool Process32First(IntPtr snapshot, ref ProcessEntry32 lppe);

        [DllImport("kernel32.dll", EntryPoint = "Process32NextW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool Process32Next(IntPtr snapshot, ref ProcessEntry32 lppe);
    }
}
