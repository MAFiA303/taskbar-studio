using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;

namespace TaskbarStudio
{
    internal enum StudioCommand
    {
        Open = 1, SettingsReady, Exit, SetCompact, SetRadius, SetAutoHide, ReadState = 9, SetTransparency, RepairAutoHide,
        ReadSplitState, SetSplitWidth, SetSplitEnabled,
        ReadBackdropState, RefreshBackdropTint = 20,
        SetOverlayTaskbar,
        ReadShellThemeState, SetThemeStartMenu, SetThemeFileExplorer, SetThemeWindowsSettings,
        SetStartTransparency = 28, SetExplorerTransparency, SetGeneralTransparency = 32, SetTransparencyLink,
        SetStartPinnedTransparency, SetStartFoldersTransparency, SetSettingsTransparency,
        SetColorLink, SetSurfaceColor, ReadColorState, ReadColorSlot
    }

    internal static class StudioMessages
    {
        internal const string WindowClass = "TaskbarStudio.Mafium";
        internal const string SettingsTitle = "Taskbar Studio Settings";
        internal const uint Request = 0x8001;
        internal const uint PreviewColor = 0x8002;
        internal const int ShellRepairing = 0x20;
        internal const int ExplorerHighContrast = 1 << 22, ShellSaveFailed = 1 << 23;

        internal static bool Post(StudioCommand command, int value = 0)
        {
            IntPtr host = Native.FindWindow(WindowClass, null);
            return host != IntPtr.Zero && Native.PostMessage(host, Request, new IntPtr((int)command), new IntPtr(value));
        }

        internal static int ReadState(StudioCommand command = StudioCommand.ReadState, int value = 0)
        {
            return (int)ReadState64(command, value);
        }

        internal static long ReadState64(StudioCommand command, int value = 0)
        {
            IntPtr host = Native.FindWindow(WindowClass, null);
            UIntPtr state;
            if (host == IntPtr.Zero || Native.SendMessageTimeout(host, Request, new IntPtr((int)command),
                new IntPtr(value), 2, 180, out state) == IntPtr.Zero) return -1;
            return (long)state.ToUInt64();
        }
    }

    internal sealed class Win32SyncContext : SynchronizationContext
    {
        internal const uint CallbackMessage = 0x8004;
        private readonly object gate = new object();
        private readonly Queue<KeyValuePair<SendOrPostCallback, object>> queue =
            new Queue<KeyValuePair<SendOrPostCallback, object>>(4);
        private readonly IntPtr hostWindow;

        internal Win32SyncContext(IntPtr window)
        {
            hostWindow = window;
        }

        public override void Post(SendOrPostCallback d, object state)
        {
            if (d == null) return;
            bool shouldSignal;
            lock (gate)
            {
                shouldSignal = queue.Count == 0;
                queue.Enqueue(new KeyValuePair<SendOrPostCallback, object>(d, state));
            }
            if (shouldSignal && hostWindow != IntPtr.Zero)
                Native.PostMessage(hostWindow, CallbackMessage, IntPtr.Zero, IntPtr.Zero);
        }

        internal void Drain()
        {
            while (true)
            {
                KeyValuePair<SendOrPostCallback, object> work;
                lock (gate)
                {
                    if (queue.Count == 0) return;
                    work = queue.Dequeue();
                }
                work.Key(work.Value);
            }
        }
    }

    internal sealed class BackgroundStudio
    {
        private const string Title = "Taskbar Studio";
        private const uint TrayMessage = 0x8003;
        private const uint QuitMessage = 0x8005;
        private const int StartupTrimTimerId = 99;
        private readonly TaskbarController controller = new TaskbarController();
        private readonly WindowSplit windowSplit = new WindowSplit();
        private readonly WindowProcedure procedure;
        private readonly uint taskbarCreated = RegisterWindowMessage("TaskbarCreated");
        private Win32SyncContext syncContext;
        private IntPtr window;
        private IntPtr icon;
        private Process settings;
        private int? pendingColor;

