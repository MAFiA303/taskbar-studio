using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading.Tasks;

namespace TaskbarStudio
{
    internal sealed class WindowSplit
    {
        internal const uint HotkeyMessage = 0x0312;
        internal const int LeftHotkey = 1;
        internal const int RightHotkey = 2;
        internal const int DefaultLeftWidth = 33;
        internal const int MinimumLeftWidth = 20;
        internal const int MaximumLeftWidth = 80;

        private readonly Dictionary<IntPtr, int> placements = new Dictionary<IntPtr, int>();
        private int placementNumber;

        internal bool ShortcutsActive { get; private set; }

        internal void SetShortcuts(IntPtr host, bool enabled)
        {
            if (ShortcutsActive == enabled) return;
            if (enabled)
            {
                const uint modifiers = 0x4007; // Alt, Ctrl, Shift, and no key repeat.
                if (!RegisterHotKey(host, LeftHotkey, modifiers, 0x25)) return;
                if (RegisterHotKey(host, RightHotkey, modifiers, 0x27))
                {
                    ShortcutsActive = true;
                    return;
                }
            }
            UnregisterHotKey(host, LeftHotkey);
            UnregisterHotKey(host, RightHotkey);
            ShortcutsActive = false;
        }

        internal IntPtr ActiveAppWindow()
        {
            IntPtr window = GetForegroundWindow();
            if (!ShortcutsActive || window == IntPtr.Zero || window == Native.FindWindow(null, StudioMessages.SettingsTitle))
                return IntPtr.Zero;
            return window;
        }

        internal async Task Place(IntPtr window, int leftPercent, bool left)
        {
            if (window == IntPtr.Zero || !IsWindowVisible(window) || IsIconic(window) || !Native.IsResizableWindow(window)) return;
            ScreenRect desktop = Native.MonitorBounds(window, workArea: true);
            if (desktop.IsEmpty) return;
            uint owner;
            if (Native.GetWindowThreadProcessId(window, out owner) == 0) return;

            int placement = ++placementNumber;
            placements[window] = placement;
            try
            {
                if (IsZoomed(window))
                {
                    const int restore = 9;
                    if (!Native.ShowWindowAsync(window, restore)) return;
                    var elapsed = Stopwatch.StartNew();
                    do { await Task.Delay(25); }
                    while (IsZoomed(window) && elapsed.ElapsedMilliseconds < 750);
                }

                int latest;
                uint currentOwner;
                if (!placements.TryGetValue(window, out latest) || latest != placement || IsZoomed(window) || IsIconic(window)
                    || Native.GetWindowThreadProcessId(window, out currentOwner) == 0 || currentOwner != owner) return;

                int split = (int)desktop.Left + (int)Math.Round(desktop.Width * leftPercent / 100.0);
                int x = left ? (int)desktop.Left : split;
                int right = left ? split : (int)desktop.Right;
                int y = (int)desktop.Top;
                int bottom = (int)desktop.Bottom;
                ScreenRect frame = Native.WindowBounds(window);
                ScreenRect visible = Native.VisibleWindowBounds(window);
                if (!frame.IsEmpty && !visible.IsEmpty)
                {
                    // Align the visible borders. The extra resize area may extend past each column.
                    x -= Math.Max(0, (int)(visible.Left - frame.Left));
                    y -= Math.Max(0, (int)(visible.Top - frame.Top));
                    right += Math.Max(0, (int)(frame.Right - visible.Right));
                    bottom += Math.Max(0, (int)(frame.Bottom - visible.Bottom));
                }

                const uint noZOrder = 0x0004, noActivate = 0x0010, asyncPosition = 0x4000;
                SetWindowPos(window, IntPtr.Zero, x, y, right - x, bottom - y, noZOrder | noActivate | asyncPosition);
            }
            finally
            {
                int latest;
                if (placements.TryGetValue(window, out latest) && latest == placement) placements.Remove(window);
            }
        }

        [DllImport("user32.dll")]
        private static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);

        [DllImport("user32.dll")]
        private static extern bool UnregisterHotKey(IntPtr window, int id);

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();

        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);

        [DllImport("user32.dll")]
        private static extern bool IsIconic(IntPtr window);

        [DllImport("user32.dll")]
        private static extern bool IsZoomed(IntPtr window);

        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr window, IntPtr insertAfter, int x, int y, int width, int height, uint flags);
    }
}
