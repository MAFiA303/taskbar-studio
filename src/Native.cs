using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

namespace TaskbarStudio
{
    internal struct ScreenPoint
    {
        internal readonly double X;
        internal readonly double Y;

        internal ScreenPoint(double x, double y)
        {
            X = x;
            Y = y;
        }
    }

    internal struct ScreenRect
    {
        internal static readonly ScreenRect Empty = default(ScreenRect);

        private readonly bool hasValue;
        internal readonly double Left;
        internal readonly double Top;
        internal readonly double Width;
        internal readonly double Height;

        internal ScreenRect(double left, double top, double width, double height)
        {
            if (width < 0 || height < 0)
            {
                hasValue = false;
                Left = Top = Width = Height = 0;
                return;
            }
            hasValue = true;
            Left = left;
            Top = top;
            Width = width;
            Height = height;
        }

        internal bool IsEmpty { get { return !hasValue; } }
        internal double Right { get { return Left + Width; } }
        internal double Bottom { get { return Top + Height; } }

        internal bool Contains(ScreenPoint point)
        {
            return hasValue && point.X >= Left && point.X <= Right && point.Y >= Top && point.Y <= Bottom;
        }

        internal bool IntersectsWith(ScreenRect rect)
        {
            return hasValue && rect.hasValue
                && rect.Left <= Right && rect.Right >= Left
                && rect.Top <= Bottom && rect.Bottom >= Top;
        }

        internal static ScreenRect Intersect(ScreenRect first, ScreenRect second)
        {
            if (!first.IntersectsWith(second)) return Empty;
            double left = Math.Max(first.Left, second.Left);
            double top = Math.Max(first.Top, second.Top);
            double right = Math.Min(first.Right, second.Right);
            double bottom = Math.Min(first.Bottom, second.Bottom);
            return new ScreenRect(left, top, Math.Max(0, right - left), Math.Max(0, bottom - top));
        }

        internal static ScreenRect Union(ScreenRect first, ScreenRect second)
        {
            if (first.IsEmpty) return second;
            if (second.IsEmpty) return first;
            double left = Math.Min(first.Left, second.Left);
            double top = Math.Min(first.Top, second.Top);
            double right = Math.Max(first.Right, second.Right);
            double bottom = Math.Max(first.Bottom, second.Bottom);
            return new ScreenRect(left, top, right - left, bottom - top);
        }
    }