        [STAThread]
        private static int Main(string[] arguments)
        {
            if (arguments != null && arguments.Length > 0 && string.Equals(arguments[0], "--attach-tap", StringComparison.Ordinal))
                return RunAttachTap(arguments);
            if (arguments != null && arguments.Length > 0 && arguments[0] == BackdropRecovery.Argument)
                return BackdropRecovery.Run(arguments);

            if (arguments != null && Array.IndexOf(arguments, "--settings") >= 0)
            {
                RunSettingsUi();
                return 0;
            }

            bool minimized = arguments != null && Array.IndexOf(arguments, StartupRegistration.MinimizedArgument) >= 0;
            using (var mutex = new Mutex(false, "Local\\TaskbarStudio"))
            {
                bool acquired;
                try { acquired = mutex.WaitOne(0); }
                catch (AbandonedMutexException) { acquired = true; }
                if (!acquired)
                {
                    if (!minimized) StudioMessages.Post(StudioCommand.Open);
                    return 0;
                }
                try { new BackgroundStudio().Run(minimized); }
                catch (Exception error) { MessageBox(IntPtr.Zero, error.GetBaseException().Message, Title, 0x10); }
                finally { mutex.ReleaseMutex(); }
            }
            return 0;
        }

        // Keep Studio (WPF) and InitializeXamlDiagnosticsEx (Windows.UI.Xaml) out of Main's JIT graph!
        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void RunSettingsUi()
        {
            Studio.RunSettings();
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static int RunAttachTap(string[] arguments)
        {
            return TaskbarBackdrop.RunAttachCli(arguments);
        }

        private BackgroundStudio() { procedure = HandleMessage; }

        private void Run(bool minimized)
        {
            IntPtr module = GetModuleHandle(null);
            icon = LoadIcon(module, new IntPtr(32512));
            if (icon == IntPtr.Zero) icon = LoadIcon(module, new IntPtr(1));
            if (icon == IntPtr.Zero) throw new Win32Exception("The Mafium app icon could not be loaded.");
            var windowClass = new WindowClass {
                Size = Marshal.SizeOf(typeof(WindowClass)), Instance = module, Name = StudioMessages.WindowClass,
                Procedure = procedure, Icon = icon, SmallIcon = icon
            };
            if (RegisterClassEx(ref windowClass) == 0) throw new Win32Exception();
            const uint toolWindow = 0x00000080;
            // The hidden top-level window receives notification-area, timer, hotkey, and Explorer restart messages.
            window = CreateWindowEx(toolWindow, windowClass.Name, Title, 0,
                0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, module, IntPtr.Zero);
            if (window == IntPtr.Zero) throw new Win32Exception();

            syncContext = new Win32SyncContext(window);
            SynchronizationContext.SetSynchronizationContext(syncContext);

            try
            {
                SetTrayIcon(true);
                controller.Start(window);
                windowSplit.SetShortcuts(window, controller.SplitEnabled);
                if (!minimized) OpenSettings();
                SetTimer(window, new UIntPtr(StartupTrimTimerId), 1500, IntPtr.Zero);

                NativeMsg msg;
                while (GetMessage(out msg, IntPtr.Zero, 0, 0) > 0)
                {
                    TranslateMessage(ref msg);
                    DispatchMessage(ref msg);
                }
            }
            finally
            {
                KillTimer(window, new UIntPtr(StartupTrimTimerId));
                try { controller.Dispose(); }
                finally
                {
                    windowSplit.SetShortcuts(window, false);
                    SetTrayIcon(false);
                    IntPtr editor = SettingsWindow();
                    if (editor != IntPtr.Zero) Native.PostMessage(editor, 0x0010, IntPtr.Zero, IntPtr.Zero);
                    if (settings != null) settings.Dispose();
                    DestroyWindow(window);
                }
            }
        }

        private void RequestExit()
        {
            if (window != IntPtr.Zero)
                Native.PostMessage(window, QuitMessage, IntPtr.Zero, IntPtr.Zero);
            else
                PostQuitMessage(0);
        }

        private IntPtr HandleMessage(IntPtr handle, uint message, IntPtr wParam, IntPtr lParam)
        {
            try
            {
                if (message == taskbarCreated && window != IntPtr.Zero)
                {
                    SetTrayIcon(true);
                    controller.OnTaskbarCreated();
                }
                switch (message)
                {
                    case 0x0113: // WM_TIMER
                        int timerId = (int)wParam.ToInt64();
                        if (timerId == StartupTrimTimerId)
                        {
                            KillTimer(handle, new UIntPtr(StartupTrimTimerId));
                            if (settings != null && settings.HasExited)
                            {
                                settings.Dispose();
                                settings = null;
                            }
                            Native.TrimProcessMemory();
                        }
                        else
                        {
                            controller.OnTimer(timerId);
                        }
                        return IntPtr.Zero;
                    case Win32SyncContext.CallbackMessage:
                        if (syncContext != null) syncContext.Drain();
                        return IntPtr.Zero;
                    case QuitMessage:
                        PostQuitMessage(0);
                        return IntPtr.Zero;
                    case 0x001A: // WM_SETTINGCHANGE
                    case 0x007E: // WM_DISPLAYCHANGE
                    case 0x0320: // WM_DWMCOLORIZATIONCOLORCHANGED
                        controller.OnThemeChanged();
                        break;
                    case StudioMessages.Request: return HandleCommand((StudioCommand)wParam.ToInt32(), lParam.ToInt32());
                    case WindowSplit.HotkeyMessage:
                        int hotkey = wParam.ToInt32();
                        if (hotkey == WindowSplit.LeftHotkey || hotkey == WindowSplit.RightHotkey)
                        {
                            IntPtr target = windowSplit.ActiveAppWindow();
                            if (target != IntPtr.Zero && syncContext != null)
                            {
                                bool isLeft = hotkey == WindowSplit.LeftHotkey;
                                syncContext.Post(async delegate {
                                    await windowSplit.Place(target, controller.SplitLeftWidth, isLeft);
                                }, null);
                            }
                        }
                        return IntPtr.Zero;
                    case TrayMessage:
                        if (lParam.ToInt32() == 0x0202 || lParam.ToInt32() == 0x0203) OpenSettings();
                        if (lParam.ToInt32() == 0x0205) OpenTrayMenu();
                        return IntPtr.Zero;
                    case 0x0010: return IntPtr.Zero;
                    case 0x0016: // WM_ENDSESSION
                        if (wParam != IntPtr.Zero) RequestExit();
                        return IntPtr.Zero;
                }
            }
            catch (Exception error)
            {
                MessageBox(handle, error.GetBaseException().Message, Title, 0x10);
                return IntPtr.Zero;
            }
            return DefWindowProc(handle, message, wParam, lParam);
        }

        private IntPtr HandleCommand(StudioCommand command, int value)
        {
            switch (command)
            {
                case StudioCommand.ReadSplitState:
                    return new IntPtr(controller.SplitLeftWidth | (controller.SplitEnabled ? 0x100 : 0)
                        | (windowSplit.ShortcutsActive ? 0x200 : 0) | (controller.SettingsSaveFailed ? 0x400 : 0));
                case StudioCommand.SetSplitWidth:
                    controller.SetSplitWidth(value);
                    return IntPtr.Zero;
                case StudioCommand.SetSplitEnabled:
                    controller.SetSplitEnabled(value != 0);
                    windowSplit.SetShortcuts(window, controller.SplitEnabled);
                    return IntPtr.Zero;
                case StudioCommand.ReadBackdropState:
                    int fills = Math.Min(63, Math.Max(0, controller.BackdropTrackedFills));
                    int backdropFlags = (((int)controller.BackdropStatus & 0x7) << 6)
                        | (fills << 9)
                        | (controller.OverlayTaskbar ? 0x10000 : 0);
                    return new IntPtr((uint)backdropFlags | ((long)controller.AccentRgb << 24));
                case StudioCommand.RefreshBackdropTint:
                    controller.OnThemeChanged();
                    return IntPtr.Zero;
                case StudioCommand.ReadShellThemeState:
                    // One x64 response for all shell controls. Count + 2 includes
                    // unavailable (-2), waiting (-1), and up to 61 Explorer windows.
                    int flags = (controller.ThemeStartMenu ? 1 : 0)
                        | (controller.ThemeFileExplorer ? 2 : 0)
                        | (controller.ThemeWindowsSettings ? 4 : 0)
                        | (controller.RepairInProgress ? StudioMessages.ShellRepairing : 0)
                        | (controller.StartTransparency << 8)
                        | ((controller.ExplorerWindowCount + 2) << 16)
                        | (controller.ExplorerHighContrast ? StudioMessages.ExplorerHighContrast : 0)
                        | (controller.SettingsSaveFailed ? StudioMessages.ShellSaveFailed : 0);
                    return new IntPtr((uint)flags | ((long)controller.ExplorerTransparency << 24)
                        | ((long)controller.GeneralTransparency << 32)
                        | (((long)controller.LinkedTransparency & 0x3F) << 40)
                        | ((long)controller.Transparency << 48)
                        | (((long)controller.SettingsTransparency & 0x7F) << 56));
                case StudioCommand.ReadColorState:
                    long colorFlags = (controller.StartPinnedTransparency & 0xFF)
                        | ((controller.StartFoldersTransparency & 0xFF) << 8)
                        | (((int)controller.LinkedColors & 0x3F) << 16);
                    return new IntPtr(colorFlags | ((long)(uint)controller.ColorVersion << 24));
                case StudioCommand.ReadColorSlot:
                    return new IntPtr(controller.ReadColorSlot(value));
            }
            if (controller.RepairInProgress && command != StudioCommand.ReadState
                && command != StudioCommand.Open && command != StudioCommand.SettingsReady) return IntPtr.Zero;
            switch (command)
            {
                case StudioCommand.Open: OpenSettings(); break;
                case StudioCommand.SettingsReady: PresentSettings(); break;
                case StudioCommand.Exit: RequestExit(); break;
                case StudioCommand.SetCompact: controller.SetCompact(value != 0); break;
                case StudioCommand.SetOverlayTaskbar: controller.SetOverlayTaskbar(value != 0); break;
                case StudioCommand.SetRadius: controller.SetRadius(value); break;
                case StudioCommand.SetThemeStartMenu: controller.SetThemeStartMenu(value != 0); break;
                case StudioCommand.SetThemeFileExplorer: controller.SetThemeFileExplorer(value != 0); break;
                case StudioCommand.SetThemeWindowsSettings: controller.SetThemeWindowsSettings(value != 0); break;
                case StudioCommand.SetStartTransparency:
                case StudioCommand.SetExplorerTransparency:
                case StudioCommand.SetStartPinnedTransparency:
                case StudioCommand.SetStartFoldersTransparency:
                case StudioCommand.SetSettingsTransparency:
                case StudioCommand.SetTransparency:
                case StudioCommand.SetGeneralTransparency:
                case StudioCommand.SetTransparencyLink:
                    controller.SetShellTransparency(command, value);
                    break;
                case StudioCommand.SetColorLink:
                    controller.SetColorLink(value);
                    break;
                case StudioCommand.SetSurfaceColor:
                    controller.SetSurfaceColor(value);
                    break;
                case StudioCommand.SetAutoHide: controller.SetAutoHide(value != 0); break;
                case StudioCommand.RepairAutoHide:
                    if (syncContext != null)
                        syncContext.Post(delegate { controller.RepairAutoHide(value != 0); }, null);
                    break;
                case StudioCommand.ReadState:
                    controller.SynchronizeAutoHide();
                    int state = (controller.Compact ? 1 : 0) | (controller.AutoHide ? 2 : 0)
                        | (controller.TaskbarAvailable ? 4 : 0) | (controller.LayoutUnavailable ? 8 : 0)
                        | (controller.TransparencyUnavailable ? 16 : 0) | (controller.SettingsSaveFailed ? 32 : 0);
                    return new IntPtr(state | (controller.Radius << 8) | (controller.Transparency << 16)
                        | ((int)controller.Repair << 24));
            }
            return IntPtr.Zero;
        }

        private void OpenSettings(int? color = null)
        {
            if (color.HasValue) pendingColor = color;
            if (PresentSettings()) return;
            if (settings != null)
            {
                if (!settings.HasExited) return;
                settings.Dispose();
                settings = null;
            }
            settings = Process.Start(new ProcessStartInfo(Assembly.GetExecutingAssembly().Location, "--settings") { UseShellExecute = false });
            if (window != IntPtr.Zero)
                SetTimer(window, new UIntPtr(StartupTrimTimerId), 2000, IntPtr.Zero);
        }

        private IntPtr SettingsWindow()
        {
            if (settings == null || settings.HasExited) return IntPtr.Zero;
            settings.Refresh();
            IntPtr editor = settings.MainWindowHandle;
            uint pid;
            return editor != IntPtr.Zero && Native.GetWindowThreadProcessId(editor, out pid) != 0 && pid == settings.Id
                ? editor : IntPtr.Zero;
        }

        private bool PresentSettings()
        {
            IntPtr editor = SettingsWindow();
            if (editor == IntPtr.Zero) return false;
            if (pendingColor.HasValue)
            {
                Native.PostMessage(editor, StudioMessages.PreviewColor, new IntPtr(pendingColor.Value), IntPtr.Zero);
                pendingColor = null;
            }
            Native.ShowWindowAsync(editor, 9);
            Native.SetForegroundWindow(editor);
            return true;
        }

        private void SetTrayIcon(bool visible)
        {
            var data = new NotifyIconData { Size = Marshal.SizeOf(typeof(NotifyIconData)), Window = window, Id = 1,
                Flags = 7, Callback = TrayMessage, Icon = icon, Text = Title };
            Shell_NotifyIcon(visible ? 0u : 2u, ref data);
        }

        private void OpenTrayMenu()
        {
            ScreenPoint pointer;
            if (!Native.TryGetPointer(out pointer)) return;
            IntPtr menu = CreatePopupMenu();
            if (menu == IntPtr.Zero) return;
            var bitmaps = new IntPtr[MafiumBrand.Colors.Length];
            try
            {
                const uint checkedFlag = 0x0008;
                const uint disabledFlag = 0x0001;
                uint toggleLock = controller.RepairInProgress ? disabledFlag : 0u;

                AppendMenu(menu, 0, new UIntPtr(1), "Open Taskbar Studio");
                AppendMenu(menu, 0x800, UIntPtr.Zero, null);
                AppendMenu(menu, toggleLock | (controller.Transparency == 100 ? checkedFlag : 0u), new UIntPtr(3), "Clear taskbar (100%)");
                AppendMenu(menu, toggleLock | (controller.Compact ? checkedFlag : 0u), new UIntPtr(4), "Compact taskbar");
                AppendMenu(menu, toggleLock | (controller.OverlayTaskbar ? checkedFlag : 0u), new UIntPtr(6), "Extend windows under taskbar");
                AppendMenu(menu, 0x800, UIntPtr.Zero, null);
                AppendMenu(menu, toggleLock | (controller.ThemeStartMenu ? checkedFlag : 0u), new UIntPtr(7), "Theme Start menu");
                AppendMenu(menu, toggleLock | (controller.ThemeFileExplorer ? checkedFlag : 0u), new UIntPtr(8), "Theme File Explorer");
                AppendMenu(menu, toggleLock | (controller.ThemeWindowsSettings ? checkedFlag : 0u), new UIntPtr(9), "Theme Windows Settings");
                AppendMenu(menu, 0x800, UIntPtr.Zero, null);
                IntPtr colors = CreatePopupMenu();
                if (colors != IntPtr.Zero)
                {
                    for (int i = 0; i < controller.Swatches.Count; i++)
                    {
                        int rgb = controller.Swatches[i];
                        string hex = "#" + rgb.ToString("X6", CultureInfo.InvariantCulture);
                        string label = SwatchLabel(hex);
                        AppendMenu(colors, 0, new UIntPtr((uint)(20 + i)), label + "  " + hex);
                        bitmaps[i] = CreateSwatch(rgb);
                        if (bitmaps[i] != IntPtr.Zero)
                        {
                            var item = new MenuItemInfo { Size = Marshal.SizeOf(typeof(MenuItemInfo)), Mask = 0x80, Bitmap = bitmaps[i] };
                            SetMenuItemInfo(colors, (uint)(20 + i), false, ref item);
                        }
                    }
                    AppendMenu(menu, 0x10, new UIntPtr((ulong)colors.ToInt64()), "Preview a palette color");
                }
                AppendMenu(menu, 0x800, UIntPtr.Zero, null);
                AppendMenu(menu, controller.RepairInProgress ? 1u : 0u, new UIntPtr(2), "Exit Taskbar Studio");
                Native.SetForegroundWindow(window);
                int selection = TrackPopupMenu(menu, 0x102, (int)pointer.X, (int)pointer.Y, 0, window, IntPtr.Zero);
                Native.PostMessage(window, 0, IntPtr.Zero, IntPtr.Zero);
                if (selection == 1) OpenSettings();
                else if (selection == 2 && !controller.RepairInProgress) RequestExit();
                else if (selection == 3 && !controller.RepairInProgress) controller.ToggleClearTaskbar();
                else if (selection == 4 && !controller.RepairInProgress) controller.SetCompact(!controller.Compact);
                else if (selection == 6 && !controller.RepairInProgress) controller.SetOverlayTaskbar(!controller.OverlayTaskbar);
                else if (selection == 7 && !controller.RepairInProgress) controller.SetThemeStartMenu(!controller.ThemeStartMenu);
                else if (selection == 8 && !controller.RepairInProgress) controller.SetThemeFileExplorer(!controller.ThemeFileExplorer);
                else if (selection == 9 && !controller.RepairInProgress) controller.SetThemeWindowsSettings(!controller.ThemeWindowsSettings);
                else if (selection >= 20 && selection < 20 + controller.Swatches.Count)
                    OpenSettings(controller.Swatches[selection - 20]);
            }
            finally
            {
                DestroyMenu(menu);
                foreach (IntPtr bitmap in bitmaps)
                    if (bitmap != IntPtr.Zero) Native.DeleteObject(bitmap);
            }
        }

        private static string SwatchLabel(string hex)
        {
            foreach (var swatch in MafiumBrand.Colors)
                if (string.Equals(swatch.Item2, hex, StringComparison.OrdinalIgnoreCase))
                    return swatch.Item1;
            return "Custom";
        }

        private static IntPtr CreateSwatch(int rgb)
        {
            const int size = 12;
            int tint = unchecked((int)0xFF000000) | (rgb & 0xFFFFFF);
            var pixels = new int[size * size];
            for (int i = 0; i < pixels.Length; i++)
                pixels[i] = i < size || i >= pixels.Length - size || i % size == 0 || i % size == size - 1
                    ? unchecked((int)0xFF383440) : tint;
            return CreateBitmap(size, size, 1, 32, pixels);
        }

        private delegate IntPtr WindowProcedure(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        private struct NativeMsg
        {
            internal IntPtr Window;
            internal uint Message;
            internal IntPtr WParam, LParam;
            internal uint Time;
            internal int PtX, PtY;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct WindowClass
        {
            internal int Size;
            internal uint Style;
            internal WindowProcedure Procedure;
            internal int ClassExtra, WindowExtra;
            internal IntPtr Instance, Icon, Cursor, Background;
            internal string Menu, Name;
            internal IntPtr SmallIcon;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct NotifyIconData
        {
            internal int Size;
            internal IntPtr Window;
            internal uint Id, Flags, Callback;
            internal IntPtr Icon;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string Text;
            internal uint State, StateMask;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] internal string Info;
            internal uint Version;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] internal string InfoTitle;
            internal uint InfoFlags;
            internal Guid Guid;
            internal IntPtr BalloonIcon;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MenuItemInfo
        {
            internal int Size;
            internal uint Mask, Type, State, Id;
            internal IntPtr SubMenu, CheckedBitmap, UncheckedBitmap, Data, Text;
            internal uint TextLength;
            internal IntPtr Bitmap;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr GetModuleHandle(string module);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr LoadIcon(IntPtr module, IntPtr name);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern ushort RegisterClassEx(ref WindowClass windowClass);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr CreateWindowEx(uint exStyle,
            string windowClass, string title, uint style, int x, int y, int width, int height,
            IntPtr parent, IntPtr menu, IntPtr instance, IntPtr param);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr DefWindowProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool DestroyWindow(IntPtr window);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern uint RegisterWindowMessage(string name);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int MessageBox(IntPtr window, string text, string title, uint flags);
        [DllImport("shell32.dll", CharSet = CharSet.Unicode)] private static extern bool Shell_NotifyIcon(uint message, ref NotifyIconData data);
        [DllImport("user32.dll")] private static extern IntPtr CreatePopupMenu();
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool AppendMenu(IntPtr menu, uint flags, UIntPtr id, string text);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool SetMenuItemInfo(IntPtr menu, uint item, bool byPosition, ref MenuItemInfo info);
        [DllImport("user32.dll")] private static extern int TrackPopupMenu(IntPtr menu, uint flags, int x, int y, int reserved, IntPtr window, IntPtr rect);
        [DllImport("user32.dll")] private static extern bool DestroyMenu(IntPtr menu);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateBitmap(int width, int height, uint planes, uint bitsPerPixel, int[] bits);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetMessage(out NativeMsg msg, IntPtr window, uint min, uint max);
        [DllImport("user32.dll")] private static extern bool TranslateMessage(ref NativeMsg msg);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr DispatchMessage(ref NativeMsg msg);
        [DllImport("user32.dll")] private static extern void PostQuitMessage(int exitCode);
        [DllImport("user32.dll")] private static extern UIntPtr SetTimer(IntPtr window, UIntPtr id, uint elapsedMs, IntPtr callback);
        [DllImport("user32.dll")] private static extern bool KillTimer(IntPtr window, UIntPtr id);
    }
}