    internal static class Native
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct HighContrast
        {
            internal uint Size, Flags;
            internal IntPtr Scheme;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool SystemParametersInfo(uint action, uint size, ref HighContrast value, uint flags);

        internal static bool HighContrastEnabled()
        {
            var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)) };
            return SystemParametersInfo(0x0042, value.Size, ref value, 0) && (value.Flags & 1) != 0;
        }

        private const uint AbmGetState = 4;
        private const uint AbmSetState = 10;
        private const long AbsAutoHide = 1;
        private const long AbsAlwaysOnTop = 2;

        [StructLayout(LayoutKind.Sequential)]
        private struct Rect { internal int Left, Top, Right, Bottom; }

        [StructLayout(LayoutKind.Sequential)]
        private struct Point { internal int X, Y; }

        [StructLayout(LayoutKind.Sequential)]
        private struct MonitorInfo
        {
            internal int Size;
            internal Rect Monitor, WorkArea;
            internal uint Flags;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct GuiThreadInfo
        {
            internal int Size;
            internal uint Flags;
            internal IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
            internal Rect CaretBounds;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct AppBarData
        {
            internal int Size;
            internal IntPtr Window;
            internal uint CallbackMessage, Edge;
            internal Rect Bounds;
            internal IntPtr State;
        }

        [DllImport("shell32.dll")]
        private static extern UIntPtr SHAppBarMessage(uint message, ref AppBarData data);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        internal static extern IntPtr FindWindow(string className, string windowName);

        [DllImport("user32.dll")]
        internal static extern bool ShowWindowAsync(IntPtr window, int command);

        [DllImport("user32.dll")]
        internal static extern bool SetForegroundWindow(IntPtr window);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        internal static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        internal static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam,
            IntPtr lParam, uint flags, uint timeout, out UIntPtr result);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        internal static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string className, string windowName);

        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr window, out Rect bounds);

        [DllImport("user32.dll")]
        private static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);

        [DllImport("user32.dll")]
        private static extern bool GetCursorPos(out Point point);

        [DllImport("user32.dll")]
        private static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);

        [DllImport("user32.dll")]
        internal static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

        [DllImport("user32.dll")]
        internal static extern uint GetDpiForWindow(IntPtr window);

        [DllImport("user32.dll")]
        internal static extern int GetWindowRgn(IntPtr window, IntPtr region);

        [DllImport("user32.dll", SetLastError = true)]
        internal static extern int SetWindowRgn(IntPtr window, IntPtr region, bool redraw);

        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW", SetLastError = true)]
        private static extern IntPtr GetWindowLongPtr(IntPtr window, int index);

        [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW", SetLastError = true)]
        private static extern IntPtr SetWindowLongPtr(IntPtr window, int index, IntPtr value);

        [DllImport("user32.dll", EntryPoint = "GetWindowLongW", SetLastError = true)]
        private static extern int GetWindowLong(IntPtr window, int index);

        [DllImport("dwmapi.dll")]
        private static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out Rect value, int size);

        [DllImport("dwmapi.dll")]
        private static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out int value, int size);

        private delegate bool EnumWindowsProc(IntPtr window, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

        [DllImport("user32.dll")]
        internal static extern bool IsWindowVisible(IntPtr window);

        [DllImport("user32.dll")]
        internal static extern bool IsZoomed(IntPtr window);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClassName(IntPtr window, StringBuilder name, int capacity);

        [DllImport("user32.dll", EntryPoint = "SetWindowLongW", SetLastError = true)]
        private static extern int SetWindowLong(IntPtr window, int index, int value);

        [DllImport("kernel32.dll")]
        private static extern void SetLastError(uint error);

        [DllImport("user32.dll", SetLastError = true)]
        internal static extern bool SetLayeredWindowAttributes(IntPtr window, uint colorKey, byte alpha, uint flags);

        [DllImport("user32.dll", SetLastError = true)]
        internal static extern bool GetLayeredWindowAttributes(IntPtr window, out uint colorKey, out byte alpha, out uint flags);

        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        internal static extern bool SetProp(IntPtr window, string name, IntPtr data);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        internal static extern IntPtr GetProp(IntPtr window, string name);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        internal static extern IntPtr RemoveProp(IntPtr window, string name);

        internal static long ReadExtendedStyle(IntPtr window)
        {
            const int extendedStyleIndex = -20;
            SetLastError(0);
            long style = IntPtr.Size == 8 ? GetWindowLongPtr(window, extendedStyleIndex).ToInt64()
                : GetWindowLong(window, extendedStyleIndex);
            int error = Marshal.GetLastWin32Error();
            if (style == 0 && error != 0) throw new Win32Exception(error);
            return style;
        }

        internal static void WriteExtendedStyle(IntPtr window, long style)
        {
            const int extendedStyleIndex = -20;
            SetLastError(0);
            long previous = IntPtr.Size == 8 ? SetWindowLongPtr(window, extendedStyleIndex, new IntPtr(style)).ToInt64()
                : SetWindowLong(window, extendedStyleIndex, (int)style);
            int error = Marshal.GetLastWin32Error();
            if (previous == 0 && error != 0) throw new Win32Exception(error);
        }

        [DllImport("gdi32.dll")]
        internal static extern IntPtr CreateRectRgn(int left, int top, int right, int bottom);

        [DllImport("gdi32.dll")]
        internal static extern IntPtr CreateRoundRectRgn(int left, int top, int right, int bottom, int ellipseWidth, int ellipseHeight);

        [DllImport("gdi32.dll")]
        internal static extern int CombineRgn(IntPtr result, IntPtr first, IntPtr second, int mode);

        [DllImport("gdi32.dll")]
        internal static extern bool EqualRgn(IntPtr first, IntPtr second);

        [DllImport("gdi32.dll")]
        internal static extern bool DeleteObject(IntPtr handle);

        [DllImport("gdi32.dll")]
        private static extern bool PatBlt(IntPtr hdc, int x, int y, int width, int height, uint rop);

        [DllImport("user32.dll")]
        private static extern IntPtr GetDCEx(IntPtr window, IntPtr clipRegion, uint flags);

        [DllImport("user32.dll")]
        private static extern int ReleaseDC(IntPtr window, IntPtr hdc);

        [DllImport("user32.dll")]
        private static extern bool RedrawWindow(IntPtr window, IntPtr updateRect, IntPtr updateRegion, uint flags);

        internal static void RefreshWindowSurface(IntPtr window)
        {
            const uint invalidateAndEraseChildren = 0x0085;
            RedrawWindow(window, IntPtr.Zero, IntPtr.Zero, invalidateAndEraseChildren);
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmExtendFrameIntoClientArea(IntPtr window, ref Margins margins);

        [StructLayout(LayoutKind.Sequential)]
        private struct Margins { internal int Left, Right, Top, Bottom; }

        // Zeros the 32-bpp premultiplied-alpha Win32 GDI redirection surface of Shell_TrayWnd to (0,0,0,0)
        // so legacy GDI white erase rects (255,255,255,0 -> solid white under premultiplied DWM compositing)
        // never appear behind the DirectComposition XAML taskbar island.
        // Note: DCX_CLIPCHILDREN (0x08) MUST be omitted because DesktopWindowContentBridge is a full-size
        // WS_VISIBLE child HWND that would otherwise clip out 100% of the PatBlt area.
        internal static void ClearWindowGdiSurface(IntPtr window)
        {
            if (window == IntPtr.Zero) return;
            ScreenRect bounds = WindowBounds(window);
            if (bounds.IsEmpty) return;
            int w = (int)Math.Ceiling(bounds.Width);
            int h = (int)Math.Ceiling(bounds.Height);

            // Cancel any pending WM_ERASEBKGND / WM_NCPAINT dirty region queued by SetWindowRgn.
            const uint rdwCancelErase = 0x0008 | 0x0010 | 0x0020 | 0x0080 | 0x0800;
            RedrawWindow(window, IntPtr.Zero, IntPtr.Zero, rdwCancelErase);

            var sheetOfGlass = new Margins { Left = -1, Right = -1, Top = -1, Bottom = -1 };
            DwmExtendFrameIntoClientArea(window, ref sheetOfGlass);

            const uint blackness = 0x00000042;
            const uint dcxWindowCache = 0x0001 | 0x0002; // DCX_WINDOW | DCX_CACHE (no DCX_CLIPCHILDREN)
            IntPtr wdc = GetDCEx(window, IntPtr.Zero, dcxWindowCache);
            if (wdc != IntPtr.Zero)
            {
                PatBlt(wdc, 0, 0, w, h, blackness);
                ReleaseDC(window, wdc);
            }
        }

        internal static ScreenRect WindowBounds(IntPtr window)
        {
            Rect bounds;
            if (window == IntPtr.Zero || !GetWindowRect(window, out bounds) || bounds.Right <= bounds.Left || bounds.Bottom <= bounds.Top)
                return ScreenRect.Empty;
            return new ScreenRect(bounds.Left, bounds.Top, bounds.Right - bounds.Left, bounds.Bottom - bounds.Top);
        }

        internal static bool IsResizableWindow(IntPtr window)
        {
            const int styleIndex = -16;
            const int thickFrame = 0x00040000;
            return (GetWindowLong(window, styleIndex) & thickFrame) != 0;
        }

        internal static ScreenRect VisibleWindowBounds(IntPtr window)
        {
            const int extendedFrameBounds = 9;
            Rect bounds;
            if (DwmGetWindowAttribute(window, extendedFrameBounds, out bounds, Marshal.SizeOf(typeof(Rect))) != 0
                || bounds.Right <= bounds.Left || bounds.Bottom <= bounds.Top) return ScreenRect.Empty;
            return new ScreenRect(bounds.Left, bounds.Top, bounds.Right - bounds.Left, bounds.Bottom - bounds.Top);
        }

        internal static long TryReadExtendedStyle(IntPtr window)
        {
            const int extendedStyleIndex = -20;
            return IntPtr.Size == 8 ? GetWindowLongPtr(window, extendedStyleIndex).ToInt64()
                : GetWindowLong(window, extendedStyleIndex);
        }

        internal static IntPtr MonitorHandleForWindow(IntPtr window)
        {
            return window == IntPtr.Zero ? IntPtr.Zero : MonitorFromWindow(window, 2);
        }

        internal static bool IsWindowCloaked(IntPtr window)
        {
            const int dwmwaCloaked = 14;
            int cloaked;
            return DwmGetWindowAttribute(window, dwmwaCloaked, out cloaked, sizeof(int)) == 0 && cloaked != 0;
        }

        internal static int GetWindowClassName(IntPtr window, StringBuilder buffer)
        {
            buffer.Clear();
            return GetClassName(window, buffer, buffer.Capacity);
        }

        internal static void EnumTopLevelWindows(Func<IntPtr, bool> visitor)
        {
            EnumWindows(delegate(IntPtr h, IntPtr p) { return visitor(h); }, IntPtr.Zero);
        }

        internal static ScreenRect MonitorBounds(IntPtr window, bool workArea = false)
        {
            var info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
            if (window == IntPtr.Zero || !GetMonitorInfo(MonitorFromWindow(window, 2), ref info))
                return ScreenRect.Empty;
            Rect bounds = workArea ? info.WorkArea : info.Monitor;
            return new ScreenRect(bounds.Left, bounds.Top, bounds.Right - bounds.Left, bounds.Bottom - bounds.Top);
        }

        internal static bool TryGetPointer(out ScreenPoint position)
        {
            Point point;
            bool valid = GetCursorPos(out point);
            position = new ScreenPoint(point.X, point.Y);
            return valid;
        }

        [DllImport("kernel32.dll")]
        private static extern IntPtr GetCurrentProcess();

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool K32EmptyWorkingSet(IntPtr process);

        internal static void TrimProcessMemory()
        {
            try
            {
                GC.Collect(2, GCCollectionMode.Forced, true);
                GC.WaitForPendingFinalizers();
                GC.Collect(2, GCCollectionMode.Forced, true);
                K32EmptyWorkingSet(GetCurrentProcess());
            }
            catch { }
        }

        internal static bool IsTaskbarMenuOpen(IntPtr window)
        {
            uint process;
            uint thread = GetWindowThreadProcessId(window, out process);
            var info = new GuiThreadInfo { Size = Marshal.SizeOf(typeof(GuiThreadInfo)) };
            const uint menuFlags = 0x04 | 0x08 | 0x10;
            return thread != 0 && GetGUIThreadInfo(thread, ref info) && (info.Flags & menuFlags) != 0;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, UIntPtr wParam,
            string lParam, uint flags, uint timeout, out UIntPtr result);

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

        private const int CaptionColor = 35; // DWMWA_CAPTION_COLOR

        internal static int ReadCaptionColor(IntPtr window)
        {
            int color;
            // Some Windows builds only support setting this attribute.
            return DwmGetWindowAttribute(window, CaptionColor, out color, sizeof(int)) >= 0
                ? color : -1; // DWMWA_COLOR_DEFAULT
        }

        internal static bool TrySetCaptionColor(IntPtr window, int color)
        {
            return DwmSetWindowAttribute(window, CaptionColor, ref color, sizeof(int)) >= 0;
        }

        internal static void EnableDarkCaption(IntPtr window)
        {
            const int useImmersiveDarkMode = 20;
            const int textColor = 36;
            int enabled = 1;
            int caption = 0x0D0A0B;
            int text = 0xF2EEF2;
            DwmSetWindowAttribute(window, useImmersiveDarkMode, ref enabled, sizeof(int));
            TrySetCaptionColor(window, caption);
            DwmSetWindowAttribute(window, textColor, ref text, sizeof(int));
        }

        private static AppBarData Taskbar()
        {
            IntPtr taskbar = FindWindow("Shell_TrayWnd", null);
            if (taskbar == IntPtr.Zero) throw new InvalidOperationException("Windows Explorer's taskbar is unavailable.");
            return new AppBarData { Size = Marshal.SizeOf(typeof(AppBarData)), Window = taskbar };
        }

        internal static bool IsTaskbarAutoHidden()
        {
            AppBarData data = Taskbar();
            return (SHAppBarMessage(AbmGetState, ref data).ToUInt64() & AbsAutoHide) != 0;
        }

        internal static void SetTaskbarAutoHide(bool enabled)
        {
            AppBarData data = Taskbar();
            data.State = new IntPtr(AbsAlwaysOnTop | (enabled ? AbsAutoHide : 0));
            SHAppBarMessage(AbmSetState, ref data);
        }

        internal static void NotifyThemeChanged()
        {
            const uint settingChange = 0x001A;
            const uint abortIfHung = 0x0002;
            UIntPtr result;
            SendMessageTimeout(new IntPtr(0xFFFF), settingChange, UIntPtr.Zero, "ImmersiveColorSet", abortIfHung, 80, out result);
            IntPtr taskbar = FindWindow("Shell_TrayWnd", null);
            if (taskbar != IntPtr.Zero)
                SendMessageTimeout(taskbar, settingChange, UIntPtr.Zero, "TraySettings", abortIfHung, 80, out result);
        }

    }
}
